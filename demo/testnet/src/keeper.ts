// `npm run keeper`: a long-running keeper for Postern vaults on testnet.
//
// Every round, for each vault:
//   - while any adapter reports a rule (or cannot be read), it pokes, so the
//     hold counter advances and a confirmed rule exits; the keeper earns the
//     exit bounty;
//   - once an exited or staged adapter has been quiet for the tier's
//     `reopen_ledgers`, it reopens it, which puts idle money back to work;
//   - it pokes at least every half `max_gap_ledgers` even when quiet, so a
//     deposit that arrives through DeFindex (`deposit_light`) has a recent
//     reading of the rules to go out on;
//   - when money waits in the vault and a simulation shows `deploy_idle`
//     would put some to work, it calls it;
//   - once an hour it calls `update`, so drain readings and price references
//     keep moving;
//   - before any of that, it restamps the demo oracles' rounds that have gone
//     stale (same prices, new time), because on testnet a stale demo price
//     would read as a danger sign of its own. A real oracle needs no restamp.
// Calls that would do nothing are skipped, so a quiet vault costs nothing.
//
// Key: POSTERN_KEEPER_SECRET (a testnet secret key, kept in memory only), or
// a fresh friendbot key for this run. Vaults: POSTERN_VAULTS (comma
// separated), or the vaults in deployments/testnet.json,
// deployments/aquarius-testnet.json and deployments/drill-testnet.json. POSTERN_KEEPER_SECONDS sets the round
// length (default 30); POSTERN_KEEPER_ROUNDS stops after that many rounds
// (default: run until stopped).
//
// .github/workflows/keeper.yml runs it on GitHub Actions every 10 minutes,
// so the testnet vaults are watched without anyone at a keyboard.
import { Keypair, contract } from "@stellar/stellar-sdk/axios";
import { existsSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import * as N from "./net.ts";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "..");
const ST_OPEN = 0;
const DEPLOYMENTS = ["deployments/testnet.json", "deployments/aquarius-testnet.json", "deployments/drill-testnet.json"];

// Each vault's interface, read from its Wasm on chain, so the keeper runs
// without a local contract build (as on GitHub Actions).
const specs = new Map<string, contract.Spec>();
async function specFor(id: string): Promise<contract.Spec> {
  let s = specs.get(id);
  if (!s) {
    s = await N.specOf(id);
    specs.set(id, s);
  }
  return s;
}

/** Demo oracle rounds the recorded deployments read: [oracle, asset]. */
function demoRounds(): [string, string][] {
  const out: [string, string][] = [];
  for (const f of DEPLOYMENTS) {
    const p = join(ROOT, f);
    if (!existsSync(p)) continue;
    const c = JSON.parse(readFileSync(p, "utf8")).contracts ?? {};
    for (const o of [c.oracle, c.oracle_drill, c.oracle_calm]) {
      if (!o) continue;
      for (const a of [c.dUSDC, c.xlm]) if (a) out.push([o, a]);
    }
  }
  return out;
}

const RESTAMP_AGE = 120;

async function restampStale(k: Keypair) {
  for (const [o, a] of demoRounds()) {
    const s = await specFor(o);
    // re-post rounds older than RESTAMP_AGE, so they stay under the demo
    // oracles' 15-minute max age until the next run of a 10-minute schedule
    let fresh = false;
    try {
      const pd: any = await N.view(k.publicKey(), o, s, "lastprice", { asset: { tag: "Stellar", values: [a] } });
      fresh = pd != null && Date.now() / 1000 - Number(pd.timestamp) < RESTAMP_AGE;
    } catch {
      fresh = false;
    }
    if (fresh) continue;
    const r = await N.call(k, o, s, "restamp", { asset: a }, `restamp ${o.slice(0, 6)}`);
    say(`${o.slice(0, 8)} restamped a demo round  (tx ${r.hash})`);
  }
}

function vaults(): string[] {
  if (process.env.POSTERN_VAULTS) return process.env.POSTERN_VAULTS.split(",").map((v) => v.trim()).filter(Boolean);
  const out: string[] = [];
  for (const f of DEPLOYMENTS) {
    const p = join(ROOT, f);
    if (existsSync(p)) {
      const d = JSON.parse(readFileSync(p, "utf8"));
      if (d.contracts?.vault) out.push(d.contracts.vault);
    }
  }
  return out;
}

const stamp = () => new Date().toISOString().slice(11, 19);
const say = (s: string) => console.log(`${stamp()}  ${s}`);

async function round(k: Keypair, vault: string, lastUpdate: Map<string, number>, lastPoke: Map<string, number>) {
  const me = k.publicKey();
  const spec = await specFor(vault);
  const [views, tier] = await Promise.all([N.view(me, vault, spec, "adapters"), N.view(me, vault, spec, "tier")]);
  const ledger = (await N.server.getLatestLedger()).sequence;
  const firing = views.some((a: any) => !a.readable || a.signals.length > 0);
  const quietUnclocked = views.some((a: any) => a.status !== ST_OPEN && a.signals.length === 0 && a.clear_since === 0);
  const stale = ledger - (lastPoke.get(vault) ?? 0) >= Number(tier.max_gap_ledgers) / 2;
  if (firing || quietUnclocked || stale) {
    const r = await N.call(k, vault, spec, "poke", { caller: me }, `poke ${vault.slice(0, 6)}`);
    lastPoke.set(vault, r.ledger ?? ledger);
    say(`${vault.slice(0, 8)} poke: ${r.ret} exit(s)  (tx ${r.hash})`);
  }
  if (BigInt(await N.view(me, vault, spec, "idle")) > 0n && BigInt(await N.view(me, vault, spec, "deploy_idle")) > 0n) {
    const r = await N.call(k, vault, spec, "deploy_idle", {}, `deploy_idle ${vault.slice(0, 6)}`);
    say(`${vault.slice(0, 8)} put ${r.ret} idle units to work  (tx ${r.hash})`);
  }
  for (let i = 0; i < views.length; i++) {
    const a = views[i];
    const ready = a.status !== ST_OPEN && a.readable && a.signals.length === 0 && a.clear_since > 0 && ledger - a.clear_since >= Number(tier.reopen_ledgers);
    if (!ready) continue;
    try {
      const r = await N.call(k, vault, spec, "reopen", { index: i }, `reopen ${vault.slice(0, 6)} #${i}`);
      say(`${vault.slice(0, 8)} reopened adapter #${i}  (tx ${r.hash})`);
    } catch (e: any) {
      // the pool may fail its entry screen again; try next round
      say(`${vault.slice(0, 8)} adapter #${i} not reopened yet: ${String(e.message ?? e).slice(0, 80)}`);
    }
  }
  const now = Date.now();
  if (now - (lastUpdate.get(vault) ?? 0) >= 3_600_000) {
    const r = await N.call(k, vault, spec, "update", {}, `update ${vault.slice(0, 6)}`);
    lastUpdate.set(vault, now);
    say(`${vault.slice(0, 8)} update  (tx ${r.hash})`);
  }
}

async function main() {
  const secret = process.env.POSTERN_KEEPER_SECRET;
  const k = secret ? Keypair.fromSecret(secret) : Keypair.random();
  if (!secret) await N.fund(k);
  const list = vaults();
  if (list.length === 0) throw new Error("no vaults: set POSTERN_VAULTS or run make testnet first");
  const seconds = Number(process.env.POSTERN_KEEPER_SECONDS ?? 30);
  const rounds = Number(process.env.POSTERN_KEEPER_ROUNDS ?? 0);
  say(`keeper ${k.publicKey()} watching ${list.length} vault(s) every ${seconds}s`);
  const lastUpdate = new Map<string, number>();
  const lastPoke = new Map<string, number>();
  for (let n = 1; rounds === 0 || n <= rounds; n++) {
    try {
      await restampStale(k);
    } catch (e: any) {
      say(`restamp failed: ${String(e.message ?? e).slice(0, 120)}`);
    }
    for (const v of list) {
      try {
        await round(k, v, lastUpdate, lastPoke);
      } catch (e: any) {
        say(`${v.slice(0, 8)} round failed: ${String(e.message ?? e).slice(0, 120)}`);
      }
    }
    if (rounds === 0 || n < rounds) await N.sleep(seconds * 1000);
  }
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
