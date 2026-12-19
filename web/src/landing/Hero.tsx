import { useEffect, useRef } from "react";
import { useAnimate, useReducedMotion } from "motion/react";
import { archPath } from "../ui/Mark.tsx";

const RISE = [0.16, 1, 0.3, 1] as const;
const SNAP = [0.7, 0, 0.2, 1] as const;
const PASS = [0.65, 0, 0.35, 1] as const;
const wait = (s: number) => new Promise((r) => setTimeout(r, s * 1000));

// Scene geometry (viewBox 0 0 1200 720). Ground at y 640.
const MAIN = { x: 330, y: 380, w: 180, h: 260 };
const BACK = { x: 690, y: 540, w: 70, h: 100 };
const DISC_IN = { x: 420, y: 612 };

/**
 * The exit in under 8 seconds, without words: money goes in through the main
 * gate, danger shows inside and holds for three ledgers, the back gate
 * lights, the money walks out early, a receipt stays. Hover replays it.
 */
export function Hero() {
  const [scope, animate] = useAnimate();
  const reduced = useReducedMotion();
  const running = useRef(false);
  const played = useRef(false);

  async function play() {
    if (running.current || !scope.current) return;
    running.current = true;
    const set = (q: string, v: any) => animate(q, v, { duration: 0 });
    set("#wall", { scaleY: 0 });
    set(".archline", { pathLength: 0 });
    set("#danger", { clipPath: "inset(100% 0 0 0)" });
    set("#maintint", { opacity: 0 });
    set("#tag", { opacity: 0, x: -8 });
    set(".tally", { scaleY: 0 });
    set("#held", { opacity: 0 });
    set("#backlit", { clipPath: "inset(100% 0 0 0)" });
    set("#spill", { opacity: 0 });
    set("#disc", { x: 0, y: -520, scaleX: 1 });
    set("#receipt", { y: 60, opacity: 0 });
    const first = !played.current;
    played.current = true;
    if (first) {
      set(".hw", { opacity: 0, y: 28 });
      set("#heroline, #herocta", { opacity: 0, y: 12 });
    }

    if (reduced) {
      set("#wall", { scaleY: 1 });
      set(".archline", { pathLength: 1 });
      set("#danger", { clipPath: "inset(40% 0 0 0)" });
      set("#maintint", { opacity: 1 });
      set(".tally", { scaleY: 1 });
      set("#disc", { x: 600, y: 0 });
      set("#backlit", { clipPath: "inset(0% 0 0 0)" });

      set("#receipt", { y: 0, opacity: 1 });
      set(".hw, #heroline, #herocta", { opacity: 1, y: 0 });
      running.current = false;
      return;
    }

    if (first) {
      animate(".hw", { opacity: 1, y: 0 }, {
        duration: 0.6,
        ease: RISE,
        delay: (i: number) => 0.15 + i * 0.07,
      } as any);
      animate(
        "#heroline, #herocta",
        { opacity: 1, y: 0 },
        { duration: 0.6, ease: RISE, delay: 0.7 },
      );
    }
    animate("#wall", { scaleY: 1 }, { duration: 0.8, ease: RISE });
    await wait(0.3);
    animate(".archline", { pathLength: 1 }, { duration: 0.9, ease: RISE });
    await wait(0.5);
    animate("#disc", { y: 0 }, { type: "spring", stiffness: 260, damping: 18 });
    await wait(1.1);
    animate("#maintint", { opacity: 1 }, { duration: 0.25 });
    animate("#tag", { opacity: 1, x: 0 }, { duration: 0.3, ease: RISE });
    await wait(0.2);
    for (const i of [0, 1, 2]) {
      animate(`#t${i}`, { scaleY: [0, 1.15, 1] }, { duration: 0.12 });
      await wait(0.4);
    }
    animate("#held", { opacity: 1 }, { duration: 0.2 });
    animate("#danger", { clipPath: "inset(40% 0 0 0)" }, { duration: 0.6, ease: "linear" });
    await wait(0.6);
    // THE SHIFT: the back gate lights
    animate(
      "#backlit",
      { clipPath: "inset(0% 0 0 0)" },
      { duration: 0.3, ease: SNAP },
    );
    animate("#spill", { opacity: 1 }, { duration: 0.3 });
    await wait(0.3);
    animate("#disc", { x: [0, 260, 290, 600], scaleX: [1, 1, 0.92, 1] }, {
      duration: 0.9,
      ease: PASS,
      times: [0, 0.55, 0.7, 1],
    } as any);
    await wait(0.9);
    animate("#spill", { opacity: 0 }, { duration: 0.4 });
    animate("#receipt", { y: 0, opacity: 1 }, { duration: 0.6, ease: RISE });
    await wait(0.6);
    running.current = false;
  }

  useEffect(() => {
    play();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [reduced]);

  const words = ["LEAVE", "BEFORE", "THE", "GATE", "SHUTS."];
  const main = archPath(MAIN.x, MAIN.y, MAIN.w, MAIN.h);
  const back = archPath(BACK.x, BACK.y, BACK.w, BACK.h);
  return (
    <section className="hero" ref={scope}>
      <svg
        className="scene night"
        viewBox="0 0 1200 720"
        onMouseEnter={play}
        role="img"
        aria-label="Money goes in through a fort's main gate. Danger shows inside and holds for three ledgers. The small back gate lights and the money walks out early. A receipt stays."
      >
        <defs>
          <clipPath id="mainclip">
            <path d={main} />
          </clipPath>
        </defs>
        <line
          x1="0"
          x2="1200"
          y1="640"
          y2="640"
          stroke="var(--line)"
          strokeWidth="2"
        />
        <g id="wall" style={{ transformOrigin: "0px 640px" }}>
          <rect x="120" y="150" width="720" height="490" fill="var(--paper)" />
          <rect
            x="120"
            y="150"
            width="720"
            height="490"
            fill="none"
            stroke="var(--line)"
            strokeWidth="2"
          />
          {/* gate openings are cut out of the wall */}
          <path d={main} fill="var(--void)" />
          <path d={back} fill="var(--void)" />
        </g>
        <g clipPath="url(#mainclip)">
          <rect
            id="maintint"
            x={MAIN.x}
            y={MAIN.y}
            width={MAIN.w}
            height={MAIN.h}
            fill="var(--amber)"
            opacity="0"
            fillOpacity="0.12"
          />
          <rect
            id="danger"
            x={MAIN.x}
            y={MAIN.y}
            width={MAIN.w}
            height={MAIN.h}
            fill="var(--amber)"
            fillOpacity="0.92"
            style={{ clipPath: "inset(100% 0 0 0)" }}
          />
        </g>
        <path
          className="archline"
          d={main}
          fill="none"
          stroke="var(--ash)"
          strokeWidth="3"
        />
        <path
          className="archline"
          d={back}
          fill="none"
          stroke="var(--ash)"
          strokeWidth="3"
        />
        <g id="tag" className="scene-label" opacity="0">
          <line
            x1={MAIN.x + MAIN.w / 2}
            x2={MAIN.x + MAIN.w / 2}
            y1="368"
            y2="344"
            stroke="var(--amber)"
            strokeWidth="2"
          />
          <text
            x={MAIN.x + MAIN.w / 2}
            y="332"
            className="svgmono"
            fill="var(--amber)"
            textAnchor="middle"
          >
            QUEUE RISING
          </text>
        </g>
        {[0, 1, 2].map((i) => (
          <line
            key={i}
            id={`t${i}`}
            className="tally"
            x1={180 + i * 22}
            x2={180 + i * 22}
            y1="200"
            y2="262"
            stroke="var(--amber)"
            strokeWidth="6"
            style={{ transformOrigin: `0px 262px` }}
          />
        ))}
        <text
          id="held"
          x="180"
          y="300"
          className="svgmono scene-label"
          fill="var(--amber)"
          opacity="0"
        >
          HELD 3 LEDGERS
        </text>
        <g id="backlit" style={{ clipPath: "inset(100% 0 0 0)" }}>
          <path d={back} fill="var(--torch)" />
        </g>
        <rect
          id="spill"
          x={BACK.x + BACK.w}
          y="638"
          width="140"
          height="3"
          fill="var(--torch)"
          opacity="0"
        />
        <circle id="disc" className="disc" cx={DISC_IN.x} cy={DISC_IN.y} r="26" fill="var(--bone)" />
        <g id="receipt" className="scene-label" opacity="0">
          <path
            d={archPath(880, 250, 280, 330)}
            fill="var(--paper)"
            stroke="var(--line)"
            strokeWidth="2"
          />
          <text
            x="1020"
            y="318"
            className="svgmono"
            fill="var(--ash)"
            textAnchor="middle"
          >
            EXAMPLE
          </text>
          <text
            x="1020"
            y="352"
            className="svgmono b"
            fill="var(--bone)"
            textAnchor="middle"
          >
            EXIT RECEIPT
          </text>
          <text
            x="1020"
            y="380"
            className="svgmono"
            fill="var(--ash)"
            textAnchor="middle"
          >
            ON CHAIN
          </text>
          {[
            ["RULE", "QUEUE RISING", "var(--bone)"],
            ["HELD", "3 LEDGERS", "var(--bone)"],
            ["OUT", "100%", "var(--torch)"],
          ].map(([k, v, c], i) => (
            <g key={k}>
              <line
                x1="906"
                x2="1134"
                y1={410 + i * 46}
                y2={410 + i * 46}
                stroke="var(--line)"
              />
              <text x="906" y={438 + i * 46} className="svgmono" fill="var(--ash)">
                {k}
              </text>
              <text
                x="1134"
                y={438 + i * 46}
                className="svgmono"
                fill={c}
                textAnchor="end"
              >
                {v}
              </text>
            </g>
          ))}
        </g>
      </svg>
      <div className="hero-copy">
        <h1 className="display" aria-label="Leave before the gate shuts.">
          {words.map((w, i) => (
            <span key={i} className="hw" style={{ opacity: 0 }}>
              {w}{" "}
            </span>
          ))}
        </h1>
        <p id="heroline" style={{ opacity: 0 }}>
          When a pool's own danger sign holds, Postern walks your deposit out.
        </p>
        <a
          id="herocta"
          className="primary"
          href="./pools.html"
          style={{ opacity: 0 }}
        >
          See live pools
        </a>
      </div>
    </section>
  );
}
