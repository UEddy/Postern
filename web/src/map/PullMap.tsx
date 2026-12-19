import { useEffect, useMemo, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { Chain, NETWORKS } from "../lib/chain.ts";
import { issuerPower, scanMainnet, type Snapshot } from "../lib/mainnet.ts";
import { BLEND_STATUS } from "../lib/rules/blend.ts";
import { Arch, Wordmark } from "../ui/Mark.tsx";
import { REASON, SHORT, WARNING } from "../ui/words.ts";
import { compact, pct, shortId, toNum } from "../ui/format.ts";

type Snap = Snapshot & { live?: boolean };
type B = Snap["blend"][number];
type A = Snap["aquarius"][number];
const plain = (s: Snapshot): Snap =>
  JSON.parse(
    JSON.stringify(s, (_k, v) => (typeof v === "bigint" ? v.toString() : v)),
  );
const EXPLORER = NETWORKS.mainnet.explorer;
const DRAW = [0.16, 1, 0.3, 1] as const;

// The worst reason, in four words or fewer.
const WORST: Record<string, string> = {
  not_active: "Pool not active",
  oracle_no_max_age: "No price age limit",
  oracle_age_too_long: "Prices allowed too old",
  collateral_unpriced: "Collateral has no price",
  thin_collateral: "Thin collateral",
  killed: "Switched off",
  empty: "Pool is empty",
  off_peg: "Off peg",
};

export function PullMap() {
  const [snap, setSnap] = useState<Snap | null>(null);
  const [tab, setTab] = useState<"blend" | "aqua">("blend");
  const [open, setOpen] = useState<
    { kind: "blend"; b: B } | { kind: "aqua"; a: A } | null
  >(null);
  const [showAll, setShowAll] = useState(false);

  useEffect(() => {
    let stop = false;
    fetch("./mainnet-snapshot.json")
      .then((r) => (r.ok ? r.json() : null))
      .then((s) => !stop && s && setSnap((cur) => cur ?? s))
      .catch(() => {});
    scanMainnet(
      new Chain("mainnet", import.meta.env.VITE_MAINNET_RPC_URL || undefined),
    )
      .then((s) => !stop && setSnap({ ...plain(s), live: true }))
      .catch(() => {});
    return () => {
      stop = true;
    };
  }, []);

  useEffect(() => {
    const k = (e: KeyboardEvent) => e.key === "Escape" && setOpen(null);
    addEventListener("keydown", k);
    return () => removeEventListener("keydown", k);
  }, []);

  const blend = useMemo(
    () =>
      snap
        ? [...snap.blend].sort(
            (x, y) => Number(y.screen.pass) - Number(x.screen.pass),
          )
        : [],
    [snap],
  );
  const aquaAll = snap?.aquarius ?? [];
  const aquaHeld = useMemo(
    () =>
      aquaAll
        .filter((a) => a.covered)
        .sort((x, y) => Number(y.screen.pass) - Number(x.screen.pass)),
    [aquaAll],
  );
  const unsupported = aquaAll.length - aquaHeld.length;
  const sym = (t: string) => snap?.tokens[t]?.symbol ?? shortId(t);

  const passB = blend.filter((b) => b.screen.pass).length;
  const passA = aquaHeld.filter((a) => a.screen.pass).length;

  return (
    <div className="map">
      <header className="bar">
        <Wordmark />
        <span className="status num">
          {snap?.live ? <i className="dot" /> : null}
          {snap
            ? `${snap.live ? "LIVE" : "SNAPSHOT"} · LEDGER ${snap.ledger.toLocaleString("en-US")}`
            : "READING MAINNET"}
        </span>
      </header>

      <section className="lead">
        <h1 className="display">
          {snap ? (
            tab === "blend" ? (
              <>
                <span className="n">{passB}</span> of {blend.length} Blend pools
                pass.
              </>
            ) : (
              <>
                <span className="n">{passA}</span> of {aquaHeld.length} Aquarius
                pools pass.
              </>
            )
          ) : (
            "Reading mainnet."
          )}
        </h1>
        <div className="toggle" role="tablist">
          {(["blend", "aqua"] as const).map((t) => (
            <button
              key={t}
              role="tab"
              aria-selected={tab === t}
              className={tab === t ? "on" : ""}
              onClick={() => setTab(t)}
            >
              {t === "blend" ? "Blend" : "Aquarius"}
              {tab === t && (
                <motion.span
                  layoutId="tabpill"
                  className="pill"
                  transition={{ duration: 0.35, ease: DRAW }}
                />
              )}
            </button>
          ))}
        </div>
      </section>

      <section className="tiles">
        {tab === "blend"
          ? blend.map((b, i) => (
              <Tile
                key={b.pool}
                i={i}
                pass={b.screen.pass}
                name={b.label || shortId(b.pool)}
                family={b.family}
                why={
                  b.screen.pass
                    ? b.screen.warnings.length
                      ? (WARNING[b.screen.warnings[0]] ?? "")
                      : "All four checks pass"
                    : (WORST[b.screen.reasons[0]] ?? b.screen.reasons[0])
                }
                onOpen={() => setOpen({ kind: "blend", b })}
              />
            ))
          : (showAll
              ? [...aquaHeld, ...aquaAll.filter((a) => !a.covered)]
              : aquaHeld
            ).map((a, i) => (
              <Tile
                key={a.pool}
                i={i}
                pass={a.covered && a.screen.pass}
                muted={!a.covered}
                name={a.tokens.map(sym).join(" / ")}
                family={
                  a.kind === "stable"
                    ? "Stable pool"
                    : a.kind === "constant_product"
                      ? "Standard pool"
                      : "Concentrated, no adapter yet"
                }
                why={
                  !a.covered
                    ? "Not supported"
                    : a.screen.pass
                      ? "Swaps and deposits on"
                      : (WORST[a.screen.reasons[0]] ?? a.screen.reasons[0])
                }
                onOpen={() => setOpen({ kind: "aqua", a })}
              />
            ))}
        {tab === "aqua" && unsupported > 0 && (
          <button
            className="textlink more"
            onClick={() => setShowAll((v) => !v)}
          >
            {showAll ? "Hide unsupported" : `Show ${unsupported} unsupported`}
          </button>
        )}
      </section>

      <AnimatePresence>
        {open && snap && (
          <>
            <motion.div
              className="scrim"
              initial={{ opacity: 0 }}
              animate={{ opacity: 1 }}
              exit={{ opacity: 0 }}
              onClick={() => setOpen(null)}
            />
            <motion.aside
              className="sheet"
              role="dialog"
              aria-modal="true"
              initial={{ x: "100%" }}
              animate={{ x: 0 }}
              exit={{ x: "100%" }}
              transition={{ duration: 0.45, ease: DRAW }}
            >
              <button
                className="close"
                onClick={() => setOpen(null)}
                aria-label="Close"
              >
                ×
              </button>
              {open.kind === "blend" ? (
                <BlendSheet b={open.b} snap={snap} />
              ) : (
                <AquaSheet a={open.a} snap={snap} />
              )}
            </motion.aside>
          </>
        )}
      </AnimatePresence>
    </div>
  );
}

function Tile(p: {
  i: number;
  pass: boolean;
  muted?: boolean;
  name: string;
  family: string;
  why: string;
  onOpen: () => void;
}) {
  return (
    <motion.button
      className={`tile ${p.pass ? "in" : "out"} ${p.muted ? "muted" : ""}`}
      onClick={p.onOpen}
      initial={{ opacity: 0, y: 16 }}
      animate={{ opacity: 1, y: 0 }}
      transition={{
        delay: Math.min(p.i, 12) * 0.04,
        duration: 0.5,
        ease: DRAW,
      }}
    >
      <span className="tile-top">
        <Arch state={p.pass ? "open" : "bricked"} />
        <span className="verdict">
          {p.muted ? "NO ADAPTER" : p.pass ? "ENTER" : "STAY OUT"}
        </span>
      </span>
      <span className="tile-name">{p.name}</span>
      <span className="tile-why">
        {p.pass && p.why ? `Note: ${p.why}` : p.why}
      </span>
      <span className="tile-fam">{p.family}</span>
    </motion.button>
  );
}

function Check({
  ok,
  label,
  detail,
}: {
  ok: boolean;
  label: string;
  detail?: string;
}) {
  return (
    <li className={ok ? "ok" : "no"}>
      <span className="mark">{ok ? "PASS" : "FAIL"}</span>
      <span>
        {label}
        {detail && <small>{detail}</small>}
      </span>
    </li>
  );
}

function BlendSheet({ b, snap }: { b: B; snap: Snap }) {
  const r = new Set(b.screen.reasons);
  const odec = b.oracleDecimals ?? 7;
  const value = b.reserves.reduce(
    (s, x) =>
      s + (x.price ? toNum(x.supplied, x.decimals) * toNum(x.price, odec) : 0),
    0,
  );
  return (
    <div className="sheet-body">
      <p className="fam">{b.family}</p>
      <h2 className="display">{b.label || shortId(b.pool)}</h2>
      <p className="ash">
        ${compact(value)} supplied ·{" "}
        {BLEND_STATUS[b.status] ?? `status ${b.status}`}
      </p>
      <ul className="checks">
        <Check ok={!r.has("not_active")} label="Pool is active" />
        <Check
          ok={!r.has("oracle_no_max_age") && !r.has("oracle_age_too_long")}
          label="Oracle refuses old prices"
          detail={
            b.oracleMaxAge
              ? `Max age ${Number(b.oracleMaxAge) / 60} min`
              : "No max age"
          }
        />
        <Check
          ok={!r.has("thin_collateral")}
          label="Collateral is deep"
          detail={`Thin assets may back at most ${snap.tier.exposureBps / 100}% of borrowing`}
        />
        <Check
          ok={!r.has("collateral_unpriced")}
          label="Every collateral has a price"
        />
      </ul>
      {b.screen.warnings.map((w) => (
        <p key={w} className="warn">
          {WARNING[w] ?? w}
        </p>
      ))}
      <p className="sub">Backstop queue</p>
      <p className="big num">{pct(b.q4wBps, 2)}</p>
      <p className="ash small">Postern stages out at 10% and leaves at 25%.</p>
      <p className="sub">Assets</p>
      <table>
        <tbody>
          {b.reserves.map((x) => (
            <tr key={x.asset}>
              <td>
                {snap.tokens[x.asset]?.symbol ?? shortId(x.asset)}
                <Power t={snap.tokens[x.asset]} />
              </td>
              <td className="num r">
                {compact(toNum(x.supplied, x.decimals))}
              </td>
              <td className="num r ash">
                {x.utilBps === null ? "" : `${pct(x.utilBps, 0)} lent`}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      <a
        className="textlink addr num"
        href={`${EXPLORER}/contract/${b.pool}`}
        target="_blank"
        rel="noreferrer"
      >
        {shortId(b.pool)} on Stellar Expert
      </a>
    </div>
  );
}

function AquaSheet({ a, snap }: { a: A; snap: Snap }) {
  const r = new Set(a.screen.reasons);
  const sym = (t: string) => snap.tokens[t]?.symbol ?? shortId(t);
  const dec = (t: string) => snap.tokens[t]?.decimals ?? 7;
  return (
    <div className="sheet-body">
      <p className="fam">Aquarius · {a.kind.replace("_", " ")}</p>
      <h2 className="display">{a.tokens.map(sym).join(" / ")}</h2>
      {!a.covered ? (
        <p className="ash">Concentrated pools have no Postern adapter yet.</p>
      ) : (
        <ul className="checks">
          <Check ok={!r.has("killed")} label="Swaps and deposits are on" />
          <Check ok={!r.has("empty")} label="Pool holds reserves" />
          {a.pegged && (
            <Check
              ok={!r.has("off_peg")}
              label="Quotes near one to one"
              detail={
                a.driftBps === null ? undefined : `${pct(a.driftBps, 2)} away`
              }
            />
          )}
        </ul>
      )}
      <p className="sub">Reserves</p>
      <table>
        <tbody>
          {a.tokens.map((t, i) => (
            <tr key={t}>
              <td>
                {sym(t)}
                <Power t={snap.tokens[t]} />
              </td>
              <td className="num r">
                {compact(toNum(a.reserves[i] ?? 0, dec(t)))}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      <a
        className="textlink addr num"
        href={`${EXPLORER}/contract/${a.pool}`}
        target="_blank"
        rel="noreferrer"
      >
        {shortId(a.pool)} on Stellar Expert
      </a>
    </div>
  );
}

/** What the issuer can do to a balance, pinned by issuer address. */
function Power({ t }: { t?: Snap["tokens"][string] }) {
  const p = issuerPower(t);
  if (!p) return null;
  return (
    <span className="power" title={`${p.who}, issuer ${t?.issuer}`}>
      {p.power === "freeze" ? "issuer can freeze" : "issuer can claw back"}
    </span>
  );
}

export { REASON, SHORT };
