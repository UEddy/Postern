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
make test      # 79 tests
make testnet   # fresh deployment on testnet and a live exit
```

**Check it on chain (testnet):**

| What | Where |
|---|---|
| The Postern vault | [`CDHAIPPU...`](https://stellar.expert/explorer/testnet/contract/CDHAIPPUWWAW3P5KQD7VWFHWH5O7FPD5Z6PNQAYHI2TN3CP43YS5L2IY) |
| A full exit on a rising backstop queue, receipt #0 | [tx `5993e38a`](https://stellar.expert/explorer/testnet/tx/5993e38abca17828768021db6405bae1711f615f08b74e563c3e43da7429151d) |
| A full exit from a real Aquarius pool on a reserve drain | [tx `48a93b63`](https://stellar.expert/explorer/testnet/tx/48a93b63e20085da7bc1daa87e3d04ec877c477cad7c45aba7b60d9a14d60053) |
| A DeFindex vault holding Postern as a strategy, created by DeFindex's factory | [tx `c1e2354a`](https://stellar.expert/explorer/testnet/tx/c1e2354aa8feb9ac88b70160d7de965eda04a13d7d9fc64e87db7bfe1af3efa7) |

**See it on mainnet (read only):** [the Pools page](https://trypostern.vercel.app/pools.html) runs the entry screen on Blend-family, Aquarius, Soroswap, DeFindex and Upshift contracts from the browser.

**What is not real yet:** the demo oracle and test tokens, and the limits listed under [What is mocked or unfinished](#what-is-mocked-or-unfinished). Postern is unaudited and has no mainnet deployment.

## What it does

A depositor puts USDC (or LP shares, for an AMM instance) into a Postern vault. The vault supplies it through a fixed set of protocol adapters. Anyone can call `poke`:

1. Each adapter reads its protocol's public state and reports the rules that fire.
2. A rule must read true at two observations at least `hold_ledgers` apart. A single read never moves money, so a swap and swap back in one ledger cannot farm the bounty.
3. A confirmed slow rule (a backstop queue rising, high utilization, a draining pool) exits a share of the position per stage. A confirmed hard rule (a pool leaving Active, an oracle price jump, bad debt, a pause warning, a code upgrade) exits everything the protocol will release.
4. The exit is recorded as a receipt (rule, readings, ledger, share, tokens back) and the caller gets a capped bounty: a share of the position that left, paid in the same tokens that came back, so an LP vault pays one too.
5. Anyone can `reopen` once every rule has stayed false for `reopen_ledgers`. While a rule marked as shared risk is confirmed (a Blend backstop queue, since Blend backstops share one LP token), new deposits wait in the vault instead of going to another pool.

Before money goes in at all, an entry screen checks each pool. For Blend: the pool's oracle must enforce a maximum price age, every thin collateral asset that carries more than a small share of the pool's borrowable liquidity must be on the tier's allowlist of deep-market assets, and the pool must be Active. This is what keeps funds out of a YieldBlox-style pool, measured on real exposure rather than on supply caps (mainnet caps are set far above real liquidity).

Postern also ships as a DeFindex strategy (`contracts/defindex-strategy`), so a DeFindex vault can allocate to a guarded position the same way it allocates to any strategy.

There is no admin. Tier rules, the adapter set, position limits and the depositor allowlist are fixed per vault instance; a change means a new instance.

## Coverage

| Adapter | Covers | Exit call | Signals read on chain |
|---|---|---|---|
| Blend | Blend v2 and v2.1 pools, and forks with the same interface (Templar Precept, BLNT V3) | `submit` withdraw, capped by free liquidity | pool status, backstop `q4w_pct`, utilization, falling `b_rate` (bad debt), oracle price vs a rate limited reference, pool or oracle code change |
| Upshift | Upshift vaults, including Gami Labs earnUSDC and Stellar DeFi Hub Evergreen (same interface, two builds) | `redeem`, capped by the vault's idle balance | pause, admin change or pending admin, operator change, code change, share price drop, idle cover, deployed vs wallet-attributed AUM gap, loosened AUM limits |
| DeFindex | Single-asset DeFindex vaults | `withdraw(shares, min_out, from)` | value per share drop, paused strategy, manager or emergency manager change, code change, idle share |
| Aquarius | Standard and stable pools (LP providers) | pool `withdraw` with minimums from current reserves | swap or deposit kill switch, pool quote vs 1:1 for pegged pairs, reserve drain vs a stored reading, stable `A` change, code change |
| Soroswap | Pairs (LP providers) | LP to pair, then `withdraw(to)`, checked against reserves | reserve ratio vs a rate limited reference, reserve drain, code change |

Every adapter also reads an **issuer freeze**: the token contract's `authorized(holder)` for the pool or vault, the adapter and the Postern vault. A frozen balance is a full exit signal; an exit that the frozen asset blocks fails on its own and never blocks the rest of a `poke`.

Not reachable by any contract: classic Stellar AMM pools and SDEX offers, permissioned fund tokens (BENJI, Spiko, WisdomTree), Templar's NEAR markets, asynchronous vaults.

## Proof it runs

### On testnet (live exit)

`make testnet` deploys a fresh Blend v2 (from the vendored Blend Wasm) and a fresh Postern with three Blend adapters, runs a live exit, then runs the DeFindex flow below. The exit run recorded in [deployments/testnet.json](deployments/testnet.json) (114 transactions):

| What | ID or hash |
|---|---|
| Postern vault | [`CDHAIPPUWWAW3P5KQD7VWFHWH5O7FPD5Z6PNQAYHI2TN3CP43YS5L2IY`](https://stellar.expert/explorer/testnet/contract/CDHAIPPUWWAW3P5KQD7VWFHWH5O7FPD5Z6PNQAYHI2TN3CP43YS5L2IY) |
| Pool "Harbor": passed the screen, later exited | `CC3PKFSRTQTLJVQ6V6S6RQATY6UD5TERLCB2LL3VRXNZV3PUDTFDAW54` (adapter `CCL4L3P25SLIIGSPOCPTZUVQKOO5NV4UY2QYJI5NNNILW75OARXN24XS`) |
| Pool "Shallows": failed the screen (`oracle_no_max_age`, `thin_collateral`) | `CBU5RMWGDGGEITQPYMXYEXNT3QTQLFAUEIRBICFSLMGA4M3D3FZ6WAUW` (adapter `CCNN6BDB35R43WTMDLBCV3A45X4KGXQTE5BS2CR52EMPZDGPGFLW7H4E`) |
| Pool "Steady": passed the screen, stays open | `CDFETEHSPTLAXFP5WJLMISLHL2LTUUPIB6PC3P34IDSVW27T22XWERJR` (adapter `CBTJQ7NP6HCT27R2TIM36CP4MPPVNNPL5R6GAEJBUAB2AYMDMVXM3KQG`) |
| Deposit of 1,000 dUSDC (went only to the first screened pool) | [`2bf8ae4e...86136d9f5e`](https://stellar.expert/explorer/testnet/tx/2bf8ae4e7fe7d1061047794177e710143f35688d4090c77b68be5286136d9f5e) |
| First poke (backstop queue at 30% seen, hold starts, no exit) | [`a1eec42e...46c1671c95`](https://stellar.expert/explorer/testnet/tx/a1eec42e8ac172f4ee5e62cc7ed3e41cafa52d31c1f24a8b957c2046c1671c95) |
| Second poke: full exit on the backstop queue, receipt #0 | [`5993e38a...da7429151d`](https://stellar.expert/explorer/testnet/tx/5993e38abca17828768021db6405bae1711f615f08b74e563c3e43da7429151d) |
| Second deposit of 500 dUSDC (went to "Steady", skipping the exited pool) | [`c974a8fe...12afbcc53d`](https://stellar.expert/explorer/testnet/tx/c974a8feca430d8c5d8ad93a32ad3d53d7c7ab20b53a2544e4d63a12afbcc53d) |
| Demo faucet (1,000 dUSDC once per address) | `CCCS4VXC4RUDUNIHCZSZXLWF2CU5SQLKZXUU55UGKPS5FBCSAUR4SDNM` |

#### Aquarius, on Aquarius' real testnet pools

`npm run aquarius` (in `demo/testnet`) uses Aquarius' testnet router (`CBCFTQSPDBAIZ6R6PJQKSQWKNKWH2QIV3I4J72SHWBIK3ADRRAM5A6GD`, from Aquarius' docs) to create a dUSDC/XLM standard pool, paying Aquarius' 1 testnet AQUA pool fee. A whale and Alice provide liquidity, and Alice puts her LP shares into a Postern vault whose Aquarius adapter watches that pool. Recorded in [deployments/aquarius-testnet.json](deployments/aquarius-testnet.json):

| What | ID or hash |
|---|---|
| Aquarius pool (created by Aquarius' testnet router, so it runs Aquarius' testnet build) | `CD2LS53FUZBR3IUFIDCODORF4HONBFWQH4EXRKVTNGGAWIP5PRGW2J57` |
| Postern LP vault and Aquarius adapter | `CBHBUMS7FYVTT7IQACKBPN4R5P2B7ZTEUKXKP7QUX7QPONBZLY2VFBDE`, `CC4L5JX426GLIGLAFGTMDR74VI24E5PFXGD66X5EDU6VJGGOMLFQTPUV` |
| Alice deposits her LP shares into Postern | [`3eefa428...6ca760ee5b`](https://stellar.expert/explorer/testnet/tx/3eefa42824c950a3ee4225767b1813fcec121519908820ee0b3c7a6ca760ee5b) |
| The whale pulls its liquidity: reserves fall 89%, the drain rule fires | [`5dd9caf9...d08a77f2ed`](https://stellar.expert/explorer/testnet/tx/5dd9caf94932b2f734e50703baa1fb9069d361c42973c65f790f34d08a77f2ed) |
| Second poke: full exit, the adapter burns the LP shares at the pool for both tokens | [`48a93b63...9a14d60053`](https://stellar.expert/explorer/testnet/tx/48a93b63e20085da7bc1daa87e3d04ec877c477cad7c45aba7b60d9a14d60053) |
| Alice claims her dUSDC and XLM from the vault | [`ce7abf29...ef3c004c63`](https://stellar.expert/explorer/testnet/tx/ce7abf292b58248bba9062fb512d426fe9edbefc061fa25dbc9324ef3c004c63) |

#### Postern as a DeFindex strategy

`contracts/defindex-strategy` implements DeFindex's strategy interface (`DeFindexStrategyTrait`) on top of a Postern vault, so any DeFindex vault, and every wallet built on DeFindex, can hold a guarded position. A DeFindex keeper's `harvest` runs Postern's checks and receives any exit bounty. On testnet it was run against the vault above through **DeFindex's own testnet factory** (`CDSCWE4GLNBYYTES2OCYDFQA2LLY4RBIAX6ZI32VSUXD7GO6HRPO4A32`, from DeFindex's published testnet contract list):

| What | ID or hash |
|---|---|
| Postern strategy | `CAJWLPOX4QSIHBMSVFOGAIPP47P2S46NB55BYW4XBBR6NRQCITRJ45BP` |
| DeFindex vault, created by DeFindex's factory | `CB5AMXWUOLNSKJSP2XS2ZQJ5PDCODP3DMTJ5LTVJ6UV4OMPVBFYNMXWL` ([`c1e2354a...fe1af3efa7`](https://stellar.expert/explorer/testnet/tx/c1e2354aa8feb9ac88b70160d7de965eda04a13d7d9fc64e87db7bfe1af3efa7)) |
| A user deposits 1,000 dUSDC into the DeFindex vault | [`d1ad5f36...674010f044`](https://stellar.expert/explorer/testnet/tx/d1ad5f366ad126ca000b066168884a2b4edb9a2bef21f60070aa70674010f044) |
| The DeFindex manager invests 900 into the Postern strategy (into Blend, through Postern's screen) | [`4fe0d5b4...7d8baa8908`](https://stellar.expert/explorer/testnet/tx/4fe0d5b4c6e627335ffac7964cb90d150548dbfed977b43ffc56e07d8baa8908) |
| A keeper harvests: Postern checks its rules | [`ad2222e6...b775b1f17d`](https://stellar.expert/explorer/testnet/tx/ad2222e65322669cb224b0fbe8f5d60ad21f5ee8a3ffad2cf09df5b775b1f17d) |
| The user withdraws everything: 1,000 dUSDC back | [`1a8bbe8d...89dba093eb`](https://stellar.expert/explorer/testnet/tx/1a8bbe8dc965e7e76c9a24bd831a0120a014592a8815ed716c708e89dba093eb) |

The exit itself under a DeFindex vault (a backstop run while DeFindex's money sits in Blend through Postern, then a full DeFindex withdrawal from Postern's idle cash) is covered by a test on DeFindex's real mainnet vault Wasm.

The same deployment is what the widget below talks to. Its deposit and withdraw, and a keeper's `poke`, were run end to end from a headless browser with a burner key.

### On mainnet (read only): the Pools page

The Pools page (`pools.html`, served by `make web`) reads Stellar mainnet from the browser and shows, for every protocol Postern has an adapter for, what its Conservative tier would do: every Blend-family pool, every Aquarius pair that earns AQUA rewards, the Soroswap pairs and DeFindex vaults (from each factory's own list) that hold at least 1,000 USDC, 1,000 EURC or 10,000 XLM, and the two Upshift-code vaults whose addresses have a source. The rules are a port of the adapters' `screen()`, plus the issuer-freeze signal, which needs no stored state; `npm run parity` (in `web/`) checks the port against the deployed adapters on testnet, and both pools match. What it found at ledger 66,077,555 (2026-12-19):

- **Blend Fixed v2.1** passes, with one warning: its oracle has a single price source.
- **BLNT V3 Fixed** passes. **BLNT V3 YieldBlent** fails `thin_collateral`: AQUA, USDGLO, USTRY, CETES, PYUSD, USDT0 and SolvBTC together back more than 5% of what can be borrowed.
- **Blend v2 Fixed and YieldBlox** are on ice. **All five Templar Precept pools** fail `oracle_no_max_age` (their oracle exposes no `max_age`), and two also fail `thin_collateral`.
- **Aquarius:** 46 pools in 19 rewarded pairs; 28 are standard or stable pools the adapter can hold, and 26 of those pass. Two stable pools are empty, and one of those also has deposits switched off.
- **DeFindex** (ledger 66,078,711): 144 vaults in the factory, 18 hold the amounts above, and 8 of those pass. The other 10 each have a paused strategy (`strategy_paused`), among them the Beans USDC and EURC vaults and the Soroswap Earn vaults.
- **Soroswap:** 232 pairs in the factory, 5 hold the amounts above, and all 5 pass. The adapter's price and drain rules compare against a reading it stores, so the page cannot show them until an adapter holds a pair.
- **Upshift code:** Gami Labs earnUSDC and the DeFi Hub vault (named Sentora USDC on chain) both pass; earnUSDC carries the warning that part of its money sits in operator wallets.

The page loads the committed snapshot (`web/public/mainnet-snapshot.json`, refreshed with `npm run snapshot`) and replaces it with a live read.

### The widget

`web/widget.html` is the embeddable deposit widget: tier, where the money is, live signals with their hold progress, exit status, receipts, and a CSV statement export. `web/embed.html` shows it inside a wallet page with the one-line iframe to copy. It signs with Freighter (set to Testnet) or with a burner testnet key created in the browser tab; "Get 1,000 test dUSDC" funds the account with friendbot, adds the trustline and claims from the demo faucet.

### Locally (replay of the attacks)

`make demo` replays five scenarios on the real contract code in a local Soroban host. The first run compiles for two to three minutes; later runs take seconds:

1. **Poisoned oracle rounds (YieldBlox-style):** the screen keeps the guarded deposit out of the risky pool; an attacker posts a 1,000x price for a thin asset and drains it; a plain Blend supplier cannot withdraw; the guarded depositor gets everything back.
2. **Backstop run (Comet-style):** a staged exit at 15% queued, a full exit at 30%, and no move into another Blend pool, because Blend backstops share the same Comet LP token.
3. **Stable depeg in an Aquarius pool:** the exit does not revert, the receipt records the token mix, the bad leg is not sold, each depositor claims both legs.
4. **Upshift vault on Gami Labs' mainnet code:** a pending admin change triggers a full exit; one ledger later the vault is paused and a redeem would revert.
5. **Bounty farming and reopen:** a one-ledger price spike pays nothing; reopen is refused until the quiet period passes.

### Tests

79 tests: `make test`. CI runs them on every push, with `cargo fmt --check`, clippy with warnings as errors, `make demo` and the web build. Protocol code is real wherever it can be:

| Component | Tested against |
|---|---|
| Core vault (22 tests) | a scriptable mock adapter: deposits, withdrawals, pro-rata accounting, fee on yield and high water mark, inflation attack, donation, allowlist, position limits, hold rule, max gap reset, staged and full exits, bounty cap, shared-risk no-move, unreadable protocol, exit token claims, reopen, TTL archive and restore |
| Blend adapter (14) | the vendored Blend v2 Wasm (pool, backstop, emitter, Comet, factory); `vendor/blend/pool.wasm` has the same SHA-256 as mainnet Fixed v2.1's pool (`a41fc53d...4ec1350e`) |
| Upshift adapter (8 + 2) | a model, then Gami Labs' and Stellar DeFi Hub's real mainnet builds |
| DeFindex adapter (4) | DeFindex's real mainnet vault and Blend strategy Wasm, on the Blend v2 Wasm |
| Soroswap adapter (4) | Soroswap's real mainnet factory and pair Wasm |
| Aquarius adapter (7 + 1) | a model of the documented pool interface; then Aquarius' real mainnet pool, plane and share token Wasm through a reserve drain and a full exit |
| Shared math (3) | rounding, price deviation, overflow |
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
```

Environment variables, all optional, no secrets:

| Variable | Default | Used by |
|---|---|---|
| `MAINNET_RPC_URL` | `https://mainnet.sorobanrpc.com` | `make fetch` (read only) |
| `TESTNET_RPC_URL` | `https://soroban-testnet.stellar.org` | `make testnet`, `npm run parity` |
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

- Postern cannot beat an attack that happens inside one ledger; it protects against what unfolds over several.
- Exits are capped by what the protocol will release now (Blend free liquidity, Upshift idle balance).
- Upshift: `redeem` reverts once a vault is paused, so the adapter leaves on the earliest warning it can see (an admin or operator change); balances the operator reports for wallet subaccounts cannot be checked on chain.
- DeFindex: `withdraw` reverts if a strategy cannot unwind.
- A slow price drag inside the reference band is followed by the reference and does not fire; the price rule targets jumps.
- On mainnet today, two Blend-family pools pass the Conservative screen (Blend Fixed v2.1 and BLNT V3 Fixed); the entry screen refuses the others.
- If an adapter cannot read its protocol, there is no fair share price, so deposits and `withdraw` stop. `withdraw_now` lets a depositor leave anyway with their share of the idle cash and every readable position; their share of the unreadable one stays with the other holders, and no fee is charged on it.
- After a shared-risk exit, new deposits wait in the vault until that pool reopens, and exited money earns nothing in the meantime.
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
