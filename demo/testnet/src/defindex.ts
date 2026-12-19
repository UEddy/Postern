// Postern as a DeFindex strategy, on testnet, through DeFindex's own testnet
// factory (ids from defindex-io/stellar-contracts public/testnet.contracts.json):
//
//   1. deploy PosternStrategy on the Postern vault from `make testnet`;
//   2. create a DeFindex vault with it, using DeFindex's factory;
//   3. a user deposits into the DeFindex vault, the manager invests it into
//      the Postern strategy (so into Blend, through Postern's screen);
//   4. a keeper harvests (which pokes Postern); the user withdraws everything.
//
// Run alone with `npm run defindex` against deployments/testnet.json, or as
// the last part of `make testnet`.
import { Asset, Keypair, Operation, xdr } from "@stellar/stellar-sdk/axios";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import * as N from "./net.ts";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "..");
const ONE = 10_000_000n;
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

export async function runDefindex(c: Inputs) {
  console.log("\nPostern as a DeFindex strategy\n");
  const manager = Keypair.random();
  const user = Keypair.random();
  const keeper = Keypair.random();
  for (const k of [manager, user, keeper]) await N.fund(k);

  const restamp = async () => {
    for (const a of [c.dUSDC, c.xlm]) await N.callRaw(keeper, c.oracle, "restamp", [N.addr(a)], "restamp demo oracle");
  };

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

  // 3. a user deposits; the manager invests through Postern
  await N.classic(user, [Operation.changeTrust({ asset: new Asset(c.asset.code, c.asset.issuer) })], "user trustline");
  await N.callRaw(user, c.faucet, "claim", [N.addr(user.publicKey())], "user claims 1,000 dUSDC");
  const dep = await N.call(user, dfx, vSpec, "deposit", {
    amounts_desired: [1_000n * ONE],
    amounts_min: [0n],
    from: user.publicKey(),
    invest: false,
  }, "user deposits 1,000 dUSDC into DeFindex");
  say(`user deposits 1,000 dUSDC into the DeFindex vault (tx ${dep.hash})`);
  await restamp();
  const inv = await N.call(manager, dfx, vSpec, "rebalance", {
    caller: manager.publicKey(),
    instructions: [{ tag: "Invest", values: [strategy, 900n * ONE] }],
  }, "manager invests 900 through Postern");
  const held = await N.callRaw(keeper, strategy, "balance", [N.addr(dfx)], "read strategy balance");
  say(`manager invests 900 into the Postern strategy: DeFindex's balance there ${fmt(held.ret)} dUSDC (tx ${inv.hash})`);

  // 4. a keeper harvests (Postern checks its rules); the user withdraws all
  await restamp();
  const hv = await N.callRaw(keeper, strategy, "harvest", [N.addr(keeper.publicKey()), xdr.ScVal.scvVoid()], "keeper harvests");
  say(`keeper harvest runs Postern's checks (tx ${hv.hash})`);
  const shares = (await N.view(user.publicKey(), dfx, vSpec, "balance", { id: user.publicKey() })) as bigint;
  const wd = await N.call(user, dfx, vSpec, "withdraw", {
    withdraw_shares: shares,
    min_amounts_out: [0n],
    from: user.publicKey(),
  }, "user withdraws everything from DeFindex");
  say(`user withdraws all shares: ${fmt((wd.ret as bigint[])[0])} dUSDC back (tx ${wd.hash})`);

  return {
    contracts: { postern_strategy: strategy, defindex_vault: dfx, defindex_factory: DEFINDEX_TESTNET_FACTORY },
    key_transactions: {
      defindex_create: created.hash,
      defindex_deposit: dep.hash,
      defindex_invest: inv.hash,
      defindex_harvest: hv.hash,
      defindex_withdraw: wd.hash,
    },
    strategy_wasm_hash: Buffer.from(h).toString("hex"),
  };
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
