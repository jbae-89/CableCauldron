#!/usr/bin/env bash
# Build the CableCauldron plugin: test the logic, compile the component, check and package it.
#
#   ./build.sh            build cablecauldron/cablecauldron.wasm and cablecauldron.zip
#   ./build.sh --test     also run `solidcraft-cli plugin check` and `plugin test`
#
# Needs: Rust with the wasm32-unknown-unknown target, wasm-tools, zip, python3
# (`nix develop` gives you all of them).
set -euo pipefail
cd "$(dirname "$0")"

python3 tools/gen_manifest.py
python3 tools/gen_icons.py

(
  cd cablecauldron-src
  # (The tests need the stand-in host, src/fake.rs, kept out of the repository: a checkout
  # without it builds without them.)
  if [[ -f src/fake.rs ]]; then cargo test --release --quiet; fi
  # (No paths of the computer it's built on in the plugin.)
  RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo --remap-path-prefix=$PWD=/src" \
  cargo build --release --target wasm32-unknown-unknown ${CARGO_FEATURES:+--features $CARGO_FEATURES}
)
wasm-tools component new cablecauldron-src/target/wasm32-unknown-unknown/release/cablecauldron.wasm -o cablecauldron/cablecauldron.wasm
wasm-tools validate cablecauldron/cablecauldron.wasm
echo "component imports:"
wasm-tools component wit cablecauldron/cablecauldron.wasm | grep -E '^\s*import' || true

rm -f cablecauldron.zip
(cd cablecauldron && zip -qr ../cablecauldron.zip plugin.json cablecauldron.wasm icons)
echo "built cablecauldron.zip ($(du -h cablecauldron.zip | cut -f1))"

if [[ "${1:-}" == "--test" ]]; then
  solidcraft-cli plugin check cablecauldron
  solidcraft-cli plugin test cablecauldron --require-cases
fi
