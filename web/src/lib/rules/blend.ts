// The Blend adapter's screen() and its live readings, recomputed from chain
// reads. Mirrors contracts/adapter-blend/src/lib.rs; scripts/parity.ts checks
// the two agree against the testnet deployment.
import { Chain, addr, asAddr, big, sep40 } from "../chain.ts";

export const SCALAR_7 = 10_000_000n;
export const SCALAR_12 = 1_000_000_000_000n;
const BPS = 10_000n;

export interface BlendScreenParams {
  maxOracleAge: bigint; // seconds
  allow: string[]; // deep-market collateral, by asset contract
  exposureBps: number; // thin collateral share of borrowable liquidity
}

export interface ReserveRow {
  asset: string;
  decimals: number;
  cFactor: number; // SCALAR_7
  lFactor: number; // SCALAR_7
  supplied: bigint; // underlying units
  borrowed: bigint; // rounded up, as read_signals does for utilization
  borrowedFloor: bigint; // rounded down, as screen() does
  utilBps: number | null;
  price: bigint | null; // oracle units
  collateralValue: bigint; // oracle units, after c_factor
  allowed: boolean;
}

export interface BlendReading {
  pool: string;
  name: string | null;
  wasm: string | null;
  status: number;
  oracle: string;
  oracleDecimals: number | null;
  oracleMaxAge: bigint | null;
  oracleSources: number | null;
  backstop: string | null;
  q4wBps: number | null;
  reserves: ReserveRow[];
  borrowable: bigint;
  screen: { pass: boolean; reasons: string[]; warnings: string[] };
  readAt: number; // ledger
}

const div = (a: bigint, b: bigint, c: bigint) => (a * b) / c; // floor for non-negative

export async function readBlend(chain: Chain, pool: string, p: BlendScreenParams): Promise<BlendReading> {
  const [inst, cfg, list, ledger] = await Promise.all([
    chain.instance(pool),
    chain.view<any>(pool, "get_config"),
    chain.view<any[]>(pool, "get_reserve_list"),
    chain.latestLedger(),
  ]);
  const oracle = asAddr(cfg.oracle);
  const status = Number(cfg.status);
  const backstop = inst.storage.has("Backstop") ? asAddr(inst.storage.get("Backstop")) : null;
  const name = inst.storage.has("Name") ? String(inst.storage.get("Name")) : null;

  const reasons: string[] = [];
  const warnings: string[] = [];

  // (c) the pool must be Active
  if (status > 1) reasons.push("not_active");

  // (a) the oracle must enforce a max age
  const [age, srcs, odec] = await Promise.all([
    chain.tryView<bigint>(oracle, "max_age"),
    chain.tryView<any[]>(oracle, "oracles"),
    chain.tryView<number>(oracle, "decimals"),
  ]);
  if (age === undefined) reasons.push("oracle_no_max_age");
  else if (!(big(age) > 0n && big(age) <= p.maxOracleAge)) reasons.push("oracle_age_too_long");
  if (srcs && srcs.length === 1) warnings.push("single_oracle_source");

  // (b) measured collateral exposure of thin assets
  const assets = list.map(asAddr);
  const rows = await Promise.all(
    assets.map(async (a): Promise<ReserveRow> => {
      const [r, pd] = await Promise.all([
        chain.view<any>(pool, "get_reserve", [addr(a)]),
        chain.tryView<any>(oracle, "lastprice", [sep40(a)]),
      ]);
      const supplied = div(big(r.data.b_supply), big(r.data.b_rate), SCALAR_12);
      // ceil for liabilities, as the adapter does
      const dRaw = big(r.data.d_supply) * big(r.data.d_rate);
      const borrowedFloor = dRaw / SCALAR_12;
      const borrowed = borrowedFloor + (dRaw % SCALAR_12 > 0n ? 1n : 0n);
      const decimals = Number(r.config.decimals);
      const price = pd ? big(pd.price) : null;
      const unit = 10n ** BigInt(decimals);
      const cFactor = Number(r.config.c_factor);
      const collateralValue =
        price !== null && cFactor > 0 ? div(div(supplied, price, unit), BigInt(cFactor), SCALAR_7) : 0n;
      return {
        asset: a,
        decimals,
        cFactor,
        lFactor: Number(r.config.l_factor),
        supplied,
        borrowed,
        borrowedFloor,
        utilBps: supplied > 0n ? Number((borrowed * BPS) / supplied) : null,
        price,
        collateralValue,
        allowed: p.allow.includes(a),
      };
    }),
  );
  let borrowable = 0n;
  let priced = true;
  for (const r of rows) {
    if (r.price === null) {
      if (r.cFactor > 0) priced = false;
      continue;
    }
    if (r.lFactor > 0 && r.supplied > r.borrowedFloor) {
      borrowable += div(r.supplied - r.borrowedFloor, r.price, 10n ** BigInt(r.decimals));
    }
  }
  if (!priced) reasons.push("collateral_unpriced");
  const thin = rows.some(
    (r) => r.cFactor > 0 && r.price !== null && !r.allowed && r.collateralValue * BPS > borrowable * BigInt(p.exposureBps),
  );
  if (thin) reasons.push("thin_collateral");

  // q4w, read the way the adapter reads it (pool_data.q4w_pct is SCALAR_7)
  let q4wBps: number | null = null;
  if (backstop) {
    const bd = await chain.tryView<any>(backstop, "pool_data", [addr(pool)]);
    if (bd) q4wBps = Number(big(bd.q4w_pct) / 1_000n);
  }

  return {
    pool,
    name,
    wasm: inst.wasm,
    status,
    oracle,
    oracleDecimals: odec ?? null,
    oracleMaxAge: age === undefined ? null : big(age),
    oracleSources: srcs ? srcs.length : null,
    backstop,
    q4wBps,
    reserves: rows,
    borrowable,
    screen: { pass: reasons.length === 0, reasons, warnings },
    readAt: ledger.sequence,
  };
}

// From blend-contracts-v2 pool/src/pool/status.rs
export const BLEND_STATUS: Record<number, string> = {
  0: "Active (admin)",
  1: "Active",
  2: "On ice (admin)",
  3: "On ice",
  4: "Frozen (admin)",
  5: "Frozen",
  6: "Setup",
};
