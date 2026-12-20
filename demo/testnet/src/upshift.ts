// Postern on Upshift's real vault code, on testnet (`npm run upshift`).
//
// Upshift has no testnet deployment, so this run deploys the Wasm that runs
// Gami Labs' earnUSDC vault on mainnet (vendor/mainnet/upshift_gami.wasm,
// fetched read only and checked against vendor/mainnet.lock) on testnet,
// with dUSDC as its asset:
//
//   1. an Upshift vault from that Wasm, with a demo key as admin and operator;
//   2. a Postern vault whose Upshift adapter holds a position in it; Alice
//      deposits 500 dUSDC, and Postern puts it into the Upshift vault;
//   3. the Upshift admin proposes a new admin: a firm rule, so a keeper's
//      first poke exits, with the bounty held;
//   4. the proposal still stands a hold period later: the next poke pays the
//      held bounty; Alice withdraws.
import { Asset, Keypair, Operation, contract, nativeToScVal } from "@stellar/stellar-sdk/axios";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import * as N from "./net.ts";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "..");
const ONE = 10_000_000n;
const say = (s: string) => console.log(`  ${s}`);
const wasm = (p: string) => readFileSync(join(ROOT, p));

async function main() {
  console.log("Postern on Upshift's vault code, on testnet\n");
  const dep0 = JSON.parse(readFileSync(join(ROOT, "deployments/testnet.json"), "utf8"));
  const dUSDC: string = dep0.contracts.dUSDC;
  const faucet: string = dep0.contracts.faucet;
  const asset = dep0.assets.dUSDC as { code: string; issuer: string };

  const admin = Keypair.random();
  const alice = Keypair.random();
  const keeper = Keypair.random();
  for (const k of [admin, alice, keeper]) await N.fund(k);
  for (const k of [alice, keeper]) {
    await N.classic(k, [Operation.changeTrust({ asset: new Asset(asset.code, asset.issuer) })], "dUSDC trustline");
  }
  await N.callRaw(alice, faucet, "claim", [N.addr(alice.publicKey())], "claim 1,000 dUSDC from the demo faucet");

  // 1. Upshift's mainnet vault code, deployed on testnet
  const hu = await N.upload(admin, wasm("vendor/mainnet/upshift_gami.wasm"), "upload Upshift vault Wasm (Gami Labs earnUSDC build)");
  const up = await N.deployRaw(
    admin,
    hu,
    [
      nativeToScVal("earnUSDC", { type: "string" }),
      nativeToScVal("eUSDC", { type: "string" }),
      N.addr(dUSDC),
      nativeToScVal(3, { type: "u32" }),
      N.addr(admin.publicKey()),
    ],
    "deploy Upshift vault",
  );
  const U = await N.specOf(up);
  await N.call(admin, up, U, "set_operator", { admin: admin.publicKey(), new_operator: admin.publicKey() }, "Upshift admin sets the operator");
  say(`Upshift vault ${up} from Wasm ${Buffer.from(hu).toString("hex").slice(0, 8)}...`);

  // 2. Postern on it
  const W = {
    vault: wasm("target/wasm32v1-none/release/postern_vault.wasm"),
    up: wasm("target/wasm32v1-none/release/postern_adapter_upshift.wasm"),
  };
  const S = { vault: contract.Spec.fromWasm(W.vault), up: contract.Spec.fromWasm(W.up) };
  const hv = await N.upload(keeper, W.vault, "upload vault");
  const ha = await N.upload(keeper, W.up, "upload Upshift adapter");
  const vSalt = N.salt();
  const vaultId = N.contractIdFor(keeper.publicKey(), vSalt);
  const adapter = await N.deploy(keeper, ha, S.up, {
    owner: vaultId,
    vault: up,
    params: { pps_drop_bps: 200, idle_cover_bps: 5_000, allow_upgrade: true },
  }, "deploy Upshift adapter");
  await N.deploy(keeper, hv, S.vault, {
    underlying: dUSDC,
    tier: { name: "conservative", hold_ledgers: 3, max_gap_ledgers: 60, reopen_ledgers: 100, stage_bps: 2_500, stage_interval: 10, bounty_bps: 10, bounty_cap: 25n * ONE, fee_bps: 1_000, move_on_exit: false, max_share_bps: 10_000 },
    adapters: [adapter],
    limits: [BigInt(1e18)],
    maintainer: keeper.publicKey(),
    allowlist: [],
  }, "deploy Postern vault", vSalt);
  const screen = await N.view(keeper.publicKey(), adapter, S.up, "screen");
  say(`adapter screen: pass ${screen.pass}, warnings ${screen.warnings.join(", ") || "none"}`);
  const dep = await N.call(alice, vaultId, S.vault, "deposit", { from: alice.publicKey(), amount: 500n * ONE }, "Alice deposits 500 dUSDC");
  const v0 = await N.view(keeper.publicKey(), vaultId, S.vault, "adapters");
  say(`Alice deposits 500 dUSDC: Upshift position ${v0[0].value}  (tx ${dep.hash})`);

  // 3. an admin transfer is proposed: firm, so the first poke exits
  const deadline = BigInt(Math.floor(Date.now() / 1000) + 86_400);
  const pa = await N.call(admin, up, U, "propose_admin", { admin: admin.publicKey(), new_admin: Keypair.random().publicKey(), deadline }, "Upshift admin proposes a new admin");
  const sig = await N.view(keeper.publicKey(), adapter, S.up, "read_signals");
  say(`Upshift admin proposes a new admin. Signals: ${sig.map((s: any) => `${s.rule} (severity ${s.severity})`).join(", ")}  (tx ${pa.hash})`);
  const p1 = await N.call(keeper, vaultId, S.vault, "poke", { caller: keeper.publicKey() }, "keeper poke 1 (exit)");
  const r0 = await N.view(keeper.publicKey(), vaultId, S.vault, "receipt", { id: 0 });
  say(`keeper poke at ledger ${p1.ledger}: exits ${p1.ret}; receipt #0 out ${r0.position_out}, bounty ${r0.bounty} held  (tx ${p1.hash})`);

  // 4. the proposal still stands a hold period later: the bounty is paid
  await N.waitLedgers(4);
  const kb = BigInt(await N.view(keeper.publicKey(), dUSDC, await N.specOf(dUSDC), "balance", { id: keeper.publicKey() }));
  const p2 = await N.call(keeper, vaultId, S.vault, "poke", { caller: keeper.publicKey() }, "keeper poke 2 (bounty settles)");
  const ka = BigInt(await N.view(keeper.publicKey(), dUSDC, await N.specOf(dUSDC), "balance", { id: keeper.publicKey() }));
  say(`the proposal still stands: the next poke pays the keeper ${ka - kb} dUSDC units  (tx ${p2.hash})`);
  const sh = BigInt(await N.view(alice.publicKey(), vaultId, S.vault, "shares", { user: alice.publicKey() }));
  const wd = await N.call(alice, vaultId, S.vault, "withdraw", { owner: alice.publicKey(), shares: sh }, "Alice withdraws everything");
  say(`Alice withdraws ${wd.ret} dUSDC units  (tx ${wd.hash})`);

  const record = {
    network: "testnet",
    created: new Date().toISOString(),
    upshift_wasm: Buffer.from(hu).toString("hex"),
    contracts: { upshift_vault: up, vault: vaultId, upshift_adapter: adapter },
    receipt_0: { rule: r0.signals.map((s: any) => s.rule), position_out: String(r0.position_out), bounty: String(r0.bounty) },
    key_transactions: { alice_deposit: dep.hash, propose_admin: pa.hash, poke_1_exit: p1.hash, bounty_paid: p2.hash, alice_withdraw: wd.hash },
    bounty_paid_units: String(ka - kb),
    alice_withdrew_units: String(wd.ret),
    transactions: N.log,
  };
  mkdirSync(join(ROOT, "demo", "out"), { recursive: true });
  writeFileSync(join(ROOT, "demo", "out", "upshift-latest.json"), JSON.stringify(record, (_k, v) => (typeof v === "bigint" ? String(v) : v), 2));
  console.log(`\n  Written: demo/out/upshift-latest.json (${N.log.length} transactions)`);
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
