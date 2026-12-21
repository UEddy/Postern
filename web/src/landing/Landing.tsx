import { useEffect, useRef, useState } from "react";
import {
  animate,
  motion,
  useInView,
  useScroll,
  useTransform,
} from "motion/react";
import { Chain } from "../lib/chain.ts";
import { CONSERVATIVE, blendPools } from "../lib/mainnet.ts";
import { readBlend } from "../lib/rules/blend.ts";
import { Arch, Wordmark, archPath } from "../ui/Mark.tsx";
import dep from "../../../deployments/testnet.json";
import { DRILL } from "../lib/drill.ts";

// Receipt #0 of the recorded testnet run, as `make testnet` wrote it.
const r0 = (dep as any).receipt_0 as { position_out: string } | undefined;
const receiptOut = r0
  ? `${(Number(BigInt(r0.position_out) / 100_000n) / 100).toLocaleString("en-US")} dUSDC`
  : "dUSDC";
import { Hero } from "./Hero.tsx";
import { ThemeToggle } from "../ui/Theme.tsx";

const RISE = [0.16, 1, 0.3, 1] as const;
const SNAP = [0.7, 0, 0.2, 1] as const;

export function Landing() {
  return (
    <main>
      <header className="top">
        <Wordmark />
        <span className="top-r">
          {DRILL && (
            <a className="textlink" href="./drill.html">
              Run the drill
            </a>
          )}
          <a className="textlink" href="./embed.html">
            Try the vault
          </a>
          <ThemeToggle />
        </span>
      </header>
      <Hero />
      <Before />
      <Shift />
      <After />
      <Proof />
      <Judges />
      <Footer />
    </main>
  );
}

/** S2: the dark back gate, nobody answering. */
function Before() {
  const ref = useRef<HTMLElement>(null);
  const { scrollYProgress } = useScroll({
    target: ref,
    offset: ["start end", "end start"],
  });
  const scale = useTransform(scrollYProgress, [0.1, 0.55], [1.4, 1]);
  const seen = useInView(ref, { amount: 0.4 });
  const [marks, setMarks] = useState(0);
  useEffect(() => {
    if (!seen) return;
    const t = setInterval(() => setMarks((m) => (m >= 11 ? m : m + 1)), 1200);
    return () => clearInterval(t);
  }, [seen]);
  return (
    <section className="act before" ref={ref}>
      <div className="act-copy">
        <h2 className="display">Someone has to be awake.</h2>
        <p>Today, an exit depends on who is watching.</p>
      </div>
      <motion.svg
        viewBox="0 0 400 320"
        className="act-art night"
        style={{ scale }}
        aria-hidden="true"
      >
        <rect
          x="20"
          y="20"
          width="360"
          height="300"
          fill="var(--paper)"
          stroke="var(--line)"
          strokeWidth="2"
        />
        <path
          d={archPath(250, 190, 70, 130)}
          fill="var(--void)"
          stroke="var(--line)"
          strokeWidth="2"
        />
        {Array.from({ length: marks }, (_, i) => (
          <motion.line
            key={i}
            x1={60 + (i % 6) * 18 + (i >= 6 ? 6 : 0)}
            x2={60 + (i % 6) * 18 + (i >= 6 ? 6 : 0)}
            y1={70 + Math.floor(i / 6) * 70}
            y2={120 + Math.floor(i / 6) * 70}
            stroke="var(--amber)"
            strokeWidth="5"
            initial={{ scaleY: 0 }}
            animate={{ scaleY: 1 }}
            transition={{ duration: 0.12 }}
            style={{ transformOrigin: `0px ${120 + Math.floor(i / 6) * 70}px` }}
          />
        ))}
      </motion.svg>
    </section>
  );
}

const SIGNS = [
  ["DEPOSITS FROZEN", "New deposits and loans stop. Withdrawals stay open."],
  ["QUEUE RISING", "The pool's backers line up to leave."],
  ["NO PRICE AGE LIMIT", "Old prices can be passed off as new."],
  ["THIN COLLATERAL", "Loans backed by assets nobody can sell."],
  ["DEPEG", "A stable pair stops trading at one to one."],
  ["ISSUER FREEZE", "The token's issuer locks the pool's balance."],
];

/** S3: six arched windows, read from the protocols' own contracts. */
function Shift() {
  const ref = useRef<HTMLDivElement>(null);
  const seen = useInView(ref, { once: true, amount: 0.4 });
  const [hover, setHover] = useState<number | null>(null);
  return (
    <section className="act shift">
      <div className="act-copy">
        <h2 className="display">
          Danger holds. <span className="torch">Money leaves.</span>
        </h2>
        <p>Each sign is read from the protocol's own contracts.</p>
        <p className="hovered">{hover === null ? "\u00a0" : SIGNS[hover][1]}</p>
      </div>
      <div className="windows" ref={ref}>
        {SIGNS.map(([name], i) => (
          <button
            key={name}
            className="window"
            onMouseEnter={() => setHover(i)}
            onMouseLeave={() => setHover(null)}
            onFocus={() => setHover(i)}
            onBlur={() => setHover(null)}
          >
            <svg viewBox="0 0 80 110" className="night" aria-hidden="true">
              <path
                d={archPath(4, 4, 72, 102)}
                fill="var(--void)"
                stroke="var(--line)"
                strokeWidth="2"
              />
              <motion.path
                d={archPath(4, 4, 72, 102)}
                fill="var(--amber)"
                initial={{ clipPath: "inset(100% 0 0 0)" }}
                animate={
                  seen
                    ? {
                        clipPath:
                          hover === i ? "inset(0% 0 0 0)" : "inset(62% 0 0 0)",
                      }
                    : {}
                }
                transition={{
                  delay: hover === null ? 0.3 + i * 0.15 : 0,
                  duration: 0.35,
                  ease: SNAP,
                }}
              />
              <path
                d={archPath(4, 4, 72, 102)}
                fill="none"
                stroke={hover === i ? "var(--amber)" : "var(--ash)"}
                strokeWidth="2"
              />
            </svg>
            <span>{name}</span>
          </button>
        ))}
      </div>
    </section>
  );
}

/** S4: anyone can open the gate. */
function After() {
  const ref = useRef<HTMLDivElement>(null);
  const seen = useInView(ref, { once: true, amount: 0.6 });
  const T = (d: number, extra: object = {}) => ({
    delay: d,
    duration: 0.4,
    ease: RISE,
    ...extra,
  });
  return (
    <section className="act after">
      <div className="act-copy">
        <h2 className="display">Anyone can open the gate.</h2>
        <p>Whoever opens it earns a capped bounty, paid only if the danger lasts.</p>
      </div>
      <div className="gate-scene" ref={ref}>
        <div className="night">
          <svg viewBox="0 0 520 360" aria-hidden="true">
            <line
              x1="0"
              x2="520"
              y1="300"
              y2="300"
              stroke="var(--line)"
              strokeWidth="2"
            />
            <rect
              x="20"
              y="60"
              width="220"
              height="240"
              fill="var(--paper)"
              stroke="var(--line)"
              strokeWidth="2"
            />
            <path d={archPath(150, 200, 60, 100)} fill="var(--void)" />
            <motion.path
              d={archPath(150, 200, 60, 100)}
              fill="var(--torch)"
              initial={{ clipPath: "inset(100% 0 0 0)" }}
              animate={seen ? { clipPath: "inset(0% 0 0 0)" } : {}}
              transition={T(0.6, { duration: 0.3, ease: SNAP })}
            />
            <motion.circle
              cx="120"
              cy="278"
              r="20"
              fill="var(--bone)"
              initial={{ x: 0 }}
              animate={seen ? { x: [0, 60, 210] } : {}}
              transition={T(0.95, { duration: 0.8 })}
            />
            <motion.g
              initial={{ clipPath: "inset(0 0 100% 0)" }}
              animate={seen ? { clipPath: "inset(0 0 0% 0)" } : {}}
              transition={T(1.7, { duration: 0.8 })}
            >
              <path
                d={archPath(290, 40, 200, 220)}
                fill="var(--paper)"
                stroke="var(--line)"
                strokeWidth="2"
              />
              <text
                x="390"
                y="128"
                className="svgmono b"
                style={{ fontSize: 17 }}
                fill="var(--bone)"
                textAnchor="middle"
              >
                EXIT RECEIPT #0
              </text>
              {[
                ["OUT", receiptOut, "var(--bone)"],
                ["BOUNTY", "IF IT LASTS", "var(--bone)"],
              ].map(([k, v, c], i) => (
                <g key={k}>
                  <line
                    x1="310"
                    x2="470"
                    y1={152 + i * 44}
                    y2={152 + i * 44}
                    stroke="var(--line)"
                  />
                  <text
                    x="310"
                    y={176 + i * 44}
                    className="svgmono"
                    style={{ fontSize: 12 }}
                    fill="var(--ash)"
                  >
                    {k}
                  </text>
                  <text
                    x="470"
                    y={176 + i * 44}
                    className="svgmono"
                    style={{ fontSize: 12 }}
                    fill={c}
                    textAnchor="end"
                  >
                    {v}
                  </text>
                </g>
              ))}
            </motion.g>
            <motion.path
              d="M190 160 l22 12 -10 3 -4 10z"
              fill="var(--bone)"
              initial={{ opacity: 0, x: 60, y: -60 }}
              animate={seen ? { opacity: 1, x: 0, y: 0 } : {}}
              transition={T(0.1, { duration: 0.5 })}
            />
          </svg>
        </div>
        <a
          className="receipt-src num"
          href={`https://stellar.expert/explorer/testnet/tx/${dep.key_transactions.poke_2_exit}`}
          target="_blank"
          rel="noreferrer"
        >
          See receipt #0 on testnet
        </a>
      </div>
    </section>
  );
}

/** S5: one real number, read from mainnet. */
function Proof() {
  const [pass, setPass] = useState<number | null>(null);
  const [total, setTotal] = useState<number | null>(null);
  const [ledger, setLedger] = useState<number | null>(null);
  const [live, setLive] = useState(false);
  const shown = useRef<HTMLSpanElement>(null);
  const ref = useRef<HTMLDivElement>(null);
  const seen = useInView(ref, { once: true, amount: 0.35 });

  useEffect(() => {
    let stop = false;
    fetch("./mainnet-snapshot.json")
      .then((r) => r.json())
      .then((s) => {
        if (stop) return;
        setPass((p) => p ?? s.blend.filter((b: any) => b.screen.pass).length);
        setTotal((t) => t ?? s.blend.length);
        setLedger((l) => l ?? s.ledger);
      })
      .catch(() => {});
    (async () => {
      const chain = new Chain(
        "mainnet",
        import.meta.env.VITE_MAINNET_RPC_URL || undefined,
      );
      const pools = await blendPools(chain);
      const reads = await Promise.allSettled(
        pools.map((p) => readBlend(chain, p.id, CONSERVATIVE)),
      );
      const ok = reads
        .filter((r) => r.status === "fulfilled")
        .map((r) => (r as PromiseFulfilledResult<any>).value);
      if (stop || ok.length < pools.length) return;
      setPass(ok.filter((b) => b.screen.pass).length);
      setTotal(ok.length);
      setLedger(Math.max(...ok.map((b) => b.readAt)));
      setLive(true);
    })().catch(() => {});
    return () => {
      stop = true;
    };
  }, []);

  useEffect(() => {
    if (!seen || pass === null || !shown.current) return;
    const c = animate(0, pass, {
      duration: 0.8,
      ease: RISE,
      onUpdate: (v) =>
        shown.current && (shown.current.textContent = String(Math.round(v))),
    });
    return () => c.stop();
  }, [seen, pass]);

  return (
    // The observer watches an unclipped wrapper: Chrome counts clip-path when it
    // measures what is in view, so the clipped section would never count as seen.
    <div ref={ref}>
      <section className={seen ? "act proof open" : "act proof"}>
        <p className="figure display">
          <span ref={shown}>0</span>
          <span className="of"> of {total ?? ""}</span>
        </p>
        <h2 className="display">
          Lending pools pass.
        </h2>
        <p className="ash">
          {live
            ? "Blend, Templar Precept, BLNT V3 and Orbit pools, read live from Stellar mainnet"
            : "Blend, Templar Precept, BLNT V3 and Orbit pools, from the last Stellar mainnet snapshot"}
          {ledger ? `, ledger ${ledger.toLocaleString("en-US")}.` : "."}
        </p>
        {total !== null && pass !== null && (
          <div
            className="gates"
            aria-label={`${pass} of ${total} pools pass the entry screen`}
          >
            {Array.from({ length: total }, (_, i) => (
              <motion.span
                key={i}
                initial={{ opacity: 0, y: 8 }}
                animate={seen ? { opacity: 1, y: 0 } : {}}
                transition={{
                  delay: 0.9 + i * 0.05,
                  duration: 0.4,
                  ease: RISE,
                }}
              >
                <Arch state={i < pass ? "open" : "bricked"} size={36} />
              </motion.span>
            ))}
          </div>
        )}
        <div className="proof-actions">
          <a className="primary" href="./pools.html">
            See every pool
          </a>
          <a className="textlink" href="./embed.html">
            Try the vault
          </a>
        </div>
      </section>
    </div>
  );
}

/** For the judges: three things to check, each one click away. */
function Judges() {
  const ax = (dep as any).key_transactions?.poke_2_exit as string;
  return (
    <section className="judges" aria-labelledby="judges-h">
      <h2 id="judges-h" className="display">
        For the judges
      </h2>
      <ol>
        {DRILL && (
          <li>
            <a href="./drill.html">Run the drill</a>
            <span>
              Poison a price round yourself and watch Postern leave the pool on
              the first read. About a minute, no wallet needed.
            </span>
          </li>
        )}
        <li>
          <a href="./embed.html">Try the vault</a>
          <span>
            No wallet needed: choose Use a test key, get 1,000 test dUSDC,
            deposit.
          </span>
        </li>
        <li>
          <a
            href={`https://stellar.expert/explorer/testnet/tx/${ax}`}
            target="_blank"
            rel="noreferrer"
          >
            See the live exit ↗
          </a>
          <span>
            Receipt #0 on testnet: a full exit when the backstop queue rose past
            its limit.
          </span>
        </li>
        <li>
          <a
            href="https://github.com/UEddy/Postern#the-market"
            target="_blank"
            rel="noreferrer"
          >
            The market ↗
          </a>
          <span>
            Meru Earn USDC's $11.3M can be guarded where it already sits,
            with no new vault and no change at DeFindex. The screen flags the
            Meru vault's $5.9M, which sits in a pool on ice.
          </span>
        </li>
        <li>
          <a href="./pools.html">Read mainnet</a>
          <span>
            The entry screen run on Blend-family, Aquarius, Soroswap, DeFindex
            and Upshift contracts.
          </span>
        </li>
      </ol>
      <p className="ash">
        Testnet only, with a demo oracle and test tokens. Unaudited.
      </p>
    </section>
  );
}

/** The wall's foot: where to go next, and what is real. */
function Footer() {
  return (
    <footer className="foot">
      <div className="foot-mark">
        <Wordmark />
        <p>An exit layer for Stellar DeFi.</p>
      </div>
      <nav className="foot-links" aria-label="Footer">
        <a href="./pools.html">Pools</a>
        <a href="./embed.html">Vault demo</a>
        <a
          href={`https://stellar.expert/explorer/testnet/contract/${dep.contracts.vault}`}
          target="_blank"
          rel="noreferrer"
        >
          Vault on Stellar Expert ↗
        </a>
      </nav>
      <p className="foot-note">
        Pool readings come from Stellar mainnet and are read only. The vault
        runs on Stellar testnet with test tokens. Built for Stellar Hacks: Full
        Orbit.
      </p>
    </footer>
  );
}
