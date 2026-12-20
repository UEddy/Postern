// Read-only Soroban access shared by the pages and the node scripts.
import {
  Account,
  Address,
  BASE_FEE,
  Contract,
  Networks,
  TransactionBuilder,
  nativeToScVal,
  rpc,
  scValToNative,
  xdr,
} from "@stellar/stellar-sdk";

export type Net = "mainnet" | "testnet";

export const NETWORKS: Record<Net, { rpc: string; passphrase: string; explorer: string }> = {
  mainnet: {
    rpc: "https://mainnet.sorobanrpc.com",
    passphrase: Networks.PUBLIC,
    explorer: "https://stellar.expert/explorer/public",
  },
  testnet: {
    rpc: "https://soroban-testnet.stellar.org",
    passphrase: Networks.TESTNET,
    explorer: "https://stellar.expert/explorer/testnet",
  },
};

// Simulation needs a source account but never signs or submits. This is
// Circle's USDC issuer on mainnet; any valid account id works.
const SIM_SOURCE = "GA5ZSEJYB37JRC5AVCIA5MOP4RHTM335X2KGX3IHOJAPP5RE34K4KZVN";

export class Chain {
  readonly net: Net;
  readonly server: rpc.Server;
  // Public RPCs rate limit; keep a few requests in flight and back off on 429.
  private inFlight = 0;
  private queue: (() => void)[] = [];
  private readonly maxInFlight: number;
  constructor(net: Net, url?: string, maxInFlight = 4) {
    this.net = net;
    this.server = new rpc.Server(url ?? NETWORKS[net].rpc);
    this.maxInFlight = maxInFlight;
  }

  private async limited<T>(f: () => Promise<T>): Promise<T> {
    if (this.inFlight >= this.maxInFlight) await new Promise<void>((r) => this.queue.push(r));
    this.inFlight++;
    try {
      for (let attempt = 0; ; attempt++) {
        try {
          return await f();
        } catch (e: any) {
          const msg = String(e?.message ?? e);
          const retry = /\b(429|502|503|504)\b|ECONNRESET|ETIMEDOUT|socket hang up|queue full|-32004/i.test(msg);
          if (!retry || attempt >= 5) throw e;
          await new Promise((r) => setTimeout(r, 400 * 2 ** attempt + Math.random() * 200));
        }
      }
    } finally {
      this.inFlight--;
      this.queue.shift()?.();
    }
  }

  /** Simulate a read-only call and return the decoded result. Throws on contract error. */
  async view<T = any>(contract: string, fn: string, args: xdr.ScVal[] = []): Promise<T> {
    const tx = new TransactionBuilder(new Account(SIM_SOURCE, "0"), {
      fee: BASE_FEE,
      networkPassphrase: NETWORKS[this.net].passphrase,
    })
      .addOperation(new Contract(contract).call(fn, ...args))
      .setTimeout(30)
      .build();
    const sim = await this.simulate(tx);
    if (rpc.Api.isSimulationError(sim)) throw new ChainError(contract, fn, sim.error);
    const ret = sim.result?.retval;
    return (ret ? scValToNative(ret) : undefined) as T;
  }

  simulate(tx: Parameters<rpc.Server["simulateTransaction"]>[0]) {
    return this.limited(() => this.server.simulateTransaction(tx));
  }

  /** Like view, but returns undefined when the contract call itself fails. Network errors still throw. */
  async tryView<T = any>(contract: string, fn: string, args: xdr.ScVal[] = []): Promise<T | undefined> {
    try {
      return await this.view<T>(contract, fn, args);
    } catch (e) {
      if (e instanceof ChainError) return undefined;
      throw e;
    }
  }

  /** A contract's instance: its Wasm hash and instance storage (decoded keys and values). */
  async instance(contract: string): Promise<{ wasm: string | null; storage: Map<string, any> }> {
    const key = xdr.LedgerKey.contractData(
      new xdr.LedgerKeyContractData({
        contract: new Address(contract).toScAddress(),
        key: xdr.ScVal.scvLedgerKeyContractInstance(),
        durability: xdr.ContractDataDurability.persistent,
      }),
    );
    const res = await this.limited(() => this.server.getLedgerEntries(key));
    if (!res.entries.length) throw new ChainError(contract, "instance", "not found");
    // stellar-sdk 17 exposes XDR fields as properties
    const inst = (res.entries[0].val as any).contractData.val.instance;
    const exe = inst.executable;
    const wasm = exe.type === "contractExecutableWasm" ? bytesHex(exe.wasmHash.value) : null;
    const storage = new Map<string, any>();
    for (const e of inst.storage ?? []) {
      let k: any;
      try {
        k = scValToNative(e.key);
      } catch {
        continue;
      }
      const name = Array.isArray(k) ? k.map(String).join(":") : String(k);
      try {
        storage.set(name, scValToNative(e.val));
      } catch {
        storage.set(name, undefined);
      }
    }
    return { wasm, storage };
  }

  async latestLedger(): Promise<{ sequence: number; closeTime?: number }> {
    const l = await this.limited(() => this.server.getLatestLedger());
    return { sequence: l.sequence };
  }
}

export class ChainError extends Error {
  readonly contract: string;
  readonly fn: string;
  readonly detail: string;
  constructor(contract: string, fn: string, detail: string) {
    super(`${fn} on ${short(contract)} failed: ${detail.split("\n")[0]}`);
    this.contract = contract;
    this.fn = fn;
    this.detail = detail;
  }
}

export const addr = (a: string) => nativeToScVal(a, { type: "address" });
export const u32 = (n: number) => nativeToScVal(n, { type: "u32" });
export const u128 = (n: bigint) => nativeToScVal(n, { type: "u128" });
export const i128 = (n: bigint) => nativeToScVal(n, { type: "i128" });
/** SEP-40 Asset::Stellar(address). */
export const sep40 = (a: string) => xdr.ScVal.scvVec([xdr.ScVal.scvSymbol("Stellar"), addr(a)]);

export const short = (a: string) => (a.length > 12 ? `${a.slice(0, 4)}…${a.slice(-4)}` : a);

function bytesHex(b: Uint8Array | Buffer): string {
  return Array.from(b as Uint8Array, (x) => x.toString(16).padStart(2, "0")).join("");
}

/** Decoded addresses come back as strings; anything else is passed through. */
export const asAddr = (v: any): string => (typeof v === "string" ? v : String(v));

export const big = (v: any): bigint => (typeof v === "bigint" ? v : BigInt(v ?? 0));
