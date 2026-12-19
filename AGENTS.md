# AGENTS.md

Postern is a Soroban workspace (Rust) plus a small Node script for the testnet demo.

## Setup

- Rust: `rust-toolchain.toml` pins 1.97.0 with the `wasm32v1-none` target; rustup installs it on first use.
- stellar-cli 30.1.0: `make cli` (Linux x86_64, hash checked) or `brew install stellar-cli` on macOS. Contracts use soroban-sdk 30.1.0, which must be built with `stellar contract build` from stellar-cli 30 or newer.
- Node 22.12 or newer, only for `make testnet`.

## One command

```bash
make demo
```

It fetches the protocols' mainnet Wasm (read only, checked against `vendor/mainnet.lock`) and replays five attack scenarios on the real contract code in a local Soroban host.

Other commands: `make test` (all tests), `make build` (Wasm), `make testnet` (fresh testnet deployment and a live exit), `make web` (the landing page, the mainnet Pools page and the testnet deposit widget on http://localhost:4173).

## Environment variables (optional, no secrets)

- `MAINNET_RPC_URL`: RPC for fetching mainnet Wasm. Default `https://mainnet.sorobanrpc.com`.
- `TESTNET_RPC_URL`: RPC for `make testnet`. Default `https://soroban-testnet.stellar.org`.
- `VITE_MAINNET_RPC_URL`, `VITE_TESTNET_RPC_URL`: RPCs the web pages use, set at build time. Same defaults.

## Layout

- `contracts/vault`: the core vault. `contracts/adapter-*`: one adapter per protocol. `contracts/shared`: the adapter interface and checked math.
- `contracts/demo-oracle`: mock SEP-40 oracle for the demo and tests. `contracts/testkit`: Blend fixture and an Aquarius model pool for tests.
- `demo/src/main.rs`: `make demo`. `demo/testnet`: `make testnet`.
- `web/`: Vite and React. `src/lib/rules/` ports the adapters' `screen()`; `npm run parity` checks it against testnet; `npm run snapshot` refreshes the mainnet snapshot.
- `contracts/demo-faucet`: testnet dUSDC faucet for the widget.
- `contracts/defindex-strategy`: Postern as a DeFindex strategy. `demo/testnet/src/defindex.ts` (`npm run defindex`) runs it through DeFindex's testnet factory.
- `demo/testnet/src/keeper.ts` (`npm run keeper`): a long-running testnet keeper that pokes, reopens and updates the recorded vaults.
- `vendor/blend`: Blend v2 Wasm (MIT). `vendor/mainnet.lock`: hashes of the protocol Wasm fetched from mainnet.
