# Ripcord

**An exit layer for Stellar DeFi.** Ripcord holds a wallet's or treasury's position in Blend, Upshift, DeFindex, Aquarius or Soroswap, reads each protocol's own on-chain danger signals, and leaves before the damage reaches its depositors: in stages for slow warnings, in full for hard ones. Every exit leaves a receipt on chain.

Built for Stellar Hacks: Full Orbit.

## Who it is for

Wallets and treasury apps that park their users' USDC in Stellar DeFi and cannot watch every pool around the clock: for example Meru, a non-custodial USDC wallet for small businesses and remote workers in Latin America that has Blend integrated (SDF case study), and wallets that build on DeFindex vaults. A second group is liquidity providers in Aquarius and Soroswap pools. No partner has agreed to use Ripcord; these are the integration paths it is built for.

## What it does

A depositor puts USDC (or LP shares, for an AMM instance) into a Ripcord vault. The vault supplies it through a fixed set of protocol adapters. Anyone can call `poke`:

1. Each adapter reads its protocol's public state and reports the rules that fire.
2. A rule must read true at two observations at least `hold_ledgers` apart. A single read never moves money, so a swap and swap back in one ledger cannot farm the bounty.
3. A confirmed slow rule (a backstop queue rising, high utilization, a draining pool) exits a share of the position per stage. A confirmed hard rule (a pool leaving Active, an oracle price jump, bad debt, a pause warning, a code upgrade) exits everything the protocol will release.
4. The exit is recorded as a receipt (rule, readings, ledger, share, tokens back) and the caller gets a capped bounty.
5. Anyone can `reopen` once every rule has stayed false for `reopen_ledgers`.

Before money goes in at all, an entry screen checks each pool. For Blend: the pool's oracle must enforce a maximum price age, every thin collateral asset that carries more than a small share of the pool's borrowable liquidity must be on the tier's allowlist of deep-market assets, and the pool must be Active. This is what keeps funds out of a YieldBlox-style pool, measured on real exposure rather than on supply caps (mainnet caps are set far above real liquidity).

There is no admin. Tier rules, the adapter set, position limits and the depositor allowlist are fixed per vault instance; a change means a new instance.

## Coverage

| Adapter | Covers | Exit call | Signals read on chain |
|---|---|---|---|
| Blend | Blend v2 and v2.1 pools, and forks with the same interface (Templar Precept, BLNT V3) | `submit` withdraw, capped by free liquidity | pool status, backstop `q4w_pct`, utilization, falling `b_rate` (bad debt), oracle price vs a rate limited reference, pool or oracle code change |
| Upshift | Upshift vaults, including Gami Labs earnUSDC and Stellar DeFi Hub Evergreen (same interface, two builds) | `redeem`, capped by the vault's idle balance | pause, admin change or pending admin, operator change, code change, share price drop, idle cover, deployed vs wallet-attributed AUM gap, loosened AUM limits |
| DeFindex | Single-asset DeFindex vaults | `withdraw(shares, min_out, from)` | value per share drop, paused strategy, manager or emergency manager change, code change, idle share |
| Aquarius | Standard and stable pools (LP providers) | pool `withdraw` with minimums from current reserves | swap or deposit kill switch, pool quote vs 1:1 for pegged pairs, reserve drain vs a stored reading, stable `A` change, code change |
| Soroswap | Pairs (LP providers) | LP to pair, then `withdraw(to)`, checked against reserves | reserve ratio vs a rate limited reference, reserve drain, code change |

Not reachable by any contract: classic Stellar AMM pools and SDEX offers, permissioned fund tokens (BENJI, Spiko, WisdomTree), Templar's NEAR markets, asynchronous vaults.

## Proof it runs

### On testnet (live exit)

`make testnet` deploys a fresh Blend v2 (from the vendored Blend Wasm) and a fresh Ripcord, then runs a live exit. The run recorded in [deployments/testnet.json](deployments/testnet.json):

| What | ID or hash |
|---|---|
| Ripcord vault | [`CCPJNFHJR5TEUZQT3OZJZVBU2C3RGIJNBYGDHFVBPWMUTJF34G2IAFSC`](https://stellar.expert/explorer/testnet/contract/CCPJNFHJR5TEUZQT3OZJZVBU2C3RGIJNBYGDHFVBPWMUTJF34G2IAFSC) |
| Blend adapter (safe pool) | `CA2DN3EXQO7GW6P6KWH3PA6WG2M5CEYL6W63BMHRPO7TBYE26RSHG5RN` |
| Blend pool that passed the screen | `CCN3YUBAWYHEL6K2IDV43N5CEVA4DQISFTF3GRYGVSFDDM4XLI7TCS25` |
| Blend pool that failed it (`oracle_no_max_age`, `thin_collateral`) | `CAN4SN7DDZLR6FW4ESOI674VIUTSEW3NANCXY6VHRIYHNB35C262GYP4` |
| Deposit (went only to the screened pool) | [`8219b4b3...1821a8b165`](https://stellar.expert/explorer/testnet/tx/8219b4b3f251b82749abcb4fc6e7332a74404063059c117f040f6d1821a8b165) |
| First poke (rule seen, hold starts, no exit) | [`527da588...5421f9fc28`](https://stellar.expert/explorer/testnet/tx/527da5885700956cd0fa81ce10e16976e79d4d6e183f135d800ca85421f9fc28) |
| Second poke: full exit on the backstop queue | [`ffdda285...6c6865b2e`](https://stellar.expert/explorer/testnet/tx/ffdda285fda652d4954a14a89f4fe81f5a42894214fb88a6ce7de5e6c6865b2e) |

### Locally (replay of the attacks)

`make demo` replays five scenarios on the real contract code in a local Soroban host, in about a minute:

1. **Poisoned oracle rounds (YieldBlox-style):** the screen keeps the guarded deposit out of the risky pool; an attacker posts a 1,000x price for a thin asset and drains it; a plain Blend supplier cannot withdraw; the guarded depositor gets everything back.
2. **Backstop run (Comet-style):** a staged exit at 15% queued, a full exit at 30%, and no move into another Blend pool, because Blend backstops share the same Comet LP token.
3. **Stable depeg in an Aquarius pool:** the exit does not revert, the receipt records the token mix, the bad leg is not sold, each depositor claims both legs.
4. **Upshift vault on Gami Labs' mainnet code:** a pending admin change triggers a full exit; one ledger later the vault is paused and a redeem would revert.
5. **Bounty farming and reopen:** a one-ledger price spike pays nothing; reopen is refused until the quiet period passes.

### Tests

62 tests: `make test`. Protocol code is real wherever it can be:

| Component | Tested against |
|---|---|
| Core vault (22 tests) | a scriptable mock adapter: deposits, withdrawals, pro-rata accounting, fee on yield and high water mark, inflation attack, donation, allowlist, position limits, hold rule, max gap reset, staged and full exits, bounty cap, shared-risk no-move, unreadable protocol, exit token claims, reopen, TTL archive and restore |
| Blend adapter (13) | the vendored Blend v2 Wasm (pool, backstop, emitter, Comet, factory); `vendor/blend/pool.wasm` has the same SHA-256 as mainnet Fixed v2.1's pool (`a41fc53d...4ec1350e`) |
| Upshift adapter (8 + 2) | a model, then Gami Labs' and Stellar DeFi Hub's real mainnet builds |
| DeFindex adapter (4) | DeFindex's real mainnet vault and Blend strategy Wasm, on the Blend v2 Wasm |
| Soroswap adapter (4) | Soroswap's real mainnet factory and pair Wasm |
| Aquarius adapter (6) | a model of the documented pool interface |

The protocols' mainnet Wasm is fetched from mainnet by `scripts/fetch-mainnet-wasm.sh` into `vendor/mainnet/` (not committed) and checked against [vendor/mainnet.lock](vendor/mainnet.lock).

## How to run

Requirements: Rust (the pinned toolchain in `rust-toolchain.toml` installs itself through rustup), stellar-cli 30.1.0 (`make cli` installs it on Linux x86_64; on macOS `brew install stellar-cli`), and Node 22.12 or newer for the testnet demo.

```bash
make demo      # fetch protocol Wasm from mainnet, then replay the five attacks locally
make test      # every test
make testnet   # build, deploy a fresh Blend v2 and Ripcord to testnet, run a live exit
```

Environment variables, all optional, no secrets:

| Variable | Default | Used by |
|---|---|---|
| `MAINNET_RPC_URL` | `https://mainnet.sorobanrpc.com` | `make fetch` (read only) |
| `TESTNET_RPC_URL` | `https://soroban-testnet.stellar.org` | `make testnet` |

`make testnet` creates throwaway testnet accounts and funds them with friendbot. Keys live in memory for the run and are never written to disk.

## What is mocked or unfinished

- **Prices** in the demo and on testnet come from Ripcord's demo oracle (`contracts/demo-oracle`), a mock SEP-40 oracle the demo admin sets. It can be deployed with or without a max age check, to show both sides of the screen.
- **Tokens** on testnet (dUSDC, dBLND, dTHIN) are issued by a throwaway demo account.
- **Aquarius** is tested on a model of its documented interface, not its real Wasm: the real pool needs setup contracts that could not be started in the local host. The exit's authorization follows Aquarius' documented auth tree (`pool.withdraw` with a nested `share_token.burn(user, amount)`). A testnet run against Aquarius' own testnet router is not done yet.
- **Not built yet:** the embeddable deposit widget, the read-only mainnet status page, and the DeFindex strategy wrapper (Ripcord as a DeFindex strategy).

## Honest limits

- Ripcord cannot beat an attack that happens inside one ledger; it protects against what unfolds over several.
- Exits are capped by what the protocol will release now (Blend free liquidity, Upshift idle balance).
- Upshift: `redeem` reverts once a vault is paused, so the adapter leaves on the earliest warning it can see (an admin or operator change); balances the operator reports for wallet subaccounts cannot be checked on chain.
- DeFindex: `withdraw` reverts if a strategy cannot unwind.
- A slow price drag inside the reference band is followed by the reference and does not fire; the price rule targets jumps.
- On mainnet today, Blend coverage is effectively one live pool (Fixed v2.1).
- A paused protocol is recorded and new deposits stop, but funds already locked stay where they are until it reopens.
- Ripcord is unaudited. It is not for real funds before an audit.

## Compliance

Ripcord is non-custodial infrastructure. There is no admin key and no upgrade path. The integrating wallet owns KYC, disclosures and the user relationship; an instance can set a depositor allowlist for treasury use.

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
