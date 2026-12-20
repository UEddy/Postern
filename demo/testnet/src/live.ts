// `make testnet`: deploys a fresh Postern on Stellar testnet, on top of a
// fresh Blend v2 deployment built from the vendored Blend Wasm (the same pool
// build as mainnet's Fixed v2.1), and runs a live exit:
//
//   1. the entry screen keeps a guarded deposit out of a pool whose oracle
//      has no max age and whose collateral includes a thin asset;
//   2. Postern runs as the strategy of a DeFindex vault created by DeFindex's
//      own testnet factory (see defindex.ts), so DeFindex money sits in the
//      safe pool through Postern too;
//   3. backstop depositors queue 30% for withdrawal on the safe pool;
//   4. a keeper pokes, then a harvest call on the DeFindex strategy (the
//      call DeFindex keepers make; here a demo key) pokes Postern after the
//      hold: Postern leaves the pool and records an exit receipt on chain;
//      the bounty is held, and a later harvest pays it once the rule has
//      lasted;
//   5. the queue is a shared-risk rule (Blend backstops share one LP token),
//      so a new deposit waits in the vault; the DeFindex user withdraws;
//   6. the backstop queue is cancelled; after the quiet period Postern
//      reopens the pool and puts the idle money back to work;
//   7. a Soroswap pair and a DeFindex adapter are set up read only, so the
//      page's ports can be checked against the adapters (`npm run parity`).
//
// Demo tokens (dUSDC, dBLND, dTHIN) are issued by a throwaway testnet
// account; prices come from Postern's demo oracle (a mock). Keys are created
// for this run and never saved. A demo faucet hands out dUSDC so anyone can
// try the widget, and anyone may restamp the demo oracle's last prices.
import { Asset, Keypair, Operation, contract } from "@stellar/stellar-sdk/axios";
import { readFileSync, mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import * as N from "./net.ts";
import { startDefindex, harvest, finishDefindex, dfxRecord, SOROSWAP_TESTNET_ROUTER } from "./defindex.ts";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "..");
const wasm = (p: string) => readFileSync(join(ROOT, p));
const ONE = 10_000_000n;
const EXPLORER = "https://stellar.expert/explorer/testnet";

const W = {
  pool: wasm("vendor/blend/pool.wasm"),
  backstop: wasm("vendor/blend/backstop.wasm"),
  emitter: wasm("vendor/blend/emitter.wasm"),
  comet: wasm("vendor/blend/comet.wasm"),
  factory: wasm("vendor/blend/pool_factory.wasm"),
  vault: wasm("target/wasm32v1-none/release/postern_vault.wasm"),
  blendAdapter: wasm("target/wasm32v1-none/release/postern_adapter_blend.wasm"),
  soroswapAdapter: wasm("target/wasm32v1-none/release/postern_adapter_soroswap.wasm"),
  oracle: wasm("target/wasm32v1-none/release/postern_demo_oracle.wasm"),
  faucet: wasm("target/wasm32v1-none/release/postern_demo_faucet.wasm"),
};
const S = Object.fromEntries(Object.entries(W).map(([k, v]) => [k, contract.Spec.fromWasm(v)])) as Record<keyof typeof W, contract.Spec>;

function say(s: string) {
  console.log(`  ${s}`);
}

async function main() {
  console.log("Postern on Stellar testnet: fresh deployment and a live exit\n");
  const admin = Keypair.random();
  const alice = Keypair.random();
  const keeper = Keypair.random();
  const mm = Keypair.random();
  for (const k of [admin, alice, keeper, mm]) await N.fund(k);
  say(`accounts funded by friendbot: admin ${admin.publicKey()}`);

  // ---- demo assets ----
  const dUSDC = new Asset("dUSDC", admin.publicKey());
  const dBLND = new Asset("dBLND", admin.publicKey());
  const dTHIN = new Asset("dTHIN", admin.publicKey());
  for (const k of [alice, keeper, mm]) {
    await N.classic(k, [dUSDC, dBLND, dTHIN].map((asset) => Operation.changeTrust({ asset })), `trustlines ${k.publicKey().slice(0, 6)}`);
  }
  const usdc = await N.deploySac(admin, dUSDC, "dUSDC contract");
  const blnd = await N.deploySac(admin, dBLND, "dBLND contract");
  const thin = await N.deploySac(admin, dTHIN, "dTHIN contract");
  const xlm = await N.deploySac(admin, Asset.native(), "XLM contract");
  say(`assets: dUSDC ${usdc}, XLM ${xlm}`);

  // ---- Blend v2 from the vendored Wasm ----
  const h: Record<string, Buffer> = {};
  for (const k of ["pool", "backstop", "emitter", "comet", "factory", "vault", "blendAdapter", "soroswapAdapter", "oracle", "faucet"] as const) {
    h[k] = await N.upload(admin, W[k], `upload ${k}`);
  }
  const emitter = await N.deploy(admin, h.emitter, null, null, "deploy emitter");
  const comet = await N.deploy(admin, h.comet, null, null, "deploy comet");
  const bSalt = N.salt();
  const fSalt = N.salt();
  const backstopId = N.contractIdFor(admin.publicKey(), bSalt);
  const factoryId = N.contractIdFor(admin.publicKey(), fSalt);
  await N.call(admin, comet, S.comet, "init", {
    controller: admin.publicKey(),
    tokens: [blnd, usdc],
    weights: [8_000_000n, 2_000_000n],
    balances: [1_000n * ONE, 25n * ONE],
    swap_fee: 30_000n,
  }, "comet init");
  await N.call(admin, comet, S.comet, "join_pool", {
    pool_amount_out: 199_900n * ONE,
    max_amounts_in: [1_000n * ONE * 2_000n, 25n * ONE * 2_000n],
    user: admin.publicKey(),
  }, "comet join");
  await N.callRaw(admin, blnd, "set_admin", [N.addr(emitter)], "dBLND admin to emitter");
  await N.call(admin, emitter, S.emitter, "initialize", { blnd_token: blnd, backstop: backstopId, backstop_token: comet }, "emitter init");
  await N.deploy(admin, h.backstop, S.backstop, {
    backstop_token: comet,
    emitter,
    blnd_token: blnd,
    usdc_token: usdc,
    pool_factory: factoryId,
    drop_list: [],
  }, "deploy backstop", bSalt);
  await N.deploy(admin, h.factory, S.factory, { pool_init_meta: { backstop: backstopId, blnd_id: blnd, pool_hash: h.pool } }, "deploy pool factory", fSalt);
  say(`Blend v2: backstop ${backstopId}, pool factory ${factoryId}`);

  // ---- oracles: one that enforces a 900 s max age, one that does not ----
  const oracle = await N.deploy(admin, h.oracle, S.oracle, { admin: admin.publicKey(), decimals: 7, max_age: 900n }, "deploy oracle (max age)");
  const badOracle = await N.deploy(admin, h.oracle, S.oracle, { admin: admin.publicKey(), decimals: 7, max_age: 0n }, "deploy oracle (no max age)");
  // The 900 s oracle returns no price for older rounds, so prices are
  // pushed again right before each step that reads them.
  async function prices() {
    for (const o of [oracle, badOracle]) {
      for (const [a, p] of [[usdc, ONE], [xlm, 3_000_000n], [thin, ONE]] as const) {
        await N.call(admin, o, S.oracle, "set_price", { asset: a, price: p }, "oracle price round");
      }
    }
  }
  await prices();

  const reserve = (index: number, c: number, l: number) => ({
    decimals: 7, c_factor: c, l_factor: l, util: 7_500_000, max_util: 9_500_000, r_base: 100_000, r_one: 500_000,
    r_two: 5_000_000, r_three: 15_000_000, reactivity: 20, index, supply_cap: 1_000_000_000n * ONE, enabled: true,
  });
  async function newPool(name: string, o: string, withThin: boolean): Promise<string> {
    const r = await N.call(admin, factoryId, S.factory, "deploy", {
      admin: admin.publicKey(), name, salt: N.salt(), oracle: o, backstop_take_rate: 1_000_000, max_positions: 4, min_collateral: ONE,
    }, `deploy pool ${name}`);
    const pool = r.ret as string;
    const assets: [string, any][] = [[usdc, reserve(0, 9_500_000, 9_500_000)], [xlm, reserve(1, 7_500_000, 7_500_000)]];
    if (withThin) assets.push([thin, reserve(2, 9_000_000, 0)]);
    for (const [a, cfg] of assets) {
      await N.call(admin, pool, S.pool, "queue_set_reserve", { asset: a, metadata: cfg }, `${name} queue reserve`);
      await N.call(admin, pool, S.pool, "set_reserve", { asset: a }, `${name} set reserve`);
    }
    await N.call(admin, backstopId, S.backstop, "deposit", { from: admin.publicKey(), pool_address: pool, amount: 50_000n * ONE }, `${name} backstop deposit`);
    await N.call(admin, pool, S.pool, "set_status", { pool_status: 3 }, `${name} set status`);
    await N.call(admin, pool, S.pool, "update_status", {}, `${name} update status`);
    return pool;
  }
  const safe = await newPool("Harbor", oracle, false);
  const risky = await newPool("Shallows", badOracle, true);
  const steady = await newPool("Steady", oracle, false);
  say(`pools: safe ${safe}, risky ${risky}, steady ${steady}`);

  // liquidity from a market maker, and thin collateral in the risky pool
  await N.callRaw(admin, usdc, "mint", [N.addr(mm.publicKey()), N.i128(200_000n * ONE)], "mint dUSDC to market maker");
  await N.callRaw(admin, thin, "mint", [N.addr(mm.publicKey()), N.i128(100_000n * ONE)], "mint dTHIN to market maker");
  for (const p of [safe, risky, steady]) {
    await N.call(mm, p, S.pool, "submit", {
      from: mm.publicKey(), spender: mm.publicKey(), to: mm.publicKey(),
      requests: [{ address: usdc, amount: 50_000n * ONE, request_type: 0 }, { address: xlm, amount: 2_000n * ONE, request_type: 2 }],
    }, "market maker supply");
  }
  await N.call(mm, risky, S.pool, "submit", {
    from: mm.publicKey(), spender: mm.publicKey(), to: mm.publicKey(),
    requests: [{ address: thin, amount: 100_000n * ONE, request_type: 2 }],
  }, "thin collateral in risky pool");

  // ---- Postern ----
  await prices();
  const vSalt = N.salt();
  const vaultId = N.contractIdFor(admin.publicKey(), vSalt);
  const params = {
    q4w_slow_bps: 1_000, q4w_full_bps: 2_500, util_slow_bps: 9_000, price_full_bps: 1_500, ref_interval: 3_600n,
    ref_max_move_bps: 200, watch: [xlm], max_oracle_age: 900n, allow: [xlm, usdc], exposure_bps: 500,
    // run detectors and fast-attack limits (see README, "Bank runs and fast attacks")
    price_firm_bps: 5_000, cover_bps: 2_000, cover_slow_bps: 3_500, cover_full_bps: 6_000,
    drain_slow_bps: 1_500, drain_full_bps: 3_000, backstop_min_bps: 500, code_allow: [],
  };
  const aRisky = await N.deploy(admin, h.blendAdapter, S.blendAdapter, { owner: vaultId, pool: risky, asset: usdc, backstop: backstopId, params }, "deploy adapter (risky)");
  const aSafe = await N.deploy(admin, h.blendAdapter, S.blendAdapter, { owner: vaultId, pool: safe, asset: usdc, backstop: backstopId, params }, "deploy adapter (safe)");
  const aSteady = await N.deploy(admin, h.blendAdapter, S.blendAdapter, { owner: vaultId, pool: steady, asset: usdc, backstop: backstopId, params }, "deploy adapter (steady)");
  await N.deploy(admin, h.vault, S.vault, {
    underlying: usdc,
    tier: { name: "conservative", hold_ledgers: 3, max_gap_ledgers: 60, reopen_ledgers: 100, stage_bps: 2_500, stage_interval: 10, bounty_bps: 10, bounty_cap: 25n * ONE, fee_bps: 1_000, move_on_exit: true, max_share_bps: 10_000 },
    adapters: [aRisky, aSafe, aSteady],
    limits: [1_000_000n * ONE, 1_000_000n * ONE, 1_000_000n * ONE],
    maintainer: admin.publicKey(),
    allowlist: [],
  }, "deploy Postern vault", vSalt);
  say(`Postern vault ${vaultId}`);

  await prices();
  const sr = await N.view(admin.publicKey(), aRisky, S.blendAdapter, "screen");
  const ss = await N.view(admin.publicKey(), aSafe, S.blendAdapter, "screen");
  say(`screen, risky pool: pass=${sr.pass} reasons=[${sr.reasons.join(", ")}]`);
  say(`screen, safe pool:  pass=${ss.pass} reasons=[${ss.reasons.join(", ")}]`);

  await N.callRaw(admin, usdc, "mint", [N.addr(alice.publicKey()), N.i128(1_000n * ONE)], "mint dUSDC to Alice");
  const dep = await N.call(alice, vaultId, S.vault, "deposit", { from: alice.publicKey(), amount: 1_000n * ONE }, "Alice deposits 1,000 dUSDC");
  const views = await N.view(admin.publicKey(), vaultId, S.vault, "adapters");
  say(`Alice deposits 1,000 dUSDC: risky pool ${fmt(views[0].value)}, safe pool ${fmt(views[1].value)}  (tx ${dep.hash})`);

  // ---- a faucet so anyone can try the widget ----
  const faucet = await N.deploy(admin, h.faucet, S.faucet, { token: usdc, amount: 1_000n * ONE }, "deploy demo faucet");
  await N.callRaw(admin, usdc, "mint", [N.addr(faucet), N.i128(1_000_000n * ONE)], "fund demo faucet");
  say(`demo faucet ${faucet}: 1,000 dUSDC once per address`);

  // ---- DeFindex money goes into the same pool, through Postern ----
  // A keeper's regular check first: a deposit that arrives inside DeFindex's
  // transaction goes out on the last recent reading of the rules.
  const p0 = await N.call(keeper, vaultId, S.vault, "poke", { caller: keeper.publicKey() }, "keeper poke 0 (all quiet)");
  say(`keeper poke at ledger ${p0.ledger}: all quiet  (tx ${p0.hash})`);
  const dfx = await startDefindex({ vault: vaultId, dUSDC: usdc, faucet, oracle, xlm, asset: { code: "dUSDC", issuer: admin.publicKey() } });
  const before = await N.view(admin.publicKey(), vaultId, S.vault, "adapters");
  say(`Postern now holds ${fmt(before[1].value)} dUSDC in the safe pool and ${fmt(before[2].value)} in the steady pool: new money is spread, capped per pool\n`);

  // ---- backstop run on the safe pool ----
  await prices();
  const q = await N.call(admin, backstopId, S.backstop, "queue_withdrawal", { from: admin.publicKey(), pool_address: safe, amount: 15_000n * ONE }, "backstop queues 30%");
  const sig = await N.view(admin.publicKey(), aSafe, S.blendAdapter, "read_signals");
  say(`backstop depositors queue 30% of the safe pool's backstop. Signals: ${sig.map((s: any) => `${s.rule} ${s.value} vs ${s.limit}`).join(", ")}  (tx ${q.hash})`);
  const p1 = await N.call(keeper, vaultId, S.vault, "poke", { caller: keeper.publicKey() }, "keeper poke 1");
  say(`keeper poke at ledger ${p1.ledger}: exits ${p1.ret} (rule seen, hold starts)  (tx ${p1.hash})`);
  await N.waitLedgers(3);
  await prices();
  const p2 = await harvest(dfx, "harvest call on the strategy (poke 2)");
  say(`a harvest on the DeFindex strategy at ledger ${p2.ledger} pokes Postern  (tx ${p2.hash})`);
  const count = await N.view(admin.publicKey(), vaultId, S.vault, "receipt_count");
  for (let i = 0; i < Number(count); i++) {
    const r = await N.view(admin.publicKey(), vaultId, S.vault, "receipt", { id: i });
    say(`receipt #${r.id}: ledger ${r.ledger}, ${r.severity === 2 ? "full" : "staged"} exit, rules [${r.signals.map((s: any) => s.rule).join(", ")}], out ${fmt(r.position_out)}, bounty ${fmt(r.bounty)}, moved ${fmt(r.moved)}`);
  }
  say(`vault idle after the exit: ${fmt(await N.view(admin.publicKey(), vaultId, S.vault, "idle"))} dUSDC`);
  const r0 = await N.view(admin.publicKey(), vaultId, S.vault, "receipt", { id: 0 });
  say(`the ${fmt(r0.bounty)} dUSDC bounty is held until the rule has lasted one more hold period`);

  // ---- a shared-risk rule holds new money in the vault ----
  await prices();
  await N.callRaw(admin, usdc, "mint", [N.addr(keeper.publicKey()), N.i128(500n * ONE)], "mint dUSDC to a second depositor");
  const dep2 = await N.call(keeper, vaultId, S.vault, "deposit", { from: keeper.publicKey(), amount: 500n * ONE }, "second depositor deposits 500 dUSDC");
  const held = await N.view(admin.publicKey(), vaultId, S.vault, "adapters");
  say(`a second depositor adds 500 dUSDC: the queue is a shared-risk rule, so it waits in the vault (steady pool ${fmt(held[2].value)}, idle ${fmt(await N.view(admin.publicKey(), vaultId, S.vault, "idle"))})  (tx ${dep2.hash})`);
  const dw = await finishDefindex(dfx);
  // the queue is still there a hold period later: the next poke pays the bounty
  await N.waitLedgers(1);
  await prices();
  const bp = await harvest(dfx, "DeFindex harvest (bounty settles)");
  const heldLeft = (await N.view(admin.publicKey(), vaultId, S.vault, "pending_bounties")).length;
  say(`the rule still holds, so the next harvest settles the held bounty: Postern pays it straight to the harvester who made the exit (bounties still held: ${heldLeft})  (tx ${bp.hash})`);

  // ---- the run ends; after a quiet period the pool reopens ----
  await prices();
  const dq = await N.call(admin, backstopId, S.backstop, "dequeue_withdrawal", { from: admin.publicKey(), pool_address: safe, amount: 15_000n * ONE }, "backstop cancels its queue");
  const p3 = await N.call(keeper, vaultId, S.vault, "poke", { caller: keeper.publicKey() }, "keeper poke 3 (quiet)");
  say(`the backstop cancels its queue; a poke records the pool as quiet from ledger ${p3.ledger}  (tx ${dq.hash})`);
  const tier = await N.view(admin.publicKey(), vaultId, S.vault, "tier");
  say(`waiting ${tier.reopen_ledgers} ledgers of quiet before the pool can reopen...`);
  await N.waitLedgers(Number(tier.reopen_ledgers) + 1);
  await prices();
  await N.call(keeper, vaultId, S.vault, "poke", { caller: keeper.publicKey() }, "keeper poke 4 (still quiet)");
  const ro = await N.call(keeper, vaultId, S.vault, "reopen", { index: 1 }, "reopen the safe pool");
  const open = await N.view(admin.publicKey(), vaultId, S.vault, "adapters");
  say(`anyone reopens the safe pool at ledger ${ro.ledger}: it holds ${fmt(open[1].value)} dUSDC again, idle ${fmt(await N.view(admin.publicKey(), vaultId, S.vault, "idle"))}  (tx ${ro.hash})`);

  // ---- a Soroswap pair, watched read only, for the page's parity check ----
  await N.callRaw(admin, usdc, "mint", [N.addr(mm.publicKey()), N.i128(300n * ONE)], "mint dUSDC for a Soroswap pair");
  const rSpec = await N.specOf(SOROSWAP_TESTNET_ROUTER);
  await N.call(mm, SOROSWAP_TESTNET_ROUTER, rSpec, "add_liquidity", {
    token_a: usdc, token_b: xlm, amount_a_desired: 300n * ONE, amount_b_desired: 1_000n * ONE,
    amount_a_min: 0n, amount_b_min: 0n, to: mm.publicKey(), deadline: BigInt(Math.floor(Date.now() / 1000) + 3_600),
  }, "add dUSDC/XLM liquidity on Soroswap");
  const pair = (await N.view(mm.publicKey(), SOROSWAP_TESTNET_ROUTER, rSpec, "router_pair_for", { token_a: usdc, token_b: xlm })) as string;
  const aPair = await N.deploy(admin, h.soroswapAdapter, S.soroswapAdapter, {
    owner: admin.publicKey(),
    pair,
    params: { price_full_bps: 1_500, window: 3_600n, ref_max_move_bps: 200, drain_slow_bps: 1_500, drain_full_bps: 3_000, slippage_bps: 100 },
  }, "deploy Postern Soroswap adapter (read only)");
  say(`Soroswap pair ${pair}, watched by Postern adapter ${aPair} (for the parity check)`);

  const out = {
    network: "testnet",
    created: new Date().toISOString(),
    contracts: {
      vault: vaultId, adapter_risky: aRisky, adapter_safe: aSafe, adapter_steady: aSteady,
      blend_pool_safe: safe, blend_pool_risky: risky, blend_pool_steady: steady, blend_backstop: backstopId, blend_pool_factory: factoryId,
      oracle, oracle_no_max_age: badOracle, dUSDC: usdc, faucet, xlm,
      soroswap_router: SOROSWAP_TESTNET_ROUTER, soroswap_pair: pair, adapter_soroswap: aPair,
    },
    assets: { dUSDC: { code: "dUSDC", issuer: admin.publicKey() } },
    wasm_hashes: Object.fromEntries(Object.entries(h).map(([k, v]) => [k, Buffer.from(v).toString("hex")])),
    key_transactions: {
      alice_deposit: dep.hash, poke_0: p0.hash, backstop_queue: q.hash, poke_1: p1.hash, poke_2_exit: p2.hash, second_deposit: dep2.hash,
      backstop_dequeue: dq.hash, poke_3_quiet: p3.hash, reopen: ro.hash,
    },
    receipt_0: { rule: String(r0.signals[0]?.rule ?? ""), position_out: String(r0.position_out), bounty: String(r0.bounty), bounty_paid_tx: bp.hash },
    defindex: dfxRecord(dfx, { defindex_harvest_exit: p2.hash, defindex_withdraw: dw.hash }),
    transactions: N.log,
  };
  const dir = join(ROOT, "demo", "out");
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, "testnet-latest.json"), JSON.stringify(out, null, 2));
  console.log(`\n  Explorer: ${EXPLORER}/contract/${vaultId}`);
  console.log(`  Exit transaction: ${EXPLORER}/tx/${p2.hash}`);
  console.log(`  Written: demo/out/testnet-latest.json (${N.log.length} transactions)`);
}

function fmt(x: bigint | number): string {
  const n = Number(x) / 1e7;
  return n.toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
