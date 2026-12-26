//! A lock's id is never used twice, proven by Verus for every sequence of instructions.
//!
//! `mint_ram` takes an id only if the time in its high half is at most `window` from the
//! clock. Here a lock's whole life is a sequence of steps, each with its own clock reading,
//! that never goes back. What a step does to the numbers is what the program does, which the
//! rules for the prover say of the real handlers; that the mint of the NFT closes with the
//! lock and never before is the program's to keep, since only the config can close it.

use vstd::prelude::*;

verus! {

/// `MIN_COOLDOWN_SECS`. Every cooldown is at least this, when it is set and when it is read.
pub open spec fn least_wait() -> int { 90_000int }

pub struct Lock {
    pub minted: nat,
    pub locked: nat,
    pub pending: nat,
    pub unlock_at: int,
}

/// `mint_ram` accepts this time in an id at this clock.
pub open spec fn accepted(id_time: int, clock: int, window: int) -> bool {
    -window <= clock - id_time <= window
}

/// What `mint_ram` opens.
pub open spec fn opened(lock: Lock) -> bool {
    lock.minted > 0 && lock.locked >= 1_000_000 * lock.minted && lock.pending == 0
}

/// `burn_ram` of `ram`, with a cooldown of `wait`. `lock.rs` proves this of `Lock::free`.
pub open spec fn burns_some(a: Lock, b: Lock, clock: int, ram: nat, wait: int) -> bool {
    &&& 0 < ram <= a.minted
    &&& wait >= least_wait()
    &&& b.minted == a.minted - ram
    &&& b.pending >= a.pending + 1_000_000 * ram
    &&& b.locked >= 1_000_000 * b.minted
    &&& b.unlock_at == clock + wait
}

/// `burn_ram`, whatever the cooldown is then.
pub open spec fn burns(a: Lock, b: Lock, clock: int) -> bool {
    exists|ram: nat, wait: int| burns_some(a, b, clock, ram, wait)
}

/// `unlock`.
pub open spec fn unlocks(a: Lock, b: Lock, clock: int) -> bool {
    &&& a.pending > 0
    &&& clock >= a.unlock_at
    &&& b == Lock { pending: 0, ..a }
}

/// `unlock` closes the lock and the mint of its NFT, and nothing else does.
pub open spec fn is_empty(lock: Lock) -> bool {
    lock.minted == 0 && lock.locked == 0 && lock.pending == 0
}

/// The life of a lock: `states[0]` is what the mint opened at `clocks[0]`, and `clocks[i]`
/// is when the step to `states[i]` ran.
pub open spec fn is_life(states: Seq<Lock>, clocks: Seq<int>) -> bool {
    &&& states.len() == clocks.len() && states.len() > 0
    &&& opened(states[0])
    &&& forall|i: int| 0 < i < states.len() ==> clocks[i - 1] <= #[trigger] clocks[i]
    &&& forall|i: int| 0 < i < states.len() ==>
        burns(states[i - 1], #[trigger] states[i], clocks[i])
            || unlocks(states[i - 1], states[i], clocks[i])
}

/// Before the shortest wait is over, a lock still owes RAM or has TINY waiting.
proof fn stays(states: Seq<Lock>, clocks: Seq<int>, i: int)
    requires is_life(states, clocks), 0 <= i < states.len(),
    ensures
        clocks[0] <= clocks[i],
        states[i].minted > 0 || states[i].pending > 0
            || clocks[i] >= clocks[0] + least_wait(),
        states[i].pending > 0 ==> states[i].unlock_at >= clocks[0] + least_wait(),
    decreases i,
{
    if i > 0 {
        stays(states, clocks, i - 1);
        assert(clocks[i - 1] <= clocks[i]);
        assert(burns(states[i - 1], states[i], clocks[i])
            || unlocks(states[i - 1], states[i], clocks[i]));
    }
}

/// RULE. No lock is empty, so none closes, within 25 hours of its mint.
pub proof fn none_closes_early(states: Seq<Lock>, clocks: Seq<int>, i: int)
    requires is_life(states, clocks), 0 <= i < states.len(), is_empty(states[i]),
    ensures clocks[i] >= clocks[0] + least_wait(),
{
    stays(states, clocks, i);
}

/// RULE. Once a lock closed, its id is refused forever, if the window is under 12.5 hours.
pub proof fn no_id_is_used_twice(
    states: Seq<Lock>, clocks: Seq<int>, i: int, id_time: int, window: int, again: int,
)
    requires
        is_life(states, clocks), 0 <= i < states.len(), is_empty(states[i]),
        2 * window < least_wait(),
        accepted(id_time, clocks[0], window),
        again >= clocks[i],
    ensures !accepted(id_time, again, window),
{
    none_closes_early(states, clocks, i);
}

/// The bound is exact: with a window of 12.5 hours, an id can be taken again at the first
/// second its lock can close.
pub proof fn half_the_wait_is_too_long()
    ensures
        2 * 45_000 == least_wait(),
        accepted(45_000, 0, 45_000),
        accepted(45_000, least_wait(), 45_000),
{
}

fn main() {}

} // verus!
