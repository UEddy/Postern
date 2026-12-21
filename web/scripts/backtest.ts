// `npm run backtest`: replays the Blend adapter's liquidity and backstop rules
// on Blend Fixed v2.1 (mainnet) over the history the mainnet RPC keeps (about
// seven days), and counts the exits Postern's Conservative tier would have
// made. Read only: it spends nothing.
//
// How: read each reserve's state and the backstop's balance now, page through
// every event the pool and the backstop emitted in the window, and walk back
// from now, undoing each event's b-token, d-token and backstop share change,
// so the state at every ledger in the window is known. Then a simulated
// keeper reads the rules every KEEPER_LEDGERS ledgers with the adapter's
// formulas and the tier's hold, stage and reopen logic.
//
// Not replayed: rules that need oracle price history (`price`, `oracle`),
// which the RPC does not keep. b_rate and d_rate are held at today's values
// (interest moves them by well under 1% in a week).
import { writeFileSync } from "node:fs";
import { Chain, addr, asAddr, big } from "../src/lib/chain.ts";

const RPC = process.env.MAINNET_RPC_URL ?? "https://mainnet.sorobanrpc.com";
const POOL = "CBAKAZUEJBAFA2DCGBRS2WKJT3FNIMJBHTFL76AY7XMAVEINQNNIQWAO"; // Blend Fixed v2.1
const USDC = "CCW67TSZV3SSS2HXMBQ5JFGCKJNXKZM7UQUWUZPUTHXSTZLEO7SJMI75";
const KEEPER_LEDGERS = 6; // a poke about every 30 seconds, as `npm run keeper` does
// Conservative tier and Blend parameters, as deployed in `make testnet`
const T = { hold: 3, maxGap: 60, reopen: 100, stageBps: 2_500, stageInterval: 10 };
const P = { q4wSlow: 1_000, q4wFull: 2_500, utilSlow: 9_000, coverSlow: 3_500, coverFull: 6_000, drainSlow: 1_500, drainFull: 3_000, refSeconds: 3_600 };
const SCALAR_12 = 10n ** 12n;
const SEV_SLOW = 1, SEV_FULL = 2, SEV_FIRM = 3;

async function rpc(method: string, params: any) {
  for (let i = 0; ; i++) {
    try {
      const r = await fetch(RPC, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }) });
      const j: any = await r.json();
      if (j.error) throw new Error(JSON.stringify(j.error));
      return j.result;
    } catch (e) {
      if (i >= 4) throw e;
      await new Promise((r) => setTimeout(r, 500 * 2 ** i));
    }
  }
}

// A getEvents cursor is a TOID: the ledger sequence sits in the top 32 bits.
const cursorLedger = (c: string) => Number(BigInt(c.split("-")[0]) >> 32n);

async function events(contract: string, from: number, to: number) {
  const out: any[] = [];
  let cursor: string | undefined;
  for (;;) {
    const params: any = { filters: [{ type: "contract", contractIds: [contract] }], pagination: { limit: 1000 }, xdrFormat: "json" };
    if (cursor) params.pagination.cursor = cursor;
    else params.startLedger = from;
    const r = await rpc("getEvents", params);
    for (const e of r.events) if (e.ledger <= to) out.push(e);
    // A page can hold fewer than `limit` events and still not be the end: the
    // RPC scans a bounded ledger range per call. Stop only once the cursor has
    // passed `to` or stops moving.
    if (r.events.at(-1)?.ledger > to || !r.cursor || r.cursor === cursor) break;
    if (cursorLedger(r.cursor) >= to) break;
    cursor = r.cursor;
  }
  return out;
}

const n = (v: any) => BigInt(v?.i128 ?? v?.u128 ?? v);
const sym = (e: any) => e.topicJson[0].symbol;
const topicAddr = (e: any, i: number) => e.topicJson[i]?.address;

const chain = new Chain("mainnet", RPC);
const health = await rpc("getHealth", {});
const inst = await chain.instance(POOL);
const backstop = asAddr(inst.storage.get("Backstop"));
const now = (await rpc("getLatestLedger", {})).sequence as number;
const reserve = await chain.view<any>(POOL, "get_reserve", [addr(USDC)]);
const pd = await chain.view<any>(backstop, "pool_data", [addr(POOL)]);
const cfg = await chain.view<any>(POOL, "get_config");
const start = health.oldestLedger + 1;
const [poolEv, bsEv] = await Promise.all([events(POOL, start, now), events(backstop, start, now)]);
const bsPool = bsEv.filter((e) => topicAddr(e, 1) === POOL);

// Close times, to turn the hourly reference update into ledgers.
const first = await rpc("getLedgers", { startLedger: start, pagination: { limit: 1 } });
const t0 = Number(first.ledgers[0].ledgerCloseTime);
const t1 = Number((await rpc("getLatestLedger", {})).closeTime ?? health.latestLedgerCloseTime);
const secPerLedger = (t1 - t0) / (now - start);
const refLedgers = Math.round(P.refSeconds / secPerLedger);

// --- walk back from now ------------------------------------------------------
type St = { b: bigint; d: bigint; shares: bigint; q4w: bigint; status: number };
const bRate = big(reserve.data.b_rate), dRate = big(reserve.data.d_rate);
const shares0 = big(pd.shares);
let cur: St = {
  b: big(reserve.data.b_supply),
  d: big(reserve.data.d_supply),
  shares: shares0,
  q4w: (big(pd.q4w_pct) * shares0) / 10_000_000n,
  status: Number(cfg.status),
};
const all = [...poolEv.map((e) => ({ e, src: "pool" })), ...bsPool.map((e) => ({ e, src: "backstop" }))].sort((a, b) =>
  a.e.id < b.e.id ? -1 : 1,
);
const unknown: Record<string, number> = {};
const seen: Record<string, number> = {};
const timeline: { ledger: number; st: St }[] = [{ ledger: now + 1, st: { ...cur } }];
for (let i = all.length - 1; i >= 0; i--) {
  const { e, src } = all[i];
  const s = sym(e);
  seen[`${src}:${s}`] = (seen[`${src}:${s}`] ?? 0) + 1;
  const v = e.valueJson?.vec;
  if (src === "pool") {
    if (topicAddr(e, 1) !== USDC && !["set_status", "update_status"].includes(s)) continue;
    // undo: supply and supply_collateral minted b tokens, withdraw burned them
    if (s === "supply" || s === "supply_collateral") cur.b -= n(v[1]);
    else if (s === "withdraw" || s === "withdraw_collateral") cur.b += n(v[1]);
    else if (s === "borrow" || s === "flash_loan") cur.d -= n(v[1]);
    else if (s === "repay") cur.d += n(v[1]);
    else if (s === "defaulted_debt") cur.d += n(e.valueJson);
    else if (!["reserve_emission_update", "gulp_emissions", "new_auction", "fill_auction", "delete_auction", "claim", "bad_debt"].includes(s))
      unknown[s] = (unknown[s] ?? 0) + 1;
  } else {
    if (s === "deposit") cur.shares -= n(v[1]);
    else if (s === "queue_withdrawal") cur.q4w -= n(v[0]);
    else if (s === "dequeue_withdrawal") cur.q4w += n(e.valueJson);
    else if (s === "withdraw") {
      cur.shares += n(v[0]);
      cur.q4w += n(v[0]);
    } else if (!["donate", "distribute", "gulp_emissions", "draw", "claim"].includes(s)) unknown[`backstop:${s}`] = (unknown[`backstop:${s}`] ?? 0) + 1;
  }
  timeline.push({ ledger: e.ledger, st: { ...cur } });
}
timeline.reverse(); // timeline[k].st holds from timeline[k].ledger until the next entry
// The state at ledger l: the last entry that starts at or before l. A binary
// search, so every caller (the range scan and each simulated position) can
// read the timeline from its start.
const stateAt = (l: number) => {
  let lo = 0, hi = timeline.length - 1;
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (timeline[mid].ledger <= l) lo = mid;
    else hi = mid - 1;
  }
  return timeline[lo].st;
};

const supplyOf = (s: St) => (s.b * bRate) / SCALAR_12;
const liabOf = (s: St) => (s.d * dRate + SCALAR_12 - 1n) / SCALAR_12;
const freeOf = (s: St) => {
  const f = supplyOf(s) - liabOf(s);
  return f > 0n ? f : 0n;
};
const maxUtilBps = BigInt(reserve.config.max_util) / 1_000n;

// --- simulated keeper and vault ----------------------------------------------
function run(position: bigint) {
  let status: "open" | "staged" | "exited" = "open";
  let pos = position;
  let firstSeen = new Map<string, number>();
  let lastObs = 0, lastStage = 0, clearSince = 0;
  let ref = freeOf(stateAt(start)), refAt = start;
  const exits: any[] = [];
  let reopens = 0, ledgersOut = 0;
  const stretches: { out_at: number; reopen_at: number | null; rules: string[] }[] = [];
  const peak = { util: 0n, drain: 0n, q4w: 0n, cover: 0n };
  for (let l = start; l <= now; l += KEEPER_LEDGERS) {
    const s = stateAt(l);
    // hourly update of the drain reference, as the adapter's `math::step_toward`:
    // it moves toward the current reading by at most drain_slow/2, up or down
    if (l - refAt >= refLedgers) {
      const f = freeOf(s);
      const step = (ref * BigInt(P.drainSlow / 2)) / 10_000n;
      ref = ref <= 0n ? f : f > ref + step ? ref + step : f < ref - step ? ref - step : f;
      refAt = l;
    }
    const sig: { rule: string; sev: number }[] = [];
    if (s.status > 1) sig.push({ rule: "status", sev: s.status % 2 === 0 ? SEV_FIRM : SEV_FULL });
    const q4wBps = s.shares > 0n ? (s.q4w * 10_000n) / s.shares : 0n;
    if (q4wBps > peak.q4w) peak.q4w = q4wBps;
    if (q4wBps >= P.q4wFull) sig.push({ rule: "q4w", sev: SEV_FULL });
    else if (q4wBps >= P.q4wSlow) sig.push({ rule: "q4w", sev: SEV_SLOW });
    const sup = supplyOf(s), liab = liabOf(s);
    if (sup > 0n) {
      const u = (liab * 10_000n) / sup;
      if (u > peak.util) peak.util = u;
      if (u >= P.utilSlow) sig.push({ rule: "util", sev: SEV_SLOW });
      if (u > maxUtilBps) sig.push({ rule: "over_max_util", sev: SEV_SLOW });
    }
    const free = freeOf(s);
    if (ref > 0n && free < ref) {
      const d = ((ref - free) * 10_000n) / ref;
      if (d > peak.drain) peak.drain = d;
      if (d >= P.drainFull) sig.push({ rule: "drain", sev: SEV_FULL });
      else if (d >= P.drainSlow) sig.push({ rule: "drain", sev: SEV_SLOW });
    }
    if (pos > 0n && status !== "exited") {
      const c = free > 0n ? (pos * 10_000n + free - 1n) / free : 10n ** 12n;
      if (c > peak.cover) peak.cover = c;
      if (c >= P.coverFull) sig.push({ rule: "cover", sev: SEV_FULL });
      else if (c >= P.coverSlow) sig.push({ rule: "cover", sev: SEV_SLOW });
    }
    // the vault's hold counters
    const fresh = lastObs === 0 || l - lastObs > T.maxGap;
    const nextSeen = new Map<string, number>();
    for (const x of sig) nextSeen.set(x.rule, fresh ? l : (firstSeen.get(x.rule) ?? l));
    firstSeen = nextSeen;
    lastObs = l;
    if (sig.length === 0) { if (clearSince === 0) clearSince = l; } else clearSince = 0;
    let sev = 0;
    const confirmed: string[] = [];
    for (const x of sig) {
      const hold = x.sev >= SEV_FIRM ? 0 : T.hold;
      if (l - (firstSeen.get(x.rule) ?? l) >= hold) { sev = Math.max(sev, x.sev); confirmed.push(x.rule); }
    }
    if (status !== "open") ledgersOut += KEEPER_LEDGERS;
    if (sev >= SEV_SLOW && pos > 0n) {
      const share = sev >= SEV_FULL ? 10_000 : lastStage === 0 || l - lastStage >= T.stageInterval ? T.stageBps : 0;
      if (share > 0) {
        const out = (pos * BigInt(share)) / 10_000n;
        pos -= out;
        if (status === "open") stretches.push({ out_at: l, reopen_at: null, rules: [] });
        const st = stretches[stretches.length - 1];
        for (const r of confirmed) if (!st.rules.includes(r)) st.rules.push(r);
        exits.push({ ledger: l, rules: confirmed, kind: sev >= SEV_FULL ? "full" : "staged", out: Number(out) / 1e7 });
        if (sev < SEV_FULL) lastStage = l;
        status = sev >= SEV_FULL || pos === 0n ? "exited" : "staged";
      }
    }
    // reopen once every rule has read false for `reopen` ledgers; money goes back in
    if (status !== "open" && sig.length === 0 && clearSince > 0 && l - clearSince >= T.reopen) {
      status = "open"; pos = position; lastStage = 0; firstSeen = new Map(); reopens++;
      stretches[stretches.length - 1].reopen_at = l;
    }
  }
  return {
    position_usdc: Number(position) / 1e7,
    exits: exits.length,
    full_exits: exits.filter((e) => e.kind === "full").length,
    staged_exits: exits.filter((e) => e.kind === "staged").length,
    reopens,
    share_of_window_out_of_pool: Number(((ledgersOut / (now - start)) * 100).toFixed(1)),
    first_exits: exits.slice(0, 5),
    // each stretch out of the pool: the first exit, the reopen (null if still out at the end) and the rules that fired
    stretches,
    rules: [...new Set(exits.flatMap((e) => e.rules))],
    peak_util_bps: Number(peak.util), peak_drain_bps: Number(peak.drain), peak_q4w_bps: Number(peak.q4w), peak_cover_bps: Number(peak.cover),
  };
}

const free0 = freeOf(stateAt(start));
// how much the USDC reserve moved over the window
let uMin = 10n ** 9n, uMax = 0n, fMin = 10n ** 30n, fMax = 0n;
for (const t of timeline) {
  const sp = supplyOf(t.st);
  if (sp <= 0n) continue;
  const u = (liabOf(t.st) * 10_000n) / sp;
  if (u < uMin) uMin = u;
  if (u > uMax) uMax = u;
  const f = freeOf(t.st);
  if (f < fMin) fMin = f;
  if (f > fMax) fMax = f;
}
const out = {
  pool: POOL,
  asset: "USDC",
  window: { from_ledger: start, to_ledger: now, from: new Date(t0 * 1000).toISOString(), to: new Date(t1 * 1000).toISOString(), seconds_per_ledger: Number(secPerLedger.toFixed(2)) },
  source: { rpc: RPC, pool_events: poolEv.length, backstop_events_for_pool: bsPool.length, event_kinds: seen, not_modelled: unknown },
  state_now: { supply_usdc: Number(supplyOf(stateAt(now))) / 1e7, free_usdc: Number(freeOf(stateAt(now))) / 1e7, util_bps: Number((liabOf(stateAt(now)) * 10_000n) / supplyOf(stateAt(now))) },
  state_start: { free_usdc: Number(free0) / 1e7, util_bps: Number((liabOf(stateAt(start)) * 10_000n) / supplyOf(stateAt(start))), q4w_bps: Number((stateAt(start).q4w * 10_000n) / stateAt(start).shares) },
  usdc_events: timeline.length - 1,
  range: { util_bps_min: Number(uMin), util_bps_max: Number(uMax), free_usdc_min: Number(fMin) / 1e7, free_usdc_max: Number(fMax) / 1e7 },
  keeper_every_ledgers: KEEPER_LEDGERS,
  tier: T,
  params: P,
  // the most Postern puts in: 20% of free liquidity (`cover_bps`), at the start
  runs: [1_000n, 10_000n, 100_000n, (free0 * 2_000n) / 10_000n / 10_000_000n].map((usd) => run(usd * 10_000_000n)),
};
const file = new URL("../public/backtest-fixed-v2-1.json", import.meta.url);
writeFileSync(file, JSON.stringify(out, null, 2) + "\n");
console.log(JSON.stringify(out, null, 2));
