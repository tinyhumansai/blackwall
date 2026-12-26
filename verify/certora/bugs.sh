#!/bin/bash
# Plants each bug, one at a time, and expects the rule beside it to be VIOLATED.
# bugs.sh [<bug>...]. Exits with how many weren't.
set -uo pipefail
cd "$(dirname "$0")"
missed=0
while read -r rule bugs; do
  for bug in $bugs; do
    [ $# -eq 0 ] || [[ " $* " == *" $bug "* ]] || continue
    ./build.sh "$bug" > "target/$bug.log" 2>&1 || { echo "$bug: DOESN'T BUILD"; missed=$((missed + 1)); continue; }
    verdict=$(./prove.sh "target/rules-$bug.so" "$rule")
    echo "$bug: $verdict"
    [[ $verdict == VIOLATED* ]] || missed=$((missed + 1))
  done
done << END
withdraw_waits_and_pays_what_is_pending withdraw-no-wait withdraw-keeps-pending withdraw-pays-more
stake_moves_the_total_and_fills_the_vault stake-ignores-pause stake-skips-total stake-any-size stake-moves-less
unstake_moves_the_total_and_starts_the_wait unstake-skips-total unstake-no-claim-first unstake-keeps-clock unstake-leaves-dust unstake-forgets-earlier
target_moves_by_a_tenth_a_day target-any-step target-any-time target-raised-while-paused target-no-floor
cooldown_stays_within_its_bounds cooldown-no-minimum cooldown-no-maximum
pause_changes_nothing_else target-no-interval-after-pause
burn_moves_tiny_only_within_the_lock burn-no-holder-check burn-no-claim-first burn-more-than-minted burn-ignores-min burn-keeps-debt burn-keeps-locked burn-forgets-earlier burn-keeps-clock burn-destroys-less holder-without-the-nft holder-has-listed-it
END
exit $missed
