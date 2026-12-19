# Ripcord: one command per job. Needs Rust (see rust-toolchain.toml) and
# stellar-cli 30.1.0 (`make cli` installs it on Linux x86_64).

.PHONY: demo test build fetch cli testnet clean web

## Replay the attacks on the real contract code in a local Soroban host.
demo: fetch
	cargo run --release -q -p ripcord-demo

## Every test, including those against protocol Wasm fetched from mainnet.
test: fetch
	cargo test --all-features

## Build the contracts to Wasm (target/wasm32v1-none/release).
build:
	stellar contract build

## Fetch the protocols' mainnet Wasm into vendor/mainnet and check hashes.
fetch:
	./scripts/fetch-mainnet-wasm.sh

## Install stellar-cli 30.1.0 into ~/.local/bin (Linux x86_64).
cli:
	mkdir -p $$HOME/.local/bin && ./scripts/install-stellar-cli.sh $$HOME/.local/bin

## Deploy a fresh Ripcord to testnet and run a live exit (see demo/testnet).
testnet: build
	cd demo/testnet && npm ci --silent && npm run --silent live

## Build the pull map and the widget and serve them on http://localhost:4173
web:
	cd web && npm ci --silent && npm run --silent build && npx vite preview

clean:
	cargo clean
