// What the read-only page watches on mainnet, and where each address came from.
import { Account, BASE_FEE, Contract, TransactionBuilder, rpc, scValToNative, xdr } from "@stellar/stellar-sdk";
import { Chain, NETWORKS, asAddr } from "./chain.ts";
import { readBlend, type BlendReading, type BlendScreenParams } from "./rules/blend.ts";
import { readAquaPool, type AquaReading } from "./rules/aquarius.ts";
import { readUpshift, type UpshiftReading } from "./rules/upshift.ts";
import { dfxFunds, readDefindex, type DfxReading } from "./rules/defindex.ts";
import { pairReserves, pairTokens, readPair, type PairReading } from "./rules/soroswap.ts";
import { u32 } from "./chain.ts";

export const MAINNET = {
  // Stellar Asset Contracts (Circle docs; Stellar Expert)
  XLM: "CAS3J7GYLGXMF6TDJBBYYSE3HQ6BBSMLNUQ34T6TZMYMW2EVH34XOWMA",
  USDC: "CCW67TSZV3SSS2HXMBQ5JFGCKJNXKZM7UQUWUZPUTHXSTZLEO7SJMI75",
  EURC: "CDTKPWPLOURQA2SGTKTUQOWRCBZEORB4BWBOMJ3D3ZTQQSGE5F6JBQLV",
  // Blend v2.1: the backstop is read from this pool's own instance storage.
  BLEND_FIXED_V2_1: "CBAKAZUEJBAFA2DCGBRS2WKJT3FNIMJBHTFL76AY7XMAVEINQNNIQWAO",
  // Aquarius router (Aquarius docs)
  AQUA_ROUTER: "CBQDHNBFBZYE4MKPWBSJOPIYLW4SFSXAXUTSXJN76GNKYVYPCKWC6QUK",
  // Soroswap factory and DeFindex factory (each protocol's published mainnet
  // addresses; recorded with their Wasm hashes in vendor/mainnet.lock)
  SOROSWAP_FACTORY: "CA4HEQTL2WPEUYKYKCDOHCDNIV4QHNJ7EL4J4NQ6VADP7SYHVRYZ7AW2",
  DEFINDEX_FACTORY: "CDKFHFJIET3A73A2YN4KV7NSV32S6YGQMUFH3DNJXLBWL4SKEGVRNFKI",
};

// Vaults that run Upshift's code (Wasm hashes 4b3d9f6b and 3bd05dfa), from
// their contract pages on Stellar Expert. These are the two whose addresses
// have a source; other Upshift-code vaults are not listed.
export const UPSHIFT_LISTED: PoolSource[] = [
  { id: "CCL3WITWFFXIHV2I52ECV5DPIEOFSTU3PBPR53ILPLF2IP5KHECXRUTY", family: "Gami Labs", label: "", source: "stellar.expert" },
  { id: "CALFCZ4TY2CLHDHNJWCZX6JKYGUPV7P3GNQ3UVABXNE5JCV2E774APUM", family: "DeFi Hub Evergreen", label: "", source: "stellar.expert" },
];

/**
 * A vault or pair is listed when it holds at least this much of a deep-market
 * asset; the rest are counted, not shown. Units are the token's own (7 decimals).
 */
export const MATERIAL: Record<string, bigint> = {
  [MAINNET.USDC]: 1_000n * 10_000_000n,
  [MAINNET.EURC]: 1_000n * 10_000_000n,
  [MAINNET.XLM]: 10_000n * 10_000_000n,
};
const material = (assets: { asset: string; amount: bigint }[]) =>
  assets.some((a) => MATERIAL[a.asset] !== undefined && a.amount >= MATERIAL[a.asset]);

export interface PoolSource {
  id: string;
  family: string;
  label: string;
  source: string;
}

// Blend v2 pools from blend-capital/blend-utils mainnet.contracts.json; Templar
// Precept and BLNT V3 pools from their contract pages on Stellar Expert (Wasm
// hashes acf7a128 and 0e4f8f45); the Orbit pool from Orbit's site (below).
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
  // Orbit: the pool id in the "Launch App" link on Orbit's site
  // (orbit-landing-x7c.pages.dev, a Blend dashboard link), whose own
  // instance storage holds Name "Orbit" and runs the Blend v2.1 Wasm a41fc53d.
  { id: "CAE7QVOMBLZ53CDRGK3UNRRHG5EZ5NQA7HHTFASEMYBWHG6MDFZTYHXC", family: "Orbit", label: "Orbit", source: "Orbit's site" },
];

/** The Conservative tier's screen, as fixed at deploy. */
export const CONSERVATIVE: BlendScreenParams = {
  maxOracleAge: 900n,
  allow: [MAINNET.XLM, MAINNET.USDC, MAINNET.EURC],
  exposureBps: 500,
  // the backstop must be worth at least 5% of the pool's debt
  backstopMinBps: 500,
  // only the Blend v2 pool build that mainnet Fixed v2.1 runs (vendor/blend)
  codeAllow: ["a41fc53d6753b6c04eb15b021c55052366a4c8e0e21bc72700f461264ec1350e"],
};
export const DRIFT_LIMIT_BPS = 300;

export interface TokenMeta {
  symbol: string;
  decimals: number;
  /** Classic issuer, from a Stellar Asset Contract's name (CODE:ISSUER). */
  issuer?: string;
}

// Issuer powers, pinned by full issuer address (from the tokens' own Stellar
// Asset Contract names, CODE:ISSUER). Each issuer account's flags were read
// from mainnet RPC at ledger 66,085,277 (2026-12-19): flag 2 lets the issuer
// freeze a holder's balance, flag 8 lets it claw one back.
const CIRCLE_USDC = "GA5ZSEJYB37JRC5AVCIA5MOP4RHTM335X2KGX3IHOJAPP5RE34K4KZVN";
const CIRCLE_EURC = "GDHU6WRG4IEQXM5NZ4BMPKOXHW76MZM4Y2IEMFDVXBSDP6SJY4ITNPP2";
const PAXOS = "GDQE7IXJ4HUHV6RQHIUPRJSEZE4DRS5WY577O2FY6YQ5LVWZ7JZTU2V5";
const ETHERFUSE = "GCRYUGD5NVARGXT56XEZI5CIFCQETYHAPQQTHO2O3IQZTHDH4LATMYWC";
const ONDO = "GAJMPX5NBOG6TQFPQGRABJEEB2YE7RFRLUKJDZAZGAD5GFX4J7TADAZ6";
export const ISSUER_POWERS: { code: string; issuer: string; power: "freeze" | "clawback"; who: string }[] = [
  { code: "USDC", issuer: CIRCLE_USDC, power: "freeze", who: "Circle" },
  { code: "EURC", issuer: CIRCLE_EURC, power: "freeze", who: "Circle" },
  { code: "PYUSD", issuer: PAXOS, power: "clawback", who: "Paxos" },
  { code: "CETES", issuer: ETHERFUSE, power: "clawback", who: "Etherfuse" },
  { code: "USTRY", issuer: ETHERFUSE, power: "clawback", who: "Etherfuse" },
  { code: "TESOURO", issuer: ETHERFUSE, power: "clawback", who: "Etherfuse" },
  { code: "USDY", issuer: ONDO, power: "clawback", who: "Ondo" },
];

export function issuerPower(m?: TokenMeta) {
  if (!m?.issuer) return undefined;
  return ISSUER_POWERS.find((p) => p.code === m.symbol && m.issuer === p.issuer);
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
  upshift?: (UpshiftReading & { family: string })[];
  defindex?: DfxReading[];
  defindexCount?: number;
  soroswap?: PairReading[];
  soroswapCount?: number;
  otherErrors?: { id: string; error: string }[];
  threshold?: string;
}

/** DeFindex vaults from the factory's own list, kept when they hold material funds. */
export async function defindexVaults(chain: Chain): Promise<{ ids: string[]; count: number }> {
  const n = await chain.view<number>(MAINNET.DEFINDEX_FACTORY, "total_vaults");
  const all = await Promise.all(
    Array.from({ length: n }, (_, i) => chain.tryView<any>(MAINNET.DEFINDEX_FACTORY, "get_vault_by_index", [u32(i)])),
  );
  const ids = all.filter((x) => x !== undefined).map(asAddr);
  const keep: string[] = [];
  await Promise.all(
    ids.map(async (v) => {
      const f = await dfxFunds(chain, v).catch(() => []);
      if (material(f.map((x) => ({ asset: x.asset, amount: x.total })))) keep.push(v);
    }),
  );
  return { ids: keep, count: ids.length };
}

/** Soroswap pairs from the factory's own list, kept when they hold material reserves. */
export async function soroswapPairs(chain: Chain): Promise<{ pairs: { id: string; tokens: [string, string] }[]; count: number }> {
  const n = await chain.view<number>(MAINNET.SOROSWAP_FACTORY, "all_pairs_length");
  const ids = (
    await Promise.all(Array.from({ length: n }, (_, i) => chain.tryView<any>(MAINNET.SOROSWAP_FACTORY, "all_pairs", [u32(i)])))
  )
    .filter((x) => x !== undefined)
    .map(asAddr);
  const keep: { id: string; tokens: [string, string] }[] = [];
  await Promise.all(
    ids.map(async (id) => {
      try {
        const [tokens, r] = await Promise.all([pairTokens(chain, id), pairReserves(chain, id)]);
        if (material([{ asset: tokens[0], amount: r[0] }, { asset: tokens[1], amount: r[1] }])) keep.push({ id, tokens });
      } catch {
        /* unreadable pairs are not listed */
      }
    }),
  );
  return { pairs: keep, count: ids.length };
}

/**
 * Read Upshift, DeFindex and Soroswap. With `known` (the ids a snapshot
 * listed), only those are read again, which keeps a browser's live read small.
 */
export async function scanOthers(
  chain: Chain,
  tokens: Record<string, TokenMeta>,
  known?: { defindex: string[]; defindexCount: number; soroswap: { id: string; tokens: [string, string] }[]; soroswapCount: number },
  say: (m: string) => void = () => {},
) {
  const otherErrors: { id: string; error: string }[] = [];
  const keep = <T,>(id: string, p: Promise<T>) =>
    p.catch((e: any) => {
      otherErrors.push({ id, error: String(e?.message ?? e) });
      return undefined;
    });

  say("Reading Upshift vaults");
  const upshift = (await Promise.all(UPSHIFT_LISTED.map((u) => keep(u.id, readUpshift(chain, u.id).then((r) => ({ ...r, family: u.family }))))))
    .filter((x) => x !== undefined) as (UpshiftReading & { family: string })[];

  say("Reading DeFindex vaults");
  const dl = known ? { ids: known.defindex, count: known.defindexCount } : await defindexVaults(chain);
  const defindex = (await Promise.all(dl.ids.map((v) => keep(v, readDefindex(chain, v))))).filter((x) => x !== undefined) as DfxReading[];

  say("Reading Soroswap pairs");
  const sl = known ? { pairs: known.soroswap, count: known.soroswapCount } : await soroswapPairs(chain);
  const soroswap = (await Promise.all(sl.pairs.map((p) => keep(p.id, readPair(chain, p.id, p.tokens))))).filter(
    (x) => x !== undefined,
  ) as PairReading[];

  await tokenMeta(
    chain,
    [...upshift.map((u) => u.asset), ...defindex.flatMap((d) => d.assets.map((a) => a.asset)), ...soroswap.flatMap((p) => p.tokens)],
    tokens,
  );
  return {
    upshift,
    defindex,
    defindexCount: dl.count,
    soroswap,
    soroswapCount: sl.count,
    otherErrors,
    threshold: "at least 1,000 USDC, 1,000 EURC or 10,000 XLM",
  };
}

/** Read everything the page shows. Runs in the browser and in node. */
export async function scanMainnet(
  chain: Chain,
  onProgress?: (msg: string) => void,
  known?: Parameters<typeof scanOthers>[2],
): Promise<Snapshot> {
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
  const others = await scanOthers(chain, tokens, known, say);
  return {
    ...others,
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
