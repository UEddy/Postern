#!/usr/bin/env bash
# Installs stellar-cli 30.1.0 (Linux x86_64) and checks the tarball hash.
set -euo pipefail
VERSION=30.1.0
SHA256=3b63e324c205273d06bced9a629b8b797b39bd160c75badfc261cebf0fcba67b
DEST=${1:-/usr/local/bin}
tmp=$(mktemp -d)
curl -sSL -o "$tmp/stellar.tgz" "https://github.com/stellar/stellar-cli/releases/download/v${VERSION}/stellar-cli-${VERSION}-x86_64-unknown-linux-gnu.tar.gz"
echo "${SHA256}  $tmp/stellar.tgz" | sha256sum -c -
tar xzf "$tmp/stellar.tgz" -C "$tmp"
install -m 0755 "$tmp/stellar" "$DEST/stellar"
stellar --version
