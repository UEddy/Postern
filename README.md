# Postern

**An exit layer for Stellar DeFi.** Postern holds a wallet's or treasury's position in Blend, Upshift, DeFindex, Aquarius or Soroswap, reads each protocol's own on-chain danger signals, and leaves before the damage reaches its depositors: in stages for slow warnings, in full for hard ones. Every exit leaves a receipt on chain.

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
make test      # 101 tests
make testnet   # fresh deployment on testnet and a live exit
```

**Check it on chain (testnet):**

| What | Where |
|---|---|
| The Postern vault | [`CAS6AJHP...`](https://stellar.expert/explorer/testnet/contract/CAS6AJHPMCCGX3DA6RVPAVWLYNYVSE7EDMWBQF32ER6TQHKYCDX3XG42) |
| A full exit on a rising backstop queue, made by DeFindex's keeper while DeFindex money sat in the pool, receipt #0 | [tx `502e4bf4`](https://stellar.expert/explorer/testnet/tx/502e4bf4a52e7310ec3a6841868cf8fdc33034107c9126e90a8e7e4eff8c4f97) |
| The same pool reopened after the queue was cancelled and stayed quiet | [tx `8220303d`](https://stellar.expert/explorer/testnet/tx/8220303d51063adfbf8e1695a7ec8bd12e84f63fed8e2f5629e6977411711b64) |
| A full exit from a real Aquarius pool on a reserve drain, with the keeper paid in both tokens | [tx `d1cd9598`](https://stellar.expert/explorer/testnet/tx/d1cd9598ac9fea7b35649350986de1ccb7e6aa9f729d76f36244f4ea1970d8e0) |
| A DeFindex vault holding Postern as a strategy, created by DeFindex's factory | [tx `2184c45d`](https://stellar.expert/explorer/testnet/tx/2184c45d9543701bbde9b6d61794a03864d392f90a36070d1fa45e845738f70e) |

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
| Blend | Blend v2 and v2.1 pools, and forks with the same interface (Templar Precept, BLNT V3) | `submit` withdraw, capped by free liquidity | pool status, backstop `q4w_pct`, utilization and utilization above `max_util`, free liquidity drain, position against free liquidity, bad debt on the backstop, falling `b_rate` (socialised bad debt), oracle price vs a rate limited reference, pool or oracle code change |
| Upshift | Upshift vaults, including Gami Labs earnUSDC and Stellar DeFi Hub Evergreen (same interface, two builds) | `redeem`, capped by the vault's idle balance | pause, admin change or pending admin, operator change, code change, share price drop, idle cover, deployed vs wallet-attributed AUM gap, loosened AUM limits |
| DeFindex | Single-asset DeFindex vaults | `withdraw(shares, min_out, from)` | value per share drop, paused strategy, manager or emergency manager change, code change, idle share |
| Aquarius | Standard and stable pools (LP providers) | pool `withdraw` with minimums from current reserves | swap or deposit kill switch, pool quote vs 1:1 for pegged pairs, reserve drain vs a stored reading, stable `A` change, code change |
| Soroswap | Pairs (LP providers) | LP to pair, then `withdraw(to)`, checked against reserves | reserve ratio vs a rate limited reference, reserve drain, code change |

Every adapter also reads an **issuer freeze**: the token contract's `authorized(holder)` for the pool or vault, the adapter and the Postern vault. A frozen balance is a full exit signal; an exit that the frozen asset blocks fails on its own and never blocks the rest of a `poke`.

Not reachable by any contract: classic Stellar AMM pools and SDEX offers, permissioned fund tokens (BENJI, Spiko, WisdomTree), Templar's NEAR markets, asynchronous vaults.

## Proof it runs

### On testnet (live exit)

`make testnet` deploys a fresh Blend v2 (from the vendored Blend Wasm) and a fresh Postern with three Blend adapters, puts both a direct deposit and a DeFindex vault's money into the screened pool, runs a live exit, then a reopen. The run recorded in [deployments/testnet.json](deployments/testnet.json) (146 transactions):

| What | ID or hash |
|---|---|
| Postern vault | [`CAS6AJHPMCCGX3DA6RVPAVWLYNYVSE7EDMWBQF32ER6TQHKYCDX3XG42`](https://stellar.expert/explorer/testnet/contract/CAS6AJHPMCCGX3DA6RVPAVWLYNYVSE7EDMWBQF32ER6TQHKYCDX3XG42) |
| Pool "Harbor": passed the screen, exited, reopened | `CCIYU7RL3SKH4Q3CQMYM5K4IFG2ZBDPRMTBLVWIIE32YRVYR64J5BBNB` (adapter `CCZHALQQL4O6PYU7E6VBRFYYFOYYYLZPZVBP4J2WLAIVSIFWLBALOQNJ`) |
| Pool "Shallows": failed the screen (`oracle_no_max_age`, `thin_collateral`) | `CCF7XJJN35MJ5QTYQFEWPU27ESE4KWM72M2LU5LMK7DJI3YEJ2WKGD45` (adapter `CCYAIWLNPU2DIAMPDAVZFUONRXQFIPQXGGYV66P2KAQCU54EX22UJRST`) |
| Pool "Steady": passed the screen, never used | `CDAMIHOA4UX6NXQU7UTCCQO4W5G4XILBUQNQV4GKWRSOOBWT4KE4HGPU` (adapter `CDAPMJVKZA4HWQA7SE5PPIS2QDBODTRLNUDSYIWWMEMWH5XTTKCHDOM6`) |
| Alice deposits 1,000 dUSDC (it goes only to the first screened pool) | [`754c2679...d084023342`](https://stellar.expert/explorer/testnet/tx/754c267918405df7f1c658e66637e17e5455bb3f69d0f619c9bebed084023342) |
| A DeFindex vault invests 900 dUSDC through the Postern strategy (so the pool now holds 1,900 through Postern) | [`835ba83e...3cb887b90f`](https://stellar.expert/explorer/testnet/tx/835ba83e2682d1637c0a70fb0c0be6dcd1865655e4f1e474f057473cb887b90f) |
| Backstop depositors queue 30% of Harbor's backstop | [`08895d00...43fea6eab8`](https://stellar.expert/explorer/testnet/tx/08895d002d193dfd97412de408421e8c68e50caaf763e220b3874d43fea6eab8) |
| First poke (the queue rule is seen, the hold starts, no exit) | [`17e0e059...bc4368518d`](https://stellar.expert/explorer/testnet/tx/17e0e059568be245a80f2af7d8fe1e474a3c7d7cab0bb5e3f231f4bc4368518d) |
| DeFindex's keeper harvests, which pokes Postern: full exit of 1,900 dUSDC, receipt #0, bounty 1.90 | [`502e4bf4...4eff8c4f97`](https://stellar.expert/explorer/testnet/tx/502e4bf4a52e7310ec3a6841868cf8fdc33034107c9126e90a8e7e4eff8c4f97) |
| A second deposit of 500 dUSDC waits in the vault: the queue is a shared-risk rule, so nothing goes to "Steady" | [`b23e498d...ab9033d8d6`](https://stellar.expert/explorer/testnet/tx/b23e498d7375e7f8a17413418cf9fafeeba6dfe0f596003ecb6028ab9033d8d6) |
| The DeFindex user withdraws everything, paid from Postern's idle cash: 999.10 dUSDC (the rest was the keeper's bounty share) | [`da76200e...e20f97cb9c`](https://stellar.expert/explorer/testnet/tx/da76200e3d4a48350d8beb0c397afb8c160661ef5bf8882779a104e20f97cb9c) |
| The backstop cancels its queue | [`41437916...5ae1b86819`](https://stellar.expert/explorer/testnet/tx/41437916163674e52350497ec9ec8caa2e5043b8649f89e86e937e5ae1b86819) |
| After 100 quiet ledgers anyone reopens Harbor: the 1,499 dUSDC left in the vault goes back to work | [`8220303d...7411711b64`](https://stellar.expert/explorer/testnet/tx/8220303d51063adfbf8e1695a7ec8bd12e84f63fed8e2f5629e6977411711b64) |
| Demo faucet (1,000 dUSDC once per address) | `CAM33RR6XNX4FHYWF2IQRUVT2R2XG6BHTNJD3YYO5BJFMDOVES4ARUQ7` |

#### Aquarius, on Aquarius' real testnet pools

`npm run aquarius` (in `demo/testnet`) uses Aquarius' testnet router (`CBCFTQSPDBAIZ6R6PJQKSQWKNKWH2QIV3I4J72SHWBIK3ADRRAM5A6GD`, from Aquarius' docs) to create a dUSDC/XLM standard pool, paying Aquarius' 1 testnet AQUA pool fee. A whale and Alice provide liquidity, and Alice puts her LP shares into a Postern vault whose Aquarius adapter watches that pool. Recorded in [deployments/aquarius-testnet.json](deployments/aquarius-testnet.json):

| What | ID or hash |
|---|---|
| Aquarius pool (created by Aquarius' testnet router, so it runs Aquarius' testnet build) | `CBGLZMUD4O3RQARALO4GXNKNWXTN62RL2JOHB6B4OXXXBV744WUNXHO4` |
| Postern LP vault and Aquarius adapter | `CDMHGQKMA6SFWPXDLHJRVNJS7BHZEAHBBV4C26FNIFMIW4PL576FYHJ5`, `CD73XAKDPQGOMMF7UFEHM7NUFYCQEUC7EFFPUTI5DIBQJ2XJ5W5SRLA4` |
| Alice deposits her LP shares into Postern | [`8d5fe8f2...a3a47d6d79`](https://stellar.expert/explorer/testnet/tx/8d5fe8f2ca5873a5837e537dfa9dac45e8c3104dd669542f085cdaa3a47d6d79) |
| The whale pulls its liquidity: reserves fall 89%, the drain rule fires | [`fc085d70...5ac95be2f3`](https://stellar.expert/explorer/testnet/tx/fc085d709277ef406ba831dd780f8d390f166eaf6831c89dbf54505ac95be2f3) |
| Second poke: full exit, the adapter burns the LP shares at the pool for both tokens; the keeper's 10 bps bounty is paid in both | [`d1cd9598...ea1970d8e0`](https://stellar.expert/explorer/testnet/tx/d1cd9598ac9fea7b35649350986de1ccb7e6aa9f729d76f36244f4ea1970d8e0) |
| Alice claims her dUSDC and XLM from the vault | [`1e4bb803...9bf204d494`](https://stellar.expert/explorer/testnet/tx/1e4bb80350e7cfed7e85d49924e2679e46573f673cf2ab799b78519bf204d494) |

#### Postern as a DeFindex strategy

`contracts/defindex-strategy` implements DeFindex's strategy interface (`DeFindexStrategyTrait`) on top of a Postern vault, so any DeFindex vault, and every wallet built on DeFindex, can hold a guarded position. A `harvest` call on the strategy, the call DeFindex keepers make, runs Postern's checks and passes on any exit bounty. `harvest` is open to anyone, so in the testnet run a demo key made it; that key holds no role on the DeFindex vault. In the run above it went through **DeFindex's own testnet factory** (`CDSCWE4GLNBYYTES2OCYDFQA2LLY4RBIAX6ZI32VSUXD7GO6HRPO4A32`, from DeFindex's published testnet contract list), and a harvest call on the strategy is the call that made the exit:

| What | ID or hash |
|---|---|
| Postern strategy | `CAP4U6KHNNMIZNPKFNT732CI5URV7GA2LQYEAZF6HCWULGML26LRNF4P` |
| DeFindex vault, created by DeFindex's factory | `CBBY47WQ5PQAVIUANVGDYDAJVK7QYZGHD2CP6Y42BBS7NCAR3WQHLALL` ([`2184c45d...845738f70e`](https://stellar.expert/explorer/testnet/tx/2184c45d9543701bbde9b6d61794a03864d392f90a36070d1fa45e845738f70e)) |
| A user deposits 1,000 dUSDC into the DeFindex vault | [`ff5a0b8e...5b18ed6889`](https://stellar.expert/explorer/testnet/tx/ff5a0b8e243ff430217fd306d81733e5732ca2642802abb2f260a85b18ed6889) |
| The DeFindex manager invests 900 into the Postern strategy (into Blend, through Postern's screen) | [`835ba83e...3cb887b90f`](https://stellar.expert/explorer/testnet/tx/835ba83e2682d1637c0a70fb0c0be6dcd1865655e4f1e474f057473cb887b90f) |
| DeFindex's keeper harvests during the backstop run: Postern exits the pool | [`502e4bf4...4eff8c4f97`](https://stellar.expert/explorer/testnet/tx/502e4bf4a52e7310ec3a6841868cf8fdc33034107c9126e90a8e7e4eff8c4f97) |
| The user withdraws everything from the DeFindex vault | [`da76200e...e20f97cb9c`](https://stellar.expert/explorer/testnet/tx/da76200e3d4a48350d8beb0c397afb8c160661ef5bf8882779a104e20f97cb9c) |

The same deployment is what the widget below talks to. Its deposit, withdraw and receipts were run end to end from a headless browser with a burner key. `npm run keeper` (in `demo/testnet`) is a long-running keeper for the testnet vaults: it pokes while a rule fires, reopens a pool once it has been quiet long enough, and calls `update` hourly.

### On mainnet (read only): the Pools page

The Pools page (`pools.html`, served by `make web`) reads Stellar mainnet from the browser and shows, for every protocol Postern has an adapter for, what its Conservative tier would do: every Blend-family pool, every Aquarius pair that earns AQUA rewards, the Soroswap pairs and DeFindex vaults (from each factory's own list) that hold at least 1,000 USDC, 1,000 EURC or 10,000 XLM, and the two Upshift-code vaults whose addresses have a source. The rules are a port of the adapters' `screen()`, plus the issuer-freeze signal, which needs no stored state; `npm run parity` (in `web/`) checks the ports against deployed adapters on testnet: three Blend pools, the Aquarius pool, a Soroswap pair and the DeFindex vault, and all six match. Upshift has no testnet deployment to check against. What it found at ledger 66,077,555 (2026-12-19):

- **Blend Fixed v2.1** passes, with one warning: its oracle has a single price source.
- **BLNT V3 Fixed** passes. **BLNT V3 YieldBlent** fails `thin_collateral`: AQUA, USDGLO, USTRY, CETES, PYUSD, USDT0 and SolvBTC together back more than 5% of what can be borrowed.
- **Blend v2 Fixed and YieldBlox** are on ice. **All five Templar Precept pools** fail `oracle_no_max_age` (their oracle exposes no `max_age`), and two also fail `thin_collateral`.
- **Aquarius:** 46 pools in 19 rewarded pairs; 28 are standard or stable pools the adapter can hold, and 26 of those pass. Two stable pools are empty, and one of those also has deposits switched off.
- **DeFindex** (ledger 66,078,711): 144 vaults in the factory, 18 hold the amounts above, and 8 of those pass. The other 10 each have a paused strategy (`strategy_paused`), among them the Beans USDC and EURC vaults and the Soroswap Earn vaults.
- **Soroswap:** 232 pairs in the factory, 5 hold the amounts above, and all 5 pass. The adapter's price and drain rules compare against a reading it stores, so the page cannot show them until an adapter holds a pair.
- **Upshift code:** Gami Labs earnUSDC and the DeFi Hub vault (named Sentora USDC on chain) both pass; earnUSDC carries the warning that part of its money sits in operator wallets.

The page loads the committed snapshot (`web/public/mainnet-snapshot.json`, refreshed with `npm run snapshot`) and replaces it with a live read. The Blend backstop check and the pinned pool build were added to the Conservative tier after the read above; the committed snapshot and the findings above do not include them yet, and BLNT V3 and Templar run builds of their own, so a pinned tier refuses them.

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

101 tests: `make test`. CI runs them on every push, with `cargo fmt --check`, clippy with warnings as errors, `make demo` and the web build. Protocol code is real wherever it can be:

| Component | Tested against |
|---|---|
| Core vault (32 tests) | a scriptable mock adapter: deposits, withdrawals, pro-rata accounting, fee on yield and high water mark, inflation attack, donation, allowlist, even spread, position limits, share-of-value cap, an adapter's own room, hold rule, first-read exits for firm rules, max gap reset, staged and full exits, bounty cap and bounty legs in every returned token, a bounty leg the caller cannot take, shared-risk no-move and deposit hold, unreadable protocol and `withdraw_now`, exit token claims, reopen, TTL archive and restore |
| Blend adapter (22) | the vendored Blend v2 Wasm, including deposits sized to free liquidity, `cover`, `drain` against other suppliers only, utilization above `max_util`, bad debt parked on the backstop after a real liquidation, a sharp price jump on the first poke, the backstop screen and pinned code (pool, backstop, emitter, Comet, factory); `vendor/blend/pool.wasm` has the same SHA-256 as mainnet Fixed v2.1's pool (`a41fc53d...4ec1350e`) |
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
- The recorded testnet run above was made before the bank-run and fast-attack changes; `make testnet` now deploys with them.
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
