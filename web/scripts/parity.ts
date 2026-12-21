// Checks that the page's screens (src/lib/rules/) give the same result as the
// deployed adapters' own screen() on testnet: Blend (three pools), Aquarius,
// Soroswap, DeFindex and Upshift (its mainnet vault code, deployed on testnet
// by `npm run upshift`).
// Read only.
import { existsSync, readFileSync } from "node:fs";
import { Chain, asAddr, big } from "../src/lib/chain.ts";
import { readBlend } from "../src/lib/rules/blend.ts";
import { readAquaPool } from "../src/lib/rules/aquarius.ts";
import { readPair } from "../src/lib/rules/soroswap.ts";
import { poolsParam, readDefindex } from "../src/lib/rules/defindex.ts";
import { readUpshift } from "../src/lib/rules/upshift.ts";
import { keepDemoPricesFresh } from "../src/lib/vault.ts";

const dep = JSON.parse(readFileSync(new URL("../../deployments/testnet.json", import.meta.url), "utf8"));
const aqua = JSON.parse(readFileSync(new URL("../../deployments/aquarius-testnet.json", import.meta.url), "utf8"));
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
    // adapters deployed before these checks existed have no such fields
    backstopMinBps: params.backstop_min_bps === undefined ? 0 : Number(params.backstop_min_bps),
    codeAllow: ((params.code_allow ?? []) as any[]).map((h) => Buffer.from(h).toString("hex")),
  });
  const a = { pass: onChain.pass, reasons: onChain.reasons.map(String), warnings: onChain.warnings.map(String) };
  const same = JSON.stringify(a) === JSON.stringify(page.screen);
  if (!same) failed++;
  console.log(`${adapterKey}: adapter ${JSON.stringify(a)} page ${JSON.stringify(page.screen)} ${same ? "MATCH" : "DIFFER"}`);
}
type S = { pass: boolean; reasons: string[]; warnings: string[] };
const norm = (x: any): S => ({ pass: !!x.pass, reasons: (x.reasons ?? []).map(String), warnings: (x.warnings ?? []).map(String) });
function check(name: string, adapter: S, page: S) {
  const same = JSON.stringify(adapter) === JSON.stringify(page);
  if (!same) failed++;
  console.log(`${name}: adapter ${JSON.stringify(adapter)} page ${JSON.stringify(page)} ${same ? "MATCH" : "DIFFER"}`);
}
// The page also shows the issuer-freeze rule, which the Soroswap and DeFindex
// adapters raise as a signal (Soroswap's screen then says rule_firing). Drop
// it from the page's side only when the adapter shows the same thing.
function withoutFreeze(page: S, adapterFiring: boolean): S {
  if (!page.reasons.includes("issuer_freeze")) return page;
  if (!adapterFiring) return page;
  const reasons = page.reasons.filter((r) => r !== "issuer_freeze");
  return { ...page, reasons, pass: reasons.length === 0 };
}

// Aquarius: the pool Postern exited in `npm run aquarius`.
{
  const adapter = aqua.contracts.aquarius_adapter;
  const params = (await chain.instance(adapter)).storage.get("Params");
  const onChain = norm(await chain.view<any>(adapter, "screen"));
  const page = await readAquaPool(chain, aqua.pool, aqua.tokens, {}, Number(params.drift_bps));
  const pegged = !!params.pegged;
  check(`aquarius, drained pool (pegged ${pegged}, page reads ${page.kind})`, onChain, page.screen);
}
// Aquarius: Aquarius' own XLM/AQUA pool on testnet, watched read only.
if (aqua.contracts.watch_adapter) {
  const adapter = aqua.contracts.watch_adapter;
  const params = (await chain.instance(adapter)).storage.get("Params");
  const onChain = norm(await chain.view<any>(adapter, "screen"));
  const page = await readAquaPool(chain, aqua.watch_pool, aqua.watch_tokens, {}, Number(params.drift_bps));
  check(`aquarius, live pool (page reads ${page.kind})`, onChain, page.screen);
}

// Soroswap: a pair on Soroswap's testnet router, watched read only.
if (dep.contracts.adapter_soroswap) {
  const adapter = dep.contracts.adapter_soroswap;
  const a = norm(await chain.view<any>(adapter, "screen"));
  const firing = a.reasons.includes("rule_firing");
  const adapterSide = { ...a, reasons: a.reasons.filter((r) => r !== "rule_firing") };
  adapterSide.pass = adapterSide.reasons.length === 0;
  const page = withoutFreeze((await readPair(chain, dep.contracts.soroswap_pair)).screen, firing);
  check("soroswap", adapterSide, page);
}

// DeFindex: the DeFindex vault that holds Postern as a strategy, watched by
// the current build's adapter (deployments/defindex-adapter-testnet.json),
// with the same look-through list the adapter was given.
const dfxFile = new URL("../../deployments/defindex-adapter-testnet.json", import.meta.url);
const dfxDep = existsSync(dfxFile) ? JSON.parse(readFileSync(dfxFile, "utf8")) : null;
const dfxAdapter = dfxDep?.adapter ?? dep.defindex?.contracts?.postern_defindex_adapter;
if (dfxAdapter) {
  const vault = dfxDep?.defindex_vault ?? dep.defindex.contracts.defindex_vault;
  const a = norm(await chain.view<any>(dfxAdapter, "screen"));
  const signals = (await chain.view<any[]>(dfxAdapter, "read_signals")) ?? [];
  const firing = signals.some((x: any) => String(x.rule) === "issuer_freeze");
  const pools = poolsParam((await chain.instance(dfxAdapter)).storage.get("Params")?.pools);
  const page = withoutFreeze((await readDefindex(chain, vault, pools)).screen, firing);
  check("defindex", a, page);
}

// Upshift: the vault from Upshift's mainnet Wasm that `npm run upshift` put
// on testnet. The page's port always warns `upgradeable`, as an adapter with
// allow_upgrade on does.
const upFile = new URL("../../deployments/upshift-testnet.json", import.meta.url);
if (existsSync(upFile)) {
  const up = JSON.parse(readFileSync(upFile, "utf8"));
  const a = norm(await chain.view<any>(up.contracts.upshift_adapter, "screen"));
  const page = withoutFreeze((await readUpshift(chain, up.contracts.upshift_vault)).screen, false);
  check("upshift", a, page);
}

process.exit(failed ? 1 : 0);
