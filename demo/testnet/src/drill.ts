// `npm run drill`: deploys the testnet drill that the site's drill page
// (web/drill.html) drives, so anyone can poison a price round themselves and
// watch Postern leave the pool.
//
//   * a fresh Blend v2 (vendored Wasm, the mainnet Fixed v2.1 pool build) with
//     two pools: "Target", priced by a drill oracle that anyone may post to,
//     and "Steady", priced by an ordinary demo oracle;
//   * a Postern vault with a Blend adapter on each pool and seed money spread
//     over both;
//   * one full drill run, recorded as proof: a poisoned XLM round (10x), a
//     poke that exits Target on the first read, the price put back, the quiet
//     period, and a reopen that puts the money back into Target.
//
// The vault does not move exited money to the other pool (`move_on_exit`
// false), and no pool may hold more than half the vault (`max_share_bps`
// 5,000), so each reopen puts all of it back into Target and the next
// visitor can run the drill again. Keys are created for this run and never saved; the
// drill oracle needs none, and the demo oracles' prices can be restamped by
// anyone. Writes deployments/drill-testnet.json.
import { Asset, Keypair, Operation, contract } from "@stellar/stellar-sdk/axios";
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import * as N from "./net.ts";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "..");
const wasm = (p: string) => readFileSync(join(ROOT, p));
const ONE = 10_000_000n;
const XLM_PRICE = 3_000_000n; // 0.30 dUSDC, 7 decimals
const POISON = 10n; // the drill's poisoned round: 10x
const EXPLORER = "https://stellar.expert/explorer/testnet";

const W = {
  pool: wasm("vendor/blend/pool.wasm"),
  backstop: wasm("vendor/blend/backstop.wasm"),
  emitter: wasm("vendor/blend/emitter.wasm"),
  comet: wasm("vendor/blend/comet.wasm"),
  factory: wasm("vendor/blend/pool_factory.wasm"),
  vault: wasm("target/wasm32v1-none/release/postern_vault.wasm"),
  blendAdapter: wasm("target/wasm32v1-none/release/postern_adapter_blend.wasm"),
  oracle: wasm("target/wasm32v1-none/release/postern_demo_oracle.wasm"),
};
const S = Object.fromEntries(Object.entries(W).map(([k, v]) => [k, contract.Spec.fromWasm(v)])) as Record<keyof typeof W, contract.Spec>;

const say = (s: string) => console.log(`  ${s}`);

async function main() {
  console.log("Postern drill on Stellar testnet: deploy and one recorded run\n");
  const admin = Keypair.random();
  const mm = Keypair.random();
  const seed = Keypair.random();
  const visitor = Keypair.random(); // stands in for a visitor to the drill page
  for (const k of [admin, mm, seed, visitor]) await N.fund(k);

  // ---- drill assets ----
  const dUSDC = new Asset("dUSDC", admin.publicKey());
  const dBLND = new Asset("dBLND", admin.publicKey());
  for (const k of [mm, seed]) {
    await N.classic(k, [dUSDC, dBLND].map((asset) => Operation.changeTrust({ asset })), `trustlines ${k.publicKey().slice(0, 6)}`);
  }
  const usdc = await N.deploySac(admin, dUSDC, "dUSDC contract");
  const blnd = await N.deploySac(admin, dBLND, "dBLND contract");
  const xlm = await N.deploySac(admin, Asset.native(), "XLM contract");

  // ---- Blend v2 from the vendored Wasm ----
  const h: Record<string, Buffer> = {};
  for (const k of Object.keys(W) as (keyof typeof W)[]) h[k] = await N.upload(admin, W[k], `upload ${k}`);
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
    backstop_token: comet, emitter, blnd_token: blnd, usdc_token: usdc, pool_factory: factoryId, drop_list: [],
  }, "deploy backstop", bSalt);
  await N.deploy(admin, h.factory, S.factory, { pool_init_meta: { backstop: backstopId, blnd_id: blnd, pool_hash: h.pool } }, "deploy pool factory", fSalt);
  say(`Blend v2: backstop ${backstopId}`);

  // ---- oracles: a drill oracle anyone may post to, and an ordinary one ----
  const drillOracle = await N.deploy(admin, h.oracle, S.oracle, { admin: admin.publicKey(), decimals: 7, max_age: 900n }, "deploy drill oracle");
  const calmOracle = await N.deploy(admin, h.oracle, S.oracle, { admin: admin.publicKey(), decimals: 7, max_age: 900n }, "deploy calm oracle");
  async function prices() {
    for (const o of [drillOracle, calmOracle]) {
      for (const [a, p] of [[usdc, ONE], [xlm, XLM_PRICE]] as const) {
        await N.call(admin, o, S.oracle, "set_price", { asset: a, price: p }, "oracle price round");
      }
    }
  }
  await prices();
  await N.call(admin, drillOracle, S.oracle, "set_open", { open: true }, "open the drill oracle to anyone");

  const reserve = (index: number, c: number, l: number) => ({
    decimals: 7, c_factor: c, l_factor: l, util: 7_500_000, max_util: 9_500_000, r_base: 100_000, r_one: 500_000,
    r_two: 5_000_000, r_three: 15_000_000, reactivity: 20, index, supply_cap: 1_000_000_000n * ONE, enabled: true,
  });
  async function newPool(name: string, o: string): Promise<string> {
    const r = await N.call(admin, factoryId, S.factory, "deploy", {
      admin: admin.publicKey(), name, salt: N.salt(), oracle: o, backstop_take_rate: 1_000_000, max_positions: 4, min_collateral: ONE,
    }, `deploy pool ${name}`);
    const pool = r.ret as string;
    for (const [a, cfg] of [[usdc, reserve(0, 9_500_000, 9_500_000)], [xlm, reserve(1, 7_500_000, 7_500_000)]] as const) {
      await N.call(admin, pool, S.pool, "queue_set_reserve", { asset: a, metadata: cfg }, `${name} queue reserve`);
      await N.call(admin, pool, S.pool, "set_reserve", { asset: a }, `${name} set reserve`);
    }
    await N.call(admin, backstopId, S.backstop, "deposit", { from: admin.publicKey(), pool_address: pool, amount: 50_000n * ONE }, `${name} backstop deposit`);
    await N.call(admin, pool, S.pool, "set_status", { pool_status: 3 }, `${name} set status`);
    await N.call(admin, pool, S.pool, "update_status", {}, `${name} update status`);
    return pool;
  }
  const target = await newPool("Target", drillOracle);
  const steady = await newPool("Steady", calmOracle);
  say(`pools: Target ${target} (drill oracle), Steady ${steady}`);

  await N.callRaw(admin, usdc, "mint", [N.addr(mm.publicKey()), N.i128(100_000n * ONE)], "mint dUSDC to market maker");
  for (const p of [target, steady]) {
    await N.call(mm, p, S.pool, "submit", {
      from: mm.publicKey(), spender: mm.publicKey(), to: mm.publicKey(),
      requests: [{ address: usdc, amount: 50_000n * ONE, request_type: 0 }, { address: xlm, amount: 2_000n * ONE, request_type: 2 }],
    }, "market maker supply");
  }

  // ---- Postern ----
  await prices();
  const vSalt = N.salt();
  const vaultId = N.contractIdFor(admin.publicKey(), vSalt);
  const params = {
    q4w_slow_bps: 1_000, q4w_full_bps: 2_500, util_slow_bps: 9_000, price_full_bps: 1_500, ref_interval: 3_600n,
    ref_max_move_bps: 200, watch: [xlm], max_oracle_age: 900n, allow: [xlm, usdc], exposure_bps: 500,
    price_firm_bps: 5_000, cover_bps: 2_000, cover_slow_bps: 3_500, cover_full_bps: 6_000,
    drain_slow_bps: 1_500, drain_full_bps: 3_000, backstop_min_bps: 500, code_allow: [],
  };
  const aTarget = await N.deploy(admin, h.blendAdapter, S.blendAdapter, { owner: vaultId, pool: target, asset: usdc, backstop: backstopId, params }, "deploy adapter (Target)");
  const aSteady = await N.deploy(admin, h.blendAdapter, S.blendAdapter, { owner: vaultId, pool: steady, asset: usdc, backstop: backstopId, params }, "deploy adapter (Steady)");
  await N.deploy(admin, h.vault, S.vault, {
    underlying: usdc,
    tier: { name: "drill", hold_ledgers: 3, max_gap_ledgers: 60, reopen_ledgers: 20, stage_bps: 2_500, stage_interval: 10, bounty_bps: 10, bounty_cap: 25n * ONE, fee_bps: 1_000, move_on_exit: false, max_share_bps: 5_000 },
    adapters: [aTarget, aSteady],
    limits: [1_000_000n * ONE, 1_000_000n * ONE],
    maintainer: admin.publicKey(),
    allowlist: [],
  }, "deploy Postern vault", vSalt);
  say(`Postern vault ${vaultId}`);

  await N.callRaw(admin, usdc, "mint", [N.addr(seed.publicKey()), N.i128(4_000n * ONE)], "mint dUSDC to the seed depositor");
  const dep = await N.call(seed, vaultId, S.vault, "deposit", { from: seed.publicKey(), amount: 4_000n * ONE }, "seed deposit 4,000 dUSDC");
  const v0 = await N.view(admin.publicKey(), vaultId, S.vault, "adapters");
  say(`seed deposit of 4,000 dUSDC: Target ${fmt(v0[0].value)}, Steady ${fmt(v0[1].value)}  (tx ${dep.hash})`);
  if (BigInt(v0[0].value) === 0n) throw new Error("the seed deposit did not reach Target");

  // ---- one recorded drill run, by a key that holds no role anywhere ----
  const poison = await N.call(visitor, drillOracle, S.oracle, "set_price", { asset: xlm, price: XLM_PRICE * POISON }, "visitor poisons the XLM round (10x)");
  say(`a visitor key posts XLM at ${POISON}x to the drill oracle  (tx ${poison.hash})`);
  const exit = await N.call(visitor, vaultId, S.vault, "poke", { caller: visitor.publicKey() }, "visitor pokes: exit on the first read");
  const r0 = await N.view(admin.publicKey(), vaultId, S.vault, "receipt", { id: 0 });
  say(`the visitor's poke exits Target on the first read: receipt #0, rule ${r0.signals.map((s: any) => s.rule).join(", ")}, out ${fmt(r0.position_out)}  (tx ${exit.hash})`);
  if (Number(exit.ret) < 1) throw new Error("the poisoned round did not exit Target");

  const restore = await N.call(visitor, drillOracle, S.oracle, "set_price", { asset: xlm, price: XLM_PRICE }, "visitor puts the price back");
  const quiet = await N.call(visitor, vaultId, S.vault, "poke", { caller: visitor.publicKey() }, "poke: Target reads quiet");
  say(`the price is put back and a poke records Target as quiet  (tx ${restore.hash}, ${quiet.hash})`);
  await N.waitLedgers(21);
  for (const a of [usdc, xlm]) {
    await N.call(visitor, drillOracle, S.oracle, "restamp", { asset: a }, "restamp drill prices");
    await N.call(visitor, calmOracle, S.oracle, "restamp", { asset: a }, "restamp calm prices");
  }
  await N.call(visitor, vaultId, S.vault, "poke", { caller: visitor.publicKey() }, "poke: still quiet");
  const reopen = await N.call(visitor, vaultId, S.vault, "reopen", { index: 0 }, "reopen Target");
  const v1 = await N.view(admin.publicKey(), vaultId, S.vault, "adapters");
  say(`after 20 quiet ledgers anyone reopens Target: Target ${fmt(v1[0].value)}, Steady ${fmt(v1[1].value)}  (tx ${reopen.hash})`);
  if (BigInt(v1[0].value) < BigInt(v0[0].value) - ONE) throw new Error("the reopen did not put Target's money back");

  const out = {
    network: "testnet",
    created: new Date().toISOString(),
    contracts: {
      vault: vaultId, adapter_target: aTarget, adapter_steady: aSteady, pool_target: target, pool_steady: steady,
      oracle_drill: drillOracle, oracle_calm: calmOracle, blend_backstop: backstopId, dUSDC: usdc, xlm,
    },
    prices: { xlm: XLM_PRICE.toString(), dUSDC: ONE.toString(), poison_multiple: Number(POISON) },
    key_transactions: {
      seed_deposit: dep.hash, poison: poison.hash, exit: exit.hash, restore: restore.hash, quiet: quiet.hash, reopen: reopen.hash,
    },
    transactions: N.log,
  };
  writeFileSync(join(ROOT, "deployments", "drill-testnet.json"), JSON.stringify(out, null, 2) + "\n");
  console.log(`\n  Exit transaction: ${EXPLORER}/tx/${exit.hash}`);
  console.log(`  Written: deployments/drill-testnet.json (${N.log.length} transactions)`);
}

function fmt(x: bigint | number): string {
  return (Number(x) / 1e7).toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
