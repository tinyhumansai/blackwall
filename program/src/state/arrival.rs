//! RAM that came to a position from another agent, and from when it counts there.
//!
//! The RAM itself is in the `Position`, like any other, so this changes nothing about getting it
//! out. It only says how much of `staked` doesn't count yet. The other agent may have had
//! inference for it today, so for this one it starts on a later day.

use anchor_lang::prelude::*;

use crate::{Position, StakingError, DAY_SECS, MOVE_MARGIN_SECS};

/// What a position got from others and doesn't count yet, at `[b"arrival", owner, agent]`. On a
/// UTC day a position counts for its `staked`, less what is here for a later day, and never for
/// less than nothing.
///
/// It is as long as a `Position` and has the agent and the owner in the same places. So one
/// question to the chain gives both, as they were at one moment. A reader that doesn't know this
/// type and checks the first 8 bytes stops, and doesn't count RAM too early.
#[account]
#[derive(InitSpace)]
pub struct Arrival {
    /// Who gets the inference, as in the position.
    pub agent: Pubkey,
    /// Whose RAM it is, as in the position.
    pub owner: Pubkey,
    /// RAM that counts from `counts_from`, in base units.
    pub amount: u64,
    /// RAM that counts from the day before `counts_from`, in base units.
    pub earlier: u64,
    /// When `amount` starts to count: the start of a UTC day, in Unix seconds.
    pub counts_from: i64,
    /// Bump of this account's address.
    pub bump: u8,
}

// Readers find both by this length.
const _: () = assert!(Arrival::INIT_SPACE == Position::INIT_SPACE);

impl Arrival {
    /// Writes whose this is, if it was just created.
    ///
    /// - `owner`, `agent`: of the position it belongs to.
    /// - `bump`: the bump of this account's address.
    pub(crate) fn open(&mut self, owner: Pubkey, agent: Pubkey, bump: u8) {
        self.owner = owner;
        self.agent = agent;
        self.bump = bump;
    }

    /// Notes RAM that came.
    ///
    /// - `amount`: how much, in base units.
    /// - `counts_from`: when it starts to count, from `start_after`.
    ///
    /// Only two days can still matter: what comes now counts from the next day or, in the last
    /// hour of a day, from the one after. Anything from before that has counted for almost a day,
    /// so it is forgotten.
    pub(crate) fn add(&mut self, amount: u64, counts_from: i64) -> Result<()> {
        if counts_from > self.counts_from {
            let next = counts_from - self.counts_from == DAY_SECS;
            self.earlier = if next { self.amount } else { 0 };
            self.amount = 0;
            self.counts_from = counts_from;
        }
        self.amount = self
            .amount
            .checked_add(amount)
            .ok_or(StakingError::Overflow)?;
        Ok(())
    }

    /// Notes RAM that moves on. What would count last goes first, so that what counts here goes
    /// on counting. That never makes the position count for more on any day.
    ///
    /// - `amount`: how much, in base units. It can be more than there is here.
    pub(crate) fn take(&mut self, amount: u64) {
        let last = amount.min(self.amount);
        self.amount -= last;
        self.earlier = self.earlier.saturating_sub(amount - last);
    }
}

/// When RAM that moves now starts to count: with the first UTC day that is more than
/// `MOVE_MARGIN_SECS` away. In Unix seconds.
///
/// - `now`: the cluster's clock.
///
/// Fails with `Overflow` if that doesn't fit, which no real clock reaches.
pub(crate) fn start_after(now: i64) -> Result<i64> {
    let soonest = now
        .checked_add(MOVE_MARGIN_SECS)
        .ok_or(StakingError::Overflow)?;
    soonest
        .checked_add(DAY_SECS - soonest.rem_euclid(DAY_SECS))
        .ok_or(StakingError::Overflow.into())
}
