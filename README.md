# Postern

**Postern guards your money across every pool.**

Postern is an exit layer for Stellar DeFi. It holds a wallet's or treasury's position in Blend, Upshift, DeFindex, Aquarius or Soroswap, reads each protocol's own on-chain danger signals, and leaves before the damage reaches its depositors: in stages for slow warnings, in full for hard ones. Every exit leaves a receipt on chain. Postern works from the depositor's side, so it needs nothing from the pool: no install, no admin role, no change to the pool's code.

**Its entry screen, on mainnet now.** The [Pools page](https://trypostern.vercel.app/pools.html) runs Postern's entry screen on live mainnet data. At ledger 66,110,489 (21 Dec 2026): of the 18 DeFindex vaults that hold real money, 10 have a paused strategy and 15 keep money in a pool that has left Active, $6.2M of it in Blend's older Fixed V2 pool, which is on ice; every Precept-build pool fails the oracle check (its oracle sets no maximum price age); YieldBlox is on ice; and only one Blend-family pool, Fixed v2.1, passes, with a warning that its backstop is 0.9% of what it has lent out.

**Real protocol contracts working with it, on testnet.** A DeFindex vault created by DeFindex's own factory invested through Postern's strategy, and a harvest call, the one DeFindex keepers make, set off a full exit from Blend while that money sat in the pool. A real Aquarius pool, created by Aquarius' own router, lost 89% of its reserves when a large provider withdrew, and Postern exited it and paid the keeper in both tokens. A Soroswap pair made by Soroswap's router took a large swap, and Postern exited it the same way. Upshift's mainnet vault code, deployed on testnet, exited on a pending admin change.

**Try the attack yourself.** The [drill page](https://trypostern.vercel.app/drill.html) lets anyone post a poisoned XLM price to a testnet pool's oracle and poke Postern: it leaves the pool on the first read, and the exit receipt names the visitor's key. About a minute, no wallet.

**The market.** On mainnet at ledger 66,110,489, venues that Postern has adapters for and whose entry screen they pass hold about $232M: $92.3M supplied to Blend Fixed v2.1 and $140.0M in the two Upshift-code vaults. Users of the wallet Meru keep $17.3M of USDC in two DeFindex vaults: Postern can guard Meru Earn USDC ($11.3M) where it already sits, and its screen flags the Meru vault ($5.9M), whose money is all in Blend's older Fixed V2 pool, on ice. At today's liquidity, one Postern vault also has room for about $724K of new money across Fixed v2.1 and Gami Labs earnUSDC ([the market](#the-market)).

**Breadth.** Five protocols, 27 on-chain exit rules, staged and full exits, a held bounty that pays nobody for a spike, six replayed scenarios, and the YieldBlox oracle attack replayed on its real timeline: Postern leaves on any read between the first poisoned round and the borrow ([the replay](#the-yieldblox-replay)).

**Bank runs:** Postern sizes each Blend position to a share of the pool's free liquidity and leaves while the whole position still fits; in demo scene 6 it takes all 10,000 out before the pool runs dry. `drain` waits out a short hold first, so other withdrawals in that window can still go first, and a race inside one ledger is a coin flip. **Fast attacks:** new money is spread across pools, a tier can cap each pool's share, and code, oracle, admin and freeze signals and a 50% price jump exit on the first read; an attack inside one transaction is still out of reach ([details](#bank-runs-and-fast-attacks)).

**How a wallet adopts it:** first by watching the vaults its users are already in, which moves no money; then by sending its users' savings through a Postern vault that holds the wallet's own DeFindex vault, so the money stays where it was and Postern can take it out ([how a wallet adopts it](#how-a-wallet-adopts-it)).

Site: [trypostern.vercel.app](https://trypostern.vercel.app). Built for Stellar Hacks: Full Orbit.

## Who it's for

- **Wallets and treasury apps** that park their users' USDC in Stellar DeFi and cannot watch every pool around the clock. For example Meru, a non-custodial USDC wallet for small businesses and remote workers in Latin America that has Blend integrated (SDF case study), and wallets built on DeFindex vaults. They embed the vault or call it from their app ([docs/INTEGRATE.md](docs/INTEGRATE.md)). What a Meru user would see, and what it costs them: [docs/WALLET.md](docs/WALLET.md).
- **Their users**, who hold the deposit: they see where their money sits and get a receipt when it leaves a pool.
- **Liquidity providers** in Aquarius and Soroswap pools, through an LP instance of the vault.

No partner has agreed to use Postern; these are the integration paths it is built for.

## The market

From Stellar mainnet at ledger 66,110,489 (21 Dec 2026), in the snapshot the Pools page shows (`web/public/mainnet-snapshot.json`; Blend reserves valued at the pool oracle's prices):

| Where users' money sits | Held | Postern's entry screen |
|---|---|---|
| Blend Fixed v2.1, all reserves | $92.3M supplied | passes, with two warnings |
| Upshift-code vaults: Gami Labs earnUSDC ($35.4M) and Sentora USDC ($104.6M) | $140.0M | both pass, with warnings |
| DeFindex vaults named Meru Earn USDC ($11.3M) and Meru ($5.9M) | $17.3M USDC | Meru Earn USDC passes; Meru fails `strategy_pool_not_active` |

Most of the DeFindex row sits inside the others. Meru Earn USDC's strategies go to Gami, Sentora, Fixed v2.1 and two Precept pools, and at this ledger $11.0M of its $11.3M was in Sentora. The Meru vault's do not: its strategies supply Blend's older Fixed V2 pool and the YieldBlox pool, both on ice, and all of its $5.9M was in Fixed V2. On ice, a Blend pool takes no new borrowing; Fixed V2 had $10.5M of USDC free, so withdrawals were open. So about $232M sits in venues that pass the screen, and about two thirds of it is USDC. Meru is the clearest case for Postern: a USDC wallet for small businesses and remote workers, whose users' deposits sit in vaults that Postern's DeFindex adapter reads today, and one of them keeps all of its money in a pool that has left Active.

**What one Postern vault can hold today.** Postern sizes each position to what the venue can pay back at once, so its room follows the venue's liquidity:

| Venue | Room today | Limit behind it |
|---|---|---|
| Blend Fixed v2.1, USDC | about $473K | the position stays under 20% of the pool's free USDC, its own deposit included ($1.89M free before it) |
| Gami Labs earnUSDC | about $252K | the vault's idle balance ($125.8K) covers at least half the position |
| Sentora USDC | up to its $104.6M | all of it is idle, so every share can be redeemed now |

The room grows with the venues: each $1M of new free USDC in Fixed v2.1 adds $250K of room.

**What it has cost.** YieldBlox, 22 Feb 2026: over $10M drained, $1M in USDC and $9.85M in XLM borrowed against a poisoned price, in about seven transactions ([BlockSec](https://blocksec.com/blog/yieldblox-dao-incident-on-stellar-oracle-misconfiguration-enabled-a-10m-drain)). Today 10 of the 18 DeFindex vaults that hold real money have a paused strategy, and 15 keep money in a pool that has left Active.

**How Postern earns.** A fee on yield above the high water mark, set per vault and paid to the maintainer in shares (10% in the demo tier). A wallet pays nothing up front; its users pay only out of what they earn. Projected at a 10% yield (Gami's realized rate for earnUSDC, as its page showed on 19 Dec 2026):

| Money guarded | Yield a year | Postern's 10% fee a year |
|---|---|---|
| $724K of new money, the room in Fixed v2.1 and earnUSDC today | $72,400 | $7,240 |
| $11.3M, the Meru Earn USDC vault, guarded where it already is | $1.13M | $113,000 |

Both rows fit today's liquidity: the first is the room computed above, and the second needs no room, because the money stays in the vault it is in. The Meru vault is left out: guarded in place, Postern would take its money out of Fixed V2 on the first read and hold it until a pool that passes takes it. The fee comes on top of what DeFindex and its strategies already charge. Set against that, a YieldBlox-style event costs the depositors in that pool their principal.

### How a wallet adopts it

Postern needs nothing from DeFindex and nothing new from the wallet's users until they opt in:

1. **Watch.** Postern's DeFindex adapter goes on the wallet's own vaults (for Meru, the Meru and Meru Earn USDC vaults; `npm run watch-mainnet` already places them, with the pool behind each strategy read from the strategy's own storage). The wallet's app reads each adapter's `read_signals` by simulation, which costs nothing, and can stop sending new money to a vault whose rule fires. No money moves.
2. **Guard in place.** The wallet deploys a Postern vault whose adapter holds shares of its own DeFindex vault, and sends its users' savings through it. The money ends up in the same DeFindex vault and the same strategies as before; what changes is that Postern can take it out on a paused strategy, a drop in value per share, a manager or code change, or a freeze. Users already in the vault move when they opt in, with one withdrawal and one deposit that the wallet can run for them. Meru Earn USDC passes the entry screen today; the Meru vault fails it, because all of its money sits in a pool on ice. The catch: a DeFindex vault holding little idle USDC answers an exit by unwinding its strategies, and DeFindex's `withdraw` reverts if one cannot.
3. **Postern as a strategy.** A wallet that wants DeFindex itself to allocate to a guarded position creates a new DeFindex vault with Postern's strategy (`contracts/defindex-strategy`), because DeFindex fixes a vault's strategies when the vault is created. This is the path the testnet run below shows.

[docs/WALLET.md](docs/WALLET.md) walks through what a Meru user would see.

## For the judges

**Watch it leave (1 minute, testnet):** open [trypostern.vercel.app/drill.html](https://trypostern.vercel.app/drill.html) and choose **Use a test key**, then **Poison the price** (XLM at 10 times its price on Target's oracle), then **Poke Postern**. Postern exits Target on the first read and the receipt shows the rule, the readings and your key as the caller. **Put the price back** and, after 20 quiet ledgers, anyone can **Reopen Target**, which puts the money back so the next visitor can run it again. How it is built: [the drill](#on-testnet-the-drill).

**Try it without a wallet (2 minutes, testnet):** open [trypostern.vercel.app/embed.html](https://trypostern.vercel.app/embed.html), choose **Use a test key** (a throwaway key in that browser tab), then **Get 1,000 test dUSDC**, then deposit. The bar shows which pools hold the money. With Freighter on testnet, **Connect wallet** works the same way.

**Run it locally:**

```bash
make demo      # six scenarios replayed on the real contract code in a local Soroban host
make test      # 118 tests
make testnet   # fresh deployment on testnet and a live exit
```

**Check it on chain (testnet):**

| What | Where |
|---|---|
| The drill: a key with no role posts XLM at 10x to Target's oracle, and its poke exits Target on the first read (receipt #0); after the price is put back and 20 quiet ledgers, a reopen puts all 2,000 dUSDC back | [tx `4a49cff8`](https://stellar.expert/explorer/testnet/tx/4a49cff8ca34bc11989a629d3e52cc13a90a24c43f4d03d4b38fae5ba6144ee1), [tx `ae37428e`](https://stellar.expert/explorer/testnet/tx/ae37428e17d3ec165a1764317f48ee921e3588fda76ff240ff005bd299577424), [tx `456d7817`](https://stellar.expert/explorer/testnet/tx/456d7817443a9ffe2c5659ac71e8b80fbe9c41b52739c079f6a27c06bbed8768) |
| The Postern vault | [`CBSZIB3A...`](https://stellar.expert/explorer/testnet/contract/CBSZIB3AA7FFBBX42CRFZ2VDYP5SKQV4YEWG2GDDUP5WVUF2DR6XCQNP) |
| A full exit on a rising backstop queue, set off by a harvest call (the one DeFindex keepers make) while DeFindex money sat in the pool, receipt #0 | [tx `9ed88a76`](https://stellar.expert/explorer/testnet/tx/9ed88a763c0f9d65b9526a91449c5585b96fbcdaff8295955c6778109ba6980c) |
| The held bounty paid once the rule had lasted another hold period | [tx `08d160e5`](https://stellar.expert/explorer/testnet/tx/08d160e5e8756b4b393d8fd0c1427c3e3c51bab33604280ee81774956b79af43) |
| The same pool reopened after the queue was cancelled and stayed quiet | [tx `1c446497`](https://stellar.expert/explorer/testnet/tx/1c44649794375816289f3354ea501673e10b77b04c10bde0506fe96f1d249c23) |
| A full exit from a real Aquarius pool on a reserve drain; the keeper's bounty paid in both tokens a hold period later | [tx `b02d5427`](https://stellar.expert/explorer/testnet/tx/b02d5427edff160f6d7732480246bb5a6af16cc25ca0109e221f36bf69f1e420), [tx `6e4d1cfe`](https://stellar.expert/explorer/testnet/tx/6e4d1cfe56f88f23c90221de6fa4db1b5889241c4521eae70f8b4a9da9a09038) |
| A DeFindex vault holding Postern as a strategy, created by DeFindex's factory | [tx `16906d81`](https://stellar.expert/explorer/testnet/tx/16906d81caee68c73a00978c1eaf4e6bfc5c98cedf610f922eae200d1b91d16d) |
| Upshift's real vault code (Gami Labs' mainnet build, deployed on testnet): a pending admin change exits on the first poke; the bounty is paid a hold period later | [tx `a9ab7aee`](https://stellar.expert/explorer/testnet/tx/a9ab7aee8f32e84a5f055dcec43a880742eca7d9eda44ca96d9f71862905b917), [tx `80915bd4`](https://stellar.expert/explorer/testnet/tx/80915bd47c7bbb562520966a732f409d481478f428e9ab5a89a75aec11f84517) |

**The YieldBlox day, replayed:** `cargo test -p postern-adapter-blend yieldblox -- --nocapture` runs 22 Feb 2026 on its real timeline against the real Blend v2 pool code and prints when Postern left and what each depositor got back ([the replay](#the-yieldblox-replay)). What a wallet's user would see: [docs/WALLET.md](docs/WALLET.md).

**See it on mainnet (read only):** [the Pools page](https://trypostern.vercel.app/pools.html) runs the entry screen on Blend-family, Aquarius, Soroswap, DeFindex and Upshift contracts from the browser. `npm run backtest` (in `web/`) replays the Blend rules on Fixed v2.1's last seven days of mainnet history: one staged exit, 81 minutes out of the pool, when utilization passed the pool's own limit ([details](#on-mainnet-history-a-backtest-of-blend-fixed-v21)).

**What is not real yet:** the demo oracle and test tokens, and the limits listed under [What is mocked or unfinished](#what-is-mocked-or-unfinished). Postern is unaudited and has no mainnet deployment; the watch-only one is a single command away ([plans for mainnet](#plans-for-mainnet)).

## What it does

A depositor puts USDC (or LP shares, for an AMM instance) into a Postern vault. The vault supplies it through a fixed set of protocol adapters. Anyone can call `poke`:

1. Each adapter reads its protocol's public state and reports the rules that fire.
2. A rule must read true at two observations at least `hold_ledgers` apart. Spikes timed to two pokes can still look like a rule that held, so the bounty is held too: see step 4. **Firm** rules, the ones nobody can switch on and off cheaply (a code upgrade, a swapped oracle, a pause or kill switch set by an admin, an admin, operator or manager change, an issuer freeze, socialised bad debt, an oracle price that jumps past a second, wider band), act on the first read instead.
3. A confirmed slow rule (a backstop queue rising, high utilization, free liquidity draining, a position growing large against what the pool can pay out) exits a share of the position per stage. A confirmed hard rule (a pool leaving Active, an oracle price jump, bad debt, a pause warning, a code upgrade, a drain or cover past the full line) exits everything the protocol will release.
4. The exit is recorded as a receipt (rule, readings, ledger, share, tokens back). The caller earns a capped bounty: a share of the position that left, in the same tokens that came back, so an LP vault pays one too. It is held for another `hold_ledgers` and paid only if the rule still reads true then; otherwise it goes back to the depositors. A spike someone switches on and off forces at most an exit that a keeper later reopens, and pays nobody.
5. Anyone can `reopen` once every rule has stayed false for `reopen_ledgers`; it reads the pool's rules itself and puts the idle money back into it. While a rule marked as shared risk is confirmed (a Blend backstop queue, since Blend backstops share one LP token), new deposits wait in the vault instead of going to another pool.

Before money goes in at all, an entry screen checks each pool. For Blend: the pool's oracle must enforce a maximum price age, every thin collateral asset that carries more than a small share of the pool's borrowable liquidity must be on the tier's allowlist of deep-market assets, the pool must be Active, and, when the tier pins builds, its code must be one of them. A backstop worth less than a set share of the pool's debt is shown as a warning. This is what keeps funds out of a YieldBlox-style pool. It is measured on the collateral actually supplied; mainnet supply caps sit far above real liquidity, so the screen does not use them.

New money is spread evenly across the open adapters that pass their screen and fire no rule when read in the deposit's own call, up to each adapter's limit, the tier's share of the vault's value (`max_share_bps`) and the adapter's own `room`. The Blend adapter's room keeps each position under a set share of the pool's free liquidity.

## Bank runs and fast attacks

Postern can come out ahead in most bank runs. It cannot escape an attack that drains a pool inside one transaction; there it can only hold less in each pool before it happens.

**Bank runs.** A supplier run is a race for the pool's free liquidity, and on Stellar it is not won by paying a higher fee: the order of transactions inside a ledger is shuffled, and fees buy inclusion, not position ([Stellar docs, transaction lifecycle](https://developers.stellar.org/docs/learn/fundamentals/transactions/transaction-lifecycle)). Postern wins by needing less of the door and seeing the run sooner:

- **Sized to the exit:** the Blend adapter takes new money only up to `cover_bps` of the pool's free liquidity (20% in the demo). A position that small still fits in one exit until other suppliers have taken most of the free money.
- **`cover`:** if free liquidity shrinks until the position is a large share of it (35% slow, 60% full in the demo), Postern leaves while the whole position still fits.
- **`drain`:** free liquidity falling fast since a stored reading (15% slow, 30% full), counting only what other suppliers and borrowers did, not Postern's own moves. The stored reading moves at most half of the slow line per interval, down or up: an update cannot hide a drain, and money parked in the pool for one update and then pulled cannot fake one (it would otherwise pay a keeper a bounty and keep the pool closed for hours).
- **`over_max_util`:** utilization above the reserve's own `max_util`. Borrowers cannot push it there, so suppliers are leaving.
- **`bad_debt`:** the backstop holds liabilities in the pool, bad debt waiting for an auction. It comes before the `b_rate` drop that means suppliers have lost money.
- **First-read exits** for firm rules, so a pause, a code change or a swapped oracle never waits out the hold.

**Fast attacks.** Blend v2 has flash loans, and an admin can upgrade some contracts and drain them in the same call. Nothing reacts inside one transaction, so Postern limits what one attack can take beforehand:

- **Spread and capped:** money is split across pools, and a tier's `max_share_bps` caps any one pool's share of the vault. The drill vault on testnet sets 5,000 (half the vault); the other testnet runs set 10,000, which is no cap.
- **Backstop against debt:** the Blend screen warns (`backstop_thin`) when a pool's backstop, its first-loss capital, is worth less than `backstop_min_bps` of what it has lent out. It is a warning, not a refusal: on mainnet today Blend's main pool, Fixed v2.1, holds a backstop of about $107,400 against $11.9M lent out, 0.9%, under the 5% line.
- **Pinned code:** a Blend tier can list the pool builds it accepts (`code_allow`), so an unknown or upgradeable fork fails the screen. The Upshift adapter's `allow_upgrade: false` would fail Upshift vaults, whose admin can replace their code; the Conservative tier as built sets it to `true`, so it only warns (`upgradeable`), and both mainnet Upshift-code vaults pass with that warning.
- **Sharp price jumps on the first read:** a watched price past `price_firm_bps` (50% in the demo, as in a poisoned round) exits at once. The YieldBlox attack took seven transactions before bridging out (trades on the DEX, an oracle update, then borrows; [BlockSec's analysis](https://blocksec.com/blog/yieldblox-dao-incident-on-stellar-oracle-misconfiguration-enabled-a-10m-drain)), so there is a gap between steps, but a keeper whose poke lands in the same ledger as the borrow has no better than an even chance of going first.

What none of this changes: a drain inside one transaction, an upgrade and drain in one call, and bugs in protocol code. The run rules also cost false exits, each costing the yield of the time until the pool reopens (100 ledgers in the demo).

Postern also ships as a DeFindex strategy (`contracts/defindex-strategy`), so a DeFindex vault created with it allocates to a guarded position the same way it allocates to any strategy.

There is no admin. Tier rules, the adapter set, position limits and the depositor allowlist are fixed per vault instance; a change means a new instance.

## Coverage

| Adapter | Covers | Exit call | Signals read on chain |
|---|---|---|---|
| Blend | Blend v2 and v2.1 pools, and forks with the same pool interface (Templar Precept; BLNT V3, whose backstop reports in another shape that the adapter also reads) | `submit` withdraw, capped by free liquidity | pool status, backstop `q4w_pct`, utilization and utilization above `max_util`, free liquidity drain, position against free liquidity, bad debt on the backstop, falling `b_rate` (socialised bad debt), oracle price vs a rate limited reference, pool or oracle code change |
| Upshift | Upshift vaults, including Gami Labs earnUSDC and Stellar DeFi Hub Evergreen (same interface, two builds) | `redeem`, capped by the vault's idle balance | pause, admin change or pending admin, operator change, code change, share price drop, idle cover, deployed vs wallet-attributed AUM gap, loosened AUM limits |
| DeFindex | Single-asset DeFindex vaults | `withdraw(shares, min_out, from)` | value per share drop, paused strategy, a pool behind a funded strategy leaving Active, manager or emergency manager change, code change, idle share |
| Aquarius | Standard and stable pools (LP providers) | pool `withdraw` with minimums from current reserves | swap or deposit kill switch, pool quote vs 1:1 for pegged pairs, reserve drain vs a stored reading, stable `A` change, code change |
| Soroswap | Pairs (LP providers) | LP to pair, then `withdraw(to)`, checked against reserves | reserve ratio vs a rate limited reference, reserve drain, code change |

Every adapter also reads an **issuer freeze**: the token contract's `authorized(holder)` for the pool or vault, the adapter and the Postern vault. A frozen balance is a full exit signal; an exit that the frozen asset blocks fails on its own and never blocks the rest of a `poke`.

Not reachable by any contract: classic Stellar AMM pools and SDEX offers, permissioned fund tokens (BENJI, Spiko, WisdomTree), Templar's NEAR markets, asynchronous vaults.

## Proof it runs

### On testnet (live exit)

`make testnet` deploys a fresh Blend v2 (from the vendored Blend Wasm) and a fresh Postern with three Blend adapters, puts a direct deposit and a DeFindex vault's money into the screened pools, runs a live exit, then a reopen. The run recorded in [deployments/testnet.json](deployments/testnet.json) (156 transactions), on the code in this repo except the demo oracle, which gained the drill's `set_open` switch after this run (deployed `80c15313`, current source builds `1f450eac`):

| What | ID or hash |
|---|---|
| Postern vault | [`CBSZIB3AA7FFBBX42CRFZ2VDYP5SKQV4YEWG2GDDUP5WVUF2DR6XCQNP`](https://stellar.expert/explorer/testnet/contract/CBSZIB3AA7FFBBX42CRFZ2VDYP5SKQV4YEWG2GDDUP5WVUF2DR6XCQNP) |
| Pool "Harbor": passed the screen, exited, reopened | `CBM3DMOT6TUBXP5X3YWBH3BHFTJK4YT4WOKJ2JD2WAXV3CN4KBGKBIWY` (adapter `CA6YX4MA5CGVORDTS6A3J57WWGVCBX36PU6OF6M5BB2AKLSOK3DLVI32`) |
| Pool "Shallows": failed the screen (`oracle_no_max_age`, `thin_collateral`) | `CCOEIJC64UPYQDXOA6L2KQOBTLQYWWWZHAVYMXDGHP6GA73JSY7ZRWWZ` (adapter `CBQWRTJUWQFBWH4AU4HLGXRT6IRVE2TLCRHT5QG2BFH5WSIDJSLPK2BB`) |
| Pool "Steady": passed the screen | `CAAYQWQLTP6H2MEDKALF53OIAX7C5YDOXYENPS4X56XGPIUFPNQOTCAG` (adapter `CBEJZRMFJ3RJJW2DHJPDIZCTWSPHDZJMMDFPVKM3VNIRH34PFWSIYQRO`) |
| Alice deposits 1,000 dUSDC; it is spread over the two screened pools, none goes to Shallows | [`63fe2355...308d8f44f3`](https://stellar.expert/explorer/testnet/tx/63fe2355b56d22d81ed35edd84ee2c6db086a32b31d4bec192b72a308d8f44f3) |
| A DeFindex vault invests 900 dUSDC through the Postern strategy, spread the same way (950 in each screened pool) | [`cff6622a...b197ae0514`](https://stellar.expert/explorer/testnet/tx/cff6622a1f39fc5b3f6806b21d4428682380dae53e9e184ce4db55b197ae0514) |
| Backstop depositors queue 30% of Harbor's backstop | [`f1af2f28...4082be31c1`](https://stellar.expert/explorer/testnet/tx/f1af2f28ab0edbecbd30bcbd1ddbc1751947514611a8cc9099fdba4082be31c1) |
| First poke (the queue rule is seen, the hold starts, no exit) | [`91639e6a...341c7d2fe1`](https://stellar.expert/explorer/testnet/tx/91639e6aa159ef61d69b14b83c1b2e933352dd6107f7d65efbcf66341c7d2fe1) |
| A harvest call on the strategy, the one DeFindex keepers make, pokes Postern: full exit of 950 dUSDC from Harbor, receipt #0, bounty 0.95 held | [`9ed88a76...109ba6980c`](https://stellar.expert/explorer/testnet/tx/9ed88a763c0f9d65b9526a91449c5585b96fbcdaff8295955c6778109ba6980c) |
| A second deposit of 500 dUSDC waits in the vault: the queue is a shared-risk rule | [`e1d046fd...08a9ad6d2d`](https://stellar.expert/explorer/testnet/tx/e1d046fd6105c3ce1d0dae28d2bc10eef77cafafce2ea942c414b808a9ad6d2d) |
| The DeFindex user withdraws everything, partly from Postern's idle cash: 999.55 dUSDC | [`98a591ab...3766540386`](https://stellar.expert/explorer/testnet/tx/98a591ab7294f9e5d9b88356ed5456e41a52871672637a6a3846af3766540386) |
| The queue still stands a hold period later: the next harvest settles the held bounty, and Postern pays it straight to the harvester who made the exit (`bounty` event: caller is the harvester's account, `paid: true`) | [`08d160e5...956b79af43`](https://stellar.expert/explorer/testnet/tx/08d160e5e8756b4b393d8fd0c1427c3e3c51bab33604280ee81774956b79af43) |
| The backstop cancels its queue | [`da79fbe7...adb8d6be3a`](https://stellar.expert/explorer/testnet/tx/da79fbe790f410fa1a0dd1de113f4b636d71c9ba5d7418e401faedadb8d6be3a) |
| After 100 quiet ledgers anyone reopens Harbor; `reopen` reads the pool's rules itself, so the idle money goes back into it in the same call | [`1c446497...6f1d249c23`](https://stellar.expert/explorer/testnet/tx/1c44649794375816289f3354ea501673e10b77b04c10bde0506fe96f1d249c23) |
| Demo faucet (1,000 dUSDC once per address) | `CBZFJBHQB6DHQJ7HHHD2IHZ5EK4YHBU23HCJTBCFVSAYY4CBK3K4B44W` |

#### Aquarius, on Aquarius' real testnet pools

`npm run aquarius` (in `demo/testnet`) uses Aquarius' testnet router (`CBCFTQSPDBAIZ6R6PJQKSQWKNKWH2QIV3I4J72SHWBIK3ADRRAM5A6GD`, from Aquarius' developer docs, Prerequisites & basics, which give `CBQDHNBF...` for mainnet, the router in `vendor/mainnet.lock`) to create a dUSDC/XLM standard pool, paying Aquarius' 1 testnet AQUA pool fee. A whale and Alice provide liquidity, and Alice puts her LP shares into a Postern vault whose Aquarius adapter watches that pool. Recorded in [deployments/aquarius-testnet.json](deployments/aquarius-testnet.json):

| What | ID or hash |
|---|---|
| Aquarius pool (created by Aquarius' testnet router, so it runs Aquarius' testnet build) | `CC7C6QYZRCAM57NZ5YSIWDKJ46EJJRTDIGT7IUX3TTXNMIIDE3UYQDS3` |
| Postern LP vault and Aquarius adapter | `CAPWBOVZBN4OJGDAX7LJ3ZAB4FXPYTMNTCEDIR3CZYX75HCVKNC6EWJ2`, `CCXQPDZ26FZ7MJW6W34A7WZIZ6HDQVKAXUSOFATVSJLFRWXV76TQ65S2` |
| Alice deposits her LP shares into Postern | [`e05bb63b...364919e425`](https://stellar.expert/explorer/testnet/tx/e05bb63bf506ef639c080dad00b54e9ec2c8b086ca92aa71b21b7c364919e425) |
| The whale pulls its liquidity: reserves fall 89%, the drain rule fires | [`107bc224...90d086a935`](https://stellar.expert/explorer/testnet/tx/107bc224bae7c5f002df4c7e2d143cd9d72f6d51aaed23f5c30e2c90d086a935) |
| Second poke: full exit, the adapter burns the LP shares at the pool for both tokens; the keeper's 10 bps bounty is held | [`b02d5427...bf69f1e420`](https://stellar.expert/explorer/testnet/tx/b02d5427edff160f6d7732480246bb5a6af16cc25ca0109e221f36bf69f1e420) |
| The drain still stands a hold period later: the next poke pays the keeper in both tokens | [`6e4d1cfe...9da9a09038`](https://stellar.expert/explorer/testnet/tx/6e4d1cfe56f88f23c90221de6fa4db1b5889241c4521eae70f8b4a9da9a09038) |
| Alice claims her dUSDC and XLM from the vault | [`c66941cb...ce2edbd442`](https://stellar.expert/explorer/testnet/tx/c66941cb26f47877936f5c90369a05f86ba2554376f7e430185fc3ce2edbd442) |

#### Soroswap, on Soroswap's testnet router

`npm run soroswap` (in `demo/testnet`) issues a test token (dEURC) from a fresh testnet key and creates a dEURC/XLM pair through Soroswap's testnet router (`CCJUD55AG6W5HAI5LRVNKAE5WDP5XGZBUDS5WNTIVDU7O264UZZE7BRD`, from `public/testnet.contracts.json` in Soroswap's own core repo). A market maker and Alice provide its liquidity; Alice puts her LP tokens into a Postern vault whose Soroswap adapter watches the pair; a whale swaps 3,000 XLM in. Recorded in [deployments/soroswap-testnet.json](deployments/soroswap-testnet.json):

| What | ID or hash |
|---|---|
| Soroswap pair (created by Soroswap's testnet router) | `CBNPNZ3L4RYASCCEQFN6SCPXBACB6SNQUJR5VEFACUZ2FNRSXVL2CAC4` ([`68fe5d03...90e11e97`](https://stellar.expert/explorer/testnet/tx/68fe5d032bd2105fda4fedd1c214c8f84e8df7b58917b1ce403a3d1d90e11e97)) |
| Postern LP vault and Soroswap adapter | `CBKECDOI5KEA4UXP5HEUTTZLTFGKDIV7VO5O447AIKMTL4PX44CELGOX`, `CAHEGDXPCI6SIKU72ARA4CM27OHDCLJ2HVOGWWMWE63BOXGU3W7MCRHJ` |
| Alice deposits her LP tokens into Postern | [`85849b91...8e58ca85`](https://stellar.expert/explorer/testnet/tx/85849b91d57eea9dd30ab4448404aeb8d6f71d5d323f7cb33ff845da8e58ca85) |
| The whale swaps 3,000 XLM in: the reserve ratio moves 260% from the reference (limit 15%) and reserves fall 47% | [`ff68a1ed...06e0babf`](https://stellar.expert/explorer/testnet/tx/ff68a1edb4623268f695c909a5688e9f950c070c5ae05e0d1268c92906e0babf) |
| Second poke: full exit on `price` and `drain`, the adapter burns the LP at the pair for both tokens; the keeper's 10 bps bounty is held | [`f60975aa...4a13ed44`](https://stellar.expert/explorer/testnet/tx/f60975aaec445cf2e6df1fc63ec4f84a4c41418a3a1a8bef9f2841064a13ed44) |
| The rule still stands a hold period later: the next poke pays the keeper in both tokens | [`5de12e2f...406c0520`](https://stellar.expert/explorer/testnet/tx/5de12e2f17f53989883af9adb6b8e98016f54b44fe04d12334066c02406c0520) |
| Alice claims her dEURC and XLM from the vault | [`0d4ca39d...51cb0302`](https://stellar.expert/explorer/testnet/tx/0d4ca39dd763ecb4e7d27a454ccd96d79a9ba28dae448d98f54afaa551cb0302) |

#### Postern as a DeFindex strategy

`contracts/defindex-strategy` implements DeFindex's strategy interface (`DeFindexStrategyTrait`) on top of a Postern vault, so a DeFindex vault created with it, and the wallet built on that vault, can hold a guarded position. A `harvest` call on the strategy, the call DeFindex keepers make, runs Postern's checks; the bounty for an exit it makes is held for that harvester and paid to them directly once the danger has lasted, so the strategy never holds it. Deposits through DeFindex go out on the keeper's last recent reading of the rules (`deposit_light`), because a DeFindex transaction has no budget left to read them all again; without one they wait in Postern for the keeper. `harvest` is open to anyone, so in the testnet run a demo key made it; that key holds no role on the DeFindex vault. In the run above it went through **DeFindex's own testnet factory** (`CDSCWE4GLNBYYTES2OCYDFQA2LLY4RBIAX6ZI32VSUXD7GO6HRPO4A32`, from DeFindex's published testnet contract list), and a harvest call on the strategy is the call that made the exit:

| What | ID or hash |
|---|---|
| Postern strategy | `CCPS33LO6A5ZRJYPEEOIATSVESNIE65KZBGN22CCGNRXEYGQ6BRVBKFA` |
| DeFindex vault, created by DeFindex's factory | `CBLR4DHXBZTWKGPHN2GDBRZXOVCQ2KQZKGY34RWMMAGDL65W5P37BD7S` ([`16906d81...0d1b91d16d`](https://stellar.expert/explorer/testnet/tx/16906d81caee68c73a00978c1eaf4e6bfc5c98cedf610f922eae200d1b91d16d)) |
| A user deposits 1,000 dUSDC into the DeFindex vault | [`814e213e...2bbe7d28c8`](https://stellar.expert/explorer/testnet/tx/814e213ec163d817b2ff0b7681b1383385f37a612de0e2f8a0d62e2bbe7d28c8) |
| The DeFindex manager invests 900 into the Postern strategy (into Blend, through Postern's screen) | [`cff6622a...b197ae0514`](https://stellar.expert/explorer/testnet/tx/cff6622a1f39fc5b3f6806b21d4428682380dae53e9e184ce4db55b197ae0514) |
| A harvest call on the strategy during the backstop run: Postern exits the pool | [`9ed88a76...109ba6980c`](https://stellar.expert/explorer/testnet/tx/9ed88a763c0f9d65b9526a91449c5585b96fbcdaff8295955c6778109ba6980c) |
| The user withdraws everything from the DeFindex vault | [`98a591ab...3766540386`](https://stellar.expert/explorer/testnet/tx/98a591ab7294f9e5d9b88356ed5456e41a52871672637a6a3846af3766540386) |
| A read-only Postern DeFindex adapter on that vault, from the current build with the pool look-through (recorded in `deployments/defindex-adapter-testnet.json`; `npm run parity` checks the page against it) | `CB7CX3XVR6N6KI3YUQWJ4ECJIG2JDSIPJRZR5QIIGBAASMI6H6DQMACS` ([`eb0c81d6...96a1d88b`](https://stellar.expert/explorer/testnet/tx/eb0c81d68c59739a788139a49e841c0cd5fda8be56bd23128b81811996a1d88b)) |
| `npm run create-vault`, the one command a wallet runs: a new DeFindex vault holding Postern as its strategy, for the Postern vault's asset, through DeFindex's factory (recorded in `deployments/create-vault-testnet.json`) | `CDS4QMMUXXAUQK72FAQDX4V3N3PVNJ5V7FOVIYTXPXQCYC4IHDAAJIBJ` ([`fef0c4e9...8010c8f7`](https://stellar.expert/explorer/testnet/tx/fef0c4e91f62c4ce46779afb53af3f29763e5ac8bdab00a0c5df8e3f8010c8f7)) |

The same deployment is what the widget below talks to. Its deposit, withdraw and receipts were run end to end from a headless browser with a burner key. `npm run keeper` (in `demo/testnet`) is the keeper for the testnet vaults: it restamps stale demo oracle rounds, pokes while a rule fires, reopens a pool once it has been quiet long enough, and calls `update`. It runs on its own: [`.github/workflows/keeper.yml`](.github/workflows/keeper.yml) runs it on GitHub Actions for the main vault, the Aquarius vault and the drill vault: each run keeps watch for about nine minutes, a round a minute, and then starts the next run itself, so the watch does not depend on GitHub's schedule, which runs late or not at all on busy days and is kept only as a backstop that restarts the chain. A quiet vault is read every half `max_gap_ledgers` (30 ledgers, about two and a half minutes, at the demo tier). The widget and the drill page show when it last read the pools (each adapter's `last_obs`, read from the vault's storage); the drill page says so when that read is more than 15 minutes old, and re-posts a stale demo price round itself when it opens.

### On mainnet (read only): the Pools page

The Pools page (`pools.html`, served by `make web`) reads Stellar mainnet from the browser and shows, for every protocol Postern has an adapter for, what its Conservative tier would do: every Blend-family pool, every Aquarius pair that earns AQUA rewards, the Soroswap pairs and DeFindex vaults (from each factory's own list) that hold at least 1,000 USDC, 1,000 EURC or 10,000 XLM, and the two Upshift-code vaults whose addresses have a source. The rules are a port of the adapters' `screen()`, plus the issuer-freeze signal, which needs no stored state; `npm run parity` (in `web/`) checks the ports against deployed adapters on testnet: three Blend pools, the drained Aquarius pool and a live XLM/AQUA Aquarius pool, a Soroswap pair, the DeFindex vault and an Upshift vault running Upshift's mainnet code (see below), and all eight match. What it found at ledger 66,110,489 (2026-12-21), with the Conservative tier as built:

- **Blend Fixed v2.1** passes, with two warnings: its oracle has a single price source, and its backstop (about $108,700) is 0.9% of what it has lent out ($11.9M), under the 5% line (`backstop_thin`, a warning, not a refusal). It is the one Blend-family pool that passes.
- **BLNT V3 Fixed** fails only `code_not_pinned`: it runs its own build, not the pinned Blend one, and both BLNT V3 pools carry the `pool_clawback` warning (their code has `clawback` and `force_withdrawal` calls). **BLNT V3 YieldBlent** also fails `thin_collateral`: AQUA, USDGLO, USTRY, CETES, PYUSD, USDT0 and SolvBTC together back more than 5% of what can be borrowed.
- **Blend v2 Fixed and YieldBlox** are on ice (`not_active`). **Orbit**'s pool (status 4, frozen by its admin) fails `not_active` and `oracle_no_max_age`. **All five Precept-build pools** (three named Precept, two named Gami Labs Pool; the two Gami Labs pools are also not active) fail `oracle_no_max_age` (their oracle exposes no `max_age`) and `code_not_pinned`; two also fail `thin_collateral`.
- **Aquarius:** 46 pools in 19 rewarded pairs; 28 are standard or stable pools the adapter can hold, and 26 of those pass at that ledger (the counts move as pools fill and empty). Two stable pools are empty, and one of those also has deposits switched off.
- **DeFindex:** 144 vaults in the factory, 18 hold the amounts above, and 1 of those passes: Meru Earn USDC. 15 keep money behind a strategy whose pool has left Active (`strategy_pool_not_active`), almost all of it in Blend's older Fixed V2 pool, among them the Meru, Beans USDC and EURC, xPortal and Vaquita USDC vaults. 10 have a paused strategy (`strategy_paused`); USDC Soroswap Earn and Soroswap Earn USDC fail on that alone.
- **Soroswap:** 233 pairs in the factory, 5 hold the amounts above, and all 5 pass. The adapter's price and drain rules compare against a reading it stores, so the page cannot show them until an adapter holds a pair.
- **Upshift code:** Gami Labs earnUSDC and the DeFi Hub vault (named Sentora USDC on chain) both pass, with the warning that their admin can replace their code; earnUSDC also carries the warning that part of its money sits in operator wallets.

The page loads the committed snapshot (`web/public/mainnet-snapshot.json`, refreshed with `npm run snapshot`) and replaces it with a live read.

### On mainnet history: a backtest of Blend Fixed v2.1

`npm run backtest` (in `web/`, read only) replays the Blend adapter's liquidity and backstop rules (`util`, `over_max_util`, `drain`, `cover`, `q4w`, `status`) on Blend Fixed v2.1's USDC reserve over the history the mainnet RPC keeps, with the Conservative tier's hold, stage and reopen logic and a keeper every 6 ledgers. It reads each reserve and the backstop now, pages through every event the pool and its backstop emitted in the window (8,342 USDC reserve events, 37 backstop events for the pool), and walks back from now, undoing each event's b-token, d-token and backstop share change. The result is in `web/public/backtest-fixed-v2-1.json`. For ledgers 65,989,383 to 66,110,341 (2026-12-14 to 2026-12-21):

| Position | Exits | Time out of the pool | Closest reading to a rule |
|---|---|---|---|
| 1,000 USDC | one staged exit | 81 minutes | utilization 90.02% (rule at 90%) |
| 10,000 USDC | the same | 81 minutes | the same |
| 100,000 USDC | the same | 81 minutes | the same; cover 7.6% of free liquidity (rule at 35%) |
| 361,697 USDC (the most Postern puts in: 20% of free liquidity) | the same | 81 minutes | the same; cover 27.5% (rule at 35%) |

On 15 Dec at 20:06 UTC, free liquidity was 26% below its reference and utilization reached 90.02%, above the reserve's own `max_util`: suppliers were leaving. Postern began a staged exit (`util`, `over_max_util` and `drain`, all slow rules, so 25% at a time), The rules read true for about an hour, so the stages took nearly all of the position out; after 100 quiet ledgers the reopen put the money back at 21:27 UTC. That was the only exit in the week, at every size, and no full exit fired. Over the week, utilization stayed between 86.20% and 90.02%, free liquidity between $1.31M and $1.89M, and the backstop withdrawal queue rose from 0.04% to 6.22% (rule at 10%). Not replayed: the `price` and `oracle` rules, which need oracle history the RPC does not keep, and interest moving `b_rate` and `d_rate` (held at today's values; well under 1% in a week).

### On testnet: the drill

`npm run drill` (in `demo/testnet`) deploys what the drill page drives: a fresh Blend v2 from the vendored Wasm with two pools, **Target**, priced by a drill oracle that anyone may post to once its admin has opened it (`set_open`, a demo-only switch in `contracts/demo-oracle`), and **Steady**, priced by an ordinary demo oracle, plus a Postern vault with the run detectors and a 50% first-read price rule on both, and 4,000 dUSDC of seed money spread over the two. The vault keeps exited money in the vault (`move_on_exit` off) and caps each pool at half its value (`max_share_bps` 5,000), so a reopen puts all of it back into Target and the drill can run again; the quiet period is 20 ledgers. The script then runs the drill once from a key that holds no role anywhere: poisoned round, exit on the first read, price put back, quiet period, reopen. It records the contracts and those transactions in `deployments/drill-testnet.json`, which the page reads. The recorded run: drill vault [`CDBK6ZLY...`](https://stellar.expert/explorer/testnet/contract/CDBK6ZLYFADRR7ND5VULWL7JCDGIKETRHAIN3J75UFML3DLQQROUFZGZ), poisoned round [`4a49cff8`](https://stellar.expert/explorer/testnet/tx/4a49cff8ca34bc11989a629d3e52cc13a90a24c43f4d03d4b38fae5ba6144ee1), exit on the first read [`ae37428e`](https://stellar.expert/explorer/testnet/tx/ae37428e17d3ec165a1764317f48ee921e3588fda76ff240ff005bd299577424), reopen [`456d7817`](https://stellar.expert/explorer/testnet/tx/456d7817443a9ffe2c5659ac71e8b80fbe9c41b52739c079f6a27c06bbed8768).

### On testnet: Upshift's real vault code

Upshift has no testnet deployment, so `npm run upshift` (in `demo/testnet`) deploys the Wasm that runs Gami Labs' earnUSDC vault on mainnet (`vendor/mainnet/upshift_gami.wasm`, Wasm `4b3d9f6b`, the same hash on testnet) with dUSDC as its asset, and puts a Postern vault with the Upshift adapter on it (recorded in `deployments/upshift-testnet.json`):

| Step | Transaction |
|---|---|
| Alice deposits 500 dUSDC; Postern puts it into the Upshift vault | [`8b2b48bf...8eeaa3e2`](https://stellar.expert/explorer/testnet/tx/8b2b48bf5a9c12cd25fd6f6dbb2dfa89104ee68258ae106b468e02d98eeaa3e2) |
| The Upshift admin proposes a new admin | [`3df1f5bf...6188d723`](https://stellar.expert/explorer/testnet/tx/3df1f5bf889b28e8ed8671fac33f6ffaaa0ba3cffaa9595a2067b06f6188d723) |
| `admin` is a firm rule: the keeper's first poke exits all 500, bounty 0.5 held | [`a9ab7aee...2905b917`](https://stellar.expert/explorer/testnet/tx/a9ab7aee8f32e84a5f055dcec43a880742eca7d9eda44ca96d9f71862905b917) |
| The proposal still stands a hold period later: the next poke pays the keeper 0.5 dUSDC | [`80915bd4...11f84517`](https://stellar.expert/explorer/testnet/tx/80915bd47c7bbb562520966a732f409d481478f428e9ab5a89a75aec11f84517) |
| Alice withdraws 499.4999 dUSDC | [`e4c94efb...f8f5d024`](https://stellar.expert/explorer/testnet/tx/e4c94efb5c98236e48e24deadafc667a26002f5ae9dfe7a5ed0ea0a9f8f5d024) |

### The widget

`web/widget.html` is the embeddable deposit widget: tier, where the money is, live signals with their hold progress, exit status, receipts, and a CSV statement export. `web/embed.html` shows it inside a wallet page with the one-line iframe to copy. It signs with Freighter (set to Testnet) or with a burner testnet key created in the browser tab; "Get 1,000 test dUSDC" funds the account with friendbot, adds the trustline and claims from the demo faucet.

### The YieldBlox replay

`yieldblox_replayed_on_its_real_timeline` (in `contracts/adapter-blend`) replays 22 Feb 2026 on the vendored Blend v2 pool code, the same build as mainnet's Fixed v2.1 pool.

From the public record ([Rekt](https://rekt.news/yieldblox-rekt), [BlockSec](https://blocksec.com/blog/yieldblox-dao-incident-on-stellar-oracle-misconfiguration-enabled-a-10m-drain)): USTRY traded at about $1.06 until a trade at 00:10:21 UTC pushed its SDEX price to $106.74. Reflector, the pool's oracle, published that price in its 00:15 and 00:20 rounds. At 00:24:27 the attacker, with about 153,000 USTRY posted as collateral, borrowed 1,000,196 USDC, then 61.2M XLM.

Modelled: the pool's size (set so that the most it lets anyone borrow, 95% utilisation, is the real 1,000,196 USDC once Postern has left), USTRY's collateral factor (0.9), a 250,000 USDC depositor, and ledger numbers at 5 seconds a ledger from 00:10:00. The XLM borrow is left out, because a USDC vault holds no XLM. The pool passes Postern's entry screen before the attack, as the real one would have with little USTRY supplied.

| Run | Postern left | Attacker took | Depositor got back |
|---|---|---|---|
| Keeper reads at 00:15:05, just after the first poisoned round | ledger +61, 112 ledgers before the borrow | 1,000,195.94 USDC | 249,974.99 of 250,000 (25 to the keeper as the bounty) |
| Keeper reads at 00:24:22, the last ledger before the borrow | ledger +172, 1 ledger before | 1,000,195.94 USDC | 249,974.99 of 250,000 |
| No Postern: the same 250,000 supplied straight to the pool | | 1,237,695.94 USDC | 0: Blend refuses the withdrawal once the pool is at its utilisation cap |

So the window is about 9.5 minutes, 113 ledgers: one read anywhere in it takes the position out on the first sight of the price (the 50% price rule exits on the first read). The testnet keeper reads a quiet vault about every two and a half minutes, so its reads land inside that window, with a gap of a minute or so between one run and the next; anyone can also poke and earn the bounty. A wallet guarding real money would run its keeper on every oracle round (5 minutes for Reflector). Postern cannot see the poisoned trade itself at 00:10:21; it reads what the pool's oracle publishes.

### Locally (replay of the attacks)

`make demo` replays six scenarios on the real contract code in a local Soroban host. The first run compiles for two to three minutes; later runs take seconds:

1. **Poisoned oracle rounds (YieldBlox-style):** the screen keeps the guarded deposit out of the risky pool; an attacker posts a 1,000x price for a thin asset and drains it, leaving the risky pool unable to pay out; the guarded depositor gets everything back.
2. **Backstop run (Comet-style):** a staged exit at 15% queued, a full exit at 30%, and no move into another Blend pool, because Blend backstops share the same Comet LP token.
3. **Stable depeg in an Aquarius pool:** the exit does not revert, the receipt records the token mix, the bad leg is not sold, each depositor claims both legs.
4. **Upshift vault on Gami Labs' mainnet code:** a pending admin change triggers a full exit; one ledger later the vault is paused and a redeem would revert.
5. **Bounty farming and reopen:** a one-ledger price spike pays nothing; a pool the admin puts on ice exits on the first poke; reopen is refused until the quiet period passes.
6. **Supplier run:** a whale pulls half the pool's free liquidity; Postern's `drain` rule takes the whole position out while it still fits; the whale then takes nearly all that is left, and the pool has almost nothing free to pay out.

### Tests

118 tests: `make test`. The invariants they check, each named with its test or, for two of them, how it was checked, and a threat model are in [docs/SECURITY.md](docs/SECURITY.md). The CI workflow (`.github/workflows/ci.yml`) is set to run them on every push, with `cargo fmt --check`, clippy with warnings as errors, `make demo` and the web build. Protocol code is real wherever it can be:

| Component | Tested against |
|---|---|
| Core vault (37 tests) | a scriptable mock adapter: deposits that read each pool's rules in the same call, light deposits that go out only on a recent quiet poke, `deploy_idle`, `poke_for` paying the named account, 12 random sequences of deposits, withdrawals, yield, exits and reopens checking that what holders can claim never exceeds what the vault holds (this found and fixed `value_of` overstating by the fee not yet charged), withdrawals, pro-rata accounting, fee on yield and high water mark, inflation attack, donation, allowlist, even spread, position limits, share-of-value cap, an adapter's own room, hold rule, first-read exits for firm rules, max gap reset, staged and full exits, bounty cap and bounty legs in every returned token, a bounty leg the caller cannot take, shared-risk no-move and deposit hold, unreadable protocol and `withdraw_now`, exit token claims, reopen, TTL archive and restore |
| Blend adapter (26) | the vendored Blend v2 Wasm, including the YieldBlox attack on its real timeline, a BLNT V3 shaped backstop, money parked for one update that cannot fake a drain, deposits sized to free liquidity, `cover`, `drain` against other suppliers only, utilization above `max_util`, bad debt parked on the backstop after a real liquidation, a sharp price jump on the first poke, the drill run twice (a poisoned round on an open oracle exits on the first read, then a reopen puts the money back), the backstop screen and pinned code (pool, backstop, emitter, Comet, factory); `vendor/blend/pool.wasm` has the same SHA-256 as mainnet Fixed v2.1's pool (`a41fc53d...4ec1350e`) |
| Upshift adapter (9 + 2) | a model (including the upgradeable screen), then Gami Labs' and Stellar DeFi Hub's real mainnet builds |
| DeFindex adapter (7) | DeFindex's real mainnet vault and Blend strategy Wasm, on the Blend v2 Wasm, including the look-through: a funded strategy's pool put on ice exits on the first poke, an empty strategy's pool on ice only warns, and a pool listed for a strategy the vault does not have is refused |
| Soroswap adapter (6) | Soroswap's real mainnet factory and pair Wasm, including an update right after a drain and liquidity parked for one update that cannot fake one |
| Aquarius adapter (9 + 1) | a model of the documented pool interface, including an update right after a drain and liquidity parked for one update that cannot fake one; then Aquarius' real mainnet pool, plane and share token Wasm through a reserve drain and a full exit |
| Shared math (4) | rounding, price deviation, overflow, readings that move a step at a time |
| Demo oracle and faucet (6) | staleness, `restamp`, a drill oracle that takes posts from anyone only once opened, one claim per address |
| DeFindex strategy (10 + 1) | Postern on the Blend v2 Wasm: deposits, per-depositor balances, partial and full withdrawals, harvest-triggered exit and bounty paid to the harvester who made the exit, deposits waiting without a recent reading, payouts while exited; then DeFindex's real mainnet vault Wasm investing through it and withdrawing after an exit |

The protocols' mainnet Wasm is fetched from mainnet by `scripts/fetch-mainnet-wasm.sh` into `vendor/mainnet/` (not committed) and checked against [vendor/mainnet.lock](vendor/mainnet.lock).

## How to run

Requirements: Rust (the pinned toolchain in `rust-toolchain.toml` installs itself through rustup), stellar-cli 30.1.0 (`make cli` installs it on Linux x86_64; on macOS `brew install stellar-cli`), and Node 22.12 or newer for the testnet demo and the web pages.

```bash
make demo      # fetch protocol Wasm from mainnet, then replay the six scenarios locally
make test      # every test
make testnet   # build, deploy a fresh Blend v2 and Postern to testnet, run a live exit
make web       # build the landing page, the Pools page, the widget and the drill page, serve them at http://localhost:4173
cd demo/testnet && npm run keeper   # a keeper for the testnet vaults: poke, deploy_idle, reopen, update
cd demo/testnet && npm run aquarius # a live exit on a new pool from Aquarius' testnet router
cd demo/testnet && npm run soroswap # a live exit on a new pair from Soroswap's testnet router
cd demo/testnet && npm run upshift  # Postern on Upshift's mainnet vault code, deployed on testnet
cd demo/testnet && npm run create-vault   # a new DeFindex vault holding Postern as its strategy, through DeFindex's factory
cd demo/testnet && npm run drill    # deploy the drill the drill page drives, and run it once (writes deployments/drill-testnet.json)
cd demo/testnet && npm run watch-mainnet  # price the watch-only mainnet deployment (simulates from a funded account, so it needs MAINNET_SECRET); --send deploys it
cd web && npm run backtest           # replay the Blend rules on Fixed v2.1's last seven days of mainnet history (read only)
```

Environment variables, all optional:

| Variable | Default | Used by |
|---|---|---|
| `MAINNET_RPC_URL` | `https://mainnet.sorobanrpc.com` | `make fetch` (read only), `npm run watch-mainnet` |
| `MAINNET_SECRET` | none | `npm run watch-mainnet` only: the key of a funded mainnet account that signs the watch-only deployment, read from the environment and never written down |
| `TESTNET_RPC_URL` | `https://soroban-testnet.stellar.org` | `make testnet`, the scripts in `demo/testnet`, `npm run parity` |
| `POSTERN_KEEPER_SECRET` | a fresh friendbot key | `npm run keeper` (a testnet key, kept in memory; never commit one) |
| `POSTERN_VAULTS`, `POSTERN_KEEPER_SECONDS`, `POSTERN_KEEPER_ROUNDS` | the recorded vaults, 30, run until stopped | `npm run keeper` |
| `POSTERN_MANAGER_SECRET`, `POSTERN_VAULT`, `POSTERN_VAULT_NAME`, `POSTERN_VAULT_SYMBOL` | a fresh friendbot key, the recorded vault, `Guarded vault`, `gVAULT` | `npm run create-vault` |
| `VITE_MAINNET_RPC_URL` | `https://mainnet.sorobanrpc.com` | the landing and Pools pages (set at build time) |
| `VITE_TESTNET_RPC_URL` | `https://soroban-testnet.stellar.org` | the widget (set at build time) |

The site deploys to Vercel as a static build: root directory `web`, install `npm ci`, build `npm run build`, output `dist` (also pinned in `web/vercel.json`), Node 22. It needs no environment variables and holds no keys; the widget runs on testnet only.

`make testnet` creates throwaway testnet accounts and funds them with friendbot. Keys live in memory for the run and are never written to disk.

## What is mocked or unfinished

- **Prices** in the demo and on testnet come from Postern's demo oracle (`contracts/demo-oracle`), a mock SEP-40 oracle the demo admin sets. It can be deployed with or without a max age check, to show both sides of the screen. Its prices go stale after 15 minutes, so it has a demo-only `restamp` that lets anyone re-publish the admin's last price at the current time (the price never changes); the widget calls it from a throwaway key before a step that reads prices. A real oracle has no such function.
- **Tokens** on testnet (dUSDC, dBLND, dTHIN) are issued by a throwaway demo account. dUSDC for the widget comes from a demo faucet contract (`contracts/demo-faucet`).
- **The widget's burner key** is a convenience for trying the testnet demo without a wallet. It lives in the browser tab's session storage and must never hold real funds.
- **The Pools page** cannot show readings that need an adapter's stored state (a falling `b_rate`, a price jump against the stored reference, a swapped oracle) until an adapter holds the pool. The Orbit pool is listed from the app link on Orbit's site (pool `CAE7QVOM...`, whose own storage names it Orbit); other Orbit pools, if any, have no source.
- **BLNT V3** adds `clawback(asset, from, amount)` and `force_withdrawal(user, asset)` calls (read from the mainnet pools' own Wasm, `0e4f8f45`). They leave no state a contract can read before they run, so no rule can see one coming; instead the Blend adapter's screen warns `pool_clawback` on any pool running that build, and the Pools page shows the warning.
- **Aquarius** unit tests run on a model of its documented interface. One more test runs Aquarius' real mainnet pool, plane and share token Wasm; two setup contracts the pool reads are stand-ins (its emergency-mode config, which reports off, and its reward boost feed, which reports zero). The testnet pool above was created by Aquarius' own testnet router, so it runs Aquarius' testnet build; that build's code hash is not the mainnet pool's, which is why the real-Wasm test uses the mainnet build. The adapter was then run end to end on that testnet pool. In that run a keeper's first poke after the drain failed once on chain with a stale simulation footprint and succeeded when prepared again; the testnet scripts now prepare once more on such a failure.

## Honest limits

- Postern cannot beat an attack that happens inside one transaction; it limits how much one pool can lose beforehand and protects against what unfolds over several ledgers. A race inside one ledger is a coin flip, because Stellar shuffles the order of transactions there.
- Exits are capped by what the protocol will release now (Blend free liquidity, Upshift idle balance).
- Upshift: `redeem` reverts once a vault is paused, so the adapter leaves on the earliest warning it can see (an admin or operator change); balances the operator reports for wallet subaccounts cannot be checked on chain.
- DeFindex: `withdraw` reverts if a strategy cannot unwind.
- A slow price drag inside the reference band is followed by the reference and does not fire; the price rule targets jumps.
- On mainnet at ledger 66,110,489, one Blend-family pool passes the Conservative screen (Blend Fixed v2.1, with warnings); the entry screen refuses the others. So with Blend alone a Postern vault would sit in one pool today; spreading across pools needs other protocols.
- If an adapter cannot read its protocol, there is no fair share price, so deposits and `withdraw` stop. `withdraw_now` lets a depositor leave anyway with their share of the idle cash and every readable position; their share of the unreadable one stays with the other holders, and no fee is charged on it.
- After a shared-risk exit, new deposits wait in the vault until that pool reopens, and exited money earns nothing in the meantime.
- A signal someone can switch on and off cheaply (a backstop queue that is later cancelled, liquidity pulled and added back) can force an exit. That costs depositors the yield of the idle time until a keeper reopens the pool. The held bounty pays the person forcing it nothing if the signal is gone a hold period later, and stored readings rise as slowly as they fall, so liquidity added for one update and then pulled does not register as a drain.
- The backtest covers one pool (Blend Fixed v2.1, the one that passes the screen) over the seven days the mainnet RPC keeps, and only the rules that need no oracle history. One week is a small sample: the run rules (`drain`, `over_max_util`) fired once in it, and each such exit costs the yield of the time out of the pool until the reopen. Older history (the YieldBlox attack in February, the DeFindex pauses) needs a history archive, which this build did not read; the YieldBlox replay is built from the public record of that day instead.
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

### Plans for mainnet

Nothing of Postern is deployed on mainnet yet. The plan has five stages, and each starts only once the one before has met its bar. Postern's contracts have no admin and no upgrade path, so a stage's limits (each adapter's deposit limit, the depositor allowlist, the tier) are set when its vault is deployed. Raising a limit or fixing a bug means a new vault, which depositors move to by withdrawing and depositing; `withdraw` stays open the whole time.

| Stage | What runs | Money at risk | Moves on when |
|---|---|---|---|
| 1. Watch only | adapters on real pools, no vault | none | four weeks of mainnet readings with no false exit |
| 2. Audit | the same, while the code is reviewed | none | every critical, high and medium finding fixed and re-checked |
| 3. Capped deposits | one vault, allowlisted, small limits | the team's and named testers' own USDC | eight weeks with every exit explained and every withdrawal paid |
| 4. Wallet pilot | a DeFindex vault with Postern's strategy, for one wallet | that wallet's users, up to each venue's room | the Audit Bank's follow-up review at $10M deposited |
| 5. Open | open vaults, more venues | anyone's | |

#### 1. Watch only

This stage holds no deposits, and its script is ready: `npm run watch-mainnet` (in `demo/testnet`) builds the lean version below. Without `--send` it only prices the run on mainnet and sends nothing; with `--send` and a funded account's key in `MAINNET_SECRET` it uploads the three adapter Wasm files, puts adapters on Blend Fixed v2.1, the Meru, Meru Earn USDC and Vaquita USDC DeFindex vaults and Gami Labs earnUSDC, reads each one back and writes `deployments/mainnet-watch.json`; `--update` moves their reference prices (hourly). It would put Postern's adapters on real pools and keep a keeper reading them, so the Pools page can show live rule readings and hold counters next to the screen it shows now.

- **Full version:** a vault with no deposits, plus adapters on Blend Fixed v2.1, three DeFindex vaults and one Upshift vault, with a keeper calling `update` hourly and `poke` every 10 minutes. This would also put the Upshift adapter on a mainnet vault; its testnet run is on Upshift's own code deployed on testnet.
- **Lean version** (what `npm run watch-mainnet` builds): the adapters only, five of them across the three adapter types. The keeper calls `update` hourly, and anyone can read each adapter's `read_signals` by simulation, which costs nothing. The Pools page does not show those readings yet.

What it would cost, from mainnet on 2026-12-20 (nothing was sent):

| Item | Full | Lean | Source |
|---|---|---|---|
| Wasm uploads | 134.1 XLM (vault 47.7, Blend adapter 40.7, DeFindex adapter 24.0, Upshift adapter 21.7) | 86.4 XLM | each upload simulated on the mainnet RPC; mainnet keeps new contract data for at least 120 days (`min_persistent_ttl` 2,073,600 ledgers in the network's settings) and charges that rent up front |
| Contract instances | about 17 XLM (six) | about 10 XLM | instance sizes of 1.1 to 1.6 KB from the testnet deployment, at about 1.4 XLM per KB for 120 days, the rate the upload simulations show |
| Keeper calls through Dec 29 | 3 to 35 XLM | about 3 XLM | a testnet poke paid 0.002 XLM on a quiet pool and 0.026 XLM with a rule firing; `stellar network settings` shows the same fee rates on both networks except rent |
| Account minimum balance | 1 XLM | 1 XLM | two base reserves of 0.5 XLM |
| **Total** | **about 155 to 190 XLM** | **about 100 XLM** | |

The bar: four weeks of readings, from a keeper reading every adapter at least every 10 minutes, in which each rule that fires is checked by hand against the pool's own state, and no rule reaches a full exit at the Conservative tier without a cause someone can name. The Pools page shows the live readings next to the entry screen by then.

#### 2. Audit

Scope: the vault, the shared math, the five adapters and the DeFindex strategy, about 3,450 lines of contract code not counting tests, blank lines or comments. If the first round has to be smaller, the Aquarius and Soroswap adapters can follow in a second. The code is frozen first. The auditor starts from [docs/SECURITY.md](docs/SECURITY.md): thirteen invariants, eleven tied to the test that checks them and two checked by reading the code, all written so a Soroban prover can take it as a rule, and a threat model in the STRIDE form that the audit programme asks for.

The route is an application to the Stellar Community Fund, whose [Soroban Audit Bank](https://stellar.org/grants-and-funding/soroban-audit-bank) pays for a funded project's first audit from one of its partner firms. The project pays 5% of the audit's cost up front, refunded if every critical, high and medium finding is fixed within 20 business days of the report, and further audits are covered at $10M and $100M deposited. The report goes in the repo.

#### 3. Capped deposits

One vault on Blend Fixed v2.1, Gami Labs earnUSDC and Sentora USDC at the Conservative tier, deployed from the audited code:

- **Limits:** $25,000 per adapter and an allowlist of the team's own accounts and named testers. A wallet pilot needs a new vault anyway, so these never need raising.
- **Keepers:** two, on different hosts, each reading every Reflector round, plus anyone who pokes for the bounty. Not GitHub's timer alone: on testnet, GitHub's 10-minute schedule had not started an hour after it was set up, and GitHub says scheduled jobs can run late or be dropped when it is busy, which is why the testnet keeper now starts its own next run. An alert fires when no read lands for two rounds, and every `exit` event is sent to the team.
- **Cost:** about 150 XLM for the Wasm uploads and contract instances, as priced for stage 1's full version, then about 0.6 XLM a day per vault for keeper calls on quiet pools (288 rounds at the 0.002 XLM a quiet poke cost on testnet), more on days a rule fires.
- **A runbook** for each kind of exit: who checks the receipt, what the team tells depositors, when a pool is reopened by hand and when the vault is replaced instead. It is rehearsed on testnet with the drill before any deposit.

The bar: eight weeks with no loss, every exit receipt explained, and a withdrawal at each venue's cap paid in full.

#### 4. Wallet pilot

One wallet puts Postern over its own DeFindex vaults, the guard-in-place path under [how a wallet adopts it](#how-a-wallet-adopts-it), as [docs/WALLET.md](docs/WALLET.md) walks through for a wallet like Meru. Users opt in one at a time, so the money behind Postern grows with them; any direct positions for new money are capped at each venue's room at the time (about $473K in Fixed v2.1 and $252K in earnUSDC at today's liquidity, more in Sentora while its balance stays idle), the wallet runs its own keeper beside Postern's two, and the wallet shows its users the last read time and the exit notices. The bar is the Audit Bank's follow-up review at $10M deposited.

#### 5. Open

Vaults without an allowlist, and more venues as they pass the entry screen: other Blend pools, and LP vaults on Aquarius and Soroswap once their adapters have had their own audit round.

## License

MIT. The vendored Blend Wasm in `vendor/blend` is MIT licensed by Blend (see `vendor/blend/LICENSE`).
