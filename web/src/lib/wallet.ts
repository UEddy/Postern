// Signing for the widget. Two kinds: the Freighter extension, or a burner
// testnet key created in this browser tab (never sent anywhere, testnet only).
import { Keypair, Networks, TransactionBuilder, rpc, scValToNative, type Transaction, type xdr } from "@stellar/stellar-sdk";
import * as freighter from "@stellar/freighter-api";
import type { Chain } from "./chain.ts";

export interface Signer {
  kind: "freighter" | "burner";
  address: string;
  sign(xdr: string): Promise<string>;
}

const PASSPHRASE = Networks.TESTNET;
const BURNER_KEY = "postern.burner.testnet";

export async function connectFreighter(): Promise<Signer> {
  const c = await freighter.isConnected();
  if (c.error || !c.isConnected) throw new Error("Freighter is not installed in this browser.");
  const a = await freighter.requestAccess();
  if (a.error || !a.address) throw new Error(a.error?.message ?? "Freighter did not share an address.");
  const n = await freighter.getNetworkDetails();
  if (n.networkPassphrase !== PASSPHRASE) throw new Error("Switch Freighter to Testnet, then connect again.");
  return {
    kind: "freighter",
    address: a.address,
    async sign(x: string) {
      const r = await freighter.signTransaction(x, { networkPassphrase: PASSPHRASE, address: a.address });
      if (r.error) throw new Error(r.error.message ?? "Signing was declined.");
      return r.signedTxXdr;
    },
  };
}

/** A burner key lives in sessionStorage for this tab only. Testnet only. */
export function burner(fresh = false): Signer {
  let secret = fresh ? null : sessionStorage.getItem(BURNER_KEY);
  if (!secret) {
    secret = Keypair.random().secret();
    sessionStorage.setItem(BURNER_KEY, secret);
  }
  const kp = Keypair.fromSecret(secret);
  return burnerFrom(kp);
}

export function burnerFrom(kp: Keypair): Signer {
  return {
    kind: "burner",
    address: kp.publicKey(),
    async sign(x: string) {
      const tx = TransactionBuilder.fromXDR(x, PASSPHRASE) as Transaction;
      tx.sign(kp);
      return tx.toXDR();
    },
  };
}

export function forgetBurner() {
  sessionStorage.removeItem(BURNER_KEY);
}

export async function friendbot(address: string) {
  const r = await fetch(`https://friendbot.stellar.org/?addr=${encodeURIComponent(address)}`);
  if (!r.ok && r.status !== 400) throw new Error(`Friendbot answered ${r.status}`);
}

export async function accountExists(chain: Chain, address: string) {
  try {
    await chain.server.getAccount(address);
    return true;
  } catch {
    return false;
  }
}

export interface Sent {
  hash: string;
  ret: any;
  ledger: number;
}

// Testnet's public RPC turns calls away for a moment when it is busy
// ("preflight queue full", 429, 503); those are tried again, other errors are not.
const BUSY = /\b(429|502|503|504)\b|ECONNRESET|ETIMEDOUT|socket hang up|queue full|-32004|Failed to fetch|NetworkError/i;

async function busyRetry<T>(f: () => Promise<T>, tries = 5): Promise<T> {
  for (let attempt = 0; ; attempt++) {
    try {
      return await f();
    } catch (e: any) {
      if (!BUSY.test(String(e?.message ?? e)) || attempt >= tries) throw e;
      await new Promise((r) => setTimeout(r, 600 * 2 ** attempt + Math.random() * 300));
    }
  }
}

/**
 * Prepare (simulate and attach auth and fees), sign, send, wait. A transaction
 * that fails on chain changes nothing but its fee, so it is prepared and sent
 * once more: on a busy testnet another call (a keeper's poke, say) can change
 * what this one reads between the simulation and the ledger, and the
 * resources the simulation set are then too small.
 */
export async function send(chain: Chain, signer: Signer, op: xdr.Operation, classic = false): Promise<Sent> {
  try {
    return await sendOnce(chain, signer, op, classic);
  } catch (e) {
    if (!(e instanceof FailedOnChain)) throw e;
    return await sendOnce(chain, signer, op, classic);
  }
}

class FailedOnChain extends Error {}

async function sendOnce(chain: Chain, signer: Signer, op: xdr.Operation, classic: boolean): Promise<Sent> {
  const account = await busyRetry(() => chain.server.getAccount(signer.address));
  let tx = new TransactionBuilder(account, { fee: "1000000", networkPassphrase: PASSPHRASE })
    .addOperation(op)
    .setTimeout(120)
    .build();
  if (!classic) {
    const raw = tx;
    tx = await busyRetry(() => chain.server.prepareTransaction(raw));
  }
  const signed = TransactionBuilder.fromXDR(await signer.sign(tx.toXDR()), PASSPHRASE) as Transaction;
  // the same signed transaction can be sent again safely: it has one hash
  let res = await busyRetry(() => chain.server.sendTransaction(signed));
  for (let i = 0; res.status === "TRY_AGAIN_LATER" && i < 5; i++) {
    await new Promise((r) => setTimeout(r, 1500 * (i + 1)));
    res = await busyRetry(() => chain.server.sendTransaction(signed));
  }
  if (res.status === "ERROR" || res.status === "TRY_AGAIN_LATER")
    throw new Error(`The network refused the transaction (${res.hash.slice(0, 8)}).`);
  for (let i = 0; i < 40; i++) {
    await new Promise((r) => setTimeout(r, 1500));
    const g = await busyRetry(() => chain.server.getTransaction(res.hash));
    if (g.status === rpc.Api.GetTransactionStatus.SUCCESS) {
      return { hash: res.hash, ret: g.returnValue ? scValToNative(g.returnValue) : undefined, ledger: g.ledger };
    }
    if (g.status === rpc.Api.GetTransactionStatus.FAILED) throw new FailedOnChain(`Transaction ${res.hash.slice(0, 8)} failed on chain.`);
  }
  throw new Error(`Transaction ${res.hash.slice(0, 8)} did not confirm in time.`);
}
