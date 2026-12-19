// Checks that the page's Blend screen (src/lib/rules/blend.ts) gives the same
// result as the deployed adapter's own screen() on testnet. Read only.
import { readFileSync } from "node:fs";
import { Chain, asAddr, big } from "../src/lib/chain.ts";
import { readBlend } from "../src/lib/rules/blend.ts";
import { keepDemoPricesFresh } from "../src/lib/vault.ts";

const dep = JSON.parse(readFileSync(new URL("../../deployments/testnet.json", import.meta.url), "utf8"));
const chain = new Chain("testnet", process.env.TESTNET_RPC_URL);
// The demo oracle's prices go stale after 15 minutes; restamp them first (same
// prices, current time), as the widget does, so both sides read live prices.
await keepDemoPricesFresh(chain, dep, (m) => console.log(m));
let failed = 0;
for (const [adapterKey, poolKey] of [
  ["adapter_safe", "blend_pool_safe"],
  ["adapter_risky", "blend_pool_risky"],
  ["adapter_steady", "blend_pool_steady"],
]) {
  const adapter = dep.contracts[adapterKey];
  const pool = dep.contracts[poolKey];
  const inst = await chain.instance(adapter);
  const params = inst.storage.get("Params");
  const onChain = await chain.view<any>(adapter, "screen");
  const page = await readBlend(chain, pool, {
    maxOracleAge: big(params.max_oracle_age),
    allow: (params.allow as any[]).map(asAddr),
    exposureBps: Number(params.exposure_bps),
  });
  const a = { pass: onChain.pass, reasons: onChain.reasons.map(String), warnings: onChain.warnings.map(String) };
  const same = JSON.stringify(a) === JSON.stringify(page.screen);
  if (!same) failed++;
  console.log(`${adapterKey}: adapter ${JSON.stringify(a)} page ${JSON.stringify(page.screen)} ${same ? "MATCH" : "DIFFER"}`);
}
process.exit(failed ? 1 : 0);
