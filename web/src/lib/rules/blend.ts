// The Blend adapter's screen() and its live readings, recomputed from chain
// reads. Mirrors contracts/adapter-blend/src/lib.rs; scripts/parity.ts checks
// the two agree against the testnet deployment.
import { Chain, addr, asAddr, big, sep40 } from "../chain.ts";

export const SCALAR_7 = 10_000_000n;

// Pool builds whose code has clawback(asset, from, amount) and
// force_withdrawal(user, asset) calls: BLNT V3, read from mainnet pools
// CACSQWCM... and CAUTPSQD... (same list as the Blend adapter's
// CLAWBACK_CODES). Blend v2.1 has neither.
export const CLAWBACK_CODES = ["0e4f8f45b94e6b0d017a496ac5620ad0e3f866533cf45acd2b070bedda1e7356"];
export const SCALAR_12 = 1_000_000_000_000n;
const BPS = 10_000n;

export interface BlendScreenParams {
  maxOracleAge: bigint; // seconds
  allow: string[]; // deep-market collateral, by asset contract
  exposureBps: number; // thin collateral share of borrowable liquidity
  backstopMinBps?: number; // backstop value as a share of the pool's debt; 0 or missing = off
  codeAllow?: string[]; // pinned pool builds (Wasm hashes, hex); empty or missing = off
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
  /** Backstop value in USDC (7 decimals) and the pool's debt in oracle units. */
  backstopValue: bigint | null;
  debt: bigint;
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
  const bd = backstop ? await chain.tryView<any>(backstop, "pool_data", [addr(pool)]) : undefined;
  if (bd) q4wBps = Number(big(bd.q4w_pct) / 1_000n);

  // (d) first-loss cover: the backstop's value against the pool's debt
  let debt = 0n;
  for (const r of rows) {
    if (r.price !== null) debt += div(r.borrowedFloor, r.price, 10n ** BigInt(r.decimals));
  }
  // Blend v2's pool_data is {tokens, token_spot_price, usdc, ...}; BLNT V3's
  // backstop returns {active_value, q4w_pct, tiers}. Read whichever is there,
  // as the adapter's read_backstop does.
  let backstopValue: bigint | null = null;
  if (bd) {
    if (bd.active_value !== undefined) backstopValue = big(bd.active_value);
    else if (bd.token_spot_price !== undefined && big(bd.token_spot_price) > 0n && bd.tokens !== undefined)
      backstopValue = div(big(bd.tokens), big(bd.token_spot_price), SCALAR_7);
    else if (bd.usdc !== undefined) backstopValue = big(bd.usdc) * 5n;
  }
  if (p.backstopMinBps && p.backstopMinBps > 0) {
    if (backstopValue === null) warnings.push("backstop_unread");
    else if (odec === undefined || odec > 30) reasons.push("oracle_no_decimals");
    else {
      const debt7 = div(debt, SCALAR_7, 10n ** BigInt(odec));
      if ((backstopValue ?? 0n) * BPS < debt7 * BigInt(p.backstopMinBps)) warnings.push("backstop_thin"); // a warning, not a refusal
    }
  }

  // (e) pinned code: only builds known not to be upgradeable
  if (p.codeAllow && p.codeAllow.length > 0 && !(inst.wasm && p.codeAllow.includes(inst.wasm))) {
    reasons.push("code_not_pinned");
  }
  // (f) code that can claw back or force out a deposit: a warning
  if (inst.wasm && CLAWBACK_CODES.includes(inst.wasm)) warnings.push("pool_clawback");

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
    backstopValue,
    debt,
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
