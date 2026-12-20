# Postern

**They guard a pool. Postern guards your money across every pool.**

Postern is an exit layer for Stellar DeFi. It holds a wallet's or treasury's position in Blend, Upshift, DeFindex, Aquarius or Soroswap, reads each protocol's own on-chain danger signals, and leaves before the damage reaches its depositors: in stages for slow warnings, in full for hard ones. Every exit leaves a receipt on chain. Pool-side guards, such as Sluice and Setpam in this hackathon, protect one pool from the inside, and only a pool that chooses to install them. Postern works from the depositor's side, in any pool, including ones that will never add a guard.

**A risk map of Stellar right now.** The [Pools page](https://trypostern.vercel.app/pools.html) runs Postern's entry screen on live mainnet data. At ledger 66,094,726 (20 Dec 2026): 10 of the 18 DeFindex vaults that hold real money have a paused strategy; every Precept-build pool fails the oracle check (its oracle sets no maximum price age); YieldBlox is on ice; and only one Blend-family pool, Fixed v2.1, passes, with a warning that its backstop is 0.9% of what it has lent out.

**Other teams' contracts working with it, on testnet.** A DeFindex vault created by DeFindex's own factory invested through Postern's strategy, and a harvest call, the one DeFindex keepers make, set off a full exit from Blend while that money sat in the pool. A real Aquarius pool, created by Aquarius' own router, lost 89% of its reserves when a large provider withdrew, and Postern exited it and paid the keeper in both tokens.

**Breadth, not one story.** Five protocols, more than 20 on-chain rules, staged and full exits, a held bounty that pays nobody for a spike, and six replayed scenarios, of which the YieldBlox oracle attack is one.

**Bank runs:** Postern sizes each Blend position to a share of the pool's free liquidity and leaves while the whole position still fits, so in a supplier run it gets out while the whole position still fits; in demo scene 6 a plain supplier who waits is then refused. `drain` waits out a short hold first, so a plain supplier watching just as closely could still leave first, and a race inside one ledger is a coin flip. **Fast attacks:** new money is spread across pools with a cap per pool, and code, oracle, admin and freeze signals and a 50% price jump exit on the first read; an attack inside one transaction is still out of reach ([details](#bank-runs-and-fast-attacks)).

**Who gets it through DeFindex:** a wallet built on DeFindex can offer guarded deposits by creating a DeFindex vault with Postern's strategy, through DeFindex's factory. DeFindex fixes a vault's strategies when the vault is created (its mainnet vault code has no call to add one), so this means a new DeFindex vault, plus a Postern vault, its adapters and a keeper. Meru, a USDC wallet with Blend integrated, is the kind of wallet it is for.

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
make demo      # six scenarios replayed on the real contract code in a local Soroban host
make test      # 109 tests
make testnet   # fresh deployment on testnet and a live exit
```

**Check it on chain (testnet):**

| What | Where |
|---|---|
| The Postern vault | [`CBK6LFDP...`](https://stellar.expert/explorer/testnet/contract/CBK6LFDPOZGMJASLAULHEY7LFLDNFN45YVE6E3L2GDAKBDWBILJI2GJE) |
| A full exit on a rising backstop queue, set off by a harvest call (the one DeFindex keepers make) while DeFindex money sat in the pool, receipt #0 | [tx `8bd7c974`](https://stellar.expert/explorer/testnet/tx/8bd7c974a5132aca09c84b633046f7e57cf9877cc999f87fed14ddab14ac8efd) |
| The held bounty paid once the rule had lasted another hold period | [tx `a959f02d`](https://stellar.expert/explorer/testnet/tx/a959f02d84fa803dd025584cc877008cbdacbb4977f6c372c86cb3ed44bfbf35) |
| The same pool reopened after the queue was cancelled and stayed quiet | [tx `b5e3fc73`](https://stellar.expert/explorer/testnet/tx/b5e3fc73d63f8b96c8d932dc9ab2f20c8cfff3654e90ddeb89f4642b49d2a027) |
| A full exit from a real Aquarius pool on a reserve drain; the keeper's bounty paid in both tokens a hold period later | [tx `5bd46242`](https://stellar.expert/explorer/testnet/tx/5bd462429429a5dd0102e758c02335b9f18c19bde1c599ab206221bbbde30d53), [tx `01f2b667`](https://stellar.expert/explorer/testnet/tx/01f2b66744eaa41b97f0deb03318b154df465e1dab1f290e40e0959ccd9962e7) |
| A DeFindex vault holding Postern as a strategy, created by DeFindex's factory | [tx `181931d5`](https://stellar.expert/explorer/testnet/tx/181931d5f33249e44f3de2c0fdf34cb6a14cf3b0a3e25514d7156d8b8c48c544) |
| Upshift's real vault code (Gami Labs' mainnet build, deployed on testnet): a pending admin change exits on the first poke; the bounty is paid a hold period later | [tx `56e16903`](https://stellar.expert/explorer/testnet/tx/56e16903aabadaa52c3784805437db5707eccdaf686ff502e3f06ac362ac873f), [tx `c1d06254`](https://stellar.expert/explorer/testnet/tx/c1d062547b719fae2f76e5ded513eae2cb9ff4b4cdccb6530e5979ab9012e55a) |

**See it on mainnet (read only):** [the Pools page](https://trypostern.vercel.app/pools.html) runs the entry screen on Blend-family, Aquarius, Soroswap, DeFindex and Upshift contracts from the browser. `npm run backtest` (in `web/`) replays the Blend rules on Fixed v2.1's last seven days of mainnet history: no exit at any size ([details](#on-mainnet-history-a-backtest-of-blend-fixed-v21)).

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
| Postern vault | [`CBK6LFDPOZGMJASLAULHEY7LFLDNFN45YVE6E3L2GDAKBDWBILJI2GJE`](https://stellar.expert/explorer/testnet/contract/CBK6LFDPOZGMJASLAULHEY7LFLDNFN45YVE6E3L2GDAKBDWBILJI2GJE) |
| Pool "Harbor": passed the screen, exited, reopened | `CB3K3KPLIUIYUAE46XPGBXVRQ7DNJETXTCUOL222AX4PHN3Z2SZ5ALIV` (adapter `CBRUYV6PEOTBJX5ZTZ2K3DW6TAXCLAECTUPLKJMD4B335LGXQICHLC3D`) |
| Pool "Shallows": failed the screen (`oracle_no_max_age`, `thin_collateral`) | `CCD3WMOEJNT3CEZH76YLFICDYHRK3PNQO4K7MEODR5X4SNKUYR5RGENC` (adapter `CCW6YL6SSFGMTFF3HDOOGAMV3LAD7AJZEN3VTQTC7HY7RHMJDRGRMMAH`) |
| Pool "Steady": passed the screen | `CA6NREWHY2P5ABOS7KA5GHIKZWT4GMLPXJIEQE6RC57QDBFVKOWBZYVX` (adapter `CBUJ6IRYVT2XRURHQXOIYM6JQSTHDBGRKIATO7OOYPQDLHVQKN4CN6XV`) |
| Alice deposits 1,000 dUSDC; it is spread over the two screened pools, none goes to Shallows | [`86a64bea...72a72b1719`](https://stellar.expert/explorer/testnet/tx/86a64beac5ce2a18001f6023e318861ad5bb75c11218c45c45308572a72b1719) |
| A DeFindex vault invests 900 dUSDC through the Postern strategy, spread the same way (950 in each screened pool) | [`22834582...dcdc7ded7c`](https://stellar.expert/explorer/testnet/tx/228345829d3363864c03d6eef540e9349cb209125ae3a93224816cdcdc7ded7c) |
| Backstop depositors queue 30% of Harbor's backstop | [`17f75661...ea21d27e9c`](https://stellar.expert/explorer/testnet/tx/17f75661c031b667992d253a2174598879f2b0ce19836fd8e8cc5fea21d27e9c) |
| First poke (the queue rule is seen, the hold starts, no exit) | [`ecb20ddd...5b8ee90ab8`](https://stellar.expert/explorer/testnet/tx/ecb20dddb38b06067e5585bef153fbcb6e6432000c9419ba71062c5b8ee90ab8) |
| A harvest call on the strategy, the one DeFindex keepers make, pokes Postern: full exit of 950 dUSDC from Harbor, receipt #0, bounty 0.95 held | [`8bd7c974...ab14ac8efd`](https://stellar.expert/explorer/testnet/tx/8bd7c974a5132aca09c84b633046f7e57cf9877cc999f87fed14ddab14ac8efd) |
| A second deposit of 500 dUSDC waits in the vault: the queue is a shared-risk rule | [`ce4768d7...dc1250fdc6`](https://stellar.expert/explorer/testnet/tx/ce4768d722a50940eb76b20d2d75198e9e9ab2bb6d64f45f898360dc1250fdc6) |
| The DeFindex user withdraws everything, partly from Postern's idle cash: 999.55 dUSDC | [`0dbb2d59...59f52ffdeb`](https://stellar.expert/explorer/testnet/tx/0dbb2d59082e06946a0e1df21b6ad5098d452a863bf40852816f4e59f52ffdeb) |
| The queue still stands a hold period later: the next harvest settles the held bounty, and Postern pays it straight to the harvester who made the exit (`bounty` event: caller is the harvester's account, `paid: true`) | [`a959f02d...ed44bfbf35`](https://stellar.expert/explorer/testnet/tx/a959f02d84fa803dd025584cc877008cbdacbb4977f6c372c86cb3ed44bfbf35) |
| The backstop cancels its queue | [`26fb00f2...faa1502a54`](https://stellar.expert/explorer/testnet/tx/26fb00f230746806035c98e1abb910b6b3c8bca49aa9165fc52135faa1502a54) |
| After 100 quiet ledgers anyone reopens Harbor and the idle money goes back to work | [`b5e3fc73...2b49d2a027`](https://stellar.expert/explorer/testnet/tx/b5e3fc73d63f8b96c8d932dc9ab2f20c8cfff3654e90ddeb89f4642b49d2a027) |
| Demo faucet (1,000 dUSDC once per address) | `CDR4M2IQX3M4PSCOU54ZTUZ4OXBDUYTE7ZSJAYDYQETBMVHNBLB4LZSJ` |

#### Aquarius, on Aquarius' real testnet pools

`npm run aquarius` (in `demo/testnet`) uses Aquarius' testnet router (`CBCFTQSPDBAIZ6R6PJQKSQWKNKWH2QIV3I4J72SHWBIK3ADRRAM5A6GD`, from Aquarius' docs) to create a dUSDC/XLM standard pool, paying Aquarius' 1 testnet AQUA pool fee. A whale and Alice provide liquidity, and Alice puts her LP shares into a Postern vault whose Aquarius adapter watches that pool. Recorded in [deployments/aquarius-testnet.json](deployments/aquarius-testnet.json):

| What | ID or hash |
|---|---|
| Aquarius pool (created by Aquarius' testnet router, so it runs Aquarius' testnet build) | `CAXUVJ7EKTHYXQTP63F6I5LOBJAXWCG5BCWUYQIIHHPYPKVTP4ZIJWFD` |
| Postern LP vault and Aquarius adapter | `CC6PV4YKU3JU2XQ3Y6VWABCKGIHALC5CYZCY7ALZ3CL46MTQ4V4HNQ4A`, `CDOARL2JXPZAEKKN5RQF2PEOLRWD3UQNIX4EDWYZKQTY66I66HHCTNBZ` |
| Alice deposits her LP shares into Postern | [`7743503c...032588de0f`](https://stellar.expert/explorer/testnet/tx/7743503c0538fba0cd1f6d05c338c401f63a7bd5e5a7b68a2b8f79032588de0f) |
| The whale pulls its liquidity: reserves fall 89%, the drain rule fires | [`8bb9ca06...159bd51d2b`](https://stellar.expert/explorer/testnet/tx/8bb9ca0695d9755c884b65669fdc76e939b386337a4a132206d87b159bd51d2b) |
| Second poke: full exit, the adapter burns the LP shares at the pool for both tokens; the keeper's 10 bps bounty is held | [`5bd46242...bbbde30d53`](https://stellar.expert/explorer/testnet/tx/5bd462429429a5dd0102e758c02335b9f18c19bde1c599ab206221bbbde30d53) |
| The drain still stands a hold period later: the next poke pays the keeper in both tokens | [`01f2b667...9ccd9962e7`](https://stellar.expert/explorer/testnet/tx/01f2b66744eaa41b97f0deb03318b154df465e1dab1f290e40e0959ccd9962e7) |
| Alice claims her dUSDC and XLM from the vault | [`62ea45d3...bb4aa6935f`](https://stellar.expert/explorer/testnet/tx/62ea45d38e5dad661ab284e46f0d3d13602acc0a6e3039994ca313bb4aa6935f) |

#### Postern as a DeFindex strategy

`contracts/defindex-strategy` implements DeFindex's strategy interface (`DeFindexStrategyTrait`) on top of a Postern vault, so a DeFindex vault created with it, and the wallet built on that vault, can hold a guarded position. A `harvest` call on the strategy, the call DeFindex keepers make, runs Postern's checks; the bounty for an exit it makes is held for that harvester and paid to them directly once the danger has lasted, so the strategy never holds it. Deposits through DeFindex go out on the keeper's last recent reading of the rules (`deposit_light`), because a DeFindex transaction has no budget left to read them all again; without one they wait in Postern for the keeper. `harvest` is open to anyone, so in the testnet run a demo key made it; that key holds no role on the DeFindex vault. In the run above it went through **DeFindex's own testnet factory** (`CDSCWE4GLNBYYTES2OCYDFQA2LLY4RBIAX6ZI32VSUXD7GO6HRPO4A32`, from DeFindex's published testnet contract list), and a harvest call on the strategy is the call that made the exit:

| What | ID or hash |
|---|---|
| Postern strategy | `CCJPLEGL5QOSPIRDNGZV5GSAQWREREDPF52YOFG7R3F74WL6DM2BCDM2` |
| DeFindex vault, created by DeFindex's factory | `CDVXTJLCQZYO5U37QP62MKRXPUAOOP3L6XXWOIAQJ7JY6EPEGC3HFK2D` ([`181931d5...8b8c48c544`](https://stellar.expert/explorer/testnet/tx/181931d5f33249e44f3de2c0fdf34cb6a14cf3b0a3e25514d7156d8b8c48c544)) |
| A user deposits 1,000 dUSDC into the DeFindex vault | [`960f96e9...5e70f87c72`](https://stellar.expert/explorer/testnet/tx/960f96e9af224a55cdbba89593d06a4b21aa347cc25b65a4856ab15e70f87c72) |
| The DeFindex manager invests 900 into the Postern strategy (into Blend, through Postern's screen) | [`22834582...dcdc7ded7c`](https://stellar.expert/explorer/testnet/tx/228345829d3363864c03d6eef540e9349cb209125ae3a93224816cdcdc7ded7c) |
| A harvest call on the strategy during the backstop run: Postern exits the pool | [`8bd7c974...ab14ac8efd`](https://stellar.expert/explorer/testnet/tx/8bd7c974a5132aca09c84b633046f7e57cf9877cc999f87fed14ddab14ac8efd) |
| The user withdraws everything from the DeFindex vault | [`0dbb2d59...59f52ffdeb`](https://stellar.expert/explorer/testnet/tx/0dbb2d59082e06946a0e1df21b6ad5098d452a863bf40852816f4e59f52ffdeb) |
| `npm run create-vault`, the one command a wallet runs: a new DeFindex vault holding Postern as its strategy, for the Postern vault's asset, through DeFindex's factory | `CCYXMCSN5YWB4KXS6SPDD6DLHK57K43CM7O6PGW2O72V6DRVD5JSB5ZH` ([`290af47d...8173974c`](https://stellar.expert/explorer/testnet/tx/290af47d2c4c59ea89f52cdc8a8a1468a3ea72609d66c4e91a2fd1588173974c)) |

The same deployment is what the widget below talks to. Its deposit, withdraw and receipts were run end to end from a headless browser with a burner key. `npm run keeper` (in `demo/testnet`) is a long-running keeper for the testnet vaults: it pokes while a rule fires, reopens a pool once it has been quiet long enough, and calls `update` hourly.

### On mainnet (read only): the Pools page

The Pools page (`pools.html`, served by `make web`) reads Stellar mainnet from the browser and shows, for every protocol Postern has an adapter for, what its Conservative tier would do: every Blend-family pool, every Aquarius pair that earns AQUA rewards, the Soroswap pairs and DeFindex vaults (from each factory's own list) that hold at least 1,000 USDC, 1,000 EURC or 10,000 XLM, and the two Upshift-code vaults whose addresses have a source. The rules are a port of the adapters' `screen()`, plus the issuer-freeze signal, which needs no stored state; `npm run parity` (in `web/`) checks the ports against deployed adapters on testnet: three Blend pools, the drained Aquarius pool and a live XLM/AQUA Aquarius pool, a Soroswap pair, the DeFindex vault and an Upshift vault running Upshift's mainnet code (see below), and all eight match. What it found at ledger 66,094,726 (2026-12-20), with the Conservative tier as built:

- **Blend Fixed v2.1** passes, with two warnings: its oracle has a single price source, and its backstop (about $107,400) is 0.9% of what it has lent out ($11.9M), under the 5% line (`backstop_thin`, a warning, not a refusal). It is the one Blend-family pool that passes.
- **BLNT V3 Fixed** fails only `code_not_pinned`: it runs its own build, not the pinned Blend one, and both BLNT V3 pools carry the `pool_clawback` warning (their code has `clawback` and `force_withdrawal` calls). **BLNT V3 YieldBlent** also fails `thin_collateral`: AQUA, USDGLO, USTRY, CETES, PYUSD, USDT0 and SolvBTC together back more than 5% of what can be borrowed.
- **Blend v2 Fixed and YieldBlox** are on ice (`not_active`). **Orbit**'s pool (status 4, frozen by its admin) fails `not_active` and `oracle_no_max_age`. **All five Precept-build pools** (three named Precept, two named Gami Labs Pool) fail `oracle_no_max_age` (their oracle exposes no `max_age`) and `code_not_pinned`; two also fail `thin_collateral`.
- **Aquarius:** 46 pools in 19 rewarded pairs; 28 are standard or stable pools the adapter can hold, and 26 of those pass at that ledger (the counts move as pools fill and empty). Two stable pools are empty, and one of those also has deposits switched off.
- **DeFindex:** 144 vaults in the factory, 18 hold the amounts above, and 8 of those pass. The other 10 each have a paused strategy (`strategy_paused`), among them the Beans USDC and EURC vaults and the Soroswap Earn vaults.
- **Soroswap:** 233 pairs in the factory, 5 hold the amounts above, and all 5 pass. The adapter's price and drain rules compare against a reading it stores, so the page cannot show them until an adapter holds a pair.
- **Upshift code:** Gami Labs earnUSDC and the DeFi Hub vault (named Sentora USDC on chain) both pass, with the warning that their admin can replace their code; earnUSDC also carries the warning that part of its money sits in operator wallets.

The page loads the committed snapshot (`web/public/mainnet-snapshot.json`, refreshed with `npm run snapshot`) and replaces it with a live read.

### On mainnet history: a backtest of Blend Fixed v2.1

`npm run backtest` (in `web/`, read only) replays the Blend adapter's liquidity and backstop rules (`util`, `over_max_util`, `drain`, `cover`, `q4w`, `status`) on Blend Fixed v2.1's USDC reserve over the history the mainnet RPC keeps, with the Conservative tier's hold, stage and reopen logic and a keeper every 6 ledgers. It reads each reserve and the backstop now, pages through every event the pool and its backstop emitted in the window (617 USDC reserve events, 4 backstop events), and walks back from now, undoing each event's b-token, d-token and backstop share change. The result is in `web/public/backtest-fixed-v2-1.json`. For ledgers 65,973,094 to 66,094,052 (2026-12-13 to 2026-12-20):

| Position | Exits | Closest reading to a rule |
|---|---|---|
| 1,000 USDC | 0 | utilization 86.80% (rule at 90%) |
| 10,000 USDC | 0 | the same |
| 100,000 USDC | 0 | cover 5.4% of free liquidity (rule at 35%) |
| 361,541 USDC (the most Postern puts in: 20% of free liquidity) | 0 | cover 19.5% (rule at 35%) |

Over the week, utilization stayed between 86.41% and 86.80%, free liquidity between $1.80M and $1.86M, and the backstop queue at 0.02%: no false exit at any size. Not replayed: the `price` and `oracle` rules, which need oracle history the RPC does not keep, and interest moving `b_rate` and `d_rate` (held at today's values; well under 1% in a week).

### On testnet: Upshift's real vault code

Upshift has no testnet deployment, so `npm run upshift` (in `demo/testnet`) deploys the Wasm that runs Gami Labs' earnUSDC vault on mainnet (`vendor/mainnet/upshift_gami.wasm`, Wasm `4b3d9f6b`, the same hash on testnet) with dUSDC as its asset, and puts a Postern vault with the Upshift adapter on it (recorded in `deployments/upshift-testnet.json`):

| Step | Transaction |
|---|---|
| Alice deposits 500 dUSDC; Postern puts it into the Upshift vault | [`6eecd2b6...1b08c545`](https://stellar.expert/explorer/testnet/tx/6eecd2b612e80f78b51abf8e4f134bd26971fa94be58374e6a2d8a1e1b08c545) |
| The Upshift admin proposes a new admin | [`7f38f9f6...aa1e4a64`](https://stellar.expert/explorer/testnet/tx/7f38f9f64b1f43c49ca81718f9446d31af35fd415136f595c3170611aa1e4a64) |
| `admin` is a firm rule: the keeper's first poke exits all 500, bounty 0.5 held | [`56e16903...62ac873f`](https://stellar.expert/explorer/testnet/tx/56e16903aabadaa52c3784805437db5707eccdaf686ff502e3f06ac362ac873f) |
| The proposal still stands a hold period later: the next poke pays the keeper 0.5 dUSDC | [`c1d06254...9012e55a`](https://stellar.expert/explorer/testnet/tx/c1d062547b719fae2f76e5ded513eae2cb9ff4b4cdccb6530e5979ab9012e55a) |
| Alice withdraws 499.4999 dUSDC | [`d7552c99...55786889`](https://stellar.expert/explorer/testnet/tx/d7552c990e12841b08463fbc6e7e98f2549dfd4773ff0452cc51885355786889) |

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

109 tests: `make test`. The CI workflow (`.github/workflows/ci.yml`) is set to run them on every push, with `cargo fmt --check`, clippy with warnings as errors, `make demo` and the web build. Protocol code is real wherever it can be:

| Component | Tested against |
|---|---|
| Core vault (37 tests) | a scriptable mock adapter: deposits that read each pool's rules in the same call, light deposits that go out only on a recent quiet poke, `deploy_idle`, `poke_for` paying the named account, 12 random sequences of deposits, withdrawals, yield, exits and reopens checking that what holders can claim never exceeds what the vault holds (this found and fixed `value_of` overstating by the fee not yet charged), withdrawals, pro-rata accounting, fee on yield and high water mark, inflation attack, donation, allowlist, even spread, position limits, share-of-value cap, an adapter's own room, hold rule, first-read exits for firm rules, max gap reset, staged and full exits, bounty cap and bounty legs in every returned token, a bounty leg the caller cannot take, shared-risk no-move and deposit hold, unreadable protocol and `withdraw_now`, exit token claims, reopen, TTL archive and restore |
| Blend adapter (23) | the vendored Blend v2 Wasm, including a BLNT V3 shaped backstop, deposits sized to free liquidity, `cover`, `drain` against other suppliers only, utilization above `max_util`, bad debt parked on the backstop after a real liquidation, a sharp price jump on the first poke, the backstop screen and pinned code (pool, backstop, emitter, Comet, factory); `vendor/blend/pool.wasm` has the same SHA-256 as mainnet Fixed v2.1's pool (`a41fc53d...4ec1350e`) |
| Upshift adapter (9 + 2) | a model (including the upgradeable screen), then Gami Labs' and Stellar DeFi Hub's real mainnet builds |
| DeFindex adapter (4) | DeFindex's real mainnet vault and Blend strategy Wasm, on the Blend v2 Wasm |
| Soroswap adapter (5) | Soroswap's real mainnet factory and pair Wasm, including an update right after a drain |
| Aquarius adapter (8 + 1) | a model of the documented pool interface, including an update right after a drain; then Aquarius' real mainnet pool, plane and share token Wasm through a reserve drain and a full exit |
| Shared math (4) | rounding, price deviation, overflow, slow-falling readings |
| Demo oracle and faucet (5) | staleness, `restamp`, one claim per address |
| DeFindex strategy (10 + 1) | Postern on the Blend v2 Wasm: deposits, per-depositor balances, partial and full withdrawals, harvest-triggered exit and bounty paid to the harvester who made the exit, deposits waiting without a recent reading, payouts while exited; then DeFindex's real mainnet vault Wasm investing through it and withdrawing after an exit |

The protocols' mainnet Wasm is fetched from mainnet by `scripts/fetch-mainnet-wasm.sh` into `vendor/mainnet/` (not committed) and checked against [vendor/mainnet.lock](vendor/mainnet.lock).

## How to run

Requirements: Rust (the pinned toolchain in `rust-toolchain.toml` installs itself through rustup), stellar-cli 30.1.0 (`make cli` installs it on Linux x86_64; on macOS `brew install stellar-cli`), and Node 22.12 or newer for the testnet demo and the web pages.

```bash
make demo      # fetch protocol Wasm from mainnet, then replay the six scenarios locally
make test      # every test
make testnet   # build, deploy a fresh Blend v2 and Postern to testnet, run a live exit
make web       # build the landing page, the Pools page and the widget, serve them at http://localhost:4173
cd demo/testnet && npm run keeper   # a keeper for the testnet vaults: poke, deploy_idle, reopen, update
cd demo/testnet && npm run upshift  # Postern on Upshift's mainnet vault code, deployed on testnet
cd demo/testnet && npm run create-vault   # a new DeFindex vault holding Postern as its strategy, through DeFindex's factory
cd web && npm run backtest           # replay the Blend rules on Fixed v2.1's last seven days of mainnet history (read only)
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
- **The Pools page** cannot show readings that need an adapter's stored state (a falling `b_rate`, a price jump against the stored reference, a swapped oracle) until an adapter holds the pool. The Orbit pool is listed from the app link on Orbit's site (pool `CAE7QVOM...`, whose own storage names it Orbit); other Orbit pools, if any, have no source.
- **BLNT V3** adds `clawback(asset, from, amount)` and `force_withdrawal(user, asset)` calls (read from the mainnet pools' own Wasm, `0e4f8f45`). They leave no state a contract can read before they run, so no rule can see one coming; instead the Blend adapter's screen warns `pool_clawback` on any pool running that build, and the Pools page shows the warning.
- **Aquarius** unit tests run on a model of its documented interface. One more test runs Aquarius' real mainnet pool, plane and share token Wasm; two setup contracts the pool reads are stand-ins (its emergency-mode config, which reports off, and its reward boost feed, which reports zero). The testnet pool above was created by Aquarius' own testnet router, so it runs Aquarius' testnet build; that build's code hash is not the mainnet pool's, which is why the real-Wasm test uses the mainnet build. The adapter was then run end to end on that testnet pool. In that run a keeper's first poke after the drain failed once on chain with a stale simulation footprint and succeeded when prepared again; the testnet scripts now prepare once more on such a failure.

## Honest limits

- Postern cannot beat an attack that happens inside one transaction; it limits how much one pool can lose beforehand and protects against what unfolds over several ledgers. A race inside one ledger is a coin flip, because Stellar shuffles the order of transactions there.
- Exits are capped by what the protocol will release now (Blend free liquidity, Upshift idle balance).
- Upshift: `redeem` reverts once a vault is paused, so the adapter leaves on the earliest warning it can see (an admin or operator change); balances the operator reports for wallet subaccounts cannot be checked on chain.
- DeFindex: `withdraw` reverts if a strategy cannot unwind.
- A slow price drag inside the reference band is followed by the reference and does not fire; the price rule targets jumps.
- On mainnet at ledger 66,094,726, one Blend-family pool passes the Conservative screen (Blend Fixed v2.1, with warnings); the entry screen refuses the others. So a Blend-only wallet would sit in one pool today, and spreading across pools needs other protocols.
- If an adapter cannot read its protocol, there is no fair share price, so deposits and `withdraw` stop. `withdraw_now` lets a depositor leave anyway with their share of the idle cash and every readable position; their share of the unreadable one stays with the other holders, and no fee is charged on it.
- After a shared-risk exit, new deposits wait in the vault until that pool reopens, and exited money earns nothing in the meantime.
- A signal someone can switch on and off cheaply (a backstop queue that is later cancelled, liquidity pulled and added back) can force an exit. That costs depositors the yield of the idle time until a keeper reopens the pool; the held bounty means it pays the person forcing it nothing.
- The backtest covers one pool (Blend Fixed v2.1, the one that passes the screen) over the seven days the mainnet RPC keeps, and only the rules that need no oracle history. A week with no exit is not proof that the run rules (`drain`, `cover`, `over_max_util`) never fire on an ordinary day; each such exit would cost the yield of the idle time until reopen. Older history (the YieldBlox attack in February, the DeFindex pauses) needs a history archive, which this build did not read.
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

### Plans for mainnet: a watch-only Postern

This is a plan, not done: nothing of Postern is deployed on mainnet. The first step would hold no deposits. It would put Postern's adapters on real pools and keep a keeper reading them, so the Pools page can show live rule readings and hold counters next to the screen it shows now.

- **Full version:** a vault with no deposits, plus adapters on Blend Fixed v2.1, three DeFindex vaults and one Upshift vault, with a keeper calling `update` hourly and `poke` every 10 minutes. This would also put the Upshift adapter on a mainnet vault; its testnet run is on Upshift's own code deployed on testnet.
- **Lean version:** the three adapter types only. The keeper calls `update` hourly, and the Pools page reads each adapter's `read_signals` by simulation, which costs nothing.

What it would cost, from mainnet on 2026-12-20 (nothing was sent):

| Item | Full | Lean | Source |
|---|---|---|---|
| Wasm uploads | 134.1 XLM (vault 47.7, Blend adapter 40.7, DeFindex adapter 24.0, Upshift adapter 21.7) | 86.4 XLM | each upload simulated on the mainnet RPC; mainnet keeps new contract data for at least 120 days (`min_persistent_ttl` 2,073,600 ledgers in the network's settings) and charges that rent up front |
| Contract instances | about 17 XLM (six) | about 10 XLM | instance sizes of 1.1 to 1.6 KB from the testnet deployment, at about 1.4 XLM per KB for 120 days, the rate the upload simulations show |
| Keeper calls through Dec 29 | 3 to 35 XLM | about 3 XLM | a testnet poke paid 0.002 XLM on a quiet pool and 0.026 XLM with a rule firing; `stellar network settings` shows the same fee rates on both networks except rent |
| Account minimum balance | 1 XLM | 1 XLM | two base reserves of 0.5 XLM |
| **Total** | **about 155 to 190 XLM** | **about 100 XLM** | |

## License

MIT. The vendored Blend Wasm in `vendor/blend` is MIT licensed by Blend (see `vendor/blend/LICENSE`).
