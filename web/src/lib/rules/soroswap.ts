// The Soroswap adapter's screen(), recomputed from chain reads. Mirrors
// contracts/adapter-soroswap/src/lib.rs (screen). Its price and drain rules
// compare against a reading the adapter stores, so the page shows them only
// once an adapter holds the pair; the issuer-freeze rule needs no state.
import { Chain, asAddr, big } from "../chain.ts";
import { issuerFrozen, type Screen } from "./common.ts";

export interface PairReading {
  pair: string;
  tokens: [string, string];
  reserves: [bigint, bigint];
  frozen: number;
  wasm: string | null;
  screen: Screen;
}

export async function pairTokens(chain: Chain, pair: string): Promise<[string, string]> {
  const [t0, t1] = await Promise.all([chain.view<any>(pair, "token_0"), chain.view<any>(pair, "token_1")]);
  return [asAddr(t0), asAddr(t1)];
}

export async function pairReserves(chain: Chain, pair: string): Promise<[bigint, bigint]> {
  const r = await chain.view<any[]>(pair, "get_reserves");
  return [big(r[0]), big(r[1])];
}

export async function readPair(chain: Chain, pair: string, tokens?: [string, string]): Promise<PairReading> {
  const [tk, reserves, inst] = await Promise.all([
    tokens ? Promise.resolve(tokens) : pairTokens(chain, pair),
    pairReserves(chain, pair),
    chain.instance(pair).catch(() => ({ wasm: null })),
  ]);
  const frozen = await issuerFrozen(chain, tk, [pair]);
  const reasons: string[] = [];
  if (reserves[0] <= 0n || reserves[1] <= 0n) reasons.push("empty");
  if (frozen > 0) reasons.push("issuer_freeze");
  return { pair, tokens: tk, reserves, frozen, wasm: inst.wasm, screen: { pass: reasons.length === 0, reasons, warnings: [] } };
}
