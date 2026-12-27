//! RAM staked by one owner for one agent.
//!
//! RAM here either counts (`staked`) or cools down (`pending`), and all of it is in the RAM
//! vault. While a position is open, `staked` is 0 or at least `MIN_STAKE`.

use anchor_lang::prelude::*;

use crate::{checks::check_pending, StakingError, MIN_STAKE};

/// RAM staked, at `[b"stake", owner, agent]`. `agent` comes first so the server can filter
/// on it at offset 8.
#[account]
#[derive(InitSpace)]
pub struct Position {
    /// Who gets the inference. Any address, and has no say over the RAM.
    pub agent: Pubkey,
    /// Who staked, and the only one who can take it out.
    pub owner: Pubkey,
    /// RAM that counts for `agent`, in base units. What came from another agent is in here too,
    /// and may count only from a later day: see `Arrival`.
    pub staked: u64,
    /// RAM cooling down, in base units. It no longer counts.
    pub pending: u64,
    /// When all of `pending` can be withdrawn, in Unix seconds. Means nothing while
    /// `pending` is 0.
    pub unlock_at: i64,
    /// Bump of this account's address.
    pub bump: u8,
}

impl Position {
    /// Writes whose position this is, if it was just created.
    ///
    /// - `owner`: who stakes.
    /// - `agent`: who it counts for.
    /// - `bump`: the bump of this account's address.
    ///
    /// A new account is all zeros. No real owner is: nobody can sign for the zero address.
    pub(crate) fn open(&mut self, owner: Pubkey, agent: Pubkey, bump: u8) {
        if self.owner == Pubkey::default() {
            self.owner = owner;
            self.agent = agent;
            self.bump = bump;
        }
    }

    /// Adds RAM that counts.
    ///
    /// - `amount`: RAM to add, in base units.
    ///
    /// Fails with `StakeTooSmall` if the position then has less than `MIN_STAKE`. It is the
    /// total that must be enough, so adding a little to a real position is fine.
    pub(crate) fn record_stake(&mut self, amount: u64) -> Result<()> {
        self.staked = self
            .staked
            .checked_add(amount)
            .ok_or(StakingError::Overflow)?;
        require!(self.staked >= MIN_STAKE, StakingError::StakeTooSmall);
        Ok(())
    }

    /// Stops RAM from counting. The caller says what becomes of it.
    ///
    /// - `amount`: RAM to take, in base units.
    ///
    /// Fails with `InsufficientStake` if less than `amount` is staked, and with
    /// `StakeTooSmall` if what stays is less than `MIN_STAKE` but not nothing. Taking all of it
    /// is never too little.
    pub(crate) fn take_staked(&mut self, amount: u64) -> Result<()> {
        self.staked = self
            .staked
            .checked_sub(amount)
            .ok_or(StakingError::InsufficientStake)?;
        require!(
            self.staked == 0 || self.staked >= MIN_STAKE,
            StakingError::StakeTooSmall
        );
        Ok(())
    }

    /// Stops RAM from counting and starts its wait. What was already cooling down joins it,
    /// and waits as long. The caller has checked that none of that was ready.
    ///
    /// - `amount`: RAM to unstake, in base units.
    /// - `unlock_at`: when the wait ends, in Unix seconds.
    ///
    /// Fails as `take_staked` does.
    pub(crate) fn record_unstake(&mut self, amount: u64, unlock_at: i64) -> Result<()> {
        self.take_staked(amount)?;
        self.pending = self
            .pending
            .checked_add(amount)
            .ok_or(StakingError::Overflow)?;
        self.unlock_at = unlock_at;
        Ok(())
    }

    /// Empties `pending`, once its wait is over.
    ///
    /// Returns the RAM to pay out, in base units. Fails with `ZeroAmount` if there is none,
    /// and with `CoolingDown` before `unlock_at`.
    pub(crate) fn take_pending(&mut self) -> Result<u64> {
        check_pending(self.pending, self.unlock_at)?;
        Ok(std::mem::take(&mut self.pending))
    }
}
