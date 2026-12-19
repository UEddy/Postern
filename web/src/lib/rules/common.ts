// Readings shared by the vault and pair rules.
import { Chain, addr } from "../chain.ts";

/**
 * How many (token, holder) pairs a token's issuer has frozen. Mirrors
 * postern_shared::issuer_freeze: a Stellar Asset Contract answers
 * authorized(holder); other tokens do not, and are skipped.
 */
export async function issuerFrozen(chain: Chain, tokens: string[], holders: string[]): Promise<number> {
  const reads = await Promise.all(
    tokens.flatMap((t) => holders.map((h) => chain.tryView<boolean>(t, "authorized", [addr(h)]))),
  );
  return reads.filter((r) => r === false).length;
}

export interface Screen {
  pass: boolean;
  reasons: string[];
  warnings: string[];
}
