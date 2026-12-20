// The Upshift adapter's screen(), recomputed from chain reads. Mirrors
// contracts/adapter-upshift/src/lib.rs (screen), plus the issuer-freeze
// signal, which needs no stored state.
import { Chain, addr, asAddr, big } from "../chain.ts";
import { issuerFrozen, type Screen } from "./common.ts";

export interface UpshiftReading {
  vault: string;
  name: string | null;
  asset: string;
  totalAssets: bigint;
  idle: bigint;
  deployed: bigint | null;
  paused: boolean;
  pendingAdmin: boolean;
  frozen: number;
  wasm: string | null;
  screen: Screen;
}

export async function readUpshift(chain: Chain, vault: string): Promise<UpshiftReading> {
  const [name, assetRaw, total, paused, pending, deployed, inst] = await Promise.all([
    chain.tryView<string>(vault, "name"),
    chain.view<any>(vault, "query_asset"),
    chain.view<any>(vault, "total_assets"),
    chain.view<boolean>(vault, "is_paused"),
    chain.tryView<any>(vault, "get_pending_admin"),
    chain.tryView<any>(vault, "get_deployed_assets"),
    chain.instance(vault).catch(() => ({ wasm: null })),
  ]);
  const asset = asAddr(assetRaw);
  const [idle, frozen] = await Promise.all([
    chain.tryView<any>(asset, "balance", [addr(vault)]),
    issuerFrozen(chain, [asset], [vault]),
  ]);
  const reasons: string[] = [];
  const warnings: string[] = [];
  if (paused) reasons.push("paused");
  if (pending !== undefined && pending !== null) reasons.push("admin_pending");
  if (frozen > 0) reasons.push("issuer_freeze");
  // the vault's admin can replace its code; a tier with allow_upgrade off refuses it
  warnings.push("upgradeable");
  if (deployed !== undefined && big(deployed) > 0n) warnings.push("operator_reported_aum");
  return {
    vault,
    name: name ?? null,
    asset,
    totalAssets: big(total),
    idle: big(idle ?? 0),
    deployed: deployed === undefined ? null : big(deployed),
    paused,
    pendingAdmin: pending !== undefined && pending !== null,
    frozen,
    wasm: inst.wasm,
    screen: { pass: reasons.length === 0, reasons, warnings },
  };
}

