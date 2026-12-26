#!/bin/bash
# Builds the program with its rules into target/rules.so (or target/rules-<bug>.so).
# build.sh [<bug>]: a name from ../bugs.py, to see that some rule notices it.
set -euo pipefail
cd "$(dirname "$0")"
rm -rf gen && mkdir -p gen
# So that a build that fails leaves nothing that could pass for its result.
rm -f target/sbpf-solana-solana/release/staking_rules.so "target/rules${1:+-$1}.so"
cp -R ../program/src gen/src
[ $# -eq 0 ] || python3 ../bugs.py apply "$1" gen/src
python3 generate.py gen/src
cargo certora-sbf ${PLATFORM_TOOLS_ROOT:+--platform-tools-root "$PLATFORM_TOOLS_ROOT"} \
  --tools-version v1.53 --arch v0 --debug
cp target/sbpf-solana-solana/release/staking_rules.so "target/rules${1:+-$1}.so"
