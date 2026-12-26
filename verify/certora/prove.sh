#!/bin/bash
# prove.sh <file.so> <rule>...: runs the local prover on each rule, side by side.
# Needs $CERTORA with emv.jar and tac_optimizer, and java, z3 and cvc5 in PATH.
# Nothing is uploaded: the prover gets no network at all.
set -uo pipefail
cd "$(dirname "$0")"
so=$(realpath "$1"); shift
jobs=${JOBS:-6} seconds=${RULE_SECONDS:-1200} heap=${HEAP:-5g} threads=${THREADS:-6}
out=${OUT:-out/$(basename "$so" .so)}
mkdir -p "$out"; out=$(realpath "$out")
summaries=$(realpath spec/summaries.txt) inlining=$(realpath spec/inlining.txt)
unset CERTORAKEY
prove() {
  rule=$1; dir=$out/$rule; rm -rf "$dir"; mkdir -p "$dir"; cd "$dir" || exit 1
  start=$SECONDS
  timeout --kill-after=20 "$seconds" unshare -rn java -Xmx"$heap" -XX:ActiveProcessorCount="$threads" \
    -jar "$CERTORA/emv.jar" "$so" -rule "$rule" -ruleSanityChecks basic \
    -solanaSummaries "$summaries" -solanaInlining "$inlining" -solanaAssertOnPanic false \
    -solanaOptimisticJoin true -solanaOptimisticOverlaps true \
    -solanaOptimisticMemcpyPromotion true -solanaOptimisticMemcmp true \
    -solanaOptimisticNoMemmove true -solanaAggressiveGlobalDetection true \
    -solanaSlicerIter 6 -solanaRemoveCFGDiamonds true -solanaTACMathInt true \
    -solanaTACOptimize 0 -solanaSkipCallRegInst true -solanaStackSize 8192 ${PROVER_ARGS:-} > log.txt 2>&1
  code=$?
  python3 "$here/verdict.py" "$rule" "$code" $((SECONDS - start)) log.txt | tee verdict.txt
}
export -f prove; export so out seconds heap threads summaries inlining here="$PWD"
printf '%s\n' "$@" | xargs -P "$jobs" -I{} bash -c 'prove "$1"' _ {}
