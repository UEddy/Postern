import { useCallback, useEffect, useMemo, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { Chain, NETWORKS, big } from "../lib/chain.ts";
import {
  DRILL,
  FIRM_BPS,
  pokeDrill,
  postXlm,
  readDrill,
  reopenTarget,
  restampStale,
  type DrillDeployment,
  type DrillState,
} from "../lib/drill.ts";
import { lastCheck, type Receipt } from "../lib/vault.ts";
import { accountExists, burner, friendbot, type Signer } from "../lib/wallet.ts";
import { ThemeToggle } from "../ui/Theme.tsx";
import { Wordmark } from "../ui/Mark.tsx";
import { ledgersAgo, units } from "../ui/format.ts";
import { RULE } from "../ui/words.ts";

const EXPLORER = NETWORKS.testnet.explorer;
const LEDGER_SECONDS = 5;
const RISE = [0.16, 1, 0.3, 1] as const;
// The drill adapters' price rule: a 15% move is a danger sign; 50% exits on the first read.
const PRICE_BPS = 1_500;
// The keeper reads a quiet vault every few minutes; a read older than 15 minutes means it has stopped for a while.
const LATE_LEDGERS = (15 * 60) / LEDGER_SECONDS;

export function DrillPage() {
  return (
    <div className="drill">
      <header className="bar">
        <Wordmark />
        <span className="bar-r">
          <a className="textlink" href="./embed.html">
            Try the vault
          </a>
          <ThemeToggle />
        </span>
      </header>
      <section className="drill-stage">
        <div className="drill-copy">
          <h1 className="display">
            Poison it.
            <br />
            <span>Watch it leave.</span>
          </h1>
          <p>
            A Postern vault holds test money in two Blend pools on Stellar testnet. Target's price oracle takes a post from
            anyone, so you can play the attacker.
          </p>
          <ol className="drill-steps">
            <li>
              <b>Poison the price.</b> Post XLM at 10 times its price, as the YieldBlox attacker did with a thin asset.
            </li>
            <li>
              <b>Poke.</b> Anyone may call Postern's check. A price jump past 50% is a firm rule, so it exits on the first read.
            </li>
            <li>
              <b>Read the receipt.</b> The rule, the readings and the money out are recorded on chain, with your key as the
              caller.
            </li>
          </ol>
          <p className="ash small">
            Testnet only, with test tokens and a drill oracle built for this page. No wallet needed: a throwaway key is
            made in this tab.
          </p>
        </div>
        {DRILL ? <Console d={DRILL} /> : <NotDeployed />}
      </section>
    </div>
  );
}

function NotDeployed() {
  return (
    <div className="console">
      <p className="console-label">DRILL · TESTNET</p>
      <p>
        The drill is not deployed yet. <code>npm run drill</code> in <code>demo/testnet</code> deploys it and writes{" "}
        <code>deployments/drill-testnet.json</code>.
      </p>
    </div>
  );
}

type Next =
  | { kind: "key" }
  | { kind: "poison" }
  | { kind: "poke" }
  | { kind: "restore" }
  | { kind: "start-clock" }
  | { kind: "wait"; ledgers: number }
  | { kind: "reopen" };

function nextStep(s: DrillState, signer: Signer | null): Next {
  if (!signer) return { kind: "key" };
  const target = s.vault.adapters[0];
  const off = s.deviationBps !== null && s.deviationBps >= PRICE_BPS;
  if (target.status !== 2) return off ? { kind: "poke" } : { kind: "poison" };
  if (off) return { kind: "restore" };
  const clear = Number(target.clear_since);
  if (s.deviationBps === null || target.signals.length || clear === 0) return { kind: "start-clock" };
  const left = clear + s.vault.tier.reopen_ledgers - s.vault.ledger;
  return left > 0 ? { kind: "wait", ledgers: left } : { kind: "reopen" };
}

function Console({ d }: { d: DrillDeployment }) {
  const chain = useMemo(() => new Chain("testnet", import.meta.env.VITE_TESTNET_RPC_URL || undefined), []);
  const [s, setS] = useState<DrillState | null>(null);
  const [signer, setSigner] = useState<Signer | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [note, setNote] = useState<{ ok: boolean; text: string; hash?: string } | null>(null);
  const [mine, setMine] = useState<number | null>(null);
  const [checked, setChecked] = useState<number | null>(null);
  const [freshening, setFreshening] = useState(false);

  const refresh = useCallback(async () => {
    try {
      const next = await readDrill(chain, d);
      setS(next);
      lastCheck(chain, d.contracts.vault, next.vault.adapters.length).then(setChecked, () => {});
    } catch (e: any) {
      setNote({ ok: false, text: `Could not read the drill. ${e?.message ?? e}` });
    }
  }, [chain, d]);

  useEffect(() => {
    refresh();
    const t = setInterval(refresh, 10_000);
    return () => clearInterval(t);
  }, [refresh]);

  // A demo round older than 15 minutes reads as no price, which the pools
  // show as a danger sign. If the page opens on one, re-post the last rounds
  // with this tab's test key, the same way each step does.
  const stale = s !== null && s.price === null;
  useEffect(() => {
    if (!stale || freshening || busy) return;
    setFreshening(true);
    (async () => {
      const k = signer ?? burner();
      if (!(await accountExists(chain, k.address))) await friendbot(k.address);
      await restampStale(chain, d, k, () => {});
    })()
      .catch(() => {})
      .finally(async () => {
        await refresh();
        setFreshening(false);
      });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [stale]);

  async function run(label: string, f: (step: (t: string) => void) => Promise<{ text: string; hash?: string }>) {
    setBusy(label);
    setNote(null);
    try {
      setNote({ ok: true, ...(await f(setBusy)) });
    } catch (e: any) {
      setNote({ ok: false, text: String(e?.message ?? e) });
    } finally {
      await refresh();
      setBusy(null);
    }
  }

  const normal = big(d.prices.xlm);
  const poisoned = normal * BigInt(d.prices.poison_multiple);

  async function act(n: Next) {
    if (n.kind === "key") {
      return run("Making a test key", async (step) => {
        const k = burner();
        if (!(await accountExists(chain, k.address))) {
          step("Funding the key with testnet XLM");
          await friendbot(k.address);
        }
        setSigner(k);
        return { text: "Your test key is ready. It pays the testnet fees for each step." };
      });
    }
    const k = signer!;
    if (n.kind === "poison") {
      return run("Posting XLM at 10x", async (step) => {
        await restampStale(chain, d, k, step);
        step("Posting XLM at 10x");
        const r = await postXlm(chain, d, k, poisoned);
        return { text: `XLM is now ${price(poisoned)} on Target's oracle. Poke to let Postern read it.`, hash: r.hash };
      });
    }
    if (n.kind === "poke") {
      return run("Poking Postern", async (step) => {
        await restampStale(chain, d, k, step);
        step("Poking Postern");
        const r = await pokeDrill(chain, d, k);
        const exits = Number(r.ret ?? 0);
        if (exits > 0) setMine(Number((await chain.view<number>(d.contracts.vault, "receipt_count")) ?? 1) - 1);
        return {
          text: exits > 0 ? "Postern left Target on the first read. The receipt is below." : "Postern read the pools; nothing exited.",
          hash: r.hash,
        };
      });
    }
    if (n.kind === "restore") {
      return run("Putting the price back", async (step) => {
        step("Putting the price back");
        await postXlm(chain, d, k, normal);
        await restampStale(chain, d, k, step);
        step("Poking, so the quiet period starts");
        const r = await pokeDrill(chain, d, k);
        return { text: "The price is back and the quiet period has started.", hash: r.hash };
      });
    }
    if (n.kind === "start-clock") {
      return run("Poking Postern", async (step) => {
        await restampStale(chain, d, k, step);
        step("Poking Postern");
        const r = await pokeDrill(chain, d, k);
        return { text: "Postern read Target as quiet. The quiet period has started.", hash: r.hash };
      });
    }
    if (n.kind === "reopen") {
      return run("Reopening Target", async (step) => {
        await restampStale(chain, d, k, step);
        step("Reopening Target");
        const r = await reopenTarget(chain, d, k);
        return { text: "Target is open again and the money is back in it. You can run the drill again.", hash: r.hash };
      });
    }
  }

  if (!s) {
    return (
      <div className="console">
        <p className="console-label">DRILL · TESTNET</p>
        <p className="ash">Reading the drill vault…</p>
      </div>
    );
  }

  const n = nextStep(s, signer);
  const [target, steady] = s.vault.adapters;
  const receipt: Receipt | undefined = s.vault.receipts.find((r) => r.id === mine) ?? s.vault.receipts[0];
  const off = s.deviationBps !== null && s.deviationBps >= FIRM_BPS;

  return (
    <div className="console">
      <p className="console-label">DRILL · TESTNET</p>
      {checked && (
        <p className="ash small checked">
          A keeper on GitHub Actions reads this vault every few minutes
          {s.vault.ledger - checked > LATE_LEDGERS ? ", but it has not read it lately" : ""}. Last read{" "}
          {ledgersAgo(s.vault.ledger - checked)}, at ledger {checked.toLocaleString("en-US")}.
        </p>
      )}

      <div className={`price ${off ? "off" : ""}`}>
        <p className="w-label">XLM on Target's oracle</p>
        <p className="price-big num">
          {s.price === null ? "–" : price(s.price)}
          <span> dUSDC</span>
        </p>
        <p className="ash small">
          {s.price === null ? (freshening ? "Re-posting the last price round… " : "No round in the last 15 minutes. ") : ""}
          Postern's reference {price(s.reference)}
          {s.deviationBps !== null && s.deviationBps > 0 ? ` · ${(s.deviationBps / 100).toFixed(0)}% off` : ""}
        </p>
      </div>

      <div className="pools">
        <PoolRow name="Target" a={target} />
        <PoolRow name="Steady" a={steady} />
        <PoolRow name="Vault" idle={s.vault.idle} />
      </div>

      <div className="console-act">
        <Action n={n} busy={busy} onClick={() => act(n)} />
        <AnimatePresence mode="wait">
          {note && (
            <motion.p
              key={note.text}
              className={`w-note ${note.ok ? "" : "err"}`}
              initial={{ opacity: 0, y: 6 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0 }}
              transition={{ duration: 0.3, ease: RISE }}
            >
              {note.text}{" "}
              {note.hash && (
                <a href={`${EXPLORER}/tx/${note.hash}`} target="_blank" rel="noreferrer">
                  View
                </a>
              )}
            </motion.p>
          )}
        </AnimatePresence>
      </div>

      {receipt && <ReceiptCard r={receipt} yours={receipt.id === mine} />}
    </div>
  );
}

function Action({ n, busy, onClick }: { n: Next; busy: string | null; onClick: () => void }) {
  if (busy)
    return (
      <button className="primary wide" disabled>
        {busy}
      </button>
    );
  const label: Record<Next["kind"], string> = {
    key: "Use a test key",
    poison: "Poison the price",
    poke: "Poke Postern",
    restore: "Put the price back",
    "start-clock": "Poke to start the quiet period",
    wait: "",
    reopen: "Reopen Target",
  };
  if (n.kind === "wait")
    return (
      <button className="primary wide" disabled>
        Target can reopen in {n.ledgers} ledgers (about {n.ledgers * LEDGER_SECONDS}s)
      </button>
    );
  return (
    <button className="primary wide" onClick={onClick}>
      {label[n.kind]}
    </button>
  );
}

function PoolRow({ name, a, idle }: { name: string; a?: DrillState["vault"]["adapters"][number]; idle?: bigint }) {
  // a stale oracle round alone is a slow sign, and on this page it means the
  // demo price is being re-posted, not that the pool is in danger
  const onlyStale = !!a && a.signals.length > 0 && a.signals.every((x) => String(x.rule) === "oracle");
  const state = !a ? "idle" : a.status === 2 ? "exited" : onlyStale ? "waiting" : a.signals.length ? "holding" : "open";
  const word = { idle: "in the vault", exited: "exited", waiting: "waiting for a price", holding: "rule firing", open: "open" }[
    state
  ];
  return (
    <div className={`pool ${state}`}>
      <span className="pool-name">{name}</span>
      <span className="pool-state">{word}</span>
      <span className="num">{units(a ? a.value : (idle ?? 0n))}</span>
    </div>
  );
}

function ReceiptCard({ r, yours }: { r: Receipt; yours: boolean }) {
  const sig = r.signals[0];
  const rule = sig ? (RULE[String(sig.rule)]?.name ?? String(sig.rule)) : "rule";
  return (
    <div className="receipt">
      <p className="console-label">
        EXIT RECEIPT #{r.id}
        {yours ? " · YOURS" : ""}
      </p>
      <dl>
        <dt>Rule</dt>
        <dd>
          {rule}
          {sig && sig.limit ? ` ${(Number(sig.value) / 100).toFixed(0)}% vs ${(Number(sig.limit) / 100).toFixed(0)}% limit` : ""}
        </dd>
        <dt>Out</dt>
        <dd className="num">{units(r.position_out)} dUSDC</dd>
        <dt>Ledger</dt>
        <dd className="num">{r.ledger.toLocaleString("en-US")}</dd>
        <dt>Bounty</dt>
        <dd className="num">{units(r.bounty)} dUSDC, paid to the caller only if the danger lasts</dd>
      </dl>
    </div>
  );
}

function price(p: bigint): string {
  return units(p, 7, 4);
}
