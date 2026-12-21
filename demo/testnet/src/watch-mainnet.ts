// `npm run watch-mainnet`: the lean watch-only Postern on Stellar MAINNET.
// It puts Postern's adapters on real pools and holds no deposits: each
// adapter reads its protocol's rules, and anyone can read `read_signals` and
// `screen` by simulation, for free.
//
//   * Blend: Fixed v2.1 (USDC reserve), with the Conservative tier's rules;
//   * DeFindex: the Meru, Meru Earn USDC and Vaquita USDC vaults, three of
//     the largest single-asset USDC vaults, each with the pool behind every
//     strategy read from the strategy's own storage. At ledger 66,110,489
//     only Meru Earn USDC passes the screen: the Meru and Vaquita vaults keep
//     their money in Blend's Fixed V2 pool, on ice, so their adapters start
//     with `strategy_pool` firing, which is what watching them is for;
//   * Upshift: Gami Labs earnUSDC.
//
// The adapters' owner is the deploying account. Nothing here can move
// anyone's money: an adapter only moves funds it holds, and these hold none.
//
// Without --send it only prices the run: it simulates each Wasm upload on
// mainnet and prints the fees, and sends nothing. With --send it uploads the
// Wasm that mainnet does not have yet, deploys the adapters, reads each one
// back and writes deployments/mainnet-watch.json. --update calls `update` on
// the recorded adapters (moves their rate limited references; run it hourly).
//
//   MAINNET_SECRET=S... npm run watch-mainnet            # price it, send nothing
//   MAINNET_SECRET=S... npm run watch-mainnet -- --send  # deploy (about 100 XLM)
//   MAINNET_SECRET=S... npm run watch-mainnet -- --update
//
// The secret is read from the environment and never written anywhere.
// MAINNET_RPC_URL overrides the RPC (default https://mainnet.sorobanrpc.com).
import {
  Address,
  BASE_FEE,
  Keypair,
  Networks,
  Operation,
  StrKey,
  TransactionBuilder,
  contract,
  hash,
  rpc,
  scValToNative,
  xdr,
} from "@stellar/stellar-sdk/axios";
import { randomBytes } from "node:crypto";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "..");
const OUT = join(ROOT, "deployments", "mainnet-watch.json");
const RPC_URL = process.env.MAINNET_RPC_URL ?? "https://mainnet.sorobanrpc.com";
const PASSPHRASE = Networks.PUBLIC;
const server = new rpc.Server(RPC_URL);

// Mainnet contracts, as the Pools page snapshot read them (web/public/mainnet-snapshot.json).
const M = {
  USDC: "CCW67TSZV3SSS2HXMBQ5JFGCKJNXKZM7UQUWUZPUTHXSTZLEO7SJMI75",
  EURC: "CDTKPWPLOURQA2SGTKTUQOWRCBZEORB4BWBOMJ3D3ZTQQSGE5F6JBQLV",
  XLM: "CAS3J7GYLGXMF6TDJBBYYSE3HQ6BBSMLNUQ34T6TZMYMW2EVH34XOWMA",
  FIXED_V2_1: "CBAKAZUEJBAFA2DCGBRS2WKJT3FNIMJBHTFL76AY7XMAVEINQNNIQWAO",
  FIXED_V2_1_BACKSTOP: "CCS4AZ5ORM6VLLPJTJUFRNXWBMHOO3L5WHHRPL2ZMILE35ZDMQFHOQMJ",
  BLEND_POOL_BUILD: "a41fc53d6753b6c04eb15b021c55052366a4c8e0e21bc72700f461264ec1350e",
  DFX_MERU: "CCA2ZJP5BVRXYTQH4FAGHCAUMRYCXVC4CRYC2NXHWMR7TIVX36U7F5HR",
  DFX_MERU_EARN: "CB2THYH3SMWJQJUIDTZ6IJU5GJHIIBVBI4SI5NCNBG6BPQJL6UJSWGKE",
  DFX_VAQUITA: "CB2U6PWS225PXWOAYGFIAWXYJBQHBWBQHEPC6NU2M257DKBRLBGMUPUZ",
  UPSHIFT_EARNUSDC: "CCL3WITWFFXIHV2I52ECV5DPIEOFSTU3PBPR53ILPLF2IP5KHECXRUTY",
};

const wasmPath = (n: string) => join(ROOT, "target", "wasm32v1-none", "release", `${n}.wasm`);
const W = {
  blend: readFileSync(wasmPath("postern_adapter_blend")),
  defindex: readFileSync(wasmPath("postern_adapter_defindex")),
  upshift: readFileSync(wasmPath("postern_adapter_upshift")),
};
const S = Object.fromEntries(Object.entries(W).map(([k, v]) => [k, contract.Spec.fromWasm(v)])) as Record<keyof typeof W, contract.Spec>;

// The Conservative tier, as the testnet runs and the Pools page use it.
const blendParams = {
  q4w_slow_bps: 1_000, q4w_full_bps: 2_500, util_slow_bps: 9_000, price_full_bps: 1_500, ref_interval: 3_600n,
  ref_max_move_bps: 200, watch: [M.XLM, M.EURC], max_oracle_age: 900n, allow: [M.XLM, M.USDC, M.EURC], exposure_bps: 500,
  price_firm_bps: 5_000, cover_bps: 2_000, cover_slow_bps: 3_500, cover_full_bps: 6_000,
  drain_slow_bps: 1_500, drain_full_bps: 3_000, backstop_min_bps: 500, code_allow: [Buffer.from(M.BLEND_POOL_BUILD, "hex")],
};
const dfxParams = { pps_drop_bps: 200, idle_min_bps: 0, slippage_bps: 50 };
// The look-through list for each DeFindex vault: strategy to the Blend-interface
// pool it supplies, read from each strategy's own `Config` just before deploying.
const POOLS: Record<string, Map<string, string>> = {};
const upshiftParams = { pps_drop_bps: 200, idle_cover_bps: 5_000, allow_upgrade: true };

type Plan = { name: string; wasm: keyof typeof W; target: string; args: (owner: string) => object };
const dfx = (vault: string) => (owner: string) => ({ owner, vault, params: { ...dfxParams, pools: POOLS[vault] ?? new Map() } });
const PLAN: Plan[] = [
  { name: "Blend Fixed v2.1", wasm: "blend", target: M.FIXED_V2_1, args: (owner) => ({ owner, pool: M.FIXED_V2_1, asset: M.USDC, backstop: M.FIXED_V2_1_BACKSTOP, params: blendParams }) },
  { name: "DeFindex Meru", wasm: "defindex", target: M.DFX_MERU, args: dfx(M.DFX_MERU) },
  { name: "DeFindex Meru Earn USDC", wasm: "defindex", target: M.DFX_MERU_EARN, args: dfx(M.DFX_MERU_EARN) },
  { name: "DeFindex Vaquita USDC", wasm: "defindex", target: M.DFX_VAQUITA, args: dfx(M.DFX_VAQUITA) },
  { name: "Upshift earnUSDC", wasm: "upshift", target: M.UPSHIFT_EARNUSDC, args: (owner) => ({ owner, vault: M.UPSHIFT_EARNUSDC, params: upshiftParams }) },
];

const xlm = (stroops: bigint | number | string) => (Number(stroops) / 1e7).toFixed(2);

function key(): Keypair {
  const s = process.env.MAINNET_SECRET;
  if (!s) throw new Error("Set MAINNET_SECRET to the secret key of a funded mainnet account (used to sign, never stored).");
  return Keypair.fromSecret(s);
}

async function build(kp: Keypair, op: xdr.Operation) {
  const acct = await server.getAccount(kp.publicKey());
  return new TransactionBuilder(acct, { fee: BASE_FEE, networkPassphrase: PASSPHRASE }).addOperation(op).setTimeout(120).build();
}

async function onChain(wasmHash: Buffer): Promise<boolean> {
  const k = xdr.LedgerKey.contractCode(new xdr.LedgerKeyContractCode({ hash: wasmHash }));
  return (await server.getLedgerEntries(k)).entries.length > 0;
}

async function submit(kp: Keypair, op: xdr.Operation, step: string) {
  let tx = await build(kp, op);
  tx = await server.prepareTransaction(tx);
  tx.sign(kp);
  const sent = await server.sendTransaction(tx);
  if (sent.status === "ERROR") throw new Error(`${step}: ${JSON.stringify(sent.errorResult)}`);
  const got = await server.pollTransaction(sent.hash, { attempts: 30 });
  if (got.status !== "SUCCESS") throw new Error(`${step}: ${got.status} ${sent.hash}`);
  console.log(`  ${step}: ${sent.hash} (fee ${xlm(tx.fee)} XLM at most)`);
  return { hash: sent.hash, ret: (got as any).returnValue ? scValToNative((got as any).returnValue) : undefined };
}

async function view(src: string, id: string, spec: contract.Spec, fn: string) {
  const acct = await server.getAccount(src);
  const tx = new TransactionBuilder(acct, { fee: BASE_FEE, networkPassphrase: PASSPHRASE })
    .addOperation(Operation.invokeContractFunction({ contract: id, function: fn, args: [] }))
    .setTimeout(60)
    .build();
  const sim = await server.simulateTransaction(tx);
  if (rpc.Api.isSimulationError(sim)) throw new Error(`${fn}: ${sim.error}`);
  return scValToNative((sim as any).result.retval);
}

/** Each strategy of a DeFindex vault that keeps a `pool` in its own `Config`, sorted as Soroban orders a map's keys. */
async function lookThrough(src: string, vault: string): Promise<Map<string, string>> {
  const sets = (await view(src, vault, S.defindex, "get_assets")) as any[];
  const found: [string, string][] = [];
  for (const st of sets.flatMap((a) => a.strategies)) {
    const id = String(st.address);
    const e = await server.getContractData(id, xdr.ScVal.scvLedgerKeyContractInstance(), rpc.Durability.Persistent);
    // stellar-sdk 17 exposes XDR fields as properties
    const inst = (e.val as any).contractData.val.instance;
    for (const kv of inst.storage ?? []) {
      const k = scValToNative(kv.key);
      if ((Array.isArray(k) ? k[0] : k) !== "Config") continue;
      const pool = scValToNative(kv.val)?.pool;
      if (pool) found.push([id, String(pool)]);
    }
  }
  const raw = (c: string) => Buffer.from(StrKey.decodeContract(c)).toString("hex");
  found.sort((a, b) => (raw(a[0]) < raw(b[0]) ? -1 : 1));
  return new Map(found);
}

async function price(kp: Keypair) {
  console.log("Pricing the watch-only deployment on mainnet (nothing is sent)\n");
  let total = 0n;
  for (const [k, w] of Object.entries(W)) {
    const h = hash(w);
    if (await onChain(h)) {
      console.log(`  ${k} adapter Wasm: already on mainnet`);
      continue;
    }
    const sim = await server.simulateTransaction(await build(kp, Operation.uploadContractWasm({ wasm: w })));
    if (rpc.Api.isSimulationError(sim)) throw new Error(`upload ${k}: ${sim.error}`);
    const fee = BigInt(sim.minResourceFee);
    total += fee;
    console.log(`  ${k} adapter Wasm (${(w.length / 1024).toFixed(1)} KB): ${xlm(fee)} XLM`);
  }
  console.log(`\n  Uploads: about ${xlm(total)} XLM. Five adapter instances add about 7 XLM of rent (1.1 to 1.6 KB each).`);
  console.log("  Run again with --send to deploy.");
}

async function send(kp: Keypair) {
  if (existsSync(OUT)) throw new Error("deployments/mainnet-watch.json exists: this deployment was made already. Use --update.");
  console.log(`Deploying the watch-only Postern on mainnet from ${kp.publicKey()}\n`);
  const hashes: Record<string, string> = {};
  for (const [k, w] of Object.entries(W)) {
    const h = hash(w);
    hashes[k] = h.toString("hex");
    if (!(await onChain(h))) await submit(kp, Operation.uploadContractWasm({ wasm: w }), `upload ${k} adapter`);
  }
  for (const p of PLAN) if (p.wasm === "defindex") POOLS[p.target] = await lookThrough(kp.publicKey(), p.target);
  const adapters = [];
  for (const p of PLAN) {
    const salt = randomBytes(32);
    const constructorArgs = S[p.wasm].funcArgsToScVals("__constructor", p.args(kp.publicKey()));
    const r = await submit(
      kp,
      Operation.createCustomContract({ address: Address.fromString(kp.publicKey()), wasmHash: hash(W[p.wasm]), salt, constructorArgs }),
      `deploy adapter on ${p.name}`,
    );
    const id = contractIdFor(kp.publicKey(), salt);
    const screen = await view(kp.publicKey(), id, S[p.wasm], "screen");
    const signals = await view(kp.publicKey(), id, S[p.wasm], "read_signals");
    console.log(`    ${id}: screen ${screen.pass ? "passes" : `fails (${screen.reasons.join(", ")})`}; rules firing: ${signals.length ? signals.map((s: any) => s.rule).join(", ") : "none"}`);
    adapters.push({ name: p.name, kind: p.wasm, target: p.target, adapter: id, deploy_tx: r.hash });
  }
  const out = { network: "mainnet", created: new Date().toISOString(), owner: kp.publicKey(), wasm_hashes: hashes, adapters };
  writeFileSync(OUT, JSON.stringify(out, null, 2) + "\n");
  console.log("\n  Written: deployments/mainnet-watch.json. Commit it; then run --update hourly.");
}

async function update(kp: Keypair) {
  const rec = JSON.parse(readFileSync(OUT, "utf8"));
  for (const a of rec.adapters) {
    await submit(kp, Operation.invokeContractFunction({ contract: a.adapter, function: "update", args: [] }), `update ${a.name}`);
  }
}

function contractIdFor(deployer: string, salt: Buffer): string {
  const preimage = xdr.HashIdPreimage.envelopeTypeContractId(
    new xdr.HashIdPreimageContractId({
      networkId: hash(Buffer.from(PASSPHRASE)),
      contractIdPreimage: xdr.ContractIdPreimage.contractIdPreimageFromAddress(
        new xdr.ContractIdPreimageFromAddress({ address: Address.fromString(deployer).toScAddress(), salt }),
      ),
    }),
  );
  return StrKey.encodeContract(hash(preimage.toXDR()));
}

const args = process.argv.slice(2);
const kp = key();
(args.includes("--send") ? send(kp) : args.includes("--update") ? update(kp) : price(kp)).catch((e) => {
  console.error(e);
  process.exit(1);
});
