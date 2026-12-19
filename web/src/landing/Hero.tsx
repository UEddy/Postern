import { useEffect, useRef } from "react";
import { useAnimate, useReducedMotion } from "motion/react";

const DRAW = [0.16, 1, 0.3, 1] as const;
const PULL = [0.7, 0, 0.2, 1] as const;
const wait = (s: number) => new Promise((r) => setTimeout(r, s * 1000));

/**
 * The exit in 7.6 seconds, without words: a cord lowers money into a pool,
 * the pool turns, the danger holds for three ledgers, the cord pulls, a
 * receipt stays. Hover replays it.
 */
export function Hero() {
  const [scope, animate] = useAnimate();
  const reduced = useReducedMotion();
  const running = useRef(false);

  async function play() {
    if (running.current) return;
    running.current = true;
    const s = (q: string) => scope.current?.querySelector(q);
    if (!scope.current) return;
    // reset
    animate("#cord", { pathLength: 0, x: 0 }, { duration: 0 });
    animate("#rig", { y: 0 }, { duration: 0 });
    animate("#disc", { y: -460 }, { duration: 0 });
    animate("#bowl", { y: 0, opacity: 1, scale: 1, fill: "#EDE6D6" }, { duration: 0 });
    animate("#tag", { opacity: 0, x: -10 }, { duration: 0 });
    animate(".notch", { scaleX: 0, opacity: 0 }, { duration: 0 });
    animate("#held", { opacity: 0 }, { duration: 0 });
    animate("#receipt", { clipPath: "inset(0 0 100% 0)" }, { duration: 0 });
    animate(".hw", { opacity: 0, y: 30 }, { duration: 0 });
    animate("#heroline, #herocta", { opacity: 0, y: 12 }, { duration: 0 });
    if (!s("#cord")) return;

    if (reduced) {
      animate("#rig", { y: -900 }, { duration: 0 });
      animate("#bowl", { opacity: 0 }, { duration: 0 });
      animate("#receipt", { clipPath: "inset(0 0 0% 0)" }, { duration: 0 });
      animate(".hw, #heroline, #herocta", { opacity: 1, y: 0 }, { duration: 0 });
      running.current = false;
      return;
    }

    animate("#cord", { pathLength: 1 }, { duration: 0.9, ease: DRAW });
    await wait(0.9);
    animate("#disc", { y: 0 }, { type: "spring", stiffness: 260, damping: 18 });
    await wait(0.9);
    animate("#bowl", { scale: [1, 1.02, 1] }, { duration: 1.2, ease: "easeInOut" });
    await wait(1.2);
    animate("#bowl", { fill: "#E9B13F" }, { duration: 0.25 });
    animate("#tag", { opacity: 1, x: 0 }, { duration: 0.3, ease: DRAW });
    await wait(0.2);
    for (const i of [0, 1, 2]) {
      animate(`#n${i}`, { scaleX: [0, 1.3, 1], opacity: 1 }, { duration: 0.12 });
      if (i === 0) animate("#cord", { x: [0, 2, -2, 2, -2, 1, -1, 0] }, { duration: 1.4, repeat: 0, ease: "linear" });
      await wait(0.5);
    }
    animate("#held", { opacity: 1 }, { duration: 0.2 });
    await wait(0.1);
    // PULL
    animate("#rig", { y: -900 }, { duration: 0.45, ease: PULL });
    animate("#bowl", { y: 420, opacity: 0 }, { duration: 1.2, ease: "easeIn" });
    animate("#tag, #held", { opacity: 0 }, { duration: 0.3 });
    await wait(0.8);
    animate("#receipt", { clipPath: "inset(0 0 0% 0)" }, { duration: 0.6, ease: DRAW });
    await wait(0.8);
    animate(".hw", { opacity: 1, y: 0 }, { duration: 0.6, ease: DRAW, delay: (i: number) => i * 0.06 } as any);
    await wait(0.6);
    animate("#heroline, #herocta", { opacity: 1, y: 0 }, { duration: 0.6, ease: DRAW });
    await wait(0.6);
    running.current = false;
  }

  useEffect(() => {
    play();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [reduced]);

  const words = ["DANGER", "HOLDS.", "MONEY", "LEAVES."];
  return (
    <section className="hero" ref={scope}>
      <svg className="scene" viewBox="0 0 1000 640" onMouseEnter={play} role="img" aria-label="A cord lowers money into a pool. The pool freezes. The danger holds for three ledgers. The cord pulls the money out and a receipt stays.">
        <g id="bowlg">
          <path id="bowl" d="M320 440 A180 180 0 0 0 680 440 Z" fill="#EDE6D6" style={{ transformOrigin: "500px 520px" }} />
          <g id="tag" opacity="0">
            <line x1="700" y1="460" x2="750" y2="460" stroke="#E9B13F" strokeWidth="1.5" />
            <text x="762" y="466" className="svgmono" fill="#E9B13F">POOL FROZEN</text>
          </g>
        </g>
        <g id="rig">
          <path id="cord" d="M500 -20 L500 394" stroke="#FF4B1F" strokeWidth="6" fill="none" />
          {[170, 240, 310].map((y, i) => (
            <line key={y} id={`n${i}`} className="notch" x1="476" x2="524" y1={y} y2={y} stroke="#E9B13F" strokeWidth="6" style={{ transformOrigin: `500px ${y}px` }} opacity="0" />
          ))}
          <text id="held" x="540" y="246" className="svgmono" fill="#E9B13F" opacity="0">HELD 3 LEDGERS</text>
          <circle id="disc" cx="500" cy="428" r="36" fill="#EDE6D6" />
        </g>
        <g id="receipt" style={{ clipPath: "inset(0 0 100% 0)" }}>
          <rect x="290" y="150" width="420" height="290" fill="#16161B" stroke="#2A2A31" />
          <rect x="290" y="150" width="420" height="8" fill="#FF4B1F" />
          <text x="322" y="214" className="svgmono b" fill="#EDE6D6">EXIT RECEIPT</text>
          <text x="322" y="240" className="svgmono" fill="#6F6A62">ON CHAIN</text>
          {[
            ["RULE", "POOL FROZEN", "#EDE6D6"],
            ["HELD", "3 LEDGERS", "#EDE6D6"],
            ["OUT", "100%", "#FF4B1F"],
          ].map(([k, v, c], i) => (
            <g key={k}>
              <line x1="322" x2="678" y1={276 + i * 50} y2={276 + i * 50} stroke="#2A2A31" />
              <text x="322" y={306 + i * 50} className="svgmono" fill="#6F6A62">{k}</text>
              <text x="678" y={306 + i * 50} className="svgmono" fill={c} textAnchor="end">{v}</text>
            </g>
          ))}
        </g>
      </svg>
      <div className="hero-copy">
        <h1 className="display" aria-label="Danger holds. Money leaves.">
          {words.map((w, i) => (
            <span key={i} className="hw" style={{ opacity: 0 }}>
              {w}{" "}
            </span>
          ))}
        </h1>
        <p id="heroline" style={{ opacity: 0 }}>
          Postern watches Stellar pools on chain and pulls deposits out.
        </p>
        <a id="herocta" className="primary" href="./map.html" style={{ opacity: 0 }}>
          See live pools
        </a>
      </div>
    </section>
  );
}
