/** An arch: a rectangle with a semicircle on top. */
export function archPath(x: number, y: number, w: number, h: number): string {
  const r = w / 2;
  return `M${x} ${y + h} V${y + r} A${r} ${r} 0 0 1 ${x + w} ${y + r} V${y + h} Z`;
}

/** Postern's mark: a wall with one lit back gate, low and to the right. */
export function Mark({ size = 26 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 32 32" aria-hidden="true">
      <rect x="4" y="4" width="24" height="24" fill="var(--bone)" />
      <path d="M17 28 V21 A4 4 0 0 1 25 21 V28 Z" fill="var(--torch)" />
    </svg>
  );
}

export function Wordmark({ href = "./index.html" }: { href?: string }) {
  return (
    <a className="wordmark" href={href} aria-label="Postern home">
      <Mark />
      <span>POSTERN</span>
    </a>
  );
}

/** A verdict as an arch: open (enter), bricked up (stay out), lit (exited), amber (danger holding). */
export function Arch({ state, size = 22 }: { state: "open" | "bricked" | "exited" | "holding"; size?: number }) {
  const d = archPath(5, 2, 14, 20);
  if (state === "bricked")
    return (
      <svg width={size} height={size} viewBox="0 0 24 24" aria-hidden="true">
        <path d={d} fill="none" stroke="var(--ash)" strokeWidth="1.6" />
        {[9, 13.5, 18].map((y) => (
          <line key={y} x1="6" x2="18" y1={y} y2={y} stroke="var(--ash)" strokeWidth="1.6" />
        ))}
      </svg>
    );
  const c = state === "exited" ? "var(--torch)" : state === "holding" ? "var(--amber)" : "var(--bone)";
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" aria-hidden="true">
      <path d={d} fill={state === "open" ? "none" : c} stroke={c} strokeWidth="1.6" />
    </svg>
  );
}
