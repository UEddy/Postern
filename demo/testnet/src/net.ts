// Small helpers over @stellar/stellar-sdk for the testnet demo: upload,
// deploy with constructor arguments, invoke, simulate. Secret keys stay in
// memory; only public addresses, contract IDs and tx hashes are written out.
import {
  Address,
  Asset,
  BASE_FEE,
  Keypair,
  Operation,
  StrKey,
  TransactionBuilder,
  contract,
  hash,
  nativeToScVal,
  rpc,
  scValToNative,
  xdr,
} from "@stellar/stellar-sdk/axios";
import { randomBytes } from "node:crypto";

export const RPC_URL = process.env.TESTNET_RPC_URL ?? "https://soroban-testnet.stellar.org";
export const FRIENDBOT = process.env.TESTNET_FRIENDBOT ?? "https://friendbot.stellar.org";
export const PASSPHRASE = "Test SDF Network ; September 2015";
export const server = new rpc.Server(RPC_URL);

export type Tx = { hash: string; ret: any; ledger: number };
export const log: { step: string; hash: string }[] = [];

export async function fund(kp: Keypair): Promise<void> {
  // RPC's friendbot helper (uses the same HTTP client as the rest of the SDK)
  await server.requestAirdrop(kp.publicKey(), process.env.TESTNET_FRIENDBOT ? FRIENDBOT : undefined);
}

async function submit(kp: Keypair, op: xdr.Operation, step: string): Promise<Tx> {
  for (let attempt = 0; attempt < 3; attempt++) {
    const acct = await server.getAccount(kp.publicKey());
    let tx = new TransactionBuilder(acct, { fee: BASE_FEE, networkPassphrase: PASSPHRASE })
      .addOperation(op)
      .setTimeout(60)
      .build();
    tx = await server.prepareTransaction(tx);
    tx.sign(kp);
    const sent = await server.sendTransaction(tx);
    if (sent.status === "TRY_AGAIN_LATER") {
      await sleep(2000);
      continue;
    }
    if (sent.status === "ERROR") throw new Error(`${step}: send error ${JSON.stringify(sent.errorResult)}`);
    const got = await server.pollTransaction(sent.hash, { attempts: 30 });
    if (got.status === "FAILED" && attempt < 2) {
      // A footprint from simulation can go stale if state moved between
      // prepare and apply; prepare again once.
      console.log(`  (${step}: failed on chain, ${sent.hash}; preparing again)`);
      await sleep(3000);
      continue;
    }
    if (got.status !== "SUCCESS") throw new Error(`${step}: ${got.status} ${sent.hash}`);
    const ret = (got as any).returnValue ? scValToNative((got as any).returnValue) : undefined;
    log.push({ step, hash: sent.hash });
    return { hash: sent.hash, ret, ledger: (got as any).ledger };
  }
  throw new Error(`${step}: network busy`);
}

/** Classic operations (trustlines, payments) in one transaction. */
export async function classic(kp: Keypair, ops: xdr.Operation[], step: string): Promise<string> {
  const acct = await server.getAccount(kp.publicKey());
  const b = new TransactionBuilder(acct, { fee: BASE_FEE, networkPassphrase: PASSPHRASE }).setTimeout(60);
  ops.forEach((o) => b.addOperation(o));
  const tx = b.build();
  tx.sign(kp);
  const sent = await server.sendTransaction(tx);
  if (sent.status === "ERROR") throw new Error(`${step}: ${JSON.stringify(sent.errorResult)}`);
  const got = await server.pollTransaction(sent.hash, { attempts: 30 });
  if (got.status !== "SUCCESS") throw new Error(`${step}: ${got.status}`);
  log.push({ step, hash: sent.hash });
  return sent.hash;
}

export async function upload(kp: Keypair, wasm: Buffer, step: string): Promise<Buffer> {
  await submit(kp, Operation.uploadContractWasm({ wasm }), step);
  return hash(wasm);
}

/** The contract ID a deploy by `deployer` with `salt` will get. */
export function contractIdFor(deployer: string, salt: Buffer): string {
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

export function salt(): Buffer {
  return randomBytes(32);
}

export async function deploy(
  kp: Keypair,
  wasmHash: Buffer,
  spec: contract.Spec | null,
  args: object | null,
  step: string,
  s: Buffer = salt(),
): Promise<string> {
  const constructorArgs = spec && args ? spec.funcArgsToScVals("__constructor", args) : [];
  await submit(
    kp,
    Operation.createCustomContract({ address: Address.fromString(kp.publicKey()), wasmHash, salt: s, constructorArgs }),
    step,
  );
  return contractIdFor(kp.publicKey(), s);
}

export async function deploySac(kp: Keypair, asset: Asset, step: string): Promise<string> {
  try {
    await submit(kp, Operation.createStellarAssetContract({ asset }), step);
  } catch (e) {
    // already deployed (native XLM on testnet): fine
  }
  return asset.contractId(PASSPHRASE);
}

/** Invoke a contract function, signed by `kp`. Arguments are encoded from the contract's spec. */
export async function call(kp: Keypair, id: string, spec: contract.Spec, fn: string, args: object, step: string): Promise<Tx> {
  const op = Operation.invokeContractFunction({ contract: id, function: fn, args: spec.funcArgsToScVals(fn, args) });
  const r = await submit(kp, op, step);
  return { ...r, ret: r.ret };
}

/** Invoke with raw ScVal arguments (used for Stellar Asset Contracts). */
export async function callRaw(kp: Keypair, id: string, fn: string, args: xdr.ScVal[], step: string): Promise<Tx> {
  return submit(kp, Operation.invokeContractFunction({ contract: id, function: fn, args }), step);
}

/** Read-only call through simulation. */
export async function view(src: string, id: string, spec: contract.Spec, fn: string, args: object = {}): Promise<any> {
  const acct = await server.getAccount(src);
  const tx = new TransactionBuilder(acct, { fee: BASE_FEE, networkPassphrase: PASSPHRASE })
    .addOperation(Operation.invokeContractFunction({ contract: id, function: fn, args: spec.funcArgsToScVals(fn, args) }))
    .setTimeout(60)
    .build();
  const sim = await server.simulateTransaction(tx);
  if (rpc.Api.isSimulationError(sim)) throw new Error(`${fn}: ${sim.error}`);
  return scValToNative((sim as any).result.retval);
}

export const addr = (a: string) => nativeToScVal(a, { type: "address" });
export const i128 = (n: bigint) => nativeToScVal(n, { type: "i128" });
export const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

export async function waitLedgers(n: number): Promise<number> {
  const start = (await server.getLatestLedger()).sequence;
  for (;;) {
    const now = (await server.getLatestLedger()).sequence;
    if (now >= start + n) return now;
    await sleep(2500);
  }
}

/** Deploy with constructor arguments already encoded. */
export async function deployRaw(kp: Keypair, wasmHash: Buffer, constructorArgs: xdr.ScVal[], step: string, s: Buffer = salt()): Promise<string> {
  await submit(kp, Operation.createCustomContract({ address: Address.fromString(kp.publicKey()), wasmHash, salt: s, constructorArgs }), step);
  return contractIdFor(kp.publicKey(), s);
}

/** A deployed contract's interface, read from its Wasm on chain. */
export async function specOf(id: string): Promise<contract.Spec> {
  const c = await contract.Client.from({ contractId: id, networkPassphrase: PASSPHRASE, rpcUrl: RPC_URL });
  return c.spec;
}
export const u128 = (n: bigint) => nativeToScVal(n, { type: "u128" });
