// `npm run create-vault`: one command for a wallet to get a guarded DeFindex
// vault on testnet. It deploys a Postern strategy on a Postern vault and
// creates a new DeFindex vault through DeFindex's own testnet factory with
// that strategy, for the Postern vault's asset. DeFindex fixes a vault's
// strategies when it is created, so a wallet makes a new DeFindex vault for
// this rather than adding Postern to one it has.
//
// Env (all optional):
//   POSTERN_MANAGER_SECRET  testnet secret key that will hold the DeFindex
//                           vault's roles (kept in memory only); default: a
//                           fresh friendbot key, printed as a public key
//   POSTERN_VAULT           the Postern vault to hold; default: the vault in
//                           deployments/testnet.json
//   POSTERN_VAULT_NAME      DeFindex vault name (default "Guarded vault")
//   POSTERN_VAULT_SYMBOL    DeFindex vault symbol (default "gVAULT")
// The asset is read from the Postern vault (`underlying`), so the two match.
import { Keypair, contract, xdr } from "@stellar/stellar-sdk/axios";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import * as N from "./net.ts";
import { DEFINDEX_TESTNET_FACTORY, SOROSWAP_TESTNET_ROUTER } from "./defindex.ts";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "..");

async function main() {
  const secret = process.env.POSTERN_MANAGER_SECRET;
  const manager = secret ? Keypair.fromSecret(secret) : Keypair.random();
  if (!secret) await N.fund(manager);
  const postern = process.env.POSTERN_VAULT ?? JSON.parse(readFileSync(join(ROOT, "deployments/testnet.json"), "utf8")).contracts.vault;
  const vaultWasm = readFileSync(join(ROOT, "target/wasm32v1-none/release/postern_vault.wasm"));
  const asset = String(await N.view(manager.publicKey(), postern, contract.Spec.fromWasm(vaultWasm), "underlying"));

  const wasm = readFileSync(join(ROOT, "target/wasm32v1-none/release/postern_defindex_strategy.wasm"));
  const h = await N.upload(manager, wasm, "upload Postern strategy");
  const strategy = await N.deployRaw(manager, h, [N.addr(asset), xdr.ScVal.scvVec([N.addr(postern)])], "deploy Postern strategy");

  const fSpec = await N.specOf(DEFINDEX_TESTNET_FACTORY);
  const roles = new Map<number, string>([0, 1, 2, 3].map((r) => [r, manager.publicKey()]));
  const created = await N.call(manager, DEFINDEX_TESTNET_FACTORY, fSpec, "create_defindex_vault", {
    roles,
    vault_fee: 0,
    assets: [{ address: asset, strategies: [{ address: strategy, name: "postern", paused: false }] }],
    soroswap_router: SOROSWAP_TESTNET_ROUTER,
    name_symbol: new Map([
      ["name", process.env.POSTERN_VAULT_NAME ?? "Guarded vault"],
      ["symbol", process.env.POSTERN_VAULT_SYMBOL ?? "gVAULT"],
    ]),
    upgradable: false,
  }, "create DeFindex vault");
  console.log(JSON.stringify({
    defindex_vault: created.ret,
    postern_strategy: strategy,
    postern_vault: postern,
    asset,
    roles_held_by: manager.publicKey(),
    defindex_factory: DEFINDEX_TESTNET_FACTORY,
    create_tx: created.hash,
    next: "Deposit into the DeFindex vault, then have its rebalance manager invest into the Postern strategy; keep a keeper (npm run keeper) poking the Postern vault.",
  }, null, 2));
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
