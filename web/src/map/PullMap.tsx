import { useEffect, useMemo, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { Chain, NETWORKS } from "../lib/chain.ts";
import { issuerPower, scanMainnet, type Snapshot } from "../lib/mainnet.ts";
import { BLEND_STATUS } from "../lib/rules/blend.ts";
import { Arch, Wordmark } from "../ui/Mark.tsx";
import { ThemeToggle } from "../ui/Theme.tsx";
import { REASON, SHORT, WARNING } from "../ui/words.ts";
import { compact, pct, shortId, toNum } from "../ui/format.ts";

type Snap = Snapshot & { live?: boolean };
type B = Snap["blend"][number];
type A = Snap["aquarius"][number];
type U = NonNullable<Snap["upshift"]>[number];
type D = NonNullable<Snap["defindex"]>[number];
type P = NonNullable<Snap["soroswap"]>[number];
type Tab = "blend" | "aqua" | "soroswap" | "defindex" | "upshift";
const TABS: { id: Tab; label: string }[] = [
  { id: "blend", label: "Blend family" },
  { id: "aqua", label: "Aquarius" },
  { id: "soroswap", label: "Soroswap" },
  { id: "defindex", label: "DeFindex" },
  { id: "upshift", label: "Upshift" },
];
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
  paused: "Vault paused",
  admin_pending: "Admin change pending",
  strategy_paused: "Strategy paused",
  strategy_pool_not_active: "Money in a pool not active",
  no_code: "No contract code",
  issuer_freeze: "Issuer froze its balance",
  code_not_pinned: "Code is not the pinned build",
  upgradeable: "Admin can replace the code",
  backstop_thin: "Small backstop",
  backstop_unread: "Backstop size unread",
  oracle_no_decimals: "Oracle decimals unknown",
};

// Short words for warnings on a tile; the pool's sheet has the full text.
const WARN_SHORT: Record<string, string> = {
  single_oracle_source: "one price source",
  operator_reported_aum: "money in operator wallets",
  withdraw_needs_strategy_unwind: "withdrawals unwind strategies",
  empty_strategy_pool_not_active: "empty strategy, pool not active",
  upgradeable: "admin can replace code",
  backstop_thin: "small backstop",
  backstop_unread: "backstop size unread",
  pool_clawback: "code can claw back deposits",
};

/** First reason a tile fails, in plain words. */
function failWhy(reasons: string[]): string {
  const r = reasons[0];
  return WORST[r] ?? SHORT[r] ?? r;
}

/** Every warning on a passing tile, so none hides behind the first. */
function warnWhy(warnings: string[], none: string): string {
  if (!warnings.length) return none;
  const words = warnings.map((w) => WARN_SHORT[w] ?? WARNING[w] ?? w);
  const text = words.join(", ");
  return text.charAt(0).toUpperCase() + text.slice(1);
}

export function PullMap() {
  const [snap, setSnap] = useState<Snap | null>(null);
  const [tab, setTab] = useState<Tab>("blend");
  const [open, setOpen] = useState<
    | { kind: "blend"; b: B }
    | { kind: "aqua"; a: A }
    | { kind: "upshift"; u: U }
    | { kind: "defindex"; d: D }
    | { kind: "soroswap"; p: P }
    | null
  >(null);
  const [showAll, setShowAll] = useState(false);

  useEffect(() => {
    let stop = false;
    // Show the committed snapshot first, then read the same pools live. The
    // snapshot's lists of DeFindex vaults and Soroswap pairs keep the live
    // read to the ones it shows.
    fetch("./mainnet-snapshot.json")
      .then((r) => (r.ok ? r.json() : null))
      .catch(() => null)
      .then((s: Snap | null) => {
        if (stop) return;
        if (s) setSnap((cur) => cur ?? s);
        const known =
          s?.defindex && s.soroswap
            ? {
                defindex: s.defindex.map((d) => d.vault),
                defindexCount: s.defindexCount ?? s.defindex.length,
                soroswap: s.soroswap.map((p) => ({
                  id: p.pair,
                  tokens: p.tokens,
                })),
                soroswapCount: s.soroswapCount ?? s.soroswap.length,
              }
            : undefined;
        return scanMainnet(
          new Chain(
            "mainnet",
            import.meta.env.VITE_MAINNET_RPC_URL || undefined,
          ),
          undefined,
          known,
        ).then((l) => !stop && setSnap({ ...plain(l), live: true }));
      })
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

  const byPass = <T extends { screen: { pass: boolean } }>(xs?: T[]) =>
    [...(xs ?? [])].sort(
      (x, y) => Number(y.screen.pass) - Number(x.screen.pass),
    );
  const upshift = useMemo(() => byPass(snap?.upshift), [snap]);
  const defindex = useMemo(() => byPass(snap?.defindex), [snap]);
  const soroswap = useMemo(() => byPass(snap?.soroswap), [snap]);
  const count = (xs: { screen: { pass: boolean } }[]) => [
    xs.filter((x) => x.screen.pass).length,
    xs.length,
  ];
  const tabCount = (t: Tab) => {
    const xs =
      t === "blend"
        ? blend
        : t === "aqua"
          ? aquaHeld
          : t === "soroswap"
            ? soroswap
            : t === "defindex"
              ? defindex
              : upshift;
    const [p, a] = count(xs);
    return `${p}/${a}`;
  };
  const [nPass, nAll] = count(
    tab === "blend"
      ? blend
      : tab === "aqua"
        ? aquaHeld
        : tab === "soroswap"
          ? soroswap
          : tab === "defindex"
            ? defindex
            : upshift,
  );
  const noun = {
    blend: "lending pools",
    aqua: "Aquarius pools",
    soroswap: "Soroswap pairs",
    defindex: "DeFindex vaults",
    upshift: "Upshift vaults",
  }[tab];
  const big = (d?: { asset: string; amount: bigint | string }) =>
    d
      ? `${compact(toNum(d.amount, snap?.tokens[d.asset]?.decimals ?? 7))} ${sym(d.asset)}`
      : "";
  const sub = snap
    ? {
        blend: "Blend, Templar Precept, BLNT V3 and Orbit pools.",
        aqua: "Pairs that earn AQUA rewards.",
        soroswap: `${snap.soroswap?.length ?? 0} of ${snap.soroswapCount ?? 0} factory pairs hold ${snap.threshold ?? "material funds"}.`,
        defindex: `${snap.defindex?.length ?? 0} of ${snap.defindexCount ?? 0} factory vaults hold ${snap.threshold ?? "material funds"}.`,
        upshift: "Gami Labs and DeFi Hub vaults that run Upshift's code.",
      }[tab]
    : "";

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
        <ThemeToggle />
      </header>

      <section className="lead">
        <div>
          <h1 className="display">
            {snap ? (
              <>
                <span className="count">
                  <span className="n">{nPass}</span> of {nAll}
                </span>
                <span className="noun">{noun} pass.</span>
              </>
            ) : (
              "Reading mainnet."
            )}
          </h1>
          <p className="lead-sub">{sub}</p>
        </div>
        <div className="toggle" role="tablist">
          {TABS.map(({ id: t, label }) => (
            <button
              key={t}
              role="tab"
              aria-selected={tab === t}
              className={tab === t ? "on" : ""}
              onClick={() => setTab(t)}
            >
              {label}
              {snap && <span className="tab-n num"> {tabCount(t)}</span>}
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
                name={blendName(b)}
                family={b.family}
                why={
                  b.screen.pass
                    ? warnWhy(b.screen.warnings, "Every check passes")
                    : failWhy(b.screen.reasons)
                }
                onOpen={() => setOpen({ kind: "blend", b })}
              />
            ))
          : tab === "upshift"
            ? upshift.map((u, i) => (
                <Tile
                  key={u.vault}
                  i={i}
                  pass={u.screen.pass}
                  name={u.name || shortId(u.vault)}
                  family={`${u.family} · ${big({ asset: u.asset, amount: u.totalAssets })}`}
                  why={
                    u.screen.pass
                      ? warnWhy(u.screen.warnings, "")
                      : failWhy(u.screen.reasons)
                  }
                  onOpen={() => setOpen({ kind: "upshift", u })}
                />
              ))
            : tab === "defindex"
              ? defindex.map((d, i) => (
                  <Tile
                    key={d.vault}
                    i={i}
                    pass={d.screen.pass}
                    name={(d.name || shortId(d.vault)).replace(
                      /^DeFindex-Vault-/i,
                      "",
                    )}
                    family={d.assets
                      .map((a) => big({ asset: a.asset, amount: a.total }))
                      .join(" + ")}
                    why={
                      d.screen.pass
                        ? warnWhy(d.screen.warnings, "")
                        : failWhy(d.screen.reasons)
                    }
                    onOpen={() => setOpen({ kind: "defindex", d })}
                  />
                ))
              : tab === "soroswap"
                ? soroswap.map((p, i) => (
                    <Tile
                      key={p.pair}
                      i={i}
                      pass={p.screen.pass}
                      name={p.tokens.map(sym).join(" / ")}
                      family={p.tokens
                        .map((t, k) => big({ asset: t, amount: p.reserves[k] }))
                        .join(" + ")}
                      why={
                        p.screen.pass
                          ? ""
                          : failWhy(p.screen.reasons)
                      }
                      onOpen={() => setOpen({ kind: "soroswap", p })}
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
                            : failWhy(a.screen.reasons)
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
              ) : open.kind === "aqua" ? (
                <AquaSheet a={open.a} snap={snap} />
              ) : open.kind === "upshift" ? (
                <UpshiftSheet u={open.u} snap={snap} />
              ) : open.kind === "defindex" ? (
                <DfxSheet d={open.d} snap={snap} />
              ) : (
                <PairSheet p={open.p} snap={snap} />
              )}
            </motion.aside>
          </>
        )}
      </AnimatePresence>
    </div>
  );
}

// "Fixed" alone is ambiguous across forks, so a fork's name leads with its family.
function blendName(b: B) {
  const label = (b.label || shortId(b.pool)).replace(/ - /g, " · ");
  if (
    b.family.startsWith("Blend") ||
    b.family
      .split(" ")
      .some((w) => label.toLowerCase().includes(w.toLowerCase()))
  )
    return label;
  return `${b.family} ${label}`;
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
          Note: {WARNING[w] ?? w}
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

function Holdings({
  rows,
  snap,
}: {
  rows: { asset: string; amount: bigint | string; note?: string }[];
  snap: Snap;
}) {
  return (
    <table>
      <tbody>
        {rows.map((x, i) => (
          <tr key={`${x.asset}${i}`}>
            <td>
              {snap.tokens[x.asset]?.symbol ?? shortId(x.asset)}
              <Power t={snap.tokens[x.asset]} />
            </td>
            <td className="num r">
              {compact(toNum(x.amount, snap.tokens[x.asset]?.decimals ?? 7))}
            </td>
            <td className="num r ash">{x.note ?? ""}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

function Explorer({ id }: { id: string }) {
  return (
    <a
      className="textlink addr num"
      href={`${EXPLORER}/contract/${id}`}
      target="_blank"
      rel="noreferrer"
    >
      {shortId(id)} on Stellar Expert
    </a>
  );
}

function UpshiftSheet({ u, snap }: { u: U; snap: Snap }) {
  const r = new Set(u.screen.reasons);
  return (
    <div className="sheet-body">
      <p className="fam">Upshift code · {u.family}</p>
      <h2 className="display">{u.name || shortId(u.vault)}</h2>
      <ul className="checks">
        <Check ok={!r.has("paused")} label="Vault is not paused" />
        <Check ok={!r.has("admin_pending")} label="No admin change pending" />
        <Check
          ok={!r.has("issuer_freeze")}
          label="Issuer has not frozen the vault"
        />
      </ul>
      {u.screen.warnings.map((w) => (
        <p key={w} className="warn">
          Note: {WARNING[w] ?? w}
        </p>
      ))}
      <p className="sub">Holdings</p>
      <Holdings
        rows={[
          { asset: u.asset, amount: u.totalAssets, note: "reported" },
          { asset: u.asset, amount: u.idle, note: "idle in the vault" },
        ]}
        snap={snap}
      />
      <p className="ash small">
        Postern can only exit from the idle part; the rest waits in the vault's
        queue.
      </p>
      <Explorer id={u.vault} />
    </div>
  );
}

function DfxSheet({ d, snap }: { d: D; snap: Snap }) {
  const r = new Set(d.screen.reasons);
  return (
    <div className="sheet-body">
      <p className="fam">DeFindex vault</p>
      <h2 className="display">
        {(d.name || shortId(d.vault)).replace(/^DeFindex-Vault-/i, "")}
      </h2>
      <ul className="checks">
        <Check
          ok={!r.has("strategy_paused")}
          label="No strategy is paused"
          detail={`${d.assets.reduce((n, a) => n + a.strategies.length, 0)} strategies`}
        />
        <Check
          ok={!r.has("strategy_pool_not_active")}
          label="Every pool holding its money is active"
          detail={
            d.pools?.length
              ? `${d.pools.length} ${d.pools.length === 1 ? "pool" : "pools"} behind its strategies`
              : "no Blend-interface pool behind its strategies"
          }
        />
        <Check
          ok={!r.has("issuer_freeze")}
          label="Issuer has not frozen the vault"
        />
      </ul>
      {d.screen.warnings.map((w) => (
        <p key={w} className="warn">
          Note: {WARNING[w] ?? w}
        </p>
      ))}
      <p className="sub">Holdings</p>
      <Holdings
        rows={d.assets.map((a) => ({
          asset: a.asset,
          amount: a.total,
          note: `${a.strategies.map((s) => s.name).join(", ")}`,
        }))}
        snap={snap}
      />
      <Explorer id={d.vault} />
    </div>
  );
}

function PairSheet({ p, snap }: { p: P; snap: Snap }) {
  const r = new Set(p.screen.reasons);
  return (
    <div className="sheet-body">
      <p className="fam">Soroswap pair</p>
      <h2 className="display">
        {p.tokens.map((t) => snap.tokens[t]?.symbol ?? shortId(t)).join(" / ")}
      </h2>
      <ul className="checks">
        <Check ok={!r.has("empty")} label="Pair holds reserves" />
        <Check
          ok={!r.has("issuer_freeze")}
          label="Issuer has not frozen the pair"
        />
      </ul>
      <p className="ash small">
        Price jumps and fast drains are measured against a reading the adapter
        stores once it holds the pair.
      </p>
      <p className="sub">Reserves</p>
      <Holdings
        rows={p.tokens.map((t, k) => ({ asset: t, amount: p.reserves[k] }))}
        snap={snap}
      />
      <Explorer id={p.pair} />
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
