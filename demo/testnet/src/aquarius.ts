// Postern on Aquarius' real testnet pools (`npm run aquarius`):
//
//   1. a whale creates a fresh dUSDC/XLM standard pool through Aquarius'
//      testnet router (paying Aquarius' 1 testnet AQUA pool fee), and the
//      whale and Alice provide its liquidity;
//   2. Alice puts her LP shares into a Postern vault whose Aquarius adapter
//      watches that pool;
//   3. the whale pulls its liquidity: the pool's reserves fall by most of
//      their size, the drain rule fires and holds, and a keeper's second poke
//      exits: the adapter burns the LP shares at the pool for both tokens;
//   4. Alice claims her XLM and USDC from the vault.
//
// Router id from Aquarius' docs (docs.aqua.network, Code examples >
// Prerequisites & basics, which also gives the mainnet router CBQDHNBF...,
// the one in vendor/mainnet.lock); pools are found through the router.
import { Account, Asset, BASE_FEE, Keypair, Operation, StrKey, TransactionBuilder, contract, rpc, scValToNative, xdr } from "@stellar/stellar-sdk/axios";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import * as N from "./net.ts";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "..");
const ROUTER = "CBCFTQSPDBAIZ6R6PJQKSQWKNKWH2QIV3I4J72SHWBIK3ADRRAM5A6GD";
const XLM = "CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2HHGCYSC";
const ONE = 10_000_000n;
const say = (s: string) => console.log(`  ${s}`);
const wasm = (p: string) => readFileSync(join(ROOT, p));

async function raw(id: string, fn: string, args: xdr.ScVal[] = []): Promise<xdr.ScVal> {
  const tx = new TransactionBuilder(new Account("GA5ZSEJYB37JRC5AVCIA5MOP4RHTM335X2KGX3IHOJAPP5RE34K4KZVN", "0"), {
    fee: BASE_FEE,
    networkPassphrase: N.PASSPHRASE,
  })
    .addOperation(Operation.invokeContractFunction({ contract: id, function: fn, args }))
    .setTimeout(30)
    .build();
  const sim = await N.server.simulateTransaction(tx);
  if (rpc.Api.isSimulationError(sim)) throw new Error(`${fn}: ${sim.error}`);
  return sim.result!.retval;
}
const nat = async (id: string, fn: string, args: xdr.ScVal[] = []) => scValToNative(await raw(id, fn, args));

interface PoolRef {
  pool: string;
  index: Buffer;
  reserves: bigint[];
}

/** Soroban orders contract addresses by their 32 bytes; Aquarius wants token sets sorted. */
function sorted(ids: string[]): string[] {
  const b = (id: string) => StrKey.decodeContract(id);
  return [...ids].sort((x, y) => Buffer.compare(b(x), b(y)));
}

async function findPool(a: string, b: string): Promise<{ tokens: string[]; scv: xdr.ScVal; pools: PoolRef[] }> {
  const tokens = sorted([a, b]);
  const scv = xdr.ScVal.scvVec(tokens.map((t) => N.addr(t)));
  const pm = await raw(ROUTER, "get_pools", [scv]);
  const pools: PoolRef[] = [];
  for (const e of (pm as any).map ?? []) {
    const pool = String(scValToNative(e.val));
    if ((await nat(pool, "pool_type")) !== "constant_product") continue;
    const reserves = ((await nat(pool, "get_reserves")) as bigint[]).map(BigInt);
    pools.push({ pool, index: Buffer.from(scValToNative(e.key) as Uint8Array), reserves });
  }
  pools.sort((x, y) => Number(y.reserves[0] - x.reserves[0]));
  return { tokens, scv, pools };
}

async function main() {
  console.log("Postern on Aquarius' testnet pools\n");
  const dep0 = JSON.parse(readFileSync(join(ROOT, "deployments/testnet.json"), "utf8"));
  const dUSDC: string = dep0.contracts.dUSDC;
  const faucet: string = dep0.contracts.faucet;
  const asset = dep0.assets.dUSDC as { code: string; issuer: string };
  const rSpec = await N.specOf(ROUTER);

  const whale = Keypair.random();
  const alice = Keypair.random();
  const keeper = Keypair.random();
  for (const k of [whale, alice, keeper]) await N.fund(k);
  for (const k of [whale, alice]) {
    await N.classic(k, [Operation.changeTrust({ asset: new Asset(asset.code, asset.issuer) })], "dUSDC trustline");
    await N.callRaw(k, faucet, "claim", [N.addr(k.publicKey())], "claim 1,000 dUSDC from the demo faucet");
  }
  // the keeper's bounty comes in both pool tokens
  await N.classic(keeper, [Operation.changeTrust({ asset: new Asset(asset.code, asset.issuer) })], "keeper dUSDC trustline");

  // Aquarius charges 1 AQUA to create a standard pool; the whale buys it with XLM.
  const payToken = String(await nat(ROUTER, "get_init_pool_payment_token"));
  const payAmount = BigInt(await nat(ROUTER, "get_standard_pool_payment_amount"));
  const aquaSet = await findPool(XLM, payToken);
  const deep = aquaSet.pools[0];
  await N.call(whale, ROUTER, rSpec, "swap", {
    user: whale.publicKey(), tokens: aquaSet.tokens, token_in: XLM, token_out: payToken, pool_index: deep.index, in_amount: 200n * ONE, out_min: payAmount,
  }, "buy AQUA for the pool fee");

  // 1. a fresh dUSDC/XLM standard pool on Aquarius, with the whale and Alice as LPs
  const tokens = sorted([dUSDC, XLM]);
  const made = await N.call(whale, ROUTER, rSpec, "init_standard_pool", { user: whale.publicKey(), tokens, fee_fraction: 30 }, "create Aquarius standard pool");
  const [indexRaw, poolAddr] = made.ret as [Uint8Array, string];
  const small: PoolRef = { pool: String(poolAddr), index: Buffer.from(indexRaw), reserves: [] };
  say(`Aquarius standard pool ${small.pool} created through the router (tx ${made.hash})`);
  const amounts = (usdcAmt: bigint) => tokens.map((t) => (t === dUSDC ? usdcAmt : (usdcAmt * 10n) / 3n)); // 0.30 dUSDC per XLM
  const wd = await N.call(whale, ROUTER, rSpec, "deposit", { user: whale.publicKey(), tokens, pool_index: small.index, desired_amounts: amounts(800n * ONE), min_shares: 0n }, "whale provides liquidity");
  const ad = await N.call(alice, ROUTER, rSpec, "deposit", { user: alice.publicKey(), tokens, pool_index: small.index, desired_amounts: amounts(100n * ONE), min_shares: 0n }, "Alice provides liquidity");
  const share = String(await nat(small.pool, "share_id"));
  const aliceLp = BigInt(await nat(share, "balance", [N.addr(alice.publicKey())]));
  const whaleLp = BigInt(await nat(share, "balance", [N.addr(whale.publicKey())]));
  const usdc = dUSDC;
  say(`whale LP ${whaleLp}, Alice LP ${aliceLp} (share token ${share})  (tx ${ad.hash})`);

  // 2. Postern on that pool
  const W = {
    vault: wasm("target/wasm32v1-none/release/postern_vault.wasm"),
    aqua: wasm("target/wasm32v1-none/release/postern_adapter_aquarius.wasm"),
  };
  const S = { vault: contract.Spec.fromWasm(W.vault), aqua: contract.Spec.fromWasm(W.aqua) };
  const hv = await N.upload(keeper, W.vault, "upload vault");
  const ha = await N.upload(keeper, W.aqua, "upload Aquarius adapter");
  const vSalt = N.salt();
  const vaultId = N.contractIdFor(keeper.publicKey(), vSalt);
  const adapter = await N.deploy(keeper, ha, S.aqua, {
    owner: vaultId,
    pool: small.pool,
    params: { pegged: false, drift_bps: 300, drain_slow_bps: 1_500, drain_full_bps: 3_000, window: 3_600n, slippage_bps: 100 },
  }, "deploy Aquarius adapter");
  await N.deploy(keeper, hv, S.vault, {
    underlying: share,
    tier: { name: "lp", hold_ledgers: 3, max_gap_ledgers: 60, reopen_ledgers: 100, stage_bps: 2_500, stage_interval: 10, bounty_bps: 10, bounty_cap: 25n * ONE, fee_bps: 0, move_on_exit: false, max_share_bps: 10_000 },
    adapters: [adapter],
    limits: [BigInt(1e18)],
    maintainer: keeper.publicKey(),
    allowlist: [],
  }, "deploy Postern LP vault", vSalt);
  // a read-only adapter on Aquarius' own deep XLM/AQUA pool, for the page's parity check
  const watch = await N.deploy(keeper, ha, S.aqua, {
    owner: keeper.publicKey(),
    pool: deep.pool,
    params: { pegged: false, drift_bps: 300, drain_slow_bps: 1_500, drain_full_bps: 3_000, window: 3_600n, slippage_bps: 100 },
  }, "deploy read-only Aquarius adapter on a live pool");
  const screen = await N.view(keeper.publicKey(), adapter, S.aqua, "screen");
  say(`Postern LP vault ${vaultId}, adapter ${adapter}; screen pass=${screen.pass}`);
  const dep = await N.call(alice, vaultId, S.vault, "deposit", { from: alice.publicKey(), amount: aliceLp }, "Alice deposits her LP shares");
  say(`Alice deposits ${aliceLp} LP shares into Postern  (tx ${dep.hash})`);

  // 3. the whale leaves; the drain rule holds; Postern exits
  const out = await N.call(whale, ROUTER, rSpec, "withdraw", {
    user: whale.publicKey(), tokens, pool_index: small.index, share_amount: whaleLp, min_amounts: [0n, 0n],
  }, "whale pulls its liquidity");
  const sig = await N.view(keeper.publicKey(), adapter, S.aqua, "read_signals");
  say(`whale pulls its liquidity (tx ${out.hash}). Signals: ${sig.map((s: any) => `${s.rule} ${s.value} vs ${s.limit}`).join(", ")}`);
  const p1 = await N.call(keeper, vaultId, S.vault, "poke", { caller: keeper.publicKey() }, "keeper poke 1");
  await N.waitLedgers(3);
  const p2 = await N.call(keeper, vaultId, S.vault, "poke", { caller: keeper.publicKey() }, "keeper poke 2");
  const r = await N.view(keeper.publicKey(), vaultId, S.vault, "receipt", { id: 0 });
  say(`poke at ledger ${p1.ledger}: hold starts; poke at ledger ${p2.ledger}: exits ${p2.ret}  (tx ${p2.hash})`);
  say(`receipt #0: ${r.severity === 2 ? "full" : "staged"} exit on [${r.signals.map((s: any) => s.rule).join(", ")}], LP burned ${r.position_out}, tokens back ${r.amounts.join(" / ")}, keeper bounty ${r.bounty} LP units, held`);

  // the drain still reads true a hold period later: the next poke pays the
  // held bounty to the keeper, in both tokens
  await N.waitLedgers(4);
  const kb = [BigInt(await nat(XLM, "balance", [N.addr(keeper.publicKey())])), BigInt(await nat(usdc, "balance", [N.addr(keeper.publicKey())]))];
  const p3 = await N.call(keeper, vaultId, S.vault, "poke", { caller: keeper.publicKey() }, "keeper poke 3 (bounty settles)");
  const ka = [BigInt(await nat(XLM, "balance", [N.addr(keeper.publicKey())])), BigInt(await nat(usdc, "balance", [N.addr(keeper.publicKey())]))];
  say(`the drain still holds: the next poke pays the keeper ${ka[1] - kb[1]} dUSDC units and ${ka[0] - kb[0]} XLM stroops net of its fee  (tx ${p3.hash})`);

  // 4. Alice claims both tokens
  const before = [BigInt(await nat(XLM, "balance", [N.addr(alice.publicKey())])), BigInt(await nat(usdc, "balance", [N.addr(alice.publicKey())]))];
  const cl = await N.call(alice, vaultId, S.vault, "claim", { user: alice.publicKey() }, "Alice claims XLM and USDC");
  const after = [BigInt(await nat(XLM, "balance", [N.addr(alice.publicKey())])), BigInt(await nat(usdc, "balance", [N.addr(alice.publicKey())]))];
  say(`Alice claims: +${after[1] - before[1]} dUSDC units, XLM balance change ${after[0] - before[0]} stroops (after the fee)  (tx ${cl.hash})`);

  const record = {
    network: "testnet",
    created: new Date().toISOString(),
    aquarius_router: ROUTER,
    pool: small.pool,
    share_token: share,
    tokens,
    contracts: { vault: vaultId, aquarius_adapter: adapter, watch_adapter: watch },
    watch_pool: deep.pool,
    watch_tokens: aquaSet.tokens,
    key_transactions: { whale_deposit: wd.hash, alice_deposit_pool: ad.hash, alice_deposit_postern: dep.hash, whale_withdraw: out.hash, poke_1: p1.hash, poke_2_exit: p2.hash, bounty_paid: p3.hash, alice_claim: cl.hash },
    transactions: N.log,
  };
  mkdirSync(join(ROOT, "demo", "out"), { recursive: true });
  writeFileSync(join(ROOT, "demo", "out", "aquarius-latest.json"), JSON.stringify(record, null, 2));
  console.log(`\n  Written: demo/out/aquarius-latest.json (${N.log.length} transactions)`);
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
