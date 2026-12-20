// Postern on a Soroswap pair, on testnet (`npm run soroswap`):
//
//   1. a test token (dEURC, issued by a fresh testnet key) and XLM get a new
//      pair through Soroswap's testnet router; a market maker and Alice
//      provide its liquidity;
//   2. Alice puts her LP tokens into a Postern vault whose Soroswap adapter
//      watches that pair;
//   3. a whale swaps a large amount of XLM in: the reserve ratio moves far
//      past the adapter's price limit, the price rule fires and holds, and a
//      keeper's second poke exits: the adapter burns the LP at the pair for
//      both tokens;
//   4. the rule still reads true a hold period later: the next poke pays the
//      keeper's held bounty; Alice claims both tokens from the vault.
import { Asset, Keypair, Operation, contract } from "@stellar/stellar-sdk/axios";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import * as N from "./net.ts";
import { SOROSWAP_TESTNET_ROUTER } from "./defindex.ts";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "..");
const XLM = "CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2HHGCYSC";
const ONE = 10_000_000n;
const say = (s: string) => console.log(`  ${s}`);
const wasm = (p: string) => readFileSync(join(ROOT, p));
const deadline = () => BigInt(Math.floor(Date.now() / 1000) + 3_600);

async function main() {
  console.log("Postern on a Soroswap pair, on testnet\n");
  const issuer = Keypair.random();
  const mm = Keypair.random();
  const alice = Keypair.random();
  const whale = Keypair.random();
  const keeper = Keypair.random();
  for (const k of [issuer, mm, alice, whale, keeper]) await N.fund(k);
  const asset = new Asset("dEURC", issuer.publicKey());
  for (const k of [mm, alice, whale, keeper]) {
    await N.classic(k, [Operation.changeTrust({ asset })], "dEURC trustline");
  }
  const eur = await N.deploySac(issuer, asset, "deploy dEURC asset contract");
  for (const k of [mm, alice]) {
    await N.callRaw(issuer, eur, "mint", [N.addr(k.publicKey()), N.i128(1_000n * ONE)], "mint dEURC");
  }

  // 1. a new dEURC/XLM pair through Soroswap's router
  const rSpec = await N.specOf(SOROSWAP_TESTNET_ROUTER);
  const add = (k: Keypair, a: bigint, b: bigint, step: string) =>
    N.call(k, SOROSWAP_TESTNET_ROUTER, rSpec, "add_liquidity", {
      token_a: eur, token_b: XLM, amount_a_desired: a, amount_b_desired: b,
      amount_a_min: 0n, amount_b_min: 0n, to: k.publicKey(), deadline: deadline(),
    }, step);
  const mmAdd = await add(mm, 900n * ONE, 3_000n * ONE, "market maker creates the pair and adds liquidity");
  const pair = String(await N.view(mm.publicKey(), SOROSWAP_TESTNET_ROUTER, rSpec, "router_pair_for", { token_a: eur, token_b: XLM }));
  const aAdd = await add(alice, 100n * ONE, 333n * ONE, "Alice adds liquidity");
  const pairSpec = await N.specOf(pair);
  const lp = BigInt(await N.view(alice.publicKey(), pair, pairSpec, "balance", { id: alice.publicKey() }));
  say(`Soroswap pair ${pair} created through the router (tx ${mmAdd.hash}); Alice holds ${lp} LP units (tx ${aAdd.hash})`);

  // 2. Postern on that pair
  const W = {
    vault: wasm("target/wasm32v1-none/release/postern_vault.wasm"),
    sw: wasm("target/wasm32v1-none/release/postern_adapter_soroswap.wasm"),
  };
  const S = { vault: contract.Spec.fromWasm(W.vault), sw: contract.Spec.fromWasm(W.sw) };
  const hv = await N.upload(keeper, W.vault, "upload vault");
  const ha = await N.upload(keeper, W.sw, "upload Soroswap adapter");
  const vSalt = N.salt();
  const vaultId = N.contractIdFor(keeper.publicKey(), vSalt);
  const adapter = await N.deploy(keeper, ha, S.sw, {
    owner: vaultId,
    pair,
    params: { price_full_bps: 1_500, window: 3_600n, ref_max_move_bps: 200, drain_slow_bps: 1_500, drain_full_bps: 3_000, slippage_bps: 100 },
  }, "deploy Soroswap adapter");
  await N.deploy(keeper, hv, S.vault, {
    underlying: pair,
    tier: { name: "lp", hold_ledgers: 3, max_gap_ledgers: 60, reopen_ledgers: 100, stage_bps: 2_500, stage_interval: 10, bounty_bps: 10, bounty_cap: 25n * ONE, fee_bps: 0, move_on_exit: false, max_share_bps: 10_000 },
    adapters: [adapter],
    limits: [BigInt(1e18)],
    maintainer: keeper.publicKey(),
    allowlist: [],
  }, "deploy Postern LP vault", vSalt);
  const screen = await N.view(keeper.publicKey(), adapter, S.sw, "screen");
  const dep = await N.call(alice, vaultId, S.vault, "deposit", { from: alice.publicKey(), amount: lp }, "Alice deposits her LP into Postern");
  say(`Postern LP vault ${vaultId}, adapter ${adapter}; screen pass=${screen.pass}. Alice deposits her LP  (tx ${dep.hash})`);

  // 3. a whale swaps XLM in: the price moves far past the limit
  const sw = await N.call(whale, SOROSWAP_TESTNET_ROUTER, rSpec, "swap_exact_tokens_for_tokens", {
    amount_in: 3_000n * ONE, amount_out_min: 0n, path: [XLM, eur], to: whale.publicKey(), deadline: deadline(),
  }, "whale swaps 3,000 XLM into the pair");
  const sig = await N.view(keeper.publicKey(), adapter, S.sw, "read_signals");
  say(`whale swaps 3,000 XLM in (tx ${sw.hash}). Signals: ${sig.map((s: any) => `${s.rule} ${s.value} vs ${s.limit}`).join(", ")}`);
  const p1 = await N.call(keeper, vaultId, S.vault, "poke", { caller: keeper.publicKey() }, "keeper poke 1");
  await N.waitLedgers(4);
  const p2 = await N.call(keeper, vaultId, S.vault, "poke", { caller: keeper.publicKey() }, "keeper poke 2 (exit)");
  const r0 = await N.view(keeper.publicKey(), vaultId, S.vault, "receipt", { id: 0 });
  say(`poke at ledger ${p1.ledger}: hold starts; poke at ledger ${p2.ledger}: exits ${p2.ret}  (tx ${p2.hash})`);
  say(`receipt #0: full exit on [${r0.signals.map((s: any) => s.rule).join(", ")}], LP out ${r0.position_out}, tokens back ${r0.amounts.join(" / ")}, keeper bounty ${r0.bounty} LP units, held`);

  // 4. the bounty is paid a hold period later; Alice claims both tokens
  await N.waitLedgers(4);
  const tok = await N.specOf(eur);
  const bal = async (t: string, who: string) => BigInt(await N.view(who, t, tok, "balance", { id: who }));
  const kb = [await bal(XLM, keeper.publicKey()), await bal(eur, keeper.publicKey())];
  const p3 = await N.call(keeper, vaultId, S.vault, "poke", { caller: keeper.publicKey() }, "keeper poke 3 (bounty settles)");
  const ka = [await bal(XLM, keeper.publicKey()), await bal(eur, keeper.publicKey())];
  say(`the price rule still holds: the next poke pays the keeper ${ka[1] - kb[1]} dEURC units and ${ka[0] - kb[0]} XLM stroops net of its fee  (tx ${p3.hash})`);
  const ab = [await bal(XLM, alice.publicKey()), await bal(eur, alice.publicKey())];
  const cl = await N.call(alice, vaultId, S.vault, "claim", { user: alice.publicKey() }, "Alice claims dEURC and XLM");
  const aa = [await bal(XLM, alice.publicKey()), await bal(eur, alice.publicKey())];
  say(`Alice claims: +${aa[1] - ab[1]} dEURC units, XLM balance change ${aa[0] - ab[0]} stroops (after the fee)  (tx ${cl.hash})`);

  const record = {
    network: "testnet",
    created: new Date().toISOString(),
    soroswap_router: SOROSWAP_TESTNET_ROUTER,
    pair,
    tokens: [eur, XLM],
    contracts: { vault: vaultId, soroswap_adapter: adapter },
    receipt_0: { rule: r0.signals.map((s: any) => s.rule), position_out: String(r0.position_out), amounts: r0.amounts.map(String), bounty: String(r0.bounty) },
    key_transactions: { pair_created: mmAdd.hash, alice_deposit_postern: dep.hash, whale_swap: sw.hash, poke_1: p1.hash, poke_2_exit: p2.hash, bounty_paid: p3.hash, alice_claim: cl.hash },
    transactions: N.log,
  };
  mkdirSync(join(ROOT, "demo", "out"), { recursive: true });
  writeFileSync(join(ROOT, "demo", "out", "soroswap-latest.json"), JSON.stringify(record, (_k, v) => (typeof v === "bigint" ? String(v) : v), 2));
  console.log(`\n  Written: demo/out/soroswap-latest.json (${N.log.length} transactions)`);
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
