// Postern as a DeFindex strategy, on testnet, through DeFindex's own testnet
// factory (ids from defindex-io/stellar-contracts public/testnet.contracts.json):
//
//   1. deploy PosternStrategy on the Postern vault from `make testnet`;
//   2. create a DeFindex vault with it, using DeFindex's factory;
//   3. a user deposits into the DeFindex vault, the manager invests it into
//      the Postern strategy (so into Blend, through Postern's screen);
//   4. a harvest call on the strategy (the call DeFindex keepers make; open
//      to anyone, here a demo key with no DeFindex role) pokes Postern: in
//      `make testnet` the
//      second harvest is the one that exits the Blend pool, while this money
//      sits in it;
//   5. the user withdraws everything from the DeFindex vault.
//
// A Postern DeFindex adapter is also deployed on the DeFindex vault, read
// only, so `npm run parity` (in web/) can check the page's DeFindex screen.
//
// Run alone with `npm run defindex` against deployments/testnet.json, or as
// part of `make testnet`.
import { Asset, Keypair, Operation, contract, xdr } from "@stellar/stellar-sdk/axios";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import * as N from "./net.ts";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "..");
const ONE = 10_000_000n;
// Both from the projects' own published testnet lists: the factory from
// public/testnet.contracts.json in paltalabs/defindex, the router from
// public/testnet.contracts.json in soroswap/core.
export const DEFINDEX_TESTNET_FACTORY = "CDSCWE4GLNBYYTES2OCYDFQA2LLY4RBIAX6ZI32VSUXD7GO6HRPO4A32";
export const SOROSWAP_TESTNET_ROUTER = "CCJUD55AG6W5HAI5LRVNKAE5WDP5XGZBUDS5WNTIVDU7O264UZZE7BRD";

export interface Inputs {
  vault: string;
  dUSDC: string;
  faucet: string;
  oracle: string;
  xlm: string;
  asset: { code: string; issuer: string };
}

const say = (s: string) => console.log(`  ${s}`);
const fmt = (x: bigint | number) =>
  (Number(x) / 1e7).toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });

export interface Dfx {
  c: Inputs;
  manager: Keypair;
  user: Keypair;
  keeper: Keypair;
  strategy: string;
  dfx: string;
  adapter: string;
  vSpec: contract.Spec;
  txs: Record<string, string>;
  strategyHash: string;
}

/** Steps 1 to 3: the strategy, a DeFindex vault, a deposit and an invest. */
export async function startDefindex(c: Inputs): Promise<Dfx> {
  console.log("\nPostern as a DeFindex strategy\n");
  const manager = Keypair.random();
  const user = Keypair.random();
  const keeper = Keypair.random();
  for (const k of [manager, user, keeper]) await N.fund(k);
  for (const k of [user, keeper]) {
    await N.classic(k, [Operation.changeTrust({ asset: new Asset(c.asset.code, c.asset.issuer) })], "dUSDC trustline");
  }
  await restamp(c, keeper);

  // 1. the strategy
  const wasm = readFileSync(join(ROOT, "target/wasm32v1-none/release/postern_defindex_strategy.wasm"));
  const h = await N.upload(manager, wasm, "upload Postern strategy");
  const strategy = await N.deployRaw(manager, h, [N.addr(c.dUSDC), xdr.ScVal.scvVec([N.addr(c.vault)])], "deploy Postern strategy");
  say(`Postern strategy ${strategy} on vault ${c.vault}`);

  // 2. a DeFindex vault through DeFindex's testnet factory
  const fSpec = await N.specOf(DEFINDEX_TESTNET_FACTORY);
  const roles = new Map<number, string>([0, 1, 2, 3].map((r) => [r, manager.publicKey()]));
  const created = await N.call(manager, DEFINDEX_TESTNET_FACTORY, fSpec, "create_defindex_vault", {
    roles,
    vault_fee: 0,
    assets: [{ address: c.dUSDC, strategies: [{ address: strategy, name: "postern", paused: false }] }],
    soroswap_router: SOROSWAP_TESTNET_ROUTER,
    name_symbol: new Map([["name", "Guarded dUSDC"], ["symbol", "gdUSDC"]]),
    upgradable: false,
  }, "create DeFindex vault");
  const dfx = created.ret as string;
  say(`DeFindex vault ${dfx}, created by DeFindex's factory (tx ${created.hash})`);
  const vSpec = await N.specOf(dfx);

  // a read-only Postern DeFindex adapter on that vault, for the page's parity check
  const aw = readFileSync(join(ROOT, "target/wasm32v1-none/release/postern_adapter_defindex.wasm"));
  const ah = await N.upload(manager, aw, "upload Postern DeFindex adapter");
  const adapter = await N.deploy(manager, ah, contract.Spec.fromWasm(aw), {
    owner: manager.publicKey(),
    vault: dfx,
    // no look-through: this vault's one strategy is Postern's own, which supplies no pool directly
    params: { pps_drop_bps: 200, idle_min_bps: 0, slippage_bps: 50, pools: new Map() },
  }, "deploy Postern DeFindex adapter (read only)");
  say(`Postern DeFindex adapter ${adapter} watches the DeFindex vault (for the parity check)`);

  // 3. a user deposits; the manager invests through Postern
  await N.callRaw(user, c.faucet, "claim", [N.addr(user.publicKey())], "user claims 1,000 dUSDC");
  const dep = await N.call(user, dfx, vSpec, "deposit", {
    amounts_desired: [1_000n * ONE],
    amounts_min: [0n],
    from: user.publicKey(),
    invest: false,
  }, "user deposits 1,000 dUSDC into DeFindex");
  say(`user deposits 1,000 dUSDC into the DeFindex vault (tx ${dep.hash})`);
  await restamp(c, keeper);
  const inv = await N.call(manager, dfx, vSpec, "rebalance", {
    caller: manager.publicKey(),
    instructions: [{ tag: "Invest", values: [strategy, 900n * ONE] }],
  }, "manager invests 900 through Postern");
  const held = await N.callRaw(keeper, strategy, "balance", [N.addr(dfx)], "read strategy balance");
  say(`manager invests 900 into the Postern strategy: DeFindex's balance there ${fmt(held.ret)} dUSDC (tx ${inv.hash})`);

  return {
    c, manager, user, keeper, strategy, dfx, adapter, vSpec,
    txs: { defindex_create: created.hash, defindex_deposit: dep.hash, defindex_invest: inv.hash },
    strategyHash: Buffer.from(h).toString("hex"),
  };
}

/** Step 4: a harvest call on the strategy (open to anyone) runs Postern's poke. */
export async function harvest(d: Dfx, step: string) {
  await restamp(d.c, d.keeper);
  const hv = await N.callRaw(d.keeper, d.strategy, "harvest", [N.addr(d.keeper.publicKey()), xdr.ScVal.scvVoid()], step);
  return hv;
}

/** Step 5: the user withdraws all shares from the DeFindex vault. */
export async function finishDefindex(d: Dfx) {
  await restamp(d.c, d.keeper);
  const shares = (await N.view(d.user.publicKey(), d.dfx, d.vSpec, "balance", { id: d.user.publicKey() })) as bigint;
  const wd = await N.call(d.user, d.dfx, d.vSpec, "withdraw", {
    withdraw_shares: shares,
    min_amounts_out: [0n],
    from: d.user.publicKey(),
  }, "user withdraws everything from DeFindex");
  say(`DeFindex user withdraws all shares: ${fmt((wd.ret as bigint[])[0])} dUSDC back (tx ${wd.hash})`);
  return wd;
}

export function dfxRecord(d: Dfx, extra: Record<string, string>) {
  return {
    contracts: {
      postern_strategy: d.strategy,
      defindex_vault: d.dfx,
      defindex_factory: DEFINDEX_TESTNET_FACTORY,
      postern_defindex_adapter: d.adapter,
    },
    key_transactions: { ...d.txs, ...extra },
    strategy_wasm_hash: d.strategyHash,
  };
}

async function restamp(c: Inputs, k: Keypair) {
  for (const a of [c.dUSDC, c.xlm]) await N.callRaw(k, c.oracle, "restamp", [N.addr(a)], "restamp demo oracle");
}

/** All five steps in a row (no exit fires: the pool is healthy). */
export async function runDefindex(c: Inputs) {
  const d = await startDefindex(c);
  const hv = await harvest(d, "harvest call on the strategy");
  say(`a harvest call, the one DeFindex keepers make, runs Postern's checks (tx ${hv.hash})`);
  const wd = await finishDefindex(d);
  return dfxRecord(d, { defindex_harvest: hv.hash, defindex_withdraw: wd.hash });
}

// `npm run defindex`: against the recorded deployment.
if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const d = JSON.parse(readFileSync(join(ROOT, "deployments/testnet.json"), "utf8"));
  runDefindex({ ...d.contracts, asset: d.assets.dUSDC })
    .then((r) => console.log("\n" + JSON.stringify(r, null, 2)))
    .catch((e) => {
      console.error(e);
      process.exit(1);
    });
}
