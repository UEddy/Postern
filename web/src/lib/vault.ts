// Reads and actions for one Postern vault on testnet.
import { Address, Asset, Contract, Keypair, Operation, nativeToScVal, scValToNative, xdr } from "@stellar/stellar-sdk";
import { Chain, addr, asAddr, big, i128, sep40 } from "./chain.ts";
import { burnerFrom, friendbot, send, type Signer } from "./wallet.ts";

export interface Deployment {
  network: "testnet";
  created: string;
  contracts: Record<string, string>;
  assets?: Record<string, { code: string; issuer: string }>;
  key_transactions?: Record<string, string>;
}

export interface Signal {
  rule: string;
  severity: number;
  value: bigint;
  limit: bigint;
  shared_risk: boolean;
}
export interface AdapterView {
  adapter: string;
  target: string;
  status: number;
  limit: bigint;
  value: bigint;
  readable: boolean;
  signals: Signal[];
  first_seen: Record<string, number>;
  clear_since: number;
  screen?: { pass: boolean; reasons: string[]; warnings: string[] };
}
export interface Receipt {
  id: number;
  adapter: string;
  target: string;
  ledger: number;
  timestamp: bigint;
  severity: number;
  signals: Signal[];
  share_bps: number;
  tokens: string[];
  amounts: bigint[];
  position_out: bigint;
  position_left: bigint;
  bounty: bigint;
  caller: string;
  moved?: bigint;
}
export interface Tier {
  name: string;
  hold_ledgers: number;
  max_gap_ledgers: number;
  reopen_ledgers: number;
  stage_bps: number;
  stage_interval: number;
  bounty_bps: number;
  bounty_cap: bigint;
  fee_bps: number;
  move_on_exit: boolean;
  /** Largest share of the vault one adapter may hold, in bps (vaults deployed before it existed have none). */
  max_share_bps?: number;
}
export interface VaultState {
  ledger: number;
  tier: Tier;
  underlying: string;
  nav: bigint;
  idle: bigint;
  totalShares: bigint;
  adapters: AdapterView[];
  receipts: Receipt[];
  basket: string[];
  /** Adapters that cannot be read now; while above 0, `withdraw` stops and
   *  `withdraw_now` is the way out, and `nav` counts only what can be read. */
  unreadable: number;
}
export interface UserState {
  address: string;
  funded: boolean;
  trustline: boolean;
  balance: bigint;
  shares: bigint;
  value: bigint;
  owed: Record<string, bigint>;
  faucetClaimed: boolean;
}

export async function readVault(chain: Chain, vault: string): Promise<VaultState> {
  const [ledger, tier, underlying, nav, idle, totalShares, adapters, count, basket] = await Promise.all([
    chain.latestLedger(),
    chain.view<Tier>(vault, "tier"),
    chain.view<string>(vault, "underlying"),
    chain.tryView<bigint>(vault, "nav"),
    chain.view<bigint>(vault, "idle"),
    chain.view<bigint>(vault, "total_shares"),
    chain.view<any[]>(vault, "adapters"),
    chain.view<number>(vault, "receipt_count"),
    chain.view<any[]>(vault, "basket"),
  ]);
  const views: AdapterView[] = await Promise.all(
    adapters.map(async (a: any) => ({
      ...a,
      adapter: asAddr(a.adapter),
      target: asAddr(a.target),
      screen: await chain.tryView(asAddr(a.adapter), "screen"),
    })),
  );
  const unreadable = views.filter((a) => !a.readable).length;
  // `nav` reverts while an adapter cannot be read; show what can be read
  const readNav = big(idle) + views.filter((a) => a.readable).reduce((t, a) => t + big(a.value), 0n);
  const ids = Array.from({ length: Number(count) }, (_, i) => i).reverse().slice(0, 25);
  const receipts = await Promise.all(ids.map((id) => chain.view<Receipt>(vault, "receipt", [nativeToScVal(id, { type: "u32" })])));
  return {
    ledger: ledger.sequence,
    tier,
    underlying: asAddr(underlying),
    nav: nav === undefined ? readNav : big(nav),
    idle: big(idle),
    totalShares: big(totalShares),
    adapters: views,
    receipts,
    basket: basket.map(asAddr),
    unreadable,
  };
}

export async function readUser(
  chain: Chain,
  dep: Deployment,
  vault: string,
  underlying: string,
  basket: string[],
  who: string,
  price?: { nav: bigint; totalShares: bigint },
): Promise<UserState> {
  const funded = await chain.server.getAccount(who).then(() => true, () => false);
  const [bal, shares, value, claimed, ...owed] = await Promise.all([
    chain.tryView<bigint>(underlying, "balance", [addr(who)]),
    chain.view<bigint>(vault, "shares", [addr(who)]),
    chain.tryView<bigint>(vault, "value_of", [addr(who)]),
    dep.contracts.faucet ? chain.tryView<boolean>(dep.contracts.faucet, "claimed", [addr(who)]) : Promise.resolve(true),
    ...basket.map((t) => chain.view<bigint>(vault, "owed", [addr(who), addr(t)])),
  ]);
  return {
    address: who,
    funded,
    trustline: bal !== undefined,
    balance: big(bal ?? 0),
    shares: big(shares),
    // value_of reverts while an adapter cannot be read: use the readable price
    value: value !== undefined ? big(value) : price && price.totalShares > 0n ? (big(shares) * price.nav) / price.totalShares : 0n,
    owed: Object.fromEntries(basket.map((t, i) => [t, big(owed[i])])),
    faucetClaimed: Boolean(claimed),
  };
}

const call = (c: string, fn: string, ...args: any[]) => new Contract(c).call(fn, ...args);

/** Fund (friendbot), add the dUSDC trustline and claim from the faucet, as needed. */
export async function getTestFunds(chain: Chain, dep: Deployment, signer: Signer, u: UserState, step: (s: string) => void) {
  if (!u.funded) {
    step("Funding the account with testnet XLM");
    await friendbot(signer.address);
  }
  const a = dep.assets?.dUSDC;
  if (!u.trustline && a) {
    step("Adding the dUSDC trustline");
    await send(chain, signer, Operation.changeTrust({ asset: new Asset(a.code, a.issuer) }), true);
  }
  if (!u.faucetClaimed && dep.contracts.faucet) {
    step("Claiming 1,000 dUSDC from the demo faucet");
    await send(chain, signer, call(dep.contracts.faucet, "claim", addr(signer.address)));
  }
}

/**
 * The demo oracle is a mock whose prices go stale after 15 minutes. Before a
 * step that reads prices, a throwaway keeper restamps the admin's last prices
 * (same prices, new time). Real deployments read a real oracle.
 */
export async function keepDemoPricesFresh(chain: Chain, dep: Deployment, step: (s: string) => void) {
  const o = dep.contracts.oracle;
  const assets = [dep.contracts.dUSDC, dep.contracts.xlm].filter(Boolean);
  if (!o || !assets.length) return;
  const stale = [];
  for (const a of assets) if ((await chain.tryView(o, "lastprice", [sep40(a)])) == null) stale.push(a);
  if (!stale.length) return;
  step("Restamping the demo oracle's prices");
  const kp = keeperKey();
  if (!(await chain.server.getAccount(kp.publicKey()).then(() => true, () => false))) await friendbot(kp.publicKey());
  const k = burnerFrom(kp);
  for (const a of stale) await send(chain, k, call(o, "restamp", addr(a)));
}

function keeperKey(): Keypair {
  const K = "postern.keeper.testnet";
  // In node (the parity script) there is no sessionStorage: use a fresh key.
  const store = typeof sessionStorage === "undefined" ? null : sessionStorage;
  let s = store?.getItem(K) ?? null;
  if (!s) {
    s = Keypair.random().secret();
    store?.setItem(K, s);
  }
  return Keypair.fromSecret(s);
}

export const deposit = (chain: Chain, s: Signer, vault: string, amount: bigint) =>
  send(chain, s, call(vault, "deposit", addr(s.address), i128(amount)));
export const withdraw = (chain: Chain, s: Signer, vault: string, shares: bigint) =>
  send(chain, s, call(vault, "withdraw", addr(s.address), i128(shares)));
/** Leave while an adapter cannot be read: gives up the share of that position. */
export const withdrawNow = (chain: Chain, s: Signer, vault: string, shares: bigint) =>
  send(chain, s, call(vault, "withdraw_now", addr(s.address), i128(shares)));
export const claim = (chain: Chain, s: Signer, vault: string) => send(chain, s, call(vault, "claim", addr(s.address)));
export const poke = (chain: Chain, s: Signer, vault: string) => send(chain, s, call(vault, "poke", addr(s.address)));

export function statementCsv(vault: string, receipts: Receipt[], names: Record<string, string>): string {
  const head = ["receipt", "ledger", "time_utc", "pool", "pool_contract", "exit", "rules", "share_bps", "position_out", "position_left", "bounty", "tokens", "amounts", "caller"];
  const rows = receipts.map((r) => [
    r.id,
    r.ledger,
    new Date(Number(r.timestamp) * 1000).toISOString(),
    names[asAddr(r.target)] ?? "",
    asAddr(r.target),
    r.severity === 2 ? "full" : "staged",
    r.signals.map((s) => `${s.rule}=${s.value}/${s.limit}`).join(" "),
    r.share_bps,
    units7(r.position_out),
    units7(r.position_left),
    units7(r.bounty),
    r.tokens.map(asAddr).join(" "),
    r.amounts.map((a) => units7(a)).join(" "),
    asAddr(r.caller),
  ]);
  const esc = (v: any) => {
    const s = String(v);
    return /[",\n]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s;
  };
  return [`# Postern exit statement, vault ${vault}, testnet`, head.join(","), ...rows.map((r) => r.map(esc).join(","))].join("\n");
}

function units7(v: bigint | number | string) {
  const b = BigInt(v);
  const s = (b < 0n ? -b : b).toString().padStart(8, "0");
  return `${b < 0n ? "-" : ""}${s.slice(0, -7)}.${s.slice(-7)}`;
}

/**
 * The ledger of the vault's latest reading of its pools: every poke (and a
 * deposit or reopen that reads rules) records it per adapter as `last_obs`.
 * Read straight from the vault's storage, so it shows whether a keeper is
 * watching. null when no adapter has been read yet.
 */
export async function lastCheck(chain: Chain, vault: string, adapters: number): Promise<number | null> {
  const keys = Array.from({ length: adapters }, (_, i) =>
    xdr.LedgerKey.contractData(
      new xdr.LedgerKeyContractData({
        contract: new Address(vault).toScAddress(),
        key: xdr.ScVal.scvVec([xdr.ScVal.scvSymbol("State"), xdr.ScVal.scvU32(i)]),
        durability: xdr.ContractDataDurability.persistent,
      }),
    ),
  );
  if (!keys.length) return null;
  const res = await chain.server.getLedgerEntries(...keys);
  let best = 0;
  for (const e of res.entries) {
    try {
      const v = scValToNative((e.val as any).contractData.val);
      best = Math.max(best, Number(v?.last_obs ?? 0));
    } catch {
      // an entry that does not decode is skipped
    }
  }
  return best || null;
}
