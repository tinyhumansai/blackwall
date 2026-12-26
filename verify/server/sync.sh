#!/bin/bash
# sync.sh <host> [<file.so>]: this repository to $DIR/contracts there (~/verify/contracts),
# without keys or .git, and the built program, which the fuzzers run.
set -euo pipefail
cd "$(dirname "$0")/../.."
dir=${DIR:-verify}
ssh "$1" mkdir -p "$dir/contracts/target/deploy"
rsync -a --delete --exclude target --exclude gen --exclude out --exclude .git --exclude artifacts \
  --exclude corpus --exclude '*keypair*' --exclude '.env*' --exclude .anchor \
  ./ "$1:$dir/contracts/"
# Nothing else of target/: that has a keypair.
[ $# -lt 2 ] || rsync -a "$2" "$1:$dir/contracts/target/deploy/staking.so"
