import { useEffect, useRef, useState } from "react";
import { animate, motion, useInView, useScroll, useTransform } from "motion/react";
import { Chain } from "../lib/chain.ts";
import { CONSERVATIVE, blendPools } from "../lib/mainnet.ts";
import { readBlend } from "../lib/rules/blend.ts";
import { Wordmark } from "../ui/Mark.tsx";
import { Hero } from "./Hero.tsx";

const DRAW = [0.16, 1, 0.3, 1] as const;

export function Landing() {
  return (
    <main>
      <header className="top">
        <Wordmark />
      </header>
      <Hero />
      <Before />
      <Shift />
      <After />
      <Proof />
    </main>
  );
}

/** S2: someone has to be awake. The money sinks as you scroll. */
function Before() {
  const ref = useRef<HTMLElement>(null);
  const { scrollYProgress } = useScroll({ target: ref, offset: ["start end", "end start"] });
  const sink = useTransform(scrollYProgress, [0.2, 0.65], [-30, 70]);
  const fill = useTransform(scrollYProgress, [0.3, 0.55], ["#EDE6D6", "#E9B13F"]);
  return (
    <section className="act before" ref={ref}>
      <svg viewBox="0 0 300 220" className="act-art" aria-hidden="true">
        <motion.path d="M30 110 A120 120 0 0 0 270 110 Z" style={{ fill }} />
        <motion.circle cx="150" cy="100" r="22" fill="#EDE6D6" style={{ y: sink }} />
      </svg>
      <div className="act-copy">
        <h2 className="display">Someone has to be awake.</h2>
        <p>Today, an exit depends on who is watching.</p>
      </div>
    </section>
  );
}

const SIGNS = [
  ["FROZEN", "The pool stops taking new money or lending."],
  ["QUEUE RISING", "The people who back the pool are lining up to leave."],
  ["STALE ORACLE", "Prices with no age limit can be poisoned."],
  ["THIN COLLATERAL", "Loans backed by assets nobody can sell."],
  ["DEPEG", "A stable pair stops trading at one to one."],
];

/** S3: the pool tells on itself. Five signs light up on the cord. */
function Shift() {
  const ref = useRef<HTMLDivElement>(null);
  const seen = useInView(ref, { once: true, amount: 0.5 });
  const [hover, setHover] = useState<number | null>(null);
  return (
    <section className="act shift">
      <div className="act-copy">
        <h2 className="display">The pool tells on itself.</h2>
        <p>When a sign holds a few ledgers, anyone can pull.</p>
      </div>
      <div className="signs" ref={ref}>
        <motion.span className="signs-cord" initial={{ scaleY: 0 }} animate={seen ? { scaleY: 1 } : {}} transition={{ duration: 0.9, ease: DRAW }} />
        {SIGNS.map(([name, what], i) => (
          <motion.button
            key={name}
            className="sign"
            initial={{ opacity: 0.15 }}
            animate={seen ? { opacity: 1 } : {}}
            transition={{ delay: 0.6 + i * 0.15, duration: 0.2 }}
            onMouseEnter={() => setHover(i)}
            onMouseLeave={() => setHover(null)}
            onFocus={() => setHover(i)}
            onBlur={() => setHover(null)}
          >
            <span className="notch" />
            <span className="sign-name">{name}</span>
            <span className={`sign-what ${hover === i ? "on" : ""}`}>{what}</span>
          </motion.button>
        ))}
      </div>
    </section>
  );
}

/** S4: anyone pulls, a receipt stays. */
function After() {
  const ref = useRef<HTMLDivElement>(null);
  const seen = useInView(ref, { once: true, amount: 0.6 });
  return (
    <section className="act after">
      <div className="act-copy">
        <h2 className="display">Anyone pulls. A receipt stays.</h2>
        <p>The caller earns a capped bounty.</p>
      </div>
      <div className="receipt-wrap" ref={ref}>
        <motion.div
          className="receipt"
          initial={{ clipPath: "inset(0 0 100% 0)" }}
          animate={seen ? { clipPath: "inset(0 0 0% 0)" } : {}}
          transition={{ duration: 0.8, ease: DRAW }}
        >
          <div className="receipt-top" />
          <b>EXIT RECEIPT #0</b>
          <dl>
            <dt>RULE</dt>
            <dd>BACKSTOP QUEUE 30%</dd>
            <dt>HELD</dt>
            <dd>3 LEDGERS</dd>
            <dt>OUT</dt>
            <dd>1,000 dUSDC</dd>
            <dt>BOUNTY</dt>
            <dd className="cord">1.00</dd>
          </dl>
          <a className="receipt-src num" href="https://stellar.expert/explorer/testnet/tx/7767289736b1ee336496e720ed971125761daefe6ee230c96ed95d395a375819" target="_blank" rel="noreferrer">
            testnet tx 77672897
          </a>
        </motion.div>
        <motion.span
          className="coin"
          initial={{ opacity: 0, x: 0, y: 0 }}
          animate={seen ? { opacity: [0, 1, 1], x: [0, 90, 150], y: [0, -70, 10] } : {}}
          transition={{ delay: 0.9, duration: 0.6, ease: "easeOut" }}
        />
        <motion.svg className="cursor" viewBox="0 0 24 24" initial={{ opacity: 0 }} animate={seen ? { opacity: 1 } : {}} transition={{ delay: 0.7 }}>
          <path d="M4 2l16 9-7 2-3 7z" fill="#EDE6D6" />
        </motion.svg>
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
  const ref = useRef<HTMLElement>(null);
  const seen = useInView(ref, { once: true, amount: 0.4 });

  useEffect(() => {
    let stop = false;
    fetch("./mainnet-snapshot.json")
      .then((r) => r.json())
      .then((s) => {
        if (stop || live) return;
        setPass(s.blend.filter((b: any) => b.screen.pass).length);
        setTotal(s.blend.length);
        setLedger(s.ledger);
      })
      .catch(() => {});
    (async () => {
      const chain = new Chain("mainnet", import.meta.env.VITE_MAINNET_RPC_URL || undefined);
      const pools = await blendPools(chain);
      const reads = await Promise.allSettled(pools.map((p) => readBlend(chain, p.id, CONSERVATIVE)));
      const ok = reads.filter((r) => r.status === "fulfilled").map((r) => (r as PromiseFulfilledResult<any>).value);
      if (stop || ok.length === 0) return;
      setPass(ok.filter((b) => b.screen.pass).length);
      setTotal(ok.length);
      setLedger(Math.max(...ok.map((b) => b.readAt)));
      setLive(true);
    })().catch(() => {});
    return () => {
      stop = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    if (!seen || pass === null || !shown.current) return;
    const c = animate(0, pass, { duration: 0.8, ease: DRAW, onUpdate: (v) => shown.current && (shown.current.textContent = String(Math.round(v))) });
    return () => c.stop();
  }, [seen, pass]);

  const most = pass !== null && total !== null && pass * 2 < total;
  return (
    <section className="act proof" ref={ref}>
      <p className="figure num">
        <span ref={shown}>0</span>
        <span className="of"> of {total ?? "…"}</span>
      </p>
      <h2 className="display">{most || pass === null ? "Most Blend pools stay out." : "The screen, live."}</h2>
      <p className="ash">
        {live ? "Read live from Stellar mainnet" : "Last snapshot from Stellar mainnet"}
        {ledger ? `, ledger ${ledger.toLocaleString("en-US")}.` : "."}
      </p>
      <div className="proof-actions">
        <a className="primary" href="./map.html">
          Open the pull map
        </a>
        <a className="textlink" href="./embed.html">
          Try the vault
        </a>
      </div>
    </section>
  );
}
