export function units(v: bigint | string | number, decimals = 7, maxFrac = 2): string {
  const b = BigInt(v);
  const neg = b < 0n;
  const a = neg ? -b : b;
  const base = 10n ** BigInt(decimals);
  const whole = a / base;
  const frac = a % base;
  let f = frac.toString().padStart(decimals, "0").slice(0, maxFrac);
  f = f.replace(/0+$/, "");
  const w = whole.toLocaleString("en-US");
  return `${neg ? "-" : ""}${w}${f ? "." + f : ""}`;
}

/** Compact money: 86.2M, 453.9K. Input in units already scaled to a float. */
export function compact(n: number): string {
  if (!isFinite(n)) return "n/a";
  const a = Math.abs(n);
  if (a >= 1e9) return (n / 1e9).toFixed(1) + "B";
  if (a >= 1e6) return (n / 1e6).toFixed(1) + "M";
  if (a >= 1e3) return (n / 1e3).toFixed(1) + "K";
  if (a >= 1) return n.toFixed(0);
  return n.toFixed(2);
}

export const pct = (bps: number | null | undefined, digits = 1) =>
  bps === null || bps === undefined ? "n/a" : `${(bps / 100).toFixed(digits)}%`;

export const shortId = (a: string) => (a.length > 12 ? `${a.slice(0, 4)}…${a.slice(-4)}` : a);

export const toNum = (v: bigint | string | number, decimals: number) => Number(BigInt(v)) / 10 ** decimals;

export function ago(iso: string): string {
  const s = Math.max(0, (Date.now() - new Date(iso).getTime()) / 1000);
  if (s < 90) return "just now";
  if (s < 3600) return `${Math.round(s / 60)} min ago`;
  if (s < 86400) return `${Math.round(s / 3600)} h ago`;
  return `${Math.round(s / 86400)} days ago`;
}

/** "4 min ago" from a ledger gap (Stellar closes a ledger about every 5 s). */
export function ledgersAgo(gap: number): string {
  const s = Math.max(0, gap) * 5;
  if (s < 90) return "just now";
  if (s < 5400) return `${Math.round(s / 60)} min ago`;
  return `${Math.round(s / 3600)} h ago`;
}
