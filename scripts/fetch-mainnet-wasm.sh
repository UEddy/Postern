#!/usr/bin/env bash
# Fetches the protocol contracts Ripcord adapts to, straight from Stellar
# mainnet, into vendor/mainnet/ (git-ignored: the code stays its authors'),
# and checks every file against vendor/mainnet.lock. A contract id source is
# fetched by id (whatever code it runs now); the hash check then fails if
# that contract was upgraded since the lock was written.
set -euo pipefail
cd "$(dirname "$0")/.."
RPC=${MAINNET_RPC_URL:-https://mainnet.sorobanrpc.com}
PASS="Public Global Stellar Network ; September 2015"
OUT=vendor/mainnet
mkdir -p "$OUT"
grep -v '^#' vendor/mainnet.lock | while read -r name src sha; do
  [ -z "$name" ] && continue
  if [ -f "$OUT/$name.wasm" ] && echo "$sha  $OUT/$name.wasm" | sha256sum -c --status -; then
    continue
  fi
  case "$src" in
    id:*) stellar contract fetch --id "${src#id:}" --rpc-url "$RPC" --network-passphrase "$PASS" -o "$OUT/$name.wasm" ;;
    hash) stellar contract fetch --wasm-hash "$sha" --rpc-url "$RPC" --network-passphrase "$PASS" -o "$OUT/$name.wasm" ;;
  esac
  echo "$sha  $OUT/$name.wasm" | sha256sum -c -
done
echo "All protocol Wasm present and matching vendor/mainnet.lock"
