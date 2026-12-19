#!/usr/bin/env bash
# Fetches the protocol contracts Ripcord adapts to, straight from Stellar
# mainnet, into vendor/mainnet/ (git-ignored: the code stays its authors').
# Prints each file's SHA-256 and contract interface so they can be checked
# against the hashes recorded in vendor/mainnet.lock.
set -euo pipefail
cd "$(dirname "$0")/.."
RPC=${MAINNET_RPC_URL:-https://mainnet.sorobanrpc.com}
PASS="Public Global Stellar Network ; September 2015"
# Any existing mainnet account works as the simulation source for read-only calls.
SIM_SOURCE=GA5ZSEJYB37JRC5AVCIA5MOP4RHTM335X2KGX3IHOJAPP5RE34K4KZVN
OUT=vendor/mainnet
mkdir -p "$OUT/interfaces"
net=(--rpc-url "$RPC" --network-passphrase "$PASS")

fetch_id() { stellar contract fetch --id "$2" "${net[@]}" -o "$OUT/$1.wasm"; echo "$1 id=$2" >> "$OUT/sources.txt"; }
fetch_hash() { stellar contract fetch --wasm-hash "$2" "${net[@]}" -o "$OUT/$1.wasm"; echo "$1 hash=$2" >> "$OUT/sources.txt"; }
view() { stellar contract invoke --id "$1" "${net[@]}" --source-account "$SIM_SOURCE" --send=no -- "${@:2}"; }

: > "$OUT/sources.txt"
USDC=$(stellar contract id asset --asset USDC:GA5ZSEJYB37JRC5AVCIA5MOP4RHTM335X2KGX3IHOJAPP5RE34K4KZVN "${net[@]}")
EURC=$(stellar contract id asset --asset EURC:GDHU6WRG4IEQXM5NZ4BMPKOXHW76MZM4Y2IEMFDVXBSDP6SJY4ITNPP2 "${net[@]}")
XLM=$(stellar contract id asset --asset native "${net[@]}")
printf 'USDC=%s\nEURC=%s\nXLM=%s\n' "$USDC" "$EURC" "$XLM" | tee "$OUT/assets.env"

# Aquarius (router from docs.aqua.network, Addresses & Networks)
AQ_ROUTER=CBQDHNBFBZYE4MKPWBSJOPIYLW4SFSXAXUTSXJN76GNKYVYPCKWC6QUK
fetch_id aquarius_router "$AQ_ROUTER"
stellar contract info interface --wasm "$OUT/aquarius_router.wasm" > "$OUT/interfaces/aquarius_router.txt" || true
for pair in "$USDC $EURC" "$XLM $USDC"; do
  set -- $pair
  sorted=$(printf '%s\n%s\n' "$1" "$2" | sort | paste -sd, -)
  echo "Aquarius pools for $sorted:" | tee -a "$OUT/aquarius_pools.txt"
  view "$AQ_ROUTER" get_pools --tokens "[\"${sorted/,/\",\"}\"]" | tee -a "$OUT/aquarius_pools.txt" || echo "get_pools failed" | tee -a "$OUT/aquarius_pools.txt"
done
n=0
for pool in $(grep -oE 'C[A-Z2-7]{55}' "$OUT/aquarius_pools.txt" | sort -u); do
  n=$((n+1)); fetch_id "aquarius_pool_$n" "$pool" || true
done

# Soroswap (soroswap/core public/mainnet.contracts.json)
SS_FACTORY=CA4HEQTL2WPEUYKYKCDOHCDNIV4QHNJ7EL4J4NQ6VADP7SYHVRYZ7AW2
fetch_hash soroswap_pair 18051456816b66f12e773a56f77c5794fac1b1fb7ab6e22d4fad5a412770f73e
fetch_id soroswap_factory "$SS_FACTORY"
echo "Soroswap XLM/USDC pair:" | tee "$OUT/soroswap_pairs.txt"
view "$SS_FACTORY" get_pair --token_a "$XLM" --token_b "$USDC" | tee -a "$OUT/soroswap_pairs.txt" || true

# DeFindex (defindex-io/stellar-contracts public/mainnet.contracts.json)
fetch_hash defindex_vault ae3409a4090bc087b86b4e9b444d2b8017ccd97b90b069d44d005ab9f8e1468b
fetch_hash defindex_blend_strategy 11329c2469455f5a3815af1383c0cdddb69215b1668a17ef097516cde85da988
fetch_id defindex_factory CDKFHFJIET3A73A2YN4KV7NSV32S6YGQMUFH3DNJXLBWL4SKEGVRNFKI

# Upshift builds (Gami earnUSDC, DeFi Hub Evergreen USDC; ids from stellar.expert)
fetch_id upshift_gami CCL3WITWFFXIHV2I52ECV5DPIEOFSTU3PBPR53ILPLF2IP5KHECXRUTY
fetch_id upshift_defihub CALFCZ4TY2CLHDHNJWCZX6JKYGUPV7P3GNQ3UVABXNE5JCV2E774APUM

# Blend Fixed v2.1 pool, to confirm the vendored pool.wasm hash
fetch_id blend_fixed_v2_1 CBAKAZUEJBAFA2DCGBRS2WKJT3FNIMJBHTFL76AY7XMAVEINQNNIQWAO

for w in "$OUT"/*.wasm; do
  stellar contract info interface --wasm "$w" > "$OUT/interfaces/$(basename "$w" .wasm).txt" 2>/dev/null || true
done
(cd "$OUT" && sha256sum *.wasm | tee SHA256SUMS)
