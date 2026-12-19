// The DeFindex adapter's screen(), recomputed from chain reads. Mirrors
// contracts/adapter-defindex/src/lib.rs (screen), plus the issuer-freeze
// signal, which needs no stored state.
import { Chain, asAddr, big } from "../chain.ts";
import { issuerFrozen, type Screen } from "./common.ts";

export interface DfxAsset {
  asset: string;
  total: bigint;
  idle: bigint;
  strategies: { address: string; name: string; paused: boolean }[];
}

export interface DfxReading {
  vault: string;
  name: string | null;
  assets: DfxAsset[];
  paused: number;
  frozen: number;
  wasm: string | null;
  screen: Screen;
}

/** Each asset a DeFindex vault holds, with its total under management. */
export async function dfxFunds(chain: Chain, vault: string): Promise<{ asset: string; total: bigint; idle: bigint }[]> {
  const funds = (await chain.view<any[]>(vault, "fetch_total_managed_funds")) ?? [];
  return funds.map((f) => ({ asset: asAddr(f.asset), total: big(f.total_amount), idle: big(f.idle_amount) }));
}

export async function readDefindex(chain: Chain, vault: string): Promise<DfxReading> {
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
  const paused = assets.reduce((n, a) => n + a.strategies.filter((s) => s.paused).length, 0);
  const frozen = await issuerFrozen(chain, assets.map((a) => a.asset), [vault]);
  const reasons: string[] = [];
  if (paused > 0) reasons.push("strategy_paused");
  if (inst.wasm === null) reasons.push("no_code");
  if (frozen > 0) reasons.push("issuer_freeze");
  return {
    vault,
    name: name ?? null,
    assets,
    paused,
    frozen,
    wasm: inst.wasm,
    screen: { pass: reasons.length === 0, reasons, warnings: ["withdraw_needs_strategy_unwind"] },
  };
}
