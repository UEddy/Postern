import { useCallback, useEffect, useMemo, useState } from "react";
import dep0 from "../../../deployments/testnet.json";
import { Chain, NETWORKS } from "../lib/chain.ts";
import {
  claim,
  deposit,
  getTestFunds,
  keepDemoPricesFresh,
  poke,
  readUser,
  readVault,
  statementCsv,
  withdraw,
  type Deployment,
  type UserState,
  type VaultState,
} from "../lib/vault.ts";
import { burner, connectFreighter, forgetBurner, type Signer } from "../lib/wallet.ts";
import { Cord, Mark } from "../ui/Mark.tsx";
import { REASON, RULE, SHORT } from "../ui/words.ts";
import { pct, shortId, units } from "../ui/format.ts";

const dep = dep0 as unknown as Deployment;
const params = new URLSearchParams(location.search);
const VAULT = params.get("vault") ?? dep.contracts.vault;
const EXPLORER = NETWORKS.testnet.explorer;
const ST = ["open", "staged", "exited"] as const;

function parseAmount(s: string): bigint | null {
  if (!/^\d+(\.\d{0,7})?$/.test(s.trim())) return null;
  const [w, f = ""] = s.trim().split(".");
  return BigInt(w) * 10_000_000n + BigInt(f.padEnd(7, "0"));
}

export function Widget() {
  const chain = useMemo(() => new Chain("testnet", import.meta.env.VITE_TESTNET_RPC_URL || undefined), []);
  const [v, setV] = useState<VaultState | null>(null);
  const [names, setNames] = useState<Record<string, string>>({});
  const [signer, setSigner] = useState<Signer | null>(null);
  const [u, setU] = useState<UserState | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [note, setNote] = useState<{ kind: "ok" | "err"; text: string; hash?: string } | null>(null);
  const [tab, setTab] = useState<"deposit" | "withdraw">("deposit");
  const [amount, setAmount] = useState("");

  const refresh = useCallback(async () => {
    try {
      const s = await readVault(chain, VAULT);
      setV(s);
      if (signer) setU(await readUser(chain, dep, VAULT, s.underlying, s.basket, signer.address));
    } catch (e: any) {
      setNote({ kind: "err", text: `Could not read the vault: ${e?.message ?? e}` });
    }
  }, [chain, signer]);

  useEffect(() => {
    refresh();
    const t = setInterval(refresh, 15_000);
    return () => clearInterval(t);
  }, [refresh]);

  useEffect(() => {
    if (!v) return;
    const missing = v.adapters.map((a) => a.target).filter((t) => !names[t]);
    if (!missing.length) return;
    Promise.all(missing.map(async (t) => [t, String((await chain.instance(t)).storage.get("Name") ?? shortId(t))] as const)).then(
      (rows) => setNames((n) => ({ ...n, ...Object.fromEntries(rows) })),
    );
  }, [v, chain, names]);

  async function run(label: string, f: (step: (s: string) => void) => Promise<{ hash?: string; text: string } | void>) {
    setBusy(label);
    setNote(null);
    try {
      const r = await f((s) => setBusy(s));
      if (r) setNote({ kind: "ok", ...r });
      await refresh();
    } catch (e: any) {
      setNote({ kind: "err", text: String(e?.message ?? e) });
    } finally {
      setBusy(null);
    }
  }

  const connect = (kind: "freighter" | "burner") =>
    run(kind === "freighter" ? "Connecting Freighter" : "Creating a burner key", async () => {
      const s = kind === "freighter" ? await connectFreighter() : burner();
      setSigner(s);
      if (v) setU(await readUser(chain, dep, VAULT, v.underlying, v.basket, s.address));
    });

  const amt = parseAmount(amount);
  // round up so the user gets at least what they typed, never more shares than they hold
  const sharesFor = (value: bigint) => {
    if (!v || v.nav <= 0n || !u) return 0n;
    const s = (value * v.totalShares + v.nav - 1n) / v.nav;
    return s > u.shares ? u.shares : s;
  };
  const canAct = !!signer && !!u && !busy;
  const needsFunds = !!u && (!u.funded || !u.trustline || (u.balance === 0n && !u.faucetClaimed));
  const exited = v?.adapters.filter((a) => a.status === 2).length ?? 0;
  const owed = u ? Object.entries(u.owed).filter(([, x]) => x > 0n) : [];

  return (
    <div className="w">
      <header className="w-head">
        <Mark size={30} inverted />
        <div>
          <div className="w-title">Ripcord vault</div>
          <div className="w-sub mono">
            {v ? `${v.tier.name[0].toUpperCase()}${v.tier.name.slice(1)} tier` : "…"} ·{" "}
            <a href={`${EXPLORER}/contract/${VAULT}`} target="_blank" rel="noreferrer">
              {shortId(VAULT)}
            </a>
          </div>
        </div>
        <span className="w-net mono">Testnet</span>
      </header>

      <section className="w-pos">
        <p className="eyebrow">Your position</p>
        <div className="w-big num">
          {u ? units(u.value) : "0"} <span>dUSDC</span>
        </div>
        <div className="w-meta mono">
          {v ? (
            <>
              Vault holds {units(v.nav)} · {units(v.idle)} waiting in the vault
              {exited ? ` · ${exited} pool${exited > 1 ? "s" : ""} exited` : ""}
            </>
          ) : (
            "Reading the vault…"
          )}
        </div>
      </section>

      <section className="w-wallet">
        {!signer ? (
          <>
            <button className="btn" onClick={() => connect("freighter")} disabled={!!busy}>
              Connect Freighter
            </button>
            <button className="btn ghost" onClick={() => connect("burner")} disabled={!!busy}>
              Try with a burner key
            </button>
            <p className="w-hint">
              A burner key is a testnet account created in this tab. It never leaves your browser and disappears when
              you close the tab.
            </p>
          </>
        ) : (
          <>
            <div className="w-acct">
              <span className="chip">{signer.kind === "freighter" ? "Freighter" : "Burner"}</span>
              <a className="mono" href={`${EXPLORER}/account/${signer.address}`} target="_blank" rel="noreferrer">
                {shortId(signer.address)}
              </a>
              <span className="num w-bal">{u ? `${units(u.balance)} dUSDC` : "…"}</span>
              <button
                className="linkish"
                onClick={() => {
                  if (signer.kind === "burner") forgetBurner();
                  setSigner(null);
                  setU(null);
                }}
              >
                Disconnect
              </button>
            </div>
            {needsFunds && (
              <button
                className="btn ghost wide"
                disabled={!!busy}
                onClick={() =>
                  run("Getting test funds", async (step) => {
                    await getTestFunds(chain, dep, signer, u!, step);
                    return { text: "Ready: 1,000 dUSDC from the demo faucet." };
                  })
                }
              >
                Get 1,000 test dUSDC
              </button>
            )}
          </>
        )}
      </section>

      <section className="w-act">
        <div className="tabs" role="tablist">
          {(["deposit", "withdraw"] as const).map((t) => (
            <button key={t} role="tab" aria-selected={tab === t} className={tab === t ? "on" : ""} onClick={() => setTab(t)}>
              {t === "deposit" ? "Deposit" : "Withdraw"}
            </button>
          ))}
        </div>
        <div className="amount">
          <input
            inputMode="decimal"
            placeholder="0.00"
            value={amount}
            onChange={(e) => setAmount(e.target.value.replace(/[^0-9.]/g, ""))}
            aria-label="Amount in dUSDC"
          />
          <span className="unit mono">dUSDC</span>
          <button
            className="max mono"
            disabled={!u}
            onClick={() => u && setAmount(units(tab === "deposit" ? u.balance : u.value, 7, 7).replace(/,/g, ""))}
          >
            MAX
          </button>
        </div>
        <button
          className={`btn wide ${tab === "deposit" ? "" : "cord"}`}
          disabled={!canAct || !amt || amt <= 0n}
          onClick={() =>
            tab === "deposit"
              ? run("Depositing", async (step) => {
                  await keepDemoPricesFresh(chain, dep, step);
                  step("Waiting for your signature");
                  const r = await deposit(chain, signer!, VAULT, amt!);
                  setAmount("");
                  return { text: `Deposited ${units(amt!)} dUSDC.`, hash: r.hash };
                })
              : run("Withdrawing", async (step) => {
                  await keepDemoPricesFresh(chain, dep, step);
                  const all = u && amt! >= u.value;
                  const sh = all ? u!.shares : sharesFor(amt!);
                  step("Waiting for your signature");
                  const r = await withdraw(chain, signer!, VAULT, sh);
                  setAmount("");
                  return { text: `Withdrew ${units(BigInt(r.ret ?? 0))} dUSDC.`, hash: r.hash };
                })
          }
        >
          {busy ?? (tab === "deposit" ? "Deposit" : "Withdraw")}
        </button>
        {owed.length > 0 && (
          <button className="btn ghost wide" disabled={!canAct} onClick={() => run("Claiming", async () => {
            const r = await claim(chain, signer!, VAULT);
            return { text: "Claimed your share of the exit tokens.", hash: r.hash };
          })}>
            Claim exit tokens ({owed.length})
          </button>
        )}
        {note && (
          <p className={`w-note ${note.kind}`}>
            {note.text}{" "}
            {note.hash && (
              <a href={`${EXPLORER}/tx/${note.hash}`} target="_blank" rel="noreferrer" className="mono">
                {note.hash.slice(0, 8)}
              </a>
            )}
          </p>
        )}
      </section>

      <section className="w-list">
        <div className="w-row-head">
          <p className="eyebrow">Where the money is</p>
          <button
            className="btn small ghost"
            disabled={!canAct}
            title="Anyone can ask the vault to check its rules. A confirmed exit pays the caller a capped bounty."
            onClick={() =>
              run("Checking", async (step) => {
                await keepDemoPricesFresh(chain, dep, step);
                step("Waiting for your signature");
                const r = await poke(chain, signer!, VAULT);
                const n = Number(r.ret ?? 0);
                return { text: n ? `${n} exit${n > 1 ? "s" : ""} made. The bounty went to you.` : "Checked: nothing needs to exit right now.", hash: r.hash };
              })
            }
          >
            Check now
          </button>
        </div>
        {v?.adapters.map((a, i) => {
          const st = a.screen && !a.screen.pass && a.status === 0 && a.value <= 0n ? "out" : ST[a.status] ?? "open";
          return (
            <div className="w-pool" key={a.adapter}>
              <Cord state={st} size={30} />
              <div className="w-pool-main">
                <div className="w-pool-top">
                  <b>Blend · {names[a.target] ?? shortId(a.target)}</b>
                  <span className="num">{a.value >= 0n ? units(a.value) : "unreadable"}</span>
                </div>
                <div className="w-pool-sub">
                  {a.status === 2 ? (
                    <span className="chip bad">exited</span>
                  ) : a.status === 1 ? (
                    <span className="chip warn">staged</span>
                  ) : a.screen?.pass ? (
                    <span className="chip good">open</span>
                  ) : (
                    <span className="chip bad" title={(a.screen?.reasons ?? []).map((r) => REASON[r] ?? r).join(" ")}>
                      kept out: {(a.screen?.reasons ?? []).map((r) => SHORT[r] ?? r).join(", ")}
                    </span>
                  )}
                  {a.signals.map((s) => {
                    const seen = a.first_seen?.[s.rule];
                    const held = seen !== undefined && v ? Math.max(0, v.ledger - Number(seen)) : 0;
                    const r = RULE[s.rule];
                    const val = r?.unit === "bps" ? pct(Number(s.value)) : "";
                    return (
                      <span key={s.rule} className={`chip ${s.severity === 2 ? "bad" : "warn"}`} title={r?.what}>
                        {r?.name ?? s.rule} {val}
                        {seen !== undefined && a.status !== 2 ? ` · held ${held}/${v?.tier.hold_ledgers} ledgers` : ""}
                      </span>
                    );
                  })}
                </div>
              </div>
              <span className="w-idx mono">{i + 1}</span>
            </div>
          );
        })}
      </section>

      <section className="w-list">
        <div className="w-row-head">
          <p className="eyebrow">Exit receipts</p>
          <button
            className="btn small ghost"
            disabled={!v?.receipts.length}
            onClick={() => {
              const csv = statementCsv(VAULT, v!.receipts, names);
              const url = URL.createObjectURL(new Blob([csv], { type: "text/csv" }));
              const el = document.createElement("a");
              el.href = url;
              el.download = `ripcord-statement-${VAULT.slice(0, 6)}.csv`;
              el.click();
              URL.revokeObjectURL(url);
            }}
          >
            Export statement
          </button>
        </div>
        {v && v.receipts.length === 0 && <p className="w-hint">No exits yet.</p>}
        {v?.receipts.map((r) => (
          <div className="w-receipt" key={r.id}>
            <span className="num rid">#{r.id}</span>
            <div>
              <b>
                {r.severity === 2 ? "Full exit" : `Staged exit, ${pct(r.share_bps, 0)}`} from {names[String(r.target)] ?? shortId(String(r.target))}
              </b>
              <div className="mono small muted">
                {r.signals.map((s) => `${RULE[s.rule]?.name ?? s.rule} ${RULE[s.rule]?.unit === "bps" ? pct(Number(s.value)) : ""}`).join(", ")} · ledger{" "}
                {r.ledger} · {new Date(Number(r.timestamp) * 1000).toISOString().slice(0, 16).replace("T", " ")} UTC
              </div>
            </div>
            <div className="r">
              <div className="num">{units(r.position_out)}</div>
              <div className="mono small muted">bounty {units(r.bounty)}</div>
            </div>
          </div>
        ))}
      </section>

      {v && (
        <footer className="w-foot mono">
          Rules hold {v.tier.hold_ledgers} ledgers before an exit · staged exits take {pct(v.tier.stage_bps, 0)} · caller bounty{" "}
          {pct(v.tier.bounty_bps, 1)}, at most {units(v.tier.bounty_cap)} · fee {pct(v.tier.fee_bps, 0)} of yield · ledger {v.ledger}
        </footer>
      )}
    </div>
  );
}
