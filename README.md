# Postern

**An exit layer for Stellar DeFi.** Postern holds a wallet's or treasury's position in Blend, Upshift, DeFindex, Aquarius or Soroswap, reads each protocol's own on-chain danger signals, and leaves before the damage reaches its depositors: in stages for slow warnings, in full for hard ones. Every exit leaves a receipt on chain.

Site: [trypostern.vercel.app](https://trypostern.vercel.app). Built for Stellar Hacks: Full Orbit. The plan it was built from is in [docs/SPEC.md](docs/SPEC.md).

## Who it is for

Wallets and treasury apps that park their users' USDC in Stellar DeFi and cannot watch every pool around the clock: for example Meru, a non-custodial USDC wallet for small businesses and remote workers in Latin America that has Blend integrated (SDF case study), and wallets that build on DeFindex vaults. A second group is liquidity providers in Aquarius and Soroswap pools. No partner has agreed to use Postern; these are the integration paths it is built for.

## What it does

A depositor puts USDC (or LP shares, for an AMM instance) into a Postern vault. The vault supplies it through a fixed set of protocol adapters. Anyone can call `poke`:

1. Each adapter reads its protocol's public state and reports the rules that fire.
2. A rule must read true at two observations at least `hold_ledgers` apart. A single read never moves money, so a swap and swap back in one ledger cannot farm the bounty.
3. A confirmed slow rule (a backstop queue rising, high utilization, a draining pool) exits a share of the position per stage. A confirmed hard rule (a pool leaving Active, an oracle price jump, bad debt, a pause warning, a code upgrade) exits everything the protocol will release.
4. The exit is recorded as a receipt (rule, readings, ledger, share, tokens back) and the caller gets a capped bounty.
5. Anyone can `reopen` once every rule has stayed false for `reopen_ledgers`.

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

`make testnet` deploys a fresh Blend v2 (from the vendored Blend Wasm) and a fresh Postern with three Blend adapters, runs a live exit, then runs the DeFindex flow below. The exit run recorded in [deployments/testnet.json](deployments/testnet.json) (100 transactions):

| What | ID or hash |
|---|---|
| Postern vault | [`CCH5LFTDNJ2KLK5N7ITUQMAJDZF6CII36YCZA6MXPIJTOI6ODUDOFIXA`](https://stellar.expert/explorer/testnet/contract/CCH5LFTDNJ2KLK5N7ITUQMAJDZF6CII36YCZA6MXPIJTOI6ODUDOFIXA) |
| Pool "safe": passed the screen, later exited | `CAPEBPOBNLTPYT7XJCDWDZ2KYIKL6LWVRZXCZ2YAAUITDOQX6VBQLQYS` (adapter `CABVNXY7EKOUVU5ZOG6OZJMOH7JE427LIJMBD5V4Y4W24S3FRJ3EJHQV`) |
| Pool "risky": failed the screen (`oracle_no_max_age`, `thin_collateral`) | `CAQ5IB75W56N35DI4RBVHMGZVLZAKGIZJKNEYZNTO7RG2JFCLGRE2L6N` (adapter `CCN3CYXUP3QSPPUN64ASHKTSJ67N4PL7CRUBVDN7KR7JQ3DDWIF57HWR`) |
| Pool "steady": passed the screen, stays open | `CC7TLHIZKTV6CNESEA36HBG22REGOJGRSFCVX2HDZGIMSBJDKETPFLIO` (adapter `CAPQ44EATODRALANCKLCHZRV7D4IM7JHQIM6MSYWMVM36F667JFAVQYL`) |
| Deposit of 1,000 dUSDC (went only to the first screened pool) | [`04a379c3...8f3f4003ca`](https://stellar.expert/explorer/testnet/tx/04a379c35f8439bbfbbe43e3c19228fe12fa3b31a1716eac5a872e8f3f4003ca) |
| First poke (backstop queue at 30% seen, hold starts, no exit) | [`26a8be97...50386a679c`](https://stellar.expert/explorer/testnet/tx/26a8be972e4f9c567fd3baf4d72fa554daaf7031aea25a0f72039550386a679c) |
| Second poke: full exit on the backstop queue, receipt #0 | [`77672897...395a375819`](https://stellar.expert/explorer/testnet/tx/7767289736b1ee336496e720ed971125761daefe6ee230c96ed95d395a375819) |
| Second deposit of 500 dUSDC (went to "steady", skipping the exited pool) | [`b72a2fe2...4b59a6cd03`](https://stellar.expert/explorer/testnet/tx/b72a2fe2c706808a68ca88694b7673f1e11b0ffec8bbc928fcbd1f4b59a6cd03) |
| Demo faucet (1,000 dUSDC once per address) | `CCQ5TOG6WH57KE22ZTOTSKEBIURKL5M6L3HUQW5RDHYH4ROCAOZWGPRO` |

#### Aquarius, on Aquarius' real testnet pools

`npm run aquarius` (in `demo/testnet`) uses Aquarius' testnet router (`CBCFTQSPDBAIZ6R6PJQKSQWKNKWH2QIV3I4J72SHWBIK3ADRRAM5A6GD`, from Aquarius' docs) to create a dUSDC/XLM standard pool, paying Aquarius' 1 testnet AQUA pool fee. A whale and Alice provide liquidity, and Alice puts her LP shares into a Postern vault whose Aquarius adapter watches that pool. Recorded in [deployments/aquarius-testnet.json](deployments/aquarius-testnet.json):

| What | ID or hash |
|---|---|
| Aquarius pool (real Aquarius pool code, created through the router) | `CDKBFDUFZ7LAVC5RLALREOCKVL4DFGUHLLZEPM7UYLIK2RSFVPRO2JIF` |
| Postern LP vault and Aquarius adapter | `CAEIUVVODVANDCW7HHSQ347RYTRFWTXDP7R6CJKK4L2UXXJSXQDPR2TH`, `CARTH2QIKJ42CFYD3NITGYVWZSWP3IRASQXTGMTRRUIKS3D5YFAKRTTB` |
| Alice deposits her LP shares into Postern | [`3eefa428...6ca760ee5b`](https://stellar.expert/explorer/testnet/tx/3eefa42824c950a3ee4225767b1813fcec121519908820ee0b3c7a6ca760ee5b) |
| The whale pulls its liquidity: reserves fall 80%, the drain rule fires | [`c0d06c20...63bc381175`](https://stellar.expert/explorer/testnet/tx/c0d06c2057f4b60400821728d3e45fb02c9f9d6d8918426fb9a11e63bc381175) |
| Second poke: full exit, the adapter burns the LP shares at the pool for both tokens | [`2122bdb4...cfc4d955f8`](https://stellar.expert/explorer/testnet/tx/2122bdb4bc5611ac27f85ae444bf78af8968d2e7e1bb4272445037cfc4d955f8) |
| Alice claims her dUSDC and XLM from the vault | [`27f39b57...ebca19d080`](https://stellar.expert/explorer/testnet/tx/27f39b576285d4982f203dacfd405d1c585c536d6fed551ad88bc0ebca19d080) |

#### Postern as a DeFindex strategy

`contracts/defindex-strategy` implements DeFindex's strategy interface (`DeFindexStrategyTrait`) on top of a Postern vault, so any DeFindex vault, and every wallet built on DeFindex, can hold a guarded position. A DeFindex keeper's `harvest` runs Postern's checks and receives any exit bounty. On testnet it was run against the vault above through **DeFindex's own testnet factory** (`CDSCWE4GLNBYYTES2OCYDFQA2LLY4RBIAX6ZI32VSUXD7GO6HRPO4A32`, from DeFindex's published testnet contract list):

| What | ID or hash |
|---|---|
| Postern strategy | `CBCPTPRDDJN44WPYSW5ED2QX5U75WASKRW45UFBVNYNZBU2NL3YG6PAZ` |
| DeFindex vault, created by DeFindex's factory | `CARUQLQAMLRU2QYSOSRCEXZMPP7A4YBWJQJGRC5V73WO3VWTIAPDYV4V` ([`301a81e8...9e522daa8b`](https://stellar.expert/explorer/testnet/tx/301a81e85ec2b3dae9d26c53562842e9bc44dda3203980467183df9e522daa8b)) |
| A user deposits 1,000 dUSDC into the DeFindex vault | [`339b75c2...e954ef075a`](https://stellar.expert/explorer/testnet/tx/339b75c20c2a8e9e1b31d3d621650305cfb9b27f8b2ab465f57216e954ef075a) |
| The DeFindex manager invests 900 into the Postern strategy (into Blend, through Postern's screen) | [`741045bc...d181015406`](https://stellar.expert/explorer/testnet/tx/741045bc8a2645ad3ac1ed2ae115aa1ca355596069b4f7799c1373d181015406) |
| A keeper harvests: Postern checks its rules | [`2b15888e...9a54f5c030`](https://stellar.expert/explorer/testnet/tx/2b15888efcb2b72b16db900d45f1ec97143dfc94318c82ea25f12e9a54f5c030) |
| The user withdraws everything: 1,000 dUSDC back | [`8519ba79...e0da00acd4`](https://stellar.expert/explorer/testnet/tx/8519ba79d3defa50e80ccf1c4cdef0e572c6daf7a97f4369f886bce0da00acd4) |

The exit itself under a DeFindex vault (a backstop run while DeFindex's money sits in Blend through Postern, then a full DeFindex withdrawal from Postern's idle cash) is covered by a test on DeFindex's real mainnet vault Wasm.

The same deployment is what the widget below talks to. Its deposit and withdraw, and a keeper's `poke`, were run end to end from a headless browser with a burner key.

### On mainnet (read only): the Pools page

The Pools page (`pools.html`, served by `make web`) reads Stellar mainnet from the browser and shows, for every Blend-family pool and every Aquarius pair that earns AQUA rewards, what Postern's Conservative tier would do. The rules are a port of the adapters' `screen()`; `npm run parity` (in `web/`) checks the port against the deployed adapters on testnet, and both pools match. What it found at ledger 66,077,555 (2026-12-19):

- **Blend Fixed v2.1** passes, with one warning: its oracle has a single price source.
- **BLNT V3 Fixed** passes. **BLNT V3 YieldBlent** fails `thin_collateral`: AQUA, USDGLO, USTRY, CETES, PYUSD, USDT0 and SolvBTC together back more than 5% of what can be borrowed.
- **Blend v2 Fixed and YieldBlox** are on ice. **All five Templar Precept pools** fail `oracle_no_max_age` (their oracle exposes no `max_age`), and two also fail `thin_collateral`.
- **Aquarius:** 46 pools in 19 rewarded pairs; 28 are standard or stable pools the adapter can hold, and 26 of those pass. Two stable pools are empty, and one of those also has deposits switched off.

The page loads the committed snapshot (`web/public/mainnet-snapshot.json`, refreshed with `npm run snapshot`) and replaces it with a live read.

### The widget

`web/widget.html` is the embeddable deposit widget: tier, where the money is, live signals with their hold progress, exit status, receipts, and a CSV statement export. `web/embed.html` shows it inside a wallet page with the one-line iframe to copy. It signs with Freighter (set to Testnet) or with a burner testnet key created in the browser tab; "Get 1,000 test dUSDC" funds the account with friendbot, adds the trustline and claims from the demo faucet.

### Locally (replay of the attacks)

`make demo` replays five scenarios on the real contract code in a local Soroban host, in about a minute:

1. **Poisoned oracle rounds (YieldBlox-style):** the screen keeps the guarded deposit out of the risky pool; an attacker posts a 1,000x price for a thin asset and drains it; a plain Blend supplier cannot withdraw; the guarded depositor gets everything back.
2. **Backstop run (Comet-style):** a staged exit at 15% queued, a full exit at 30%, and no move into another Blend pool, because Blend backstops share the same Comet LP token.
3. **Stable depeg in an Aquarius pool:** the exit does not revert, the receipt records the token mix, the bad leg is not sold, each depositor claims both legs.
4. **Upshift vault on Gami Labs' mainnet code:** a pending admin change triggers a full exit; one ledger later the vault is paused and a redeem would revert.
5. **Bounty farming and reopen:** a one-ledger price spike pays nothing; reopen is refused until the quiet period passes.

### Tests

78 tests: `make test`. Protocol code is real wherever it can be:

| Component | Tested against |
|---|---|
| Core vault (22 tests) | a scriptable mock adapter: deposits, withdrawals, pro-rata accounting, fee on yield and high water mark, inflation attack, donation, allowlist, position limits, hold rule, max gap reset, staged and full exits, bounty cap, shared-risk no-move, unreadable protocol, exit token claims, reopen, TTL archive and restore |
| Blend adapter (13) | the vendored Blend v2 Wasm (pool, backstop, emitter, Comet, factory); `vendor/blend/pool.wasm` has the same SHA-256 as mainnet Fixed v2.1's pool (`a41fc53d...4ec1350e`) |
| Upshift adapter (8 + 2) | a model, then Gami Labs' and Stellar DeFi Hub's real mainnet builds |
| DeFindex adapter (4) | DeFindex's real mainnet vault and Blend strategy Wasm, on the Blend v2 Wasm |
| Soroswap adapter (4) | Soroswap's real mainnet factory and pair Wasm |
| Aquarius adapter (6) | a model of the documented pool interface |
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
- **Aquarius** unit tests run on a model of its documented interface (the real pool needs setup contracts that could not be started in the local host), and the adapter was then run end to end on a real Aquarius pool on testnet (above). In that run a keeper's first poke after the drain failed once on chain with a stale simulation footprint and succeeded when prepared again; the testnet scripts now prepare once more on such a failure.

## Honest limits

- Postern cannot beat an attack that happens inside one ledger; it protects against what unfolds over several.
- Exits are capped by what the protocol will release now (Blend free liquidity, Upshift idle balance).
- Upshift: `redeem` reverts once a vault is paused, so the adapter leaves on the earliest warning it can see (an admin or operator change); balances the operator reports for wallet subaccounts cannot be checked on chain.
- DeFindex: `withdraw` reverts if a strategy cannot unwind.
- A slow price drag inside the reference band is followed by the reference and does not fire; the price rule targets jumps.
- On mainnet today, Blend coverage is effectively one live pool (Fixed v2.1).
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
