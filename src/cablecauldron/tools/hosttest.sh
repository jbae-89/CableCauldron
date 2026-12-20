#!/usr/bin/env bash
# Run test cases on the real SolidCraft engine (headless), timing each.
#
#   tools/hosttest.sh [CASES_DIR] [OUT_DIR]
#
# CASES_DIR: a folder of plugin test cases (default: cablecauldron/tests).
# Builds the plugin with the `trace` feature first (every command it sends goes to each case's
# log in OUT_DIR), unless NOBUILD=1. SOLIDCRAFT_CLI picks the solidcraft-cli to use.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
cases=$(realpath "${1:-cablecauldron/tests}")
out=$(realpath -m "${2:-$root/hosttest-out}")
cli=${SOLIDCRAFT_CLI:-solidcraft-cli}
# Keep test runs out of your own SolidCraft data (the plugin's user storage: last cable).
export XDG_DATA_HOME="$root/.hosttest-data"
if [[ "${NOBUILD:-}" != 1 ]]; then
  CARGO_FEATURES=trace nix develop -c ./build.sh >/dev/null
fi
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cp -r cablecauldron "$work/cablecauldron"
rm -rf "$work/cablecauldron/tests"
cp -r "$cases" "$work/cablecauldron/tests"
rm -rf "$out"
(cd "$work" && "$cli" plugin test cablecauldron --out "$out") || true
echo "logs and designs: $out"
