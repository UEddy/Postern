import { useCallback, useEffect, useMemo, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import dep0 from "../../../deployments/testnet.json";
import { Chain, NETWORKS } from "../lib/chain.ts";
import {
  claim,
  deposit,
  getTestFunds,
  keepDemoPricesFresh,
  readUser,
  lastCheck,
  readVault,
  statementCsv,
  withdraw,
  withdrawNow,
  type Deployment,
  type UserState,
  type VaultState,
} from "../lib/vault.ts";
import {
  burner,
  connectFreighter,
  forgetBurner,
  type Signer,
} from "../lib/wallet.ts";
import { Mark } from "../ui/Mark.tsx";
import { RULE } from "../ui/words.ts";
import { ledgersAgo, pct, shortId, units } from "../ui/format.ts";

const dep = dep0 as unknown as Deployment;
const VAULT =
  new URLSearchParams(location.search).get("vault") ?? dep.contracts.vault;
const EXPLORER = NETWORKS.testnet.explorer;
const DRAW = [0.16, 1, 0.3, 1] as const;

function parseAmount(s: string): bigint | null {
  if (!/^\d+(\.\d{0,7})?$/.test(s.trim())) return null;
  const [w, f = ""] = s.trim().split(".");
  return BigInt(w) * 10_000_000n + BigInt(f.padEnd(7, "0"));
}

type Mode = "idle" | "deposit" | "withdraw";
type Sheet = "info" | "receipts" | null;

export function Widget() {
  const chain = useMemo(
    () =>
      new Chain("testnet", import.meta.env.VITE_TESTNET_RPC_URL || undefined),
    [],
  );
  const [v, setV] = useState<VaultState | null>(null);
  const [names, setNames] = useState<Record<string, string>>({});
  const [signer, setSigner] = useState<Signer | null>(null);
  const [u, setU] = useState<UserState | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [note, setNote] = useState<{
    ok: boolean;
    text: string;
    hash?: string;
  } | null>(null);
  const [mode, setMode] = useState<Mode>("idle");
  const [amount, setAmount] = useState("");
  const [sheet, setSheet] = useState<Sheet>(null);
  const [checked, setChecked] = useState<number | null>(null);

  const refresh = useCallback(async () => {
    try {
      const s = await readVault(chain, VAULT);
      setV(s);
      lastCheck(chain, VAULT, s.adapters.length).then(setChecked, () => {});
      if (signer)
        setU(
          await readUser(
            chain,
            dep,
            VAULT,
            s.underlying,
            s.basket,
            signer.address,
            s,
          ),
        );
    } catch (e: any) {
      setNote({
        ok: false,
        text: `Could not read the vault. ${e?.message ?? e}`,
      });
    }
  }, [chain, signer]);

  useEffect(() => {
    refresh();
    const t = setInterval(refresh, 15_000);
    return () => clearInterval(t);
  }, [refresh]);

  // Testnet demo only: the demo oracle's prices go stale after 15 minutes, and
  // a stale price is itself a danger sign. On open, re-publish the same prices
  // at the current time from a throwaway keeper key, so the vault reads as it
  // would with a live oracle. A real deployment reads a real oracle.
  useEffect(() => {
    keepDemoPricesFresh(chain, dep, () => {})
      .then(refresh)
      .catch(() => {});
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [chain]);

  useEffect(() => {
    if (!v) return;
    const missing = v.adapters.map((a) => a.target).filter((t) => !names[t]);
    if (!missing.length) return;
    Promise.all(
      missing.map(
        async (t) =>
          [
            t,
            String((await chain.instance(t)).storage.get("Name") ?? shortId(t)),
          ] as const,
      ),
    ).then((rows) => setNames((n) => ({ ...n, ...Object.fromEntries(rows) })));
  }, [v, chain, names]);

  async function run(
    label: string,
    f: (
      step: (s: string) => void,
    ) => Promise<{ hash?: string; text: string } | void>,
  ) {
    setBusy(label);
    setNote(null);
    try {
      const r = await f((s) => setBusy(s));
      if (r) setNote({ ok: true, ...r });
      await refresh();
    } catch (e: any) {
      setNote({ ok: false, text: String(e?.message ?? e) });
    } finally {
      setBusy(null);
    }
  }

  const connect = (kind: "freighter" | "burner") =>
    run(
      kind === "freighter" ? "Connecting" : "Creating a test key",
      async () => {
        const s = kind === "freighter" ? await connectFreighter() : burner();
        setSigner(s);
        if (v)
          setU(
            await readUser(
              chain,
              dep,
              VAULT,
              v.underlying,
              v.basket,
              s.address,
              v,
            ),
          );
      },
    );

  const amt = parseAmount(amount);
  const hasPos = !!u && u.value > 0n;
  const needsFunds =
    !!u &&
    (!u.funded || !u.trustline || (u.balance === 0n && !u.faucetClaimed));
  const owed = u ? Object.entries(u.owed).filter(([, x]) => x > 0n) : [];
  const total = v
    ? v.adapters.reduce((s, a) => s + (a.value > 0n ? a.value : 0n), 0n) +
      v.idle
    : 0n;

  function submit() {
    if (!amt || !signer) return;
    if (mode === "deposit")
      return run("Depositing", async (step) => {
        await keepDemoPricesFresh(chain, dep, step);
        step("Sign in your wallet");
        const r = await deposit(chain, signer, VAULT, amt);
        setAmount("");
        setMode("idle");
        return { text: `Deposited ${units(amt)} dUSDC.`, hash: r.hash };
      });
    return run("Withdrawing", async (step) => {
      await keepDemoPricesFresh(chain, dep, step);
      const all = u && amt >= u.value;
      const sh = all ? u!.shares : sharesFor(amt);
      step("Sign in your wallet");
      const stuck = (v?.unreadable ?? 0) > 0;
      const r = stuck
        ? await withdrawNow(chain, signer, VAULT, sh)
        : await withdraw(chain, signer, VAULT, sh);
      setAmount("");
      setMode("idle");
      return {
        text: stuck
          ? `Withdrew ${units(BigInt(r.ret ?? 0))} dUSDC. Your share of the pool that cannot be read stays in the vault.`
          : `Withdrew ${units(BigInt(r.ret ?? 0))} dUSDC.`,
        hash: r.hash,
      };
    });
  }
  // round up so the user gets at least what they typed, never more shares than they hold
  function sharesFor(value: bigint) {
    if (!v || v.nav <= 0n || !u) return 0n;
    const s = (value * v.totalShares + v.nav - 1n) / v.nav;
    return s > u.shares ? u.shares : s;
  }

  // ---- the one primary action for the current state ----
  let body: React.ReactNode;
  if (!signer) {
    body = (
      <>
        <button
          className="primary wide"
          onClick={() => connect("freighter")}
          disabled={!!busy}
        >
          {busy ?? "Connect wallet"}
        </button>
        <button
          className="textlink center"
          onClick={() => connect("burner")}
          disabled={!!busy}
        >
          Use a test key
        </button>
      </>
    );
  } else if (needsFunds) {
    body = (
      <button
        className="primary wide"
        disabled={!!busy}
        onClick={() =>
          run("Getting test funds", async (step) => {
            await getTestFunds(chain, dep, signer, u!, step);
            setMode("deposit");
            return { text: "1,000 test dUSDC is in your wallet." };
          })
        }
      >
        {busy ?? "Get 1,000 test dUSDC"}
      </button>
    );
  } else if (mode !== "idle" || !hasPos) {
    const m: Mode = mode === "idle" ? "deposit" : mode;
    const max = m === "deposit" ? (u?.balance ?? 0n) : (u?.value ?? 0n);
    body = (
      <>
        <label className="amount">
          <input
            autoFocus
            inputMode="decimal"
            placeholder="0"
            value={amount}
            onChange={(e) => setAmount(e.target.value.replace(/[^0-9.]/g, ""))}
            aria-label={`Amount to ${m}`}
          />
          <button
            className="max num"
            onClick={() => setAmount(units(max, 7, 7).replace(/,/g, ""))}
          >
            MAX {units(max)}
          </button>
        </label>
        {(v?.unreadable ?? 0) > 0 && (
          <p className="w-note err">
            {m === "deposit"
              ? "A pool this vault uses cannot be read right now, so deposits are paused."
              : "A pool this vault uses cannot be read right now. You can still leave with your share of everything else; your share of that pool stays in the vault."}
          </p>
        )}
        <button
          className="primary wide"
          disabled={
            !!busy ||
            !amt ||
            amt <= 0n ||
            amt > max ||
            (m === "deposit" && (v?.unreadable ?? 0) > 0)
          }
          onClick={() => (setMode(m), submit())}
        >
          {busy ?? (m === "deposit" ? "Deposit" : "Withdraw")}
        </button>
        {hasPos && (
          <button
            className="textlink center"
            onClick={() => (setMode("idle"), setAmount(""))}
          >
            Cancel
          </button>
        )}
      </>
    );
  } else {
    body = (
      <>
        <button
          className="primary wide"
          disabled={!!busy}
          onClick={() => setMode("withdraw")}
        >
          {busy ?? "Withdraw"}
        </button>
        {owed.length > 0 ? (
          <button
            className="secondary wide"
            disabled={!!busy}
            onClick={() =>
              run("Claiming", async () => {
                const r = await claim(chain, signer, VAULT);
                return {
                  text: "Claimed your share of the exit tokens.",
                  hash: r.hash,
                };
              })
            }
          >
            Claim exit tokens
          </button>
        ) : (
          <button
            className="secondary wide"
            disabled={!!busy}
            onClick={() => setMode("deposit")}
          >
            Deposit more
          </button>
        )}
      </>
    );
  }

  return (
    <div className="w">
      <header className="w-head">
        <Mark size={24} />
        <span className="w-name">POSTERN VAULT</span>
        <span className="w-net num">TESTNET</span>
        <button
          className="w-i"
          onClick={() => setSheet("info")}
          aria-label="How this vault works"
        >
          i
        </button>
      </header>

      <section className="w-hero">
        <p className="w-label">{hasPos ? "Your position" : "Vault"}</p>
        <motion.p
          key={hasPos ? "u" : "v"}
          className="w-big num"
          initial={{ opacity: 0, y: 8 }}
          animate={{ opacity: 1, y: 0 }}
          transition={{ duration: 0.4, ease: DRAW }}
        >
          {hasPos ? units(u!.value) : v ? units(v.nav) : "0"}
          <span> dUSDC</span>
        </motion.p>
        <Split v={v} total={total} names={names} />
        {v && checked && (
          <p className="w-checked">
            A keeper last read these pools {ledgersAgo(v.ledger - checked)}.
          </p>
        )}
        {signer && v && v.receipts.length > 0 && (
          <button className="w-chip" onClick={() => setSheet("receipts")}>
            <span className="tick" />
            {v.receipts.length} exit{v.receipts.length > 1 ? "s" : ""}
          </button>
        )}
      </section>

      <section className="w-act">
        {body}
        <AnimatePresence>
          {note && (
            <motion.p
              className={`w-note ${note.ok ? "" : "err"}`}
              initial={{ opacity: 0, y: -4 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0 }}
            >
              {note.text}
              {note.hash && (
                <a
                  href={`${EXPLORER}/tx/${note.hash}`}
                  target="_blank"
                  rel="noreferrer"
                >
                  View
                </a>
              )}
            </motion.p>
          )}
        </AnimatePresence>
      </section>

      <AnimatePresence>
        {sheet && v && (
          <motion.div
            className="w-sheet"
            initial={{ y: "100%" }}
            animate={{ y: 0 }}
            exit={{ y: "100%" }}
            transition={{ duration: 0.4, ease: DRAW }}
          >
            <button
              className="w-close"
              onClick={() => setSheet(null)}
              aria-label="Close"
            >
              ×
            </button>
            {sheet === "receipts" ? (
              <>
                <h3>Exit receipts</h3>
                {v.receipts.map((r) => (
                  <div className="w-receipt" key={r.id}>
                    <div>
                      <b>
                        {r.severity === 2
                          ? "Full exit"
                          : `Staged exit, ${pct(r.share_bps, 0)}`}
                        , {names[String(r.target)] ?? shortId(String(r.target))}
                      </b>
                      <small>
                        {r.signals
                          .map(
                            (s) =>
                              `${RULE[s.rule]?.name ?? s.rule}${RULE[s.rule]?.unit === "bps" ? ` ${pct(Number(s.value))}` : ""}`,
                          )
                          .join(", ")}{" "}
                        · ledger {r.ledger}
                      </small>
                    </div>
                    <span className="num">{units(r.position_out)}</span>
                  </div>
                ))}
                <button
                  className="primary wide"
                  onClick={() => {
                    const csv = statementCsv(VAULT, v.receipts, names);
                    const url = URL.createObjectURL(
                      new Blob([csv], { type: "text/csv" }),
                    );
                    const el = document.createElement("a");
                    el.href = url;
                    el.download = `postern-statement-${VAULT.slice(0, 6)}.csv`;
                    el.click();
                    URL.revokeObjectURL(url);
                  }}
                >
                  Export statement
                </button>
              </>
            ) : (
              <>
                <h3>How this vault works</h3>
                <ul className="w-rules">
                  <li>
                    A danger sign must hold <b>{v.tier.hold_ledgers} ledgers</b>{" "}
                    before money moves. Signs nobody can fake cheaply, such as a code
                    change, a pause or an admin change, move it on the first read.
                  </li>
                  <li>
                    Slow signs move <b>{pct(v.tier.stage_bps, 0)}</b> out at a
                    time. Hard signs move everything.
                  </li>
                  <li>
                    Whoever triggers an exit earns{" "}
                    <b>{pct(v.tier.bounty_bps, 1)}</b>, at most{" "}
                    {units(v.tier.bounty_cap)} dUSDC.
                  </li>
                  <li>
                    Fee: <b>{pct(v.tier.fee_bps, 0)}</b> of yield. No admin can
                    change these rules.
                  </li>
                </ul>
                <a
                  className="textlink"
                  href={`${EXPLORER}/contract/${VAULT}`}
                  target="_blank"
                  rel="noreferrer"
                >
                  Vault {shortId(VAULT)} on Stellar Expert
                </a>
                {signer && (
                  <p>
                    <button
                      className="textlink"
                      onClick={() => {
                        if (signer.kind === "burner") forgetBurner();
                        setSigner(null);
                        setU(null);
                        setSheet(null);
                      }}
                    >
                      Disconnect {shortId(signer.address)}
                    </button>
                  </p>
                )}
              </>
            )}
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}

/** Where the money is: one bar, split by pool. Bone open, amber holding, a cord tick for an exit. */
function Split({
  v,
  total,
  names,
}: {
  v: VaultState | null;
  total: bigint;
  names: Record<string, string>;
}) {
  if (!v || total <= 0n) return <div className="split empty" />;
  const parts = [
    ...v.adapters.map((a) => ({
      key: a.adapter,
      name: names[a.target] ?? shortId(a.target),
      value: a.value > 0n ? a.value : 0n,
      state: a.status === 2 ? "exited" : a.signals.length ? "holding" : "open",
    })),
    { key: "idle", name: "Waiting in the vault", value: v.idle, state: "idle" },
  ];
  const exited = v.adapters
    .filter((a) => a.status === 2)
    .map((a) => names[a.target] ?? shortId(a.target));
  return (
    <div className="split-wrap">
      <div className="split">
        {parts
          .filter((p) => p.value > 0n)
          .map((p) => (
            <motion.span
              key={p.key}
              className={`seg ${p.state}`}
              title={`${p.name}: ${units(p.value)}`}
              initial={{ flexGrow: 0 }}
              animate={{ flexGrow: Number((p.value * 1000n) / total) }}
              transition={{ duration: 0.8, ease: DRAW }}
            />
          ))}
      </div>
      <p className="split-legend">
        {parts
          .filter((p) => p.value > 0n)
          .map(
            (p) =>
              `${Math.round(Number((p.value * 100n) / total))}% ${p.key === "idle" ? "waiting in the vault" : `in ${p.name}`}`,
          )
          .join(" · ")}
        {exited.length ? ` · left ${exited.join(", ")}` : ""}
      </p>
    </div>
  );
}
