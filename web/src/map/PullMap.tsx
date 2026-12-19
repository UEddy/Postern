import { useEffect, useMemo, useState } from "react";
import { Chain, NETWORKS } from "../lib/chain.ts";
import { scanMainnet, type Snapshot } from "../lib/mainnet.ts";
import { BLEND_STATUS } from "../lib/rules/blend.ts";
import { Cord, Mark } from "../ui/Mark.tsx";
import { REASON, SHORT, WARNING } from "../ui/words.ts";
import { ago, compact, pct, shortId, toNum, units } from "../ui/format.ts";

type Snap = Snapshot & { live?: boolean };
const plain = (s: Snapshot): Snap => JSON.parse(JSON.stringify(s, (_k, v) => (typeof v === "bigint" ? v.toString() : v)));
const EXPLORER = NETWORKS.mainnet.explorer;

export function PullMap() {
  const [snap, setSnap] = useState<Snap | null>(null);
  const [progress, setProgress] = useState<string>("Loading the last snapshot");
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let stop = false;
    fetch("./mainnet-snapshot.json")
      .then((r) => (r.ok ? r.json() : null))
      .then((s) => !stop && s && setSnap(s))
      .catch(() => {});
    const chain = new Chain("mainnet", import.meta.env.VITE_MAINNET_RPC_URL || undefined);
    scanMainnet(chain, (m) => !stop && setProgress(m))
      .then((s) => {
        if (stop) return;
        setSnap({ ...plain(s), live: true });
        setProgress("");
      })
      .catch((e) => !stop && setError(String(e?.message ?? e)));
    return () => {
      stop = true;
    };
  }, []);

  return (
    <div className="page">
      <TopBar snap={snap} progress={progress} error={error} />
      <Hero snap={snap} />
      <Screen snap={snap} />
      {snap ? <BlendSection snap={snap} /> : <Skeleton />}
      {snap && <AquaSection snap={snap} />}
      <Method snap={snap} />
    </div>
  );
}

function TopBar({ snap, progress, error }: { snap: Snap | null; progress: string; error: string | null }) {
  return (
    <header className="topbar">
      <a className="brand" href="./index.html">
        <Mark size={30} />
        <span className="wordmark">Ripcord</span>
      </a>
      <nav>
        <a href="./index.html" aria-current="page">
          Pull map
        </a>
        <a href="./embed.html">Widget</a>
      </nav>
      <div className="netpill" title={error ?? progress}>
        {error ? (
          <span className="chip bad">live read failed, showing snapshot</span>
        ) : snap?.live ? (
          <>
            <span className="live-dot" />
            <span className="mono">Mainnet · ledger {snap.ledger.toLocaleString("en-US")}</span>
          </>
        ) : (
          <span className="mono muted">{progress || "Reading mainnet"}…</span>
        )}
      </div>
    </header>
  );
}

function Hero({ snap }: { snap: Snap | null }) {
  const blendPass = snap?.blend.filter((b) => b.screen.pass).length ?? 0;
  const covered = snap?.aquarius.filter((a) => a.covered) ?? [];
  const aquaPass = covered.filter((a) => a.screen.pass).length;
  return (
    <section className="hero">
      <div className="hero-copy">
        <p className="eyebrow">Exit layer for Stellar DeFi</p>
        <h1 className="display">
          <span className="nw">Every position</span>
          <br />
          <span className="nw">
            needs a <span className="red">ripcord.</span>
          </span>
        </h1>
        <p className="lede">
          Ripcord holds your deposit in Blend, Aquarius, Soroswap, DeFindex and Upshift, watches each protocol's own
          contracts, and pulls the money out on chain once a danger sign has held for a while. No admin key, no
          off-chain bot you have to trust. Anyone can trigger the exit and earn a small, capped fee.
        </p>
        <p className="lede small">
          This page reads Stellar mainnet from your browser and shows what Ripcord's Conservative tier would do in
          each pool right now.
        </p>
      </div>
      <div className="hero-art" aria-hidden="true">
        <Canopy />
        <div className="tally">
          <div>
            <b className="num">{snap ? `${blendPass}/${snap.blend.length}` : "…"}</b>
            <span>Blend-family pools pass the screen</span>
          </div>
          <div>
            <b className="num">{snap ? `${aquaPass}/${covered.length}` : "…"}</b>
            <span>Aquarius pools Ripcord can hold pass</span>
          </div>
        </div>
      </div>
    </section>
  );
}

function Canopy() {
  return (
    <svg viewBox="0 0 420 360" className="canopy">
      <path d="M20 170a190 170 0 0 1 380 0z" fill="var(--cord)" />
      <path d="M20 170a190 170 0 0 1 380 0" fill="none" stroke="var(--ink)" strokeWidth="3" />
      {[83, 146, 210, 274, 337].map((x) => (
        <path key={x} d={`M${x} 170 Q ${x} 60 210 18`} fill="none" stroke="var(--cord-deep)" strokeWidth="2" opacity=".55" />
      ))}
      {[20, 83, 146, 274, 337, 400].map((x) => (
        <line key={x} x1={x} y1="170" x2="210" y2="318" stroke="var(--ink)" strokeWidth="2" />
      ))}
      <rect x="196" y="312" width="28" height="22" rx="11" fill="none" stroke="var(--ink)" strokeWidth="5" />
      <line x1="210" y1="334" x2="210" y2="360" stroke="var(--cord)" strokeWidth="5" />
    </svg>
  );
}

function Screen({ snap }: { snap: Snap | null }) {
  const t = snap?.tier;
  const sym = (a: string) => snap?.tokens[a]?.symbol ?? shortId(a);
  const rules = [
    ["Active", "The pool must be Active. On ice, frozen or in setup: Ripcord stays out."],
    ["Fresh prices", `The pool's oracle must refuse prices older than ${t ? t.maxOracleAge / 60 : 15} minutes.`],
    [
      "Deep collateral",
      `Collateral outside ${t ? t.allow.map(sym).join(", ") : "XLM, USDC, EURC"} may back at most ${t ? t.exposureBps / 100 : 5}% of what can be borrowed. This is the rule that keeps a deposit out of a YieldBlox-style setup.`,
    ],
    ["On peg", `Stable AMM pairs must quote within ${t ? t.driftLimitBps / 100 : 3}% of 1:1, with swaps and deposits switched on.`],
  ];
  return (
    <section className="screen">
      <div className="screen-head">
        <p className="eyebrow">The entry screen · {t?.name ?? "Conservative"} tier</p>
        <h2 className="display">Four checks before a single unit goes in.</h2>
      </div>
      <ol className="rules">
        {rules.map(([h, p], i) => (
          <li key={h}>
            <span className="rule-n num">0{i + 1}</span>
            <h3>{h}</h3>
            <p>{p}</p>
          </li>
        ))}
      </ol>
    </section>
  );
}

function BlendSection({ snap }: { snap: Snap }) {
  return (
    <section className="block">
      <div className="block-head">
        <p className="eyebrow">Lending · Blend v2 and v2.1, Templar Precept, BLNT V3</p>
        <h2 className="display">Blend family</h2>
        <p className="muted">
          Pools from Blend's reward zone, Blend's own deployment list, and the Precept and BLNT pools found on chain.
          Each verdict is the adapter's <code>screen()</code>, recomputed from mainnet reads. The bar under each pool is
          its backstop withdrawal queue: Ripcord stages out at <b className="o">10%</b> and leaves in full at{" "}
          <b className="c">25%</b>, before Blend itself puts the pool on ice at 30% or freezes it at 60%.
        </p>
      </div>
      <div className="pools">
        {snap.blend.map((b) => (
          <BlendCard key={b.pool} b={b} snap={snap} />
        ))}
        {snap.blendErrors.map((e) => (
          <article key={e.id} className="pool unreadable">
            <header>
              <p className="eyebrow">{e.family}</p>
              <h3>{shortId(e.id)}</h3>
            </header>
            <p className="muted">Could not be read: {e.error}</p>
          </article>
        ))}
      </div>
    </section>
  );
}

function BlendCard({ b, snap }: { b: Snap["blend"][number]; snap: Snap }) {
  const odec = b.oracleDecimals ?? 7;
  const value = useMemo(
    () =>
      b.reserves.reduce((s, r) => s + (r.price ? toNum(r.supplied, r.decimals) * toNum(r.price, odec) : 0), 0),
    [b, odec],
  );
  const borrowable = toNum(b.borrowable, odec);
  const thinLimit = snap.tier.exposureBps / 10_000;
  const status = BLEND_STATUS[b.status] ?? `status ${b.status}`;
  const pass = b.screen.pass;
  return (
    <article className={`pool ${pass ? "pass" : "fail"}`}>
      <div className="cordline" />
      <header>
        <div>
          <p className="eyebrow">
            {b.family} · <a href={`${EXPLORER}/contract/${b.pool}`} target="_blank" rel="noreferrer">{shortId(b.pool)}</a>
          </p>
          <h3>{b.label || "Unnamed pool"}</h3>
        </div>
        <div className={`stamp ${pass ? "in" : "out"}`}>
          <Cord state={pass ? "open" : "out"} size={30} />
          <span>{pass ? "Would enter" : "Stays out"}</span>
        </div>
      </header>

      <dl className="facts">
        <div>
          <dt>Status</dt>
          <dd className={b.status > 1 ? "bad" : ""}>{status}</dd>
        </div>
        <div>
          <dt>Supplied</dt>
          <dd className="num">${compact(value)}</dd>
        </div>
        <div>
          <dt>Oracle max age</dt>
          <dd className="num">{b.oracleMaxAge ? `${Number(b.oracleMaxAge) / 60} min` : "none"}</dd>
        </div>
        <div>
          <dt>Backstop queue</dt>
          <dd className="num">{pct(b.q4wBps, 2)}</dd>
        </div>
      </dl>

      <Q4w bps={b.q4wBps} />

      {b.screen.reasons.length > 0 && (
        <ul className="reasons">
          {b.screen.reasons.map((r) => (
            <li key={r}>{REASON[r] ?? r}</li>
          ))}
        </ul>
      )}
      {b.screen.warnings.length > 0 && (
        <div className="warns">
          {b.screen.warnings.map((w) => (
            <span className="chip warn" key={w}>
              {WARNING[w] ?? w}
            </span>
          ))}
        </div>
      )}

      <table className="reserves">
        <thead>
          <tr>
            <th>Asset</th>
            <th className="r">Supplied</th>
            <th className="r">Util.</th>
            <th>Collateral weight vs borrowable</th>
          </tr>
        </thead>
        <tbody>
          {b.reserves.map((r) => {
            const share = borrowable > 0 && r.price ? toNum(r.collateralValue, odec) / borrowable : 0;
            const thin = !r.allowed && Number(r.cFactor) > 0 && share > thinLimit;
            return (
              <tr key={r.asset}>
                <td>
                  <span className={`asset ${r.allowed ? "deep" : ""}`}>{snap.tokens[r.asset]?.symbol ?? shortId(r.asset)}</span>
                </td>
                <td className="r num">{compact(toNum(r.supplied, r.decimals))}</td>
                <td className="r num">{pct(r.utilBps, 0)}</td>
                <td>
                  {Number(r.cFactor) === 0 ? (
                    <span className="muted small">not collateral</span>
                  ) : r.allowed ? (
                    <span className="muted small">deep market</span>
                  ) : (
                    <ShareBar share={share} limit={thinLimit} thin={thin} />
                  )}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </article>
  );
}

/** Backstop queue against Ripcord's thresholds and Blend's own. */
function Q4w({ bps }: { bps: number | null }) {
  if (bps === null) return null;
  const v = Math.min(bps / 10_000, 1);
  return (
    <div className="q4w" aria-label={`Backstop queue ${pct(bps)}`}>
      <div className="track">
        <div className="fill" style={{ width: `${Math.max(v * 100, 0.6)}%` }} />
        <span className="tick" style={{ left: "10%" }} title="Ripcord stages out" />
        <span className="tick hard" style={{ left: "25%" }} title="Ripcord exits in full" />
        <span className="tick blend" style={{ left: "30%" }} title="Blend puts the pool on ice" />
        <span className="tick blend" style={{ left: "60%" }} title="Blend freezes the pool" />
      </div>
      <div className="legend mono">
        <span style={{ left: "10%" }} className="o">10</span>
        <span style={{ left: "25%" }} className="c">25</span>
        <span style={{ left: "30%" }}>30</span>
        <span style={{ left: "60%" }}>60</span>
      </div>
    </div>
  );
}

function ShareBar({ share, limit, thin }: { share: number; limit: number; thin: boolean }) {
  const scale = Math.max(limit * 4, share * 1.1);
  return (
    <span className="sharebar" title={`${(share * 100).toFixed(2)}% of borrowable`}>
      <span className="bar">
        <span className={`fill ${thin ? "bad" : ""}`} style={{ width: `${Math.min(share / scale, 1) * 100}%` }} />
        <span className="limit" style={{ left: `${(limit / scale) * 100}%` }} />
      </span>
      <span className={`num small ${thin ? "red" : ""}`}>{(share * 100).toFixed(share < 0.001 ? 3 : 1)}%</span>
    </span>
  );
}

function AquaSection({ snap }: { snap: Snap }) {
  const groups = new Map<string, Snap["aquarius"]>();
  for (const a of snap.aquarius) {
    const k = a.tokens.join(",");
    groups.set(k, [...(groups.get(k) ?? []), a]);
  }
  const sym = (t: string) => snap.tokens[t]?.symbol ?? shortId(t);
  const dec = (t: string) => snap.tokens[t]?.decimals ?? 7;
  const KIND: Record<string, string> = { constant_product: "Standard", stable: "Stable", concentrated: "Concentrated" };
  return (
    <section className="block">
      <div className="block-head">
        <p className="eyebrow">AMM · Aquarius pairs that earn AQUA rewards</p>
        <h2 className="display">Aquarius</h2>
        <p className="muted">
          Ripcord's adapter holds standard and stable pools. Concentrated pools are listed for completeness; there is
          no adapter for them yet.
        </p>
      </div>
      <div className="aqua">
        <table>
          <thead>
            <tr>
              <th>Pair</th>
              <th>Pool</th>
              <th>Kind</th>
              <th className="r">Reserves</th>
              <th className="r">Peg</th>
              <th>Verdict</th>
            </tr>
          </thead>
          <tbody>
            {[...groups.entries()].map(([k, pools]) =>
              pools.map((a, i) => (
                <tr key={a.pool} className={i === 0 ? "first" : ""}>
                  <td>{i === 0 ? <b>{a.tokens.map(sym).join(" / ")}</b> : null}</td>
                  <td className="mono small">
                    <a href={`${EXPLORER}/contract/${a.pool}`} target="_blank" rel="noreferrer">
                      {shortId(a.pool)}
                    </a>
                  </td>
                  <td>{KIND[a.kind] ?? a.kind}</td>
                  <td className="r num small">
                    {a.reserves.map((r, j) => compact(toNum(r, dec(a.tokens[j])))).join(" · ")}
                  </td>
                  <td className="r num small">{a.pegged ? (a.driftBps === null ? "n/a" : pct(a.driftBps, 2)) : ""}</td>
                  <td>
                    {!a.covered ? (
                      <span className="chip">no adapter yet</span>
                    ) : a.screen.pass ? (
                      <span className="chip good">would enter</span>
                    ) : (
                      <span className="chip bad" title={a.screen.reasons.map((r) => REASON[r] ?? r).join(" ")}>
                        stays out: {a.screen.reasons.map((r) => SHORT[r] ?? r).join(", ")}
                      </span>
                    )}
                  </td>
                </tr>
              )),
            )}
          </tbody>
        </table>
      </div>
    </section>
  );
}

function Method({ snap }: { snap: Snap | null }) {
  return (
    <footer className="method">
      <div>
        <p className="eyebrow">How this page works</p>
        <p>
          Your browser calls Soroban RPC ({NETWORKS.mainnet.rpc}) with read-only simulations: pool config, reserves,
          oracle getters, backstop data. Nothing is signed. The rules are a line-for-line port of the adapters'{" "}
          <code>screen()</code>; <code>npm run parity</code> checks the port against the deployed adapter on testnet.
        </p>
      </div>
      <div>
        <p className="eyebrow">What it cannot see</p>
        <p>
          Readings that need an adapter's stored state (a falling supply rate, a price jump against the stored
          reference, a swapped oracle) appear only once an adapter holds the pool. Orbit pools are missing: no source
          for their addresses was found.
        </p>
      </div>
      <div>
        <p className="eyebrow">Data</p>
        <p className="mono small">
          {snap
            ? `${snap.live ? "Live read" : "Snapshot"} at ledger ${snap.ledger.toLocaleString("en-US")}, ${ago(snap.takenAt)}.`
            : "Loading."}{" "}
          Amounts in token units; "$" uses each pool's own oracle prices.
        </p>
      </div>
    </footer>
  );
}

function Skeleton() {
  return (
    <section className="block">
      <div className="pools">
        {[0, 1, 2].map((i) => (
          <article key={i} className="pool skeleton" />
        ))}
      </div>
    </section>
  );
}

export { units };
