# Ripcord: build spec

This is the plan Ripcord was built from, kept as written on Dec 19, 2026: version 6 of the spec plus the updates (versions 7 to 9) made the same day. What was built, what runs where and what differs from this plan is in the [README](../README.md).


> CHANGE 2026-12-19 10:25 UTC: no adapter is added or removed for Dec 29. Three changes: (1) every adapter reads an issuer-freeze signal, the asset contract's authorized(holder) for the pool or vault and for the core contract, for each asset the position touches; a false is a full exit trigger for the other assets and a stop for that asset. (2) The entry screen pins every asset by issuer address, never by code, and labels issuer powers: "issuer can freeze" (USDC, EURC: revocable) and "issuer can claw back" (PYUSD, CETES, USTRY, TESOURO, Ondo USDY). The allowlist cannot demand non-revocable assets, because that would exclude USDC. (3) Upshift adapter: Gami says 95% of its earnUSDC sits in Fordefi custody wallets, so redeem only reaches idle funds; the adapter exits pro rata from idle and reports the rest as queued. Details: section "Update, version 9" below.

## What the live checks found (sources)
- Prior art: nobody found shipping this product on Stellar or elsewhere. Closest: Tezoro (SCF #42, awarded $143.8K): a Stellar yield aggregator routing across Blend, Aquarius and Soroswap, with its Ethereum keeper doing "autonomous withdrawals from risky markets (high utilization or bad debt exposure)"; its Stellar milestones list a keeper for rebalance and harvest, and the page does not say the Stellar keeper will make risk-triggered withdrawals (https://communityfund.stellar.org/submissions/recGl3bJHP5TkDOj7). Its Stellar repo (testnet) refuses unhealthy strategies at allocation but has no risk exit (https://github.com/tezoroproject/tezoro-yield-aggregator-stellar). Others are off-chain, role-gated or protocol-side: Hypernative and Cyvers monitoring on Stellar (SCF #26), DeFindex's manual Emergency Manager rescue, Upshift and Gami Labs operator-run vaults, Cobo Argus with BlockSec (EVM auto-withdraw on a pause, off chain), DeFi Saver (user-position triggers), Morpho forceDeallocate (not risk-triggered), ERC-7265 (protocol-side). In Full Orbit: Sluice and Setpam are protocol-side; Mercury screens markets.
- Live Blend pools: only one Blend pool is Active, Fixed v2.1 (about $82.2M, mostly XLM, at ledger 66,062,675 on Dec 18, 2026). Fixed V2 and YieldBlox V2 are On-Ice; Etherfuse, Orbit, Forex, Solv and Spectra PT pools are frozen or near empty (third-party census at ledger 65,299,691, Nov 4, 2026, Keel-Official repo; decoded ledger entries). Fixed v2.1's oracle is a Blend oracle-aggregator instance with one Reflector source, max age 900 s and max deviation 60% for XLM, 20% for USDC and EURC; its USDC reserve has c_factor 0.95 and a 1 billion supply cap. YieldBlox V2's oracle was also an aggregator fork with one Reflector DEX source and a 10% deviation check that compared only the two newest rounds, which two poisoned rounds passed. So "uses a deviation-checking aggregator" does not by itself make a pool safe, and supply caps on mainnet are set far above real liquidity, so a cap-based screen would reject every pool.
- Correction to earlier rounds: YieldBlox's pool read Reflector through an aggregator fork with a weak check, not Reflector directly.

## Who it is for
Wallets and treasury apps that park users' USDC in Stellar DeFi: Meru (non-custodial USDC wallet for SMEs, freelancers and remote workers in Latin America, "has Blend integrated", SDF case study) and wallets on DeFindex such as Beans (Meridian 2026 session). Second segment: liquidity providers in Aquarius stable pools. No partner has agreed; these are the named integration paths.

## What it is
One guarded position manager. A core Soroban contract holds tier rules, receipts, reopen logic, the bounty, fees and accounting; per-protocol adapters (shared interface: read_signals, exit, position_value) read each protocol's own on-chain state and perform exits.
1. Blend adapter (v2 and v2.1 pools): backstop q4w_pct, pool status, utilization from get_reserve, oracle price vs a rate-limited reference.
2. Aquarius adapter (stable pools): kill-switch flags; the pool's own price for the pair versus 1:1 beyond a band; reserve drain speed against stored past readings.
3. DeFindex: a thin guarded strategy over the Blend adapter (implements DeFindexStrategyTrait); while exited it still accepts deposits and holds them as USDC, so a DeFindex vault never breaks.

## Entry screen (rebuilt to fit live pools)
Per tier, fixed at deploy: (a) the pool's oracle must enforce a max age; (b) every collateral asset whose current supplied value (from get_reserve) times c_factor exceeds a small share of the pool's borrowable liquidity must be on the tier's allowlist of deep-market assets (for example XLM, USDC, EURC); (c) the pool must be Active. This screens out the YieldBlox setup (thin USTRY collateral) on measured exposure rather than on caps. On today's data Fixed v2.1 passes the Conservative tier, which is the only live pool. The read-only page shows the screen result and reasons for every Blend and Aquarius pool, including warnings such as Fixed v2.1's single oracle source and 60% XLM deviation limit.

## Rules and exits
- One rule set per vault instance (risk tiers). No admin; tier parameters, adapter set and allowlist are immutable per instance; changes mean a new instance; no upgrade path.
- Signals must hold for N ledgers before exit (no single-read triggers, no bounty on a one-read signal), which blocks swap-and-swap-back bounty farming on AMM pools.
- Reference price: update() reads the pool's own oracle (caller supplies no value) at most once per interval and moves at most a capped percentage.
- Full exit of available liquidity on status leaving Active or a price jump; staged, pro-rata exits only for slow warnings (q4w rising, utilization). Move mode (to a second screened pool) is off when the fired rule is backstop-driven, since Blend backstops share the Comet LP token.
- Aquarius exit: min_amounts from current reserves within a slippage band (never from a 1:1 reference), so it does not revert in a depeg; the user keeps both returned tokens and the receipt records the mix; it does not swap the bad leg.
- reopen() is permissionless once every rule stays false for M ledgers. Capped bounty for the exit caller.
- Exit receipts (rule, readings, ledger, share recovered, token mix) as events; the widget exports them as a statement.

## Safety engineering
Internal asset accounting (unsolicited transfers ignored) and locked first-deposit shares; checked i128 math; storage layout and TTL policy stated (instance for config, persistent per depositor, extended on every touch) with an archive-and-restore test; optional depositor allowlist for treasury instances; per-adapter position limits. Tests: every rule, persistence, reference rate limit and slow-drag, staged and full exits, pro-rata accounting, inflation attack, reopen, bounty cap, Aquarius depeg exit, DeFindex strategy while exited, TTL restore.

## Product surface
Embeddable deposit widget (tier choice, live signals, exit status, receipts); read-only mainnet page; fee: a small fee on yield set per instance and paid to the maintainer; README sections: what is mocked, compliance (non-custodial infrastructure; the integrating wallet owns KYC and disclosures), honest limits (cannot beat an attack in the ledger it happens; exits capped by available liquidity; Blend mainnet coverage is effectively one live pool today), and "After Full Orbit" (adapters for Templar and Sushi once their source is public, SCF application, audit before mainnet funds).

## One-command demo
Local quickstart with a pinned image and prebuilt Blend v2 and Aquarius wasm whose hashes match mainnet; deploys a screened and an unscreened Blend pool, an Aquarius stable pool and the layer. Replays: YieldBlox-style poisoned rounds (screen keeps funds out; attacker drains the other pool; position untouched), Comet-style backstop queue (staged exit with receipt), stable depeg (Aquarius exit without revert, token mix recorded), reopen. Plain Blend position vs guarded position shown side by side. DeFindex vault flow runs from a recorded testnet run with contract IDs and hashes in the README.

## Update, version 7 (2026-12-19): coverage across Stellar
Goal: cover all of Stellar DeFi that a contract can reach.
- Dec 29 build: five adapters. (1) Blend family: Blend v2 and v2.1, Templar Precept (a Blend v2 fork on Soroban; correction to v5 and v6, which said Templar had no public Soroban source: its lending markets run on NEAR, but Precept is open source on Soroban), BLNT V3, Orbit and YieldBlox pools. (2) Upshift vault: Upshift, plus Gami Labs and Stellar DeFi Hub Evergreen vaults that run Upshift's code (to confirm by Wasm hash). (3) DeFindex vault withdraw (replaces the guarded-strategy-only packaging; the strategy wrapper stays as the delivery route). (4) Aquarius standard and stable pools. (5) Soroswap pairs.
- Later: Aquarius concentrated pools, Phoenix, Comet, K2, Sushi Stellar and Curve Stellar (no public source yet), Spectra, Tezoro and Nectar (testnet only), DeFi Hub pre-deposit vaults.
- Not reachable by any contract: classic AMM pools and SDEX offers, permissioned fund tokens (BENJI, Spiko, WisdomTree), Templar's NEAR markets, asynchronous vaults (Untangled), closed or unlaunched products.
- New shared signal: any change in a held pool's or vault's Wasm hash (get_address_executable) counts as a warning.
- Honest limits added to the README: Upshift exits are capped at the vault's idle balance and revert while paused; operator-reported balances in Upshift subaccounts cannot be checked on chain; DeFindex withdraw reverts if a strategy cannot unwind.

## Update, version 8 (2026-12-19): coverage confirmed on chain
- Upshift adapter confirmed: Gami (Wasm 4b3d9f6b) and DeFi Hub Evergreen (Wasm 3bd05dfa) vaults share the Upshift interface; one adapter covers them. DeFi Hub vaults hold $103.0M USDC and 77.5M PYUSD idle; Gami earnUSDC holds $453.9K idle. All are upgradeable by upgrade(new_wasm_hash, operator), so the Wasm-hash signal is a full exit trigger for this adapter, and pause(admin) is a full exit trigger too (redeem reverts once paused, so the layer must exit on the first pause warning it can see, such as an admin or operator change, not after).
- Blend adapter covers Templar Precept (Blend v2 interface, own build) and BLNT V3 (adds clawback and force_withdrawal: both become signals).
- Fixed v2.1 is Active on Dec 19 with about $86.2M held, so the demo pool is live.
- Aquarius adapter now rests on docs only (repo 404). Exit signature confirmed; withdrawals have no documented kill switch.
- Sources: the contracts' pages on stellar.expert, the Blend app and the Aquarius docs, read on Dec 19, 2026.

## Update, version 9 (2026-12-19 10:25 UTC): issuer flags, Gami and Templar pages
- Issuer flags from Horizon (horizon.stellar.org/assets): Circle USDC and EURC are revocable, no clawback. Paxos PYUSD (issuer GDQE7I…, domain token-metadata.paxos.com) is revocable with clawback. Etherfuse CETES, USTRY and TESOURO (issuer GCRYUGD5…ATMYWC, etherfuse.com) are revocable with clawback; holders 1,414, 1,193 and 221. Ondo USDY (issuer GAJMPX5N…TADAZ6, ondo.finance, 3,459 holders) is revocable with clawback. None is auth-required, none is immutable.
- Lookalikes exist: a second USDY issuer GCLFMBAF…7EONDO uses the domain finance-ondo.com, and several JTRSY issuers use domains like treasury.dtcc.company. So the screen pins issuers by address.
- deJTRSY: the only classic issuer found (GA3XIPEQ…O7GFDV, ultramint.org, 6 holders) could not be tied to the real product; treat deJTRSY as unknown until its contract address comes from the issuer's own docs.
- Gami earnUSDC page: TVL $35.73M, 10% realized APY, 0% withdrawal fee, 10% performance fee, withdrawals run through the Upshift app; its transparency panel says about 95% sits in Fordefi custody wallets (that panel's own figures and date look stale). On chain the vault holds $453.9K idle.
- Templar app: total deposits $35.9M for Templar and Precept, Templar $29.6M (both per DefiLlama), so Precept is about $6.3M. The app does not label which markets are Precept, so which Stellar pools are official stays unconfirmed.
