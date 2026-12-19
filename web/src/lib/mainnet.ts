// What the read-only page watches on mainnet, and where each address came from.
import { Account, BASE_FEE, Contract, TransactionBuilder, rpc, scValToNative, xdr } from "@stellar/stellar-sdk";
import { Chain, NETWORKS, asAddr } from "./chain.ts";
import { readBlend, type BlendReading, type BlendScreenParams } from "./rules/blend.ts";
import { readAquaPool, type AquaReading } from "./rules/aquarius.ts";

export const MAINNET = {
  // Stellar Asset Contracts (Circle docs; Stellar Expert)
  XLM: "CAS3J7GYLGXMF6TDJBBYYSE3HQ6BBSMLNUQ34T6TZMYMW2EVH34XOWMA",
  USDC: "CCW67TSZV3SSS2HXMBQ5JFGCKJNXKZM7UQUWUZPUTHXSTZLEO7SJMI75",
  EURC: "CDTKPWPLOURQA2SGTKTUQOWRCBZEORB4BWBOMJ3D3ZTQQSGE5F6JBQLV",
  // Blend v2.1: the backstop is read from this pool's own instance storage.
  BLEND_FIXED_V2_1: "CBAKAZUEJBAFA2DCGBRS2WKJT3FNIMJBHTFL76AY7XMAVEINQNNIQWAO",
  // Aquarius router (Aquarius docs)
  AQUA_ROUTER: "CBQDHNBFBZYE4MKPWBSJOPIYLW4SFSXAXUTSXJN76GNKYVYPCKWC6QUK",
};

export interface PoolSource {
  id: string;
  family: string;
  label: string;
  source: string;
}

// Blend v2 pools from blend-capital/blend-utils mainnet.contracts.json; Templar
// Precept and BLNT V3 pools from their contract pages on Stellar Expert (Wasm
// hashes acf7a128 and 0e4f8f45). Orbit pools are not listed: no source for
// their addresses was found.
export const BLEND_LISTED: PoolSource[] = [
  { id: "CAJJZSGMMM3PD7N33TAPHGBUGTB43OC73HVIK2L2G6BNGGGYOSSYBXBD", family: "Blend v2", label: "Fixed v2", source: "blend-utils" },
  { id: "CCCCIQSDILITHMM7PBSLVDT5MISSY7R26MNZXCX4H7J5JQ5FPIYOGYFS", family: "Blend v2", label: "YieldBlox v2", source: "blend-utils" },
  { id: "CDOU4OEOBWACSNAH7T72IAR4JXJDNS4ZFVHT7TWILVKVBOR3DZT3VSK2", family: "Templar Precept", label: "Precept pool", source: "stellar.expert" },
  { id: "CBH2ITLUBJ7H5A4ZZOWCUJ6LSXSDVN3LAMKVJ3JWIQ6TT5YCYVNA2LDH", family: "Templar Precept", label: "Precept pool", source: "stellar.expert" },
  { id: "CB3EELUOCAXATRGECNKX4YBOMJ7G3GMDC6C2DFVJ6VLPFO35FHGBBULJ", family: "Templar Precept", label: "Precept pool", source: "stellar.expert" },
  { id: "CAQUAPB65UWMBBXGLANN7PCJ5XI6W2RKNMP6EAD3BIWD2RYEU6G755NZ", family: "Templar Precept", label: "Precept pool", source: "stellar.expert" },
  { id: "CAVE7QQLFHUQ77J424SKM4DMFBAA3SQ3YP33YOO5KECYZCVXEGZF6MFP", family: "Templar Precept", label: "Precept pool", source: "stellar.expert" },
  { id: "CACSQWCMKG45TUHCQ3LXHOB7YEEJH4W376ZHQPXH2IZ3TE4NJHFZMCY7", family: "BLNT V3", label: "BLNT pool", source: "stellar.expert" },
  { id: "CAUTPSQDAJEUV5XEU3EXFVYRGDJLEJGVTFJCFZCSPTDCREAMZ573VF4D", family: "BLNT V3", label: "BLNT pool", source: "stellar.expert" },
];

/** The Conservative tier's screen, as fixed at deploy. */
export const CONSERVATIVE: BlendScreenParams = {
  maxOracleAge: 900n,
  allow: [MAINNET.XLM, MAINNET.USDC, MAINNET.EURC],
  exposureBps: 500,
};
export const DRIFT_LIMIT_BPS = 300;

export interface TokenMeta {
  symbol: string;
  decimals: number;
  /** Classic issuer, from a Stellar Asset Contract's name (CODE:ISSUER). */
  issuer?: string;
}

// Issuer powers, pinned by issuer address, from Horizon's asset records
// (horizon.stellar.org/assets, read Dec 19, 2026). Matched on the first and
// last six characters where only those were recorded.
export const ISSUER_POWERS: { code: string; start: string; end: string; power: "freeze" | "clawback"; who: string }[] = [
  { code: "USDC", start: "GA5ZSE", end: "4KZVN", power: "freeze", who: "Circle" },
  { code: "EURC", start: "GDHU6W", end: "TNPP2", power: "freeze", who: "Circle" },
  { code: "PYUSD", start: "GDQE7I", end: "", power: "clawback", who: "Paxos" },
  { code: "CETES", start: "GCRYUGD5", end: "ATMYWC", power: "clawback", who: "Etherfuse" },
  { code: "USTRY", start: "GCRYUGD5", end: "ATMYWC", power: "clawback", who: "Etherfuse" },
  { code: "TESOURO", start: "GCRYUGD5", end: "ATMYWC", power: "clawback", who: "Etherfuse" },
  { code: "USDY", start: "GAJMPX5N", end: "TADAZ6", power: "clawback", who: "Ondo" },
];

export function issuerPower(m?: TokenMeta) {
  if (!m?.issuer) return undefined;
  return ISSUER_POWERS.find((p) => p.code === m.symbol && m.issuer!.startsWith(p.start) && m.issuer!.endsWith(p.end));
}

export async function tokenMeta(chain: Chain, ids: string[], cache: Record<string, TokenMeta>) {
  await Promise.all(
    [...new Set(ids)].filter((t) => !cache[t]).map(async (t) => {
      const [symbol, decimals, name] = await Promise.all([
        chain.tryView<string>(t, "symbol"),
        chain.tryView<number>(t, "decimals"),
        chain.tryView<string>(t, "name"),
      ]);
      const issuer = name && /^[A-Za-z0-9]{1,12}:G[A-Z2-7]{55}$/.test(name) ? name.split(":")[1] : undefined;
      cache[t] = { symbol: cleanSymbol(symbol ?? "?"), decimals: decimals ?? 7, issuer };
    }),
  );
  return cache;
}

// SAC symbols read CODE:ISSUER; the native asset reads "native".
function cleanSymbol(s: string) {
  if (s === "native") return "XLM";
  return s.split(":")[0];
}

/** Every Blend-family pool to read: the v2.1 reward zone plus the listed pools. */
export async function blendPools(chain: Chain): Promise<PoolSource[]> {
  const inst = await chain.instance(MAINNET.BLEND_FIXED_V2_1);
  const backstop = asAddr(inst.storage.get("Backstop"));
  const zone = ((await chain.tryView<any[]>(backstop, "reward_zone")) ?? []).map(asAddr);
  const out: PoolSource[] = zone.map((id) => ({ id, family: "Blend v2.1", label: "", source: "reward zone" }));
  if (!zone.includes(MAINNET.BLEND_FIXED_V2_1))
    out.unshift({ id: MAINNET.BLEND_FIXED_V2_1, family: "Blend v2.1", label: "", source: "Blend app" });
  for (const p of BLEND_LISTED) if (!out.some((o) => o.id === p.id)) out.push(p);
  return out;
}

export interface AquaSet {
  tokens: string[];
  pools: string[];
}

/** Token pairs that earn AQUA rewards, with every pool the router holds for each. */
export async function aquaRewardedSets(chain: Chain): Promise<AquaSet[]> {
  // The reward map is keyed by token vectors, which scValToNative cannot key a
  // JS object by, so walk the raw map.
  const raw = await rawView(chain, MAINNET.AQUA_ROUTER, "get_tokens_for_reward");
  const sets: AquaSet[] = [];
  for (const e of (raw as any).map ?? []) {
    const tokens = (scValToNative(e.key) as any[]).map(asAddr);
    const poolsRaw = await rawView(chain, MAINNET.AQUA_ROUTER, "get_pools", [e.key]);
    const pools = (((poolsRaw as any).map ?? []) as any[]).map((pe) => asAddr(scValToNative(pe.val)));
    sets.push({ tokens, pools });
  }
  return sets;
}

async function rawView(chain: Chain, c: string, fn: string, args: xdr.ScVal[] = []): Promise<xdr.ScVal> {
  // Chain.view decodes; this keeps the ScVal.
  const tx = new TransactionBuilder(new Account("GA5ZSEJYB37JRC5AVCIA5MOP4RHTM335X2KGX3IHOJAPP5RE34K4KZVN", "0"), {
    fee: BASE_FEE,
    networkPassphrase: NETWORKS[chain.net].passphrase,
  })
    .addOperation(new Contract(c).call(fn, ...args))
    .setTimeout(30)
    .build();
  const sim = await chain.simulate(tx);
  if (rpc.Api.isSimulationError(sim)) throw new Error(sim.error);
  return sim.result!.retval;
}

export interface Snapshot {
  takenAt: string;
  ledger: number;
  tier: { name: string; maxOracleAge: number; allow: string[]; exposureBps: number; driftLimitBps: number };
  tokens: Record<string, TokenMeta>;
  blend: (BlendReading & { family: string; label: string; source: string })[];
  blendErrors: { id: string; family: string; error: string }[];
  aquarius: (AquaReading & { rewarded: true })[];
  aquaErrors: { id: string; error: string }[];
}

/** Read everything the page shows. Runs in the browser and in node. */
export async function scanMainnet(chain: Chain, onProgress?: (msg: string) => void): Promise<Snapshot> {
  const ledger = await chain.latestLedger();
  const tokens: Record<string, TokenMeta> = {};
  const say = (m: string) => onProgress?.(m);

  say("Finding Blend pools");
  const bp = await blendPools(chain);
  const blend: Snapshot["blend"] = [];
  const blendErrors: Snapshot["blendErrors"] = [];
  await Promise.all(
    bp.map(async (p) => {
      try {
        const r = await readBlend(chain, p.id, CONSERVATIVE);
        blend.push({ ...r, family: p.family, label: r.name ?? p.label, source: p.source });
      } catch (e: any) {
        blendErrors.push({ id: p.id, family: p.family, error: String(e?.message ?? e) });
      }
    }),
  );
  blend.sort((a, b) => bp.findIndex((p) => p.id === a.pool) - bp.findIndex((p) => p.id === b.pool));
  await tokenMeta(chain, blend.flatMap((b) => b.reserves.map((r) => r.asset)), tokens);

  say("Reading Aquarius reward pairs");
  const sets = await aquaRewardedSets(chain);
  await tokenMeta(chain, sets.flatMap((s) => s.tokens), tokens);
  const dec = Object.fromEntries(Object.entries(tokens).map(([k, v]) => [k, v.decimals]));
  const aquarius: Snapshot["aquarius"] = [];
  const aquaErrors: Snapshot["aquaErrors"] = [];
  for (const s of sets) {
    say(`Reading ${s.tokens.map((t) => tokens[t]?.symbol).join("/")}`);
    await Promise.all(
      s.pools.map(async (pool) => {
        try {
          aquarius.push({ ...(await readAquaPool(chain, pool, s.tokens, dec, DRIFT_LIMIT_BPS)), rewarded: true });
        } catch (e: any) {
          aquaErrors.push({ id: pool, error: String(e?.message ?? e) });
        }
      }),
    );
  }
  return {
    takenAt: new Date().toISOString(),
    ledger: ledger.sequence,
    tier: {
      name: "Conservative",
      maxOracleAge: Number(CONSERVATIVE.maxOracleAge),
      allow: CONSERVATIVE.allow,
      exposureBps: CONSERVATIVE.exposureBps,
      driftLimitBps: DRIFT_LIMIT_BPS,
    },
    tokens,
    blend,
    blendErrors,
    aquarius,
    aquaErrors,
  };
}
