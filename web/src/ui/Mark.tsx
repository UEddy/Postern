/** Postern's mark: a bowl, a cord, and the money above it. */
export function Mark({ size = 26 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 32 32" aria-hidden="true">
      <path d="M6 22a10 10 0 0 0 20 0z" fill="var(--bone)" />
      <line x1="16" y1="2" x2="16" y2="13" stroke="var(--cord)" strokeWidth="2.5" />
      <circle cx="16" cy="15" r="3.5" fill="var(--bone)" />
    </svg>
  );
}

export function Wordmark() {
  return (
    <a className="wordmark" href="./index.html" aria-label="Postern home">
      <Mark />
      <span>POSTERN</span>
    </a>
  );
}

/** A pool's state as a cord: taut (in), cut (out), trembling (holding), pulled (exited). */
export function CordGlyph({ state, size = 22 }: { state: "in" | "out" | "holding" | "exited"; size?: number }) {
  const c = state === "in" ? "var(--bone)" : state === "holding" ? "var(--amber)" : state === "exited" ? "var(--cord)" : "var(--ash)";
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" aria-hidden="true">
      {state === "out" ? (
        <>
          <line x1="12" y1="1" x2="12" y2="8" stroke={c} strokeWidth="2" />
          <line x1="12" y1="12" x2="12" y2="16" stroke={c} strokeWidth="2" />
        </>
      ) : state === "exited" ? (
        <line x1="12" y1="1" x2="12" y2="6" stroke={c} strokeWidth="2.5" />
      ) : (
        <line x1="12" y1="1" x2="12" y2="16" stroke={c} strokeWidth="2" />
      )}
      <circle cx="12" cy={state === "exited" ? 8 : 19} r="3.5" fill={state === "exited" ? "var(--cord)" : c} />
    </svg>
  );
}
