#!/bin/bash
# sync.sh <host>: this repository to the server, without keys or .git.
set -euo pipefail
cd "$(dirname "$0")/../.."
rsync -a --delete --exclude target --exclude gen --exclude out --exclude .git --exclude artifacts \
  --exclude corpus --exclude '*keypair*' --exclude '.env*' --exclude .anchor \
  ./ "$1:work/blackwall-verify/contracts/"
rsync -a docs/ram.md "$1:work/blackwall-verify/ram.md"
# The built program, which the fuzzers run. Nothing else of target/: that has a keypair.
ssh "$1" mkdir -p work/blackwall-verify/contracts/target/deploy
rsync -a target/deploy/staking.so "$1:work/blackwall-verify/contracts/target/deploy/"
