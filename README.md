# Postern

**They guard a pool. Postern guards your money across every pool.**

Postern is an exit layer for Stellar DeFi. It holds a wallet's or treasury's position in Blend, Upshift, DeFindex, Aquarius or Soroswap, reads each protocol's own on-chain danger signals, and leaves before the damage reaches its depositors: in stages for slow warnings, in full for hard ones. Every exit leaves a receipt on chain. Pool-side guards, such as Sluice and Setpam in this hackathon, protect one pool from the inside, and only a pool that chooses to install them. Postern works from the depositor's side, in any pool, including ones that will never add a guard.

**A risk map of Stellar right now.** The [Pools page](https://trypostern.vercel.app/pools.html) runs Postern's entry screen on live mainnet data. At ledger 66,093,068 (20 Dec 2026): 10 of the 18 DeFindex vaults that hold real money have a paused strategy; every Precept-build pool fails the oracle check (its oracle sets no maximum price age); YieldBlox is on ice; and only one Blend-family pool, Fixed v2.1, passes, with a warning that its backstop is 0.9% of what it has lent out.

**Other teams' contracts working with it, on testnet.** A DeFindex vault created by DeFindex's own factory invested through Postern's strategy, and a harvest call, the one DeFindex keepers make, set off a full exit from Blend while that money sat in the pool. A real Aquarius pool, created by Aquarius' own router, was drained, and Postern exited it and paid the keeper in both tokens.

**Breadth, not one story.** Five protocols, more than 20 on-chain rules, staged and full exits, a held bounty that pays nobody for a spike, and six replayed scenarios, of which the YieldBlox oracle attack is one.

**Bank runs:** Postern sizes each Blend position to a share of the pool's free liquidity and leaves while the whole position still fits, so in a supplier run it gets out while a plain supplier is refused (demo scene 6). **Fast attacks:** new money is spread across pools with a cap per pool, and code, oracle, admin and freeze signals and a 50% price jump exit on the first read; an attack inside one transaction is still out of reach ([details](#bank-runs-and-fast-attacks)).

**Who gets it with no code:** any wallet built on DeFindex can offer guarded deposits by adding Postern's strategy to its vault. Meru, a USDC wallet with Blend integrated, is the kind of wallet it is for.

Site: [trypostern.vercel.app](https://trypostern.vercel.app). Built for Stellar Hacks: Full Orbit. The plan it was built from is in [docs/SPEC.md](docs/SPEC.md).

## Who it's for

- **Wallets and treasury apps** that park their users' USDC in Stellar DeFi and cannot watch every pool around the clock. For example Meru, a non-custodial USDC wallet for small businesses and remote workers in Latin America that has Blend integrated (SDF case study), and wallets built on DeFindex vaults. They embed the vault or call it from their app ([docs/INTEGRATE.md](docs/INTEGRATE.md)).
- **Their users**, who hold the deposit: they see where their money sits and get a receipt when it leaves a pool.
- **Liquidity providers** in Aquarius and Soroswap pools, through an LP instance of the vault.

No partner has agreed to use Postern; these are the integration paths it is built for.

## For the judges

**Try it without a wallet (2 minutes, testnet):** open [trypostern.vercel.app/embed.html](https://trypostern.vercel.app/embed.html), choose **Use a test key** (a throwaway key in that browser tab), then **Get 1,000 test dUSDC**, then deposit. The bar shows which pools hold the money. With Freighter on testnet, **Connect wallet** works the same way.

**Run it locally:**

```bash
make demo      # five scenarios replayed on the real contract code in a local Soroban host
make test      # 102 tests
make testnet   # fresh deployment on testnet and a live exit
```

**Check it on chain (testnet):**

| What | Where |
|---|---|
| The Postern vault | [`CA5N47JO...`](https://stellar.expert/explorer/testnet/contract/CA5N47JOTTAXPTALGCSSQX3EZ4UPP6S6CJKVKA6JR6XV3ACEL7LGKA4C) |
| A full exit on a rising backstop queue, set off by a harvest call (the one DeFindex keepers make) while DeFindex money sat in the pool, receipt #0 | [tx `acf67b1a`](https://stellar.expert/explorer/testnet/tx/acf67b1ab8923baef8cbec9cc3f9df8bf29c37f9a796911a1a02d0f0a946fee7) |
| The held bounty paid once the rule had lasted another hold period | [tx `3d7a6d64`](https://stellar.expert/explorer/testnet/tx/3d7a6d643c25e75d4b360d8f80c94ba7dbe379c2533d4cb4288ecff9edc4c628) |
| The same pool reopened after the queue was cancelled and stayed quiet | [tx `f6473fcb`](https://stellar.expert/explorer/testnet/tx/f6473fcbbaf4e336a5feb3c8f34a1f8f0a74a6d77304daec212d6277f6ca7aa8) |
| A full exit from a real Aquarius pool on a reserve drain; the keeper's bounty paid in both tokens a hold period later | [tx `f6089260`](https://stellar.expert/explorer/testnet/tx/f60892601354322eb4c2de8b1bc5ea24d433292f3cb130bf7d7f4bafdff28516), [tx `bde0d617`](https://stellar.expert/explorer/testnet/tx/bde0d617eb7e6a7f174dc8169f71d4276e27bc06e81bf3fbe74811c864e726a7) |
| A DeFindex vault holding Postern as a strategy, created by DeFindex's factory | [tx `cf66a758`](https://stellar.expert/explorer/testnet/tx/cf66a7580aef2349d00e47d94686488fcf617ae47ef706299b43a45c7752c417) |

**See it on mainnet (read only):** [the Pools page](https://trypostern.vercel.app/pools.html) runs the entry screen on Blend-family, Aquarius, Soroswap, DeFindex and Upshift contracts from the browser.

**What is not real yet:** the demo oracle and test tokens, and the limits listed under [What is mocked or unfinished](#what-is-mocked-or-unfinished). Postern is unaudited and has no mainnet deployment.

## What it does

A depositor puts USDC (or LP shares, for an AMM instance) into a Postern vault. The vault supplies it through a fixed set of protocol adapters. Anyone can call `poke`:

1. Each adapter reads its protocol's public state and reports the rules that fire.
2. A rule must read true at two observations at least `hold_ledgers` apart. Spikes timed to two pokes can still look like a rule that held, so the bounty is held too: see step 4. **Firm** rules, the ones nobody can switch on and off cheaply (a code upgrade, a swapped oracle, a pause or kill switch set by an admin, an admin, operator or manager change, an issuer freeze, socialised bad debt, an oracle price that jumps past a second, wider band), act on the first read instead.
3. A confirmed slow rule (a backstop queue rising, high utilization, free liquidity draining, a position growing large against what the pool can pay out) exits a share of the position per stage. A confirmed hard rule (a pool leaving Active, an oracle price jump, bad debt, a pause warning, a code upgrade, a drain or cover past the full line) exits everything the protocol will release.
4. The exit is recorded as a receipt (rule, readings, ledger, share, tokens back). The caller earns a capped bounty: a share of the position that left, in the same tokens that came back, so an LP vault pays one too. It is held for another `hold_ledgers` and paid only if the rule still reads true then; otherwise it goes back to the depositors. A spike someone switches on and off forces at most an exit that a keeper later reopens, and pays nobody.
5. Anyone can `reopen` once every rule has stayed false for `reopen_ledgers`. While a rule marked as shared risk is confirmed (a Blend backstop queue, since Blend backstops share one LP token), new deposits wait in the vault instead of going to another pool.

Before money goes in at all, an entry screen checks each pool. For Blend: the pool's oracle must enforce a maximum price age, every thin collateral asset that carries more than a small share of the pool's borrowable liquidity must be on the tier's allowlist of deep-market assets, the pool must be Active, and, when the tier pins builds, its code must be one of them. A backstop worth less than a set share of the pool's debt is shown as a warning. This is what keeps funds out of a YieldBlox-style pool, measured on real exposure rather than on supply caps (mainnet caps are set far above real liquidity).

New money is spread evenly across the open adapters that pass their screen, up to each adapter's limit, the tier's share of the vault's value (`max_share_bps`) and the adapter's own `room`. The Blend adapter's room keeps each position under a set share of the pool's free liquidity.

## Bank runs and fast attacks

Postern can come out ahead in most bank runs. It cannot escape an attack that drains a pool inside one transaction; there it can only hold less in each pool before it happens.

**Bank runs.** A supplier run is a race for the pool's free liquidity, and on Stellar it is not won by paying a higher fee: the order of transactions inside a ledger is shuffled, and fees buy inclusion, not position ([Stellar docs, transaction lifecycle](https://developers.stellar.org/docs/learn/fundamentals/transactions/transaction-lifecycle)). Postern wins by needing less of the door and seeing the run sooner:

- **Sized to the exit:** the Blend adapter takes new money only up to `cover_bps` of the pool's free liquidity (20% in the demo). A position that small still fits in one exit until other suppliers have taken most of the free money.
- **`cover`:** if free liquidity shrinks until the position is a large share of it (35% slow, 60% full in the demo), Postern leaves while the whole position still fits.
- **`drain`:** free liquidity falling fast since a stored reading (15% slow, 30% full), counting only what other suppliers and borrowers did, not Postern's own moves. The stored reading falls at most half of the slow line per interval, so an update cannot hide a drain.
- **`over_max_util`:** utilization above the reserve's own `max_util`. Borrowers cannot push it there, so suppliers are leaving.
- **`bad_debt`:** the backstop holds liabilities in the pool, bad debt waiting for an auction. It comes before the `b_rate` drop that means suppliers have lost money.
- **First-read exits** for firm rules, so a pause, a code change or a swapped oracle never waits out the hold.

**Fast attacks.** Blend v2 has flash loans, and an admin can upgrade some contracts and drain them in the same call. Nothing reacts inside one transaction, so Postern limits what one attack can take beforehand:

- **Spread and capped:** money is split across pools instead of filling the first one, and `max_share_bps` caps any one pool's share of the vault.
- **Backstop against debt:** the Blend screen warns (`backstop_thin`) when a pool's backstop, its first-loss capital, is worth less than `backstop_min_bps` of what it has lent out. It is a warning, not a refusal: on mainnet today Blend's main pool, Fixed v2.1, holds a backstop of about $106,600 against $11.9M lent out, 0.9%, under the 5% line.
- **Pinned code:** a Blend tier can list the pool builds it accepts (`code_allow`), so an unknown or upgradeable fork fails the screen. The Upshift adapter's `allow_upgrade: false` fails Upshift vaults, whose admin can replace their code.
- **Sharp price jumps on the first read:** a watched price past `price_firm_bps` (50% in the demo, as in a poisoned round) exits at once. The YieldBlox attack took seven transactions before bridging out (trades on the DEX, an oracle update, then borrows; [BlockSec's analysis](https://blocksec.com/blog/yieldblox-dao-incident-on-stellar-oracle-misconfiguration-enabled-a-10m-drain)), so there is a gap between steps, but a keeper whose poke lands in the same ledger as the borrow has no better than an even chance of going first.

What none of this changes: a drain inside one transaction, an upgrade and drain in one call, and bugs in protocol code. The run rules also cost false exits, each costing the yield of the time until the pool reopens (100 ledgers in the demo).

Postern also ships as a DeFindex strategy (`contracts/defindex-strategy`), so a DeFindex vault can allocate to a guarded position the same way it allocates to any strategy.

There is no admin. Tier rules, the adapter set, position limits and the depositor allowlist are fixed per vault instance; a change means a new instance.

## Coverage

| Adapter | Covers | Exit call | Signals read on chain |
|---|---|---|---|
| Blend | Blend v2 and v2.1 pools, and forks with the same pool interface (Templar Precept; BLNT V3, whose backstop reports in another shape that the adapter also reads) | `submit` withdraw, capped by free liquidity | pool status, backstop `q4w_pct`, utilization and utilization above `max_util`, free liquidity drain, position against free liquidity, bad debt on the backstop, falling `b_rate` (socialised bad debt), oracle price vs a rate limited reference, pool or oracle code change |
| Upshift | Upshift vaults, including Gami Labs earnUSDC and Stellar DeFi Hub Evergreen (same interface, two builds) | `redeem`, capped by the vault's idle balance | pause, admin change or pending admin, operator change, code change, share price drop, idle cover, deployed vs wallet-attributed AUM gap, loosened AUM limits |
| DeFindex | Single-asset DeFindex vaults | `withdraw(shares, min_out, from)` | value per share drop, paused strategy, manager or emergency manager change, code change, idle share |
| Aquarius | Standard and stable pools (LP providers) | pool `withdraw` with minimums from current reserves | swap or deposit kill switch, pool quote vs 1:1 for pegged pairs, reserve drain vs a stored reading, stable `A` change, code change |
| Soroswap | Pairs (LP providers) | LP to pair, then `withdraw(to)`, checked against reserves | reserve ratio vs a rate limited reference, reserve drain, code change |

Every adapter also reads an **issuer freeze**: the token contract's `authorized(holder)` for the pool or vault, the adapter and the Postern vault. A frozen balance is a full exit signal; an exit that the frozen asset blocks fails on its own and never blocks the rest of a `poke`.

Not reachable by any contract: classic Stellar AMM pools and SDEX offers, permissioned fund tokens (BENJI, Spiko, WisdomTree), Templar's NEAR markets, asynchronous vaults.

## Proof it runs

### On testnet (live exit)

`make testnet` deploys a fresh Blend v2 (from the vendored Blend Wasm) and a fresh Postern with three Blend adapters, puts a direct deposit and a DeFindex vault's money into the screened pools, runs a live exit, then a reopen. The run recorded in [deployments/testnet.json](deployments/testnet.json) (155 transactions), on the code in this repo:

| What | ID or hash |
|---|---|
| Postern vault | [`CA5N47JOTTAXPTALGCSSQX3EZ4UPP6S6CJKVKA6JR6XV3ACEL7LGKA4C`](https://stellar.expert/explorer/testnet/contract/CA5N47JOTTAXPTALGCSSQX3EZ4UPP6S6CJKVKA6JR6XV3ACEL7LGKA4C) |
| Pool "Harbor": passed the screen, exited, reopened | `CCFVVWEN3YPWYAMUFR4BPLIDPSHNQRZWVC5XOK3JMQCAUMS3KLJLO2EI` (adapter `CBE7XUY77R43NLAEA6ORVJSHF7EPXW3SO6K4VE7LVEYMUIQHA7SC2MAK`) |
| Pool "Shallows": failed the screen (`oracle_no_max_age`, `thin_collateral`) | `CATIND24HERWCZG5IHEA47LRWRRYASRJBCGXHZPXUJII6X6MAO5EKD7I` (adapter `CDML3N7NHAZFMLZBGMY66GOZBOM3HFYDFUCTZJ3UDKDZW2XJR3FSNFNC`) |
| Pool "Steady": passed the screen | `CA5GLECUQHUZHS3ITAW7ZZUZFEEST7RWXFN4WCJBVMYUBOAWPKE32FLX` (adapter `CC4AETSYIDUL7RIFBECUFQ2L53LSF4POYVLQDOZCB2W4VWKH64EPJQ3A`) |
| Alice deposits 1,000 dUSDC; it is spread over the two screened pools, none goes to Shallows | [`419699b4...153a0187c2`](https://stellar.expert/explorer/testnet/tx/419699b4043b93d99de25f69193417173dda17a729f0dabc00845f153a0187c2) |
| A DeFindex vault invests 900 dUSDC through the Postern strategy, spread the same way (950 in each screened pool) | [`0948bfaf...d690d4e8b5`](https://stellar.expert/explorer/testnet/tx/0948bfaf21365768bbb7617622110ad5ff2a8f14f5aae445c783f9d690d4e8b5) |
| Backstop depositors queue 30% of Harbor's backstop | [`aef67789...0f8efbf74f`](https://stellar.expert/explorer/testnet/tx/aef67789eb6e2f0da0056c44c35d3ffef1f2326ca1a21be86854c00f8efbf74f) |
| First poke (the queue rule is seen, the hold starts, no exit) | [`bcba3ee0...35ce9b2424`](https://stellar.expert/explorer/testnet/tx/bcba3ee00954cedbc30de58987f3586a7748e9610038322b98d13135ce9b2424) |
| A harvest call on the strategy, the one DeFindex keepers make, pokes Postern: full exit of 950 dUSDC from Harbor, receipt #0, bounty 0.95 held | [`acf67b1a...f0a946fee7`](https://stellar.expert/explorer/testnet/tx/acf67b1ab8923baef8cbec9cc3f9df8bf29c37f9a796911a1a02d0f0a946fee7) |
| A second deposit of 500 dUSDC waits in the vault: the queue is a shared-risk rule | [`f4932c48...79fda00220`](https://stellar.expert/explorer/testnet/tx/f4932c48792f9675a63ae5dcbd693819a14d61375c227a6acfa3dd79fda00220) |
| The DeFindex user withdraws everything, partly from Postern's idle cash: 999.55 dUSDC | [`cc62a3d7...b7c4d81e8c`](https://stellar.expert/explorer/testnet/tx/cc62a3d7e671bfa2cbeb07868d9e13e7d4e33819199ce1ea5ded95b7c4d81e8c) |
| The queue still stands a hold period later: the next harvest pays the held bounty | [`3d7a6d64...f9edc4c628`](https://stellar.expert/explorer/testnet/tx/3d7a6d643c25e75d4b360d8f80c94ba7dbe379c2533d4cb4288ecff9edc4c628) |
| The backstop cancels its queue | [`ce702b52...652b7230d9`](https://stellar.expert/explorer/testnet/tx/ce702b52c65cf2fb3bf168b98fdc08b2ac01bd54e0cdbc0cee1d46652b7230d9) |
| After 100 quiet ledgers anyone reopens Harbor and the idle money goes back to work | [`f6473fcb...77f6ca7aa8`](https://stellar.expert/explorer/testnet/tx/f6473fcbbaf4e336a5feb3c8f34a1f8f0a74a6d77304daec212d6277f6ca7aa8) |
| Demo faucet (1,000 dUSDC once per address) | `CDKI6SUNJPLVRYSX54ZSVE3LXBM2MPRAYOCBQG4UGWJDH4XP7CBOBA6Z` |

#### Aquarius, on Aquarius' real testnet pools

`npm run aquarius` (in `demo/testnet`) uses Aquarius' testnet router (`CBCFTQSPDBAIZ6R6PJQKSQWKNKWH2QIV3I4J72SHWBIK3ADRRAM5A6GD`, from Aquarius' docs) to create a dUSDC/XLM standard pool, paying Aquarius' 1 testnet AQUA pool fee. A whale and Alice provide liquidity, and Alice puts her LP shares into a Postern vault whose Aquarius adapter watches that pool. Recorded in [deployments/aquarius-testnet.json](deployments/aquarius-testnet.json):

| What | ID or hash |
|---|---|
| Aquarius pool (created by Aquarius' testnet router, so it runs Aquarius' testnet build) | `CAXUVJ7EKTHYXQTP63F6I5LOBJAXWCG5BCWUYQIIHHPYPKVTP4ZIJWFD` |
| Postern LP vault and Aquarius adapter | `CDXVBRUZ26CXUUGOCDHIZIQDLW7JSMU6YSEDRJHUP6CDPB6CDX6ITBLL`, `CCTCBUVMUUD7KD5SUC2DU34V7POLCGESNF4Z6GJJVQGYDE5NM5LO4AKD` |
| Alice deposits her LP shares into Postern | [`d86fd216...a9b180d96b`](https://stellar.expert/explorer/testnet/tx/d86fd2162c0a5d42e0b1134b118ebf3d0282c288a37270b3a9c07ea9b180d96b) |
| The whale pulls its liquidity: reserves fall 89%, the drain rule fires | [`234fb3fe...0cf0a3854f`](https://stellar.expert/explorer/testnet/tx/234fb3fe3b4241cab5d08c26c4a428e79f6f9cd8fdc8c2980bb7520cf0a3854f) |
| Second poke: full exit, the adapter burns the LP shares at the pool for both tokens; the keeper's 10 bps bounty is held | [`f6089260...afdff28516`](https://stellar.expert/explorer/testnet/tx/f60892601354322eb4c2de8b1bc5ea24d433292f3cb130bf7d7f4bafdff28516) |
| The drain still stands a hold period later: the next poke pays the keeper in both tokens | [`bde0d617...c864e726a7`](https://stellar.expert/explorer/testnet/tx/bde0d617eb7e6a7f174dc8169f71d4276e27bc06e81bf3fbe74811c864e726a7) |
| Alice claims her dUSDC and XLM from the vault | [`ebf89630...4e2b7fa8ec`](https://stellar.expert/explorer/testnet/tx/ebf89630265a953b8b4fba44fa565360bd7a8706a7c5bf2f9cc5074e2b7fa8ec) |

#### Postern as a DeFindex strategy

`contracts/defindex-strategy` implements DeFindex's strategy interface (`DeFindexStrategyTrait`) on top of a Postern vault, so any DeFindex vault, and every wallet built on DeFindex, can hold a guarded position. A `harvest` call on the strategy, the call DeFindex keepers make, runs Postern's checks and passes on any exit bounty. `harvest` is open to anyone, so in the testnet run a demo key made it; that key holds no role on the DeFindex vault. In the run above it went through **DeFindex's own testnet factory** (`CDSCWE4GLNBYYTES2OCYDFQA2LLY4RBIAX6ZI32VSUXD7GO6HRPO4A32`, from DeFindex's published testnet contract list), and a harvest call on the strategy is the call that made the exit:

| What | ID or hash |
|---|---|
| Postern strategy | `CACIDUDT4C22OYU4PUKAMDK5Z7F3TRJVNF3VT6XJ7X5E2QLFAXH47ZTV` |
| DeFindex vault, created by DeFindex's factory | `CDIWEG5EYXMGFTFWXHGFSDD6Z4B2A7X2S42SRBH7ZCVLUHZVU3W67IUO` ([`cf66a758...5c7752c417`](https://stellar.expert/explorer/testnet/tx/cf66a7580aef2349d00e47d94686488fcf617ae47ef706299b43a45c7752c417)) |
| A user deposits 1,000 dUSDC into the DeFindex vault | [`747977ec...79cba399ad`](https://stellar.expert/explorer/testnet/tx/747977ecc2bb23e63396aa68dbe6606a84ab6444fe9a72d815e5ec79cba399ad) |
| The DeFindex manager invests 900 into the Postern strategy (into Blend, through Postern's screen) | [`0948bfaf...d690d4e8b5`](https://stellar.expert/explorer/testnet/tx/0948bfaf21365768bbb7617622110ad5ff2a8f14f5aae445c783f9d690d4e8b5) |
| A harvest call on the strategy during the backstop run: Postern exits the pool | [`acf67b1a...f0a946fee7`](https://stellar.expert/explorer/testnet/tx/acf67b1ab8923baef8cbec9cc3f9df8bf29c37f9a796911a1a02d0f0a946fee7) |
| The user withdraws everything from the DeFindex vault | [`cc62a3d7...b7c4d81e8c`](https://stellar.expert/explorer/testnet/tx/cc62a3d7e671bfa2cbeb07868d9e13e7d4e33819199ce1ea5ded95b7c4d81e8c) |

The same deployment is what the widget below talks to. Its deposit, withdraw and receipts were run end to end from a headless browser with a burner key. `npm run keeper` (in `demo/testnet`) is a long-running keeper for the testnet vaults: it pokes while a rule fires, reopens a pool once it has been quiet long enough, and calls `update` hourly.

### On mainnet (read only): the Pools page

The Pools page (`pools.html`, served by `make web`) reads Stellar mainnet from the browser and shows, for every protocol Postern has an adapter for, what its Conservative tier would do: every Blend-family pool, every Aquarius pair that earns AQUA rewards, the Soroswap pairs and DeFindex vaults (from each factory's own list) that hold at least 1,000 USDC, 1,000 EURC or 10,000 XLM, and the two Upshift-code vaults whose addresses have a source. The rules are a port of the adapters' `screen()`, plus the issuer-freeze signal, which needs no stored state; `npm run parity` (in `web/`) checks the ports against deployed adapters on testnet: three Blend pools, the drained Aquarius pool and a live XLM/AQUA Aquarius pool, a Soroswap pair and the DeFindex vault, and all seven match. Upshift has no testnet deployment to check against. What it found at ledger 66,093,068 (2026-12-20), with the Conservative tier as built:

- **Blend Fixed v2.1** passes, with two warnings: its oracle has a single price source, and its backstop (about $106,600) is 0.9% of what it has lent out ($11.9M), under the 5% line (`backstop_thin`, a warning, not a refusal). It is the one Blend-family pool that passes.
- **BLNT V3 Fixed** fails only `code_not_pinned`: it runs its own build, not the pinned Blend one. **BLNT V3 YieldBlent** also fails `thin_collateral`: AQUA, USDGLO, USTRY, CETES, PYUSD, USDT0 and SolvBTC together back more than 5% of what can be borrowed.
- **Blend v2 Fixed and YieldBlox** are on ice (`not_active`). **All five Precept-build pools** (three named Precept, two named Gami Labs Pool) fail `oracle_no_max_age` (their oracle exposes no `max_age`) and `code_not_pinned`; two also fail `thin_collateral`.
- **Aquarius:** 46 pools in 19 rewarded pairs; 28 are standard or stable pools the adapter can hold, and 26 of those pass. Two stable pools are empty, and one of those also has deposits switched off.
- **DeFindex:** 144 vaults in the factory, 18 hold the amounts above, and 8 of those pass. The other 10 each have a paused strategy (`strategy_paused`), among them the Beans USDC and EURC vaults and the Soroswap Earn vaults.
- **Soroswap:** 233 pairs in the factory, 5 hold the amounts above, and all 5 pass. The adapter's price and drain rules compare against a reading it stores, so the page cannot show them until an adapter holds a pair.
- **Upshift code:** Gami Labs earnUSDC and the DeFi Hub vault (named Sentora USDC on chain) both pass, with the warning that their admin can replace their code; earnUSDC also carries the warning that part of its money sits in operator wallets.

The page loads the committed snapshot (`web/public/mainnet-snapshot.json`, refreshed with `npm run snapshot`) and replaces it with a live read.

### The widget

`web/widget.html` is the embeddable deposit widget: tier, where the money is, live signals with their hold progress, exit status, receipts, and a CSV statement export. `web/embed.html` shows it inside a wallet page with the one-line iframe to copy. It signs with Freighter (set to Testnet) or with a burner testnet key created in the browser tab; "Get 1,000 test dUSDC" funds the account with friendbot, adds the trustline and claims from the demo faucet.

### Locally (replay of the attacks)

`make demo` replays six scenarios on the real contract code in a local Soroban host. The first run compiles for two to three minutes; later runs take seconds:

1. **Poisoned oracle rounds (YieldBlox-style):** the screen keeps the guarded deposit out of the risky pool; an attacker posts a 1,000x price for a thin asset and drains it; a plain Blend supplier cannot withdraw; the guarded depositor gets everything back.
2. **Backstop run (Comet-style):** a staged exit at 15% queued, a full exit at 30%, and no move into another Blend pool, because Blend backstops share the same Comet LP token.
3. **Stable depeg in an Aquarius pool:** the exit does not revert, the receipt records the token mix, the bad leg is not sold, each depositor claims both legs.
4. **Upshift vault on Gami Labs' mainnet code:** a pending admin change triggers a full exit; one ledger later the vault is paused and a redeem would revert.
5. **Bounty farming and reopen:** a one-ledger price spike pays nothing; a pool the admin puts on ice exits on the first poke; reopen is refused until the quiet period passes.
6. **Supplier run:** a whale pulls half the pool's free liquidity; Postern's `drain` rule takes the whole position out while it still fits; the whale then takes nearly all that is left and a plain supplier's withdrawal is refused.

### Tests

102 tests: `make test`. The CI workflow (`.github/workflows/ci.yml`) runs them on every push, with `cargo fmt --check`, clippy with warnings as errors, `make demo` and the web build. Protocol code is real wherever it can be:

| Component | Tested against |
|---|---|
| Core vault (32 tests) | a scriptable mock adapter: deposits, withdrawals, pro-rata accounting, fee on yield and high water mark, inflation attack, donation, allowlist, even spread, position limits, share-of-value cap, an adapter's own room, hold rule, first-read exits for firm rules, max gap reset, staged and full exits, bounty cap and bounty legs in every returned token, a bounty leg the caller cannot take, shared-risk no-move and deposit hold, unreadable protocol and `withdraw_now`, exit token claims, reopen, TTL archive and restore |
| Blend adapter (23) | the vendored Blend v2 Wasm, including a BLNT V3 shaped backstop, deposits sized to free liquidity, `cover`, `drain` against other suppliers only, utilization above `max_util`, bad debt parked on the backstop after a real liquidation, a sharp price jump on the first poke, the backstop screen and pinned code (pool, backstop, emitter, Comet, factory); `vendor/blend/pool.wasm` has the same SHA-256 as mainnet Fixed v2.1's pool (`a41fc53d...4ec1350e`) |
| Upshift adapter (9 + 2) | a model (including the upgradeable screen), then Gami Labs' and Stellar DeFi Hub's real mainnet builds |
| DeFindex adapter (4) | DeFindex's real mainnet vault and Blend strategy Wasm, on the Blend v2 Wasm |
| Soroswap adapter (5) | Soroswap's real mainnet factory and pair Wasm, including an update right after a drain |
| Aquarius adapter (8 + 1) | a model of the documented pool interface, including an update right after a drain; then Aquarius' real mainnet pool, plane and share token Wasm through a reserve drain and a full exit |
| Shared math (4) | rounding, price deviation, overflow, slow-falling readings |
| Demo oracle and faucet (5) | staleness, `restamp`, one claim per address |
| DeFindex strategy (8 + 1) | Postern on the Blend v2 Wasm: deposits, per-depositor balances, partial and full withdrawals, harvest-triggered exit and bounty, payouts while exited; then DeFindex's real mainnet vault Wasm investing through it and withdrawing after an exit |

The protocols' mainnet Wasm is fetched from mainnet by `scripts/fetch-mainnet-wasm.sh` into `vendor/mainnet/` (not committed) and checked against [vendor/mainnet.lock](vendor/mainnet.lock).

## How to run

Requirements: Rust (the pinned toolchain in `rust-toolchain.toml` installs itself through rustup), stellar-cli 30.1.0 (`make cli` installs it on Linux x86_64; on macOS `brew install stellar-cli`), and Node 22.12 or newer for the testnet demo and the web pages.

```bash
make demo      # fetch protocol Wasm from mainnet, then replay the five attacks locally
make test      # every test
make testnet   # build, deploy a fresh Blend v2 and Postern to testnet, run a live exit
make web       # build the landing page, the Pools page and the widget, serve them at http://localhost:4173
cd demo/testnet && npm run keeper   # a keeper for the testnet vaults: poke, reopen, update
```

Environment variables, all optional:

| Variable | Default | Used by |
|---|---|---|
| `MAINNET_RPC_URL` | `https://mainnet.sorobanrpc.com` | `make fetch` (read only) |
| `TESTNET_RPC_URL` | `https://soroban-testnet.stellar.org` | `make testnet`, `npm run parity` |
| `POSTERN_KEEPER_SECRET` | a fresh friendbot key | `npm run keeper` (a testnet key, kept in memory; never commit one) |
| `POSTERN_VAULTS`, `POSTERN_KEEPER_SECONDS`, `POSTERN_KEEPER_ROUNDS` | the recorded vaults, 30, run until stopped | `npm run keeper` |
| `VITE_MAINNET_RPC_URL` | `https://mainnet.sorobanrpc.com` | the landing and Pools pages (set at build time) |
| `VITE_TESTNET_RPC_URL` | `https://soroban-testnet.stellar.org` | the widget (set at build time) |

The site deploys to Vercel as a static build: root directory `web`, install `npm ci`, build `npm run build`, output `dist` (also pinned in `web/vercel.json`), Node 22. It needs no environment variables and holds no keys; the widget runs on testnet only.

`make testnet` creates throwaway testnet accounts and funds them with friendbot. Keys live in memory for the run and are never written to disk.

## What is mocked or unfinished

- **Prices** in the demo and on testnet come from Postern's demo oracle (`contracts/demo-oracle`), a mock SEP-40 oracle the demo admin sets. It can be deployed with or without a max age check, to show both sides of the screen. Its prices go stale after 15 minutes, so it has a demo-only `restamp` that lets anyone re-publish the admin's last price at the current time (the price never changes); the widget calls it from a throwaway key before a step that reads prices. A real oracle has no such function.
- **Tokens** on testnet (dUSDC, dBLND, dTHIN) are issued by a throwaway demo account. dUSDC for the widget comes from a demo faucet contract (`contracts/demo-faucet`).
- **The widget's burner key** is a convenience for trying the testnet demo without a wallet. It lives in the browser tab's session storage and must never hold real funds.
- **The Pools page** cannot show readings that need an adapter's stored state (a falling `b_rate`, a price jump against the stored reference, a swapped oracle) until an adapter holds the pool. Orbit pools are not listed: no source for their addresses was found.
- **BLNT V3** adds admin `clawback` and `force_withdrawal` calls. The spec planned signals for them, but they leave no state a contract can read before they run, so they are not built; Postern covers BLNT V3 pools with the Blend rules.
- **Aquarius** unit tests run on a model of its documented interface. One more test runs Aquarius' real mainnet pool, plane and share token Wasm; two setup contracts the pool reads are stand-ins (its emergency-mode config, which reports off, and its reward boost feed, which reports zero). The testnet pool above was created by Aquarius' own testnet router, so it runs Aquarius' testnet build; that build's code hash is not the mainnet pool's, which is why the real-Wasm test uses the mainnet build. The adapter was then run end to end on that testnet pool. In that run a keeper's first poke after the drain failed once on chain with a stale simulation footprint and succeeded when prepared again; the testnet scripts now prepare once more on such a failure.

## Honest limits

- Postern cannot beat an attack that happens inside one transaction; it limits how much one pool can lose beforehand and protects against what unfolds over several ledgers. A race inside one ledger is a coin flip, because Stellar shuffles the order of transactions there.
- Exits are capped by what the protocol will release now (Blend free liquidity, Upshift idle balance).
- Upshift: `redeem` reverts once a vault is paused, so the adapter leaves on the earliest warning it can see (an admin or operator change); balances the operator reports for wallet subaccounts cannot be checked on chain.
- DeFindex: `withdraw` reverts if a strategy cannot unwind.
- A slow price drag inside the reference band is followed by the reference and does not fire; the price rule targets jumps.
- On mainnet today, two Blend-family pools pass the Conservative screen (Blend Fixed v2.1 and BLNT V3 Fixed); the entry screen refuses the others.
- If an adapter cannot read its protocol, there is no fair share price, so deposits and `withdraw` stop. `withdraw_now` lets a depositor leave anyway with their share of the idle cash and every readable position; their share of the unreadable one stays with the other holders, and no fee is charged on it.
- After a shared-risk exit, new deposits wait in the vault until that pool reopens, and exited money earns nothing in the meantime.
- A signal someone can switch on and off cheaply (a backstop queue that is later cancelled, liquidity pulled and added back) can force an exit. That costs depositors the yield of the idle time until a keeper reopens the pool; the held bounty means it pays the person forcing it nothing.
- Postern has not been backtested against mainnet history, so its false exit rate on real pools is not measured. The run rules (`drain`, `cover`, `over_max_util`) will fire on some ordinary days; each such exit costs the yield of the idle time until reopen.
- Spreading money and capping each pool lowers yield when one pool pays much more than the others, and money that no pool has room for waits idle.
- The backstop check reads the backstop's value from Blend's own `pool_data` (its LP tokens at the stored spot price, or its USDC side times five); it has been tested on the vendored Blend Wasm, not yet against mainnet pools.
- A paused protocol is recorded and new deposits stop, but funds already locked stay where they are until it reopens.
- Postern is unaudited. It is not for real funds before an audit.

## Compliance

Postern is non-custodial infrastructure. There is no admin key and no upgrade path. The integrating wallet owns KYC, disclosures and the user relationship; an instance can set a depositor allowlist for treasury use.

## Design notes

- **Contracts:** `contracts/vault` (core), `contracts/adapter-*` (one per protocol, shared interface in `contracts/shared`), `contracts/demo-oracle`.
- **Adapters hold the position.** Each adapter is owned by exactly one vault and holds that vault's protocol position itself, so a protocol call is one level deep; where a protocol pulls tokens or burns shares inside its own call, the adapter authorizes exactly that nested call with `authorize_as_current_contract`.
- **Accounting:** internal balances (unsolicited transfers are ignored), 1,000 shares locked on the first deposit, checked i128 math with explicit rounding.
- **Exit tokens** other than the underlying (both legs of an AMM exit) become per-share claims of the holders at the moment of the exit, not part of the share price, so later depositors cannot take them and nobody has to price a depegged asset.
- **Storage and TTL:** configuration and small counters in instance storage, extended on every call; depositor, adapter state, receipt and basket entries in persistent storage, extended on every write. Since Protocol 23, archived entries are restored automatically; a test archives and restores a depositor's balance.
- **Fees:** a fee on yield above the high water mark, set per instance, paid to the maintainer in shares.
- **Versions:** soroban-sdk 30.1.0 and stellar-cli 30.1.0 (Protocol 30, live on mainnet since Nov 23, 2026 and on testnet since Nov 3, 2026).

## After Full Orbit

Adapters for Sushi and Curve on Stellar once their source is public, Aquarius concentrated pools, Phoenix, Comet and K2; an SCF application; an audit before any mainnet funds.

## License

MIT. The vendored Blend Wasm in `vendor/blend` is MIT licensed by Blend (see `vendor/blend/LICENSE`).
