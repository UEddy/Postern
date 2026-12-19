// The Aquarius adapter's screen(), recomputed from chain reads. Mirrors
// contracts/adapter-aquarius/src/lib.rs (screen and drift).
import { Chain, big, u32, u128 } from "../chain.ts";

const BPS = 10_000n;

export interface AquaReading {
  pool: string;
  kind: string; // constant_product, stable or concentrated
  covered: boolean; // the adapter covers standard and stable pools
  tokens: string[];
  reserves: bigint[];
  killedSwap: boolean | null;
  killedDeposit: boolean | null;
  pegged: boolean;
  driftBps: number | null; // pool's own quote of one unit against 1:1
  wasm: string | null;
  screen: { pass: boolean; reasons: string[]; warnings: string[] };
}

export function devBps(a: bigint, reference: bigint): bigint {
  if (reference <= 0n) return BigInt(Number.MAX_SAFE_INTEGER);
  const d = a > reference ? a - reference : reference - a;
  return (d * BPS) / reference;
}

export async function readAquaPool(
  chain: Chain,
  pool: string,
  tokens: string[],
  decimals: Record<string, number>,
  driftLimitBps: number,
): Promise<AquaReading> {
  const [kind, inst] = await Promise.all([
    chain.view<string>(pool, "pool_type"),
    chain.instance(pool).catch(() => ({ wasm: null })),
  ]);
  const covered = kind === "constant_product" || kind === "stable";
  const [reserves, ks, kd] = await Promise.all([
    chain.view<any[]>(pool, "get_reserves"),
    chain.tryView<boolean>(pool, "get_is_killed_swap"),
    chain.tryView<boolean>(pool, "get_is_killed_deposit"),
  ]);
  const res = reserves.map(big);
  const pegged = kind === "stable";
  let driftBps: number | null = null;
  if (pegged && tokens.length === 2) {
    const u0 = 10n ** BigInt(decimals[tokens[0]] ?? 7);
    const u1 = 10n ** BigInt(decimals[tokens[1]] ?? 7);
    const out = await chain.tryView<bigint>(pool, "estimate_swap", [u32(0), u32(1), u128(u0)]);
    if (out !== undefined) driftBps = Number(devBps(big(out), u1));
  }
  const reasons: string[] = [];
  if (ks || kd) reasons.push("killed");
  if (res.length < 2 || res[0] === 0n || res[1] === 0n) reasons.push("empty");
  if (pegged && driftBps !== null && driftBps >= driftLimitBps) reasons.push("off_peg");
  return {
    pool,
    kind,
    covered,
    tokens,
    reserves: res,
    killedSwap: ks ?? null,
    killedDeposit: kd ?? null,
    pegged,
    driftBps,
    wasm: inst.wasm,
    screen: { pass: reasons.length === 0, reasons, warnings: [] },
  };
}
