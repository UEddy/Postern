// The testnet drill: a Postern vault over two Blend pools, one of them priced
// by a drill oracle that anyone may post to (see demo/testnet/src/drill.ts).
import { Contract } from "@stellar/stellar-sdk";
import { Chain, addr, big, i128, sep40, u32 } from "./chain.ts";
import { readVault, type VaultState } from "./vault.ts";
import { send, type Sent, type Signer } from "./wallet.ts";

export interface DrillDeployment {
  network: "testnet";
  created: string;
  contracts: {
    vault: string;
    adapter_target: string;
    adapter_steady: string;
    pool_target: string;
    pool_steady: string;
    oracle_drill: string;
    oracle_calm: string;
    dUSDC: string;
    xlm: string;
  };
  prices: { xlm: string; dUSDC: string; poison_multiple: number };
  key_transactions: Record<string, string>;
}

// The deployment exists once `npm run drill` (in demo/testnet) has run and
// its record is committed; until then the page says so.
const found = import.meta.glob<{ default: DrillDeployment }>("../../../deployments/drill-testnet.json", { eager: true });
export const DRILL: DrillDeployment | null = Object.values(found)[0]?.default ?? null;

/** Price deviation at which the drill's Blend adapters exit on the first read. */
export const FIRM_BPS = 5_000;

export interface DrillState {
  vault: VaultState;
  /** XLM on the drill oracle; null while the round is older than its max age. */
  price: bigint | null;
  /** Postern's rate limited reference for XLM on Target. */
  reference: bigint;
  /** |price - reference| / reference, in bps; null while the price is stale. */
  deviationBps: number | null;
}

export async function readDrill(chain: Chain, d: DrillDeployment): Promise<DrillState> {
  const c = d.contracts;
  const [vault, p, ref] = await Promise.all([
    readVault(chain, c.vault),
    chain.tryView<{ price: bigint } | null>(c.oracle_drill, "lastprice", [sep40(c.xlm)]),
    chain.view<{ price: bigint } | null>(c.adapter_target, "reference", [addr(c.xlm)]),
  ]);
  const price = p ? big(p.price) : null;
  const reference = ref ? big(ref.price) : big(d.prices.xlm);
  const deviationBps =
    price === null || reference === 0n ? null : Number(((price > reference ? price - reference : reference - price) * 10_000n) / reference);
  return { vault, price, reference, deviationBps };
}

const call = (c: string, fn: string, ...args: any[]) => new Contract(c).call(fn, ...args);

/**
 * The demo oracles' rounds go stale after 15 minutes, and a stale price is a
 * danger sign of its own. Before a step that reads prices, re-publish the
 * last rounds at the current time (same prices). Anyone may.
 */
export async function restampStale(chain: Chain, d: DrillDeployment, s: Signer, step: (t: string) => void) {
  const c = d.contracts;
  const rounds: [string, string][] = [
    [c.oracle_drill, c.dUSDC],
    [c.oracle_drill, c.xlm],
    [c.oracle_calm, c.dUSDC],
    [c.oracle_calm, c.xlm],
  ];
  for (const [o, a] of rounds) {
    if ((await chain.tryView(o, "lastprice", [sep40(a)])) != null) continue;
    step("Restamping a demo price round");
    await send(chain, s, call(o, "restamp", addr(a)));
  }
}

export const postXlm = (chain: Chain, d: DrillDeployment, s: Signer, price: bigint): Promise<Sent> =>
  send(chain, s, call(d.contracts.oracle_drill, "set_price", addr(d.contracts.xlm), i128(price)));
export const pokeDrill = (chain: Chain, d: DrillDeployment, s: Signer): Promise<Sent> =>
  send(chain, s, call(d.contracts.vault, "poke", addr(s.address)));
export const reopenTarget = (chain: Chain, d: DrillDeployment, s: Signer): Promise<Sent> =>
  send(chain, s, call(d.contracts.vault, "reopen", u32(0)));
