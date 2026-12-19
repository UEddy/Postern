/** Ripcord's mark: a canopy, four lines, one point. */
export function Mark({ size = 28, inverted = false }: { size?: number; inverted?: boolean }) {
  const bg = inverted ? "var(--paper)" : "var(--ink)";
  const line = inverted ? "var(--ink)" : "var(--bone)";
  return (
    <svg width={size} height={size} viewBox="0 0 64 64" aria-hidden="true">
      <rect width="64" height="64" rx="14" fill={bg} />
      <path d="M10 30a22 22 0 0 1 44 0z" fill="var(--cord)" />
      <path d="M12 30 32 52M24 30l8 22M40 30l-8 22M52 30 32 52" stroke={line} strokeWidth="2.5" fill="none" />
      <circle cx="32" cy="52" r="3.5" fill={line} />
    </svg>
  );
}

/**
 * The cord: Ripcord's state glyph. Open is a taut cord with its handle;
 * staged is a half canopy; exited is a full canopy.
 */
export function Cord({ state, size = 34 }: { state: "open" | "staged" | "exited" | "out"; size?: number }) {
  const c = state === "exited" ? "var(--cord)" : state === "staged" ? "var(--ochre)" : "var(--ink)";
  return (
    <svg width={size} height={size} viewBox="0 0 40 40" aria-label={state} role="img">
      {state === "open" && (
        <>
          <path d="M20 3v22" stroke={c} strokeWidth="2.5" />
          <rect x="13" y="25" width="14" height="10" rx="5" fill="none" stroke="var(--cord)" strokeWidth="3" />
        </>
      )}
      {state === "out" && (
        <>
          <path d="M20 3v22" stroke="var(--ink-3)" strokeWidth="2.5" strokeDasharray="3 3" />
          <rect x="13" y="25" width="14" height="10" rx="5" fill="none" stroke="var(--ink-3)" strokeWidth="3" />
        </>
      )}
      {state === "staged" && (
        <>
          <path d="M8 18a12 12 0 0 1 12-10v10z" fill={c} />
          <path d="M9 18l11 14M20 18v14" stroke="var(--ink)" strokeWidth="1.5" />
          <circle cx="20" cy="33" r="2.5" fill="var(--ink)" />
        </>
      )}
      {state === "exited" && (
        <>
          <path d="M6 18a14 14 0 0 1 28 0z" fill={c} />
          <path d="M7 18l13 14M15 18l5 14M25 18l-5 14M33 18 20 32" stroke="var(--ink)" strokeWidth="1.5" />
          <circle cx="20" cy="33" r="2.5" fill="var(--ink)" />
        </>
      )}
    </svg>
  );
}
