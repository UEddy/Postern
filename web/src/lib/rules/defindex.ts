// The DeFindex adapter's screen(), recomputed from chain reads. Mirrors
// contracts/adapter-defindex/src/lib.rs (screen), plus the issuer-freeze
// signal, which needs no stored state.
//
// Look-through: the adapter is given, at deploy, the Blend-interface pool each
// strategy supplies. The page finds the same pools by reading each strategy's
// own `Config` (DeFindex's Blend and Precept strategies keep `pool` there), or
// takes an adapter's list when one is given, as the parity check does.
import { Chain, asAddr, big } from "../chain.ts";
import { issuerFrozen, type Screen } from "./common.ts";

export interface DfxAsset {
  asset: string;
  total: bigint;
  idle: bigint;
  strategies: { address: string; name: string; paused: boolean }[];
}

export interface DfxPool {
  strategy: string;
  pool: string;
  /** Blend pool status; 4 when the pool could not be read, as the adapter counts it */
  status: number;
  /** what the strategy holds for the vault */
  held: bigint;
}

export interface DfxReading {
  vault: string;
  name: string | null;
  assets: DfxAsset[];
  pools: DfxPool[];
  paused: number;
  frozen: number;
  wasm: string | null;
  screen: Screen;
}

/** Each asset a DeFindex vault holds, with its total under management and what each strategy holds. */
export async function dfxFunds(
  chain: Chain,
  vault: string,
): Promise<{ asset: string; total: bigint; idle: bigint; held: Map<string, bigint> }[]> {
  const funds = (await chain.view<any[]>(vault, "fetch_total_managed_funds")) ?? [];
  return funds.map((f) => ({
    asset: asAddr(f.asset),
    total: big(f.total_amount),
    idle: big(f.idle_amount),
    held: new Map((f.strategy_allocations ?? []).map((a: any) => [asAddr(a.strategy_address), big(a.amount)])),
  }));
}

/** The pool each strategy supplies, read from the strategy's own `Config.pool`; strategies without one are left out. */
export async function strategyPools(chain: Chain, strategies: string[]): Promise<Record<string, string>> {
  const out: Record<string, string> = {};
  await Promise.all(
    strategies.map(async (st) => {
      const inst = await chain.instance(st).catch(() => null);
      const pool = inst?.storage.get("Config")?.pool;
      if (pool) out[st] = asAddr(pool);
    }),
  );
  return out;
}

/** An adapter's `pools` param as stored on chain (a map), as strategy to pool. */
export function poolsParam(v: any): Record<string, string> {
  if (!v) return {};
  const entries: [any, any][] = v instanceof Map ? [...v.entries()] : Object.entries(v);
  return Object.fromEntries(entries.map(([k, p]) => [asAddr(k), asAddr(p)]));
}

export async function readDefindex(chain: Chain, vault: string, pools?: Record<string, string>): Promise<DfxReading> {
  const [name, sets, funds, inst] = await Promise.all([
    chain.tryView<string>(vault, "name"),
    chain.view<any[]>(vault, "get_assets"),
    dfxFunds(chain, vault),
    chain.instance(vault).catch(() => ({ wasm: null })),
  ]);
  const assets: DfxAsset[] = (sets ?? []).map((s) => {
    const a = asAddr(s.address);
    const f = funds.find((x) => x.asset === a);
    return {
      asset: a,
      total: f?.total ?? 0n,
      idle: f?.idle ?? 0n,
      strategies: (s.strategies ?? []).map((st: any) => ({ address: asAddr(st.address), name: String(st.name), paused: !!st.paused })),
    };
  });
  const held = new Map<string, bigint>();
  for (const f of funds) for (const [k, v] of f.held) held.set(k, v);
  const list = pools ?? (await strategyPools(chain, assets.flatMap((a) => a.strategies.map((s) => s.address))));
  const lookThrough: DfxPool[] = await Promise.all(
    Object.entries(list).map(async ([strategy, pool]) => {
      const cfg = await chain.tryView<any>(pool, "get_config");
      return { strategy, pool, status: cfg ? Number(cfg.status) : 4, held: held.get(strategy) ?? 0n };
    }),
  );
  const notActive = lookThrough.filter((p) => p.status > 1);
  const paused = assets.reduce((n, a) => n + a.strategies.filter((s) => s.paused).length, 0);
  const frozen = await issuerFrozen(chain, assets.map((a) => a.asset), [vault]);
  const reasons: string[] = [];
  if (paused > 0) reasons.push("strategy_paused");
  if (inst.wasm === null) reasons.push("no_code");
  if (notActive.some((p) => p.held > 0n)) reasons.push("strategy_pool_not_active");
  if (frozen > 0) reasons.push("issuer_freeze");
  const warnings: string[] = [];
  if (notActive.some((p) => p.held <= 0n)) warnings.push("empty_strategy_pool_not_active");
  warnings.push("withdraw_needs_strategy_unwind");
  return {
    vault,
    name: name ?? null,
    assets,
    pools: lookThrough,
    paused,
    frozen,
    wasm: inst.wasm,
    screen: { pass: reasons.length === 0, reasons, warnings },
  };
}
