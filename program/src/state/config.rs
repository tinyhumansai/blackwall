//! The program's settings, and how much RAM is staked.

use anchor_lang::prelude::*;

use crate::StakingError;

/// Settings and the staked total, at `[b"config"]`. This address is also the authority of
/// both vaults and of the RAM mint, and only this program can sign for it.
#[account]
#[derive(InitSpace)]
pub struct Config {
    /// Who can change the settings below. They can touch nobody's tokens.
    pub authority: Pubkey,
    /// Who can take over as `authority` by accepting, if anyone.
    pub pending_authority: Option<Pubkey>,
    /// The mint of TINY. Never changes.
    pub tiny_mint: Pubkey,
    /// How long a burn or an unstake waits, in seconds. A new value applies to later ones.
    pub cooldown_secs: i64,
    /// RAM staked and counting in all positions, without what is cooling down.
    pub total_staked: u64,
    /// The RAM supply the curve aims for, in base units. The price follows from it and from
    /// how much RAM there is.
    pub target: u64,
    /// When the target last moved or a pause last ended, in Unix seconds. The next move has
    /// to wait `TARGET_INTERVAL_SECS` from then.
    pub target_set_at: i64,
    /// True while `mint_ram` and `stake` are refused.
    pub paused: bool,
    /// Bump of this account's address, kept so that nobody has to search for it again.
    pub bump: u8,
    /// Bump of the RAM mint's address.
    pub ram_bump: u8,
}

impl Config {
    /// Adds to the RAM that counts.
    ///
    /// - `amount`: RAM staked, in base units.
    ///
    /// Fails with `Overflow` past what a `u64` holds, which is more RAM than there can be.
    pub(crate) fn record_stake(&mut self, amount: u64) -> Result<()> {
        self.total_staked = self
            .total_staked
            .checked_add(amount)
            .ok_or(StakingError::Overflow)?;
        Ok(())
    }

    /// Takes away from the RAM that counts.
    ///
    /// - `amount`: RAM unstaked, in base units.
    ///
    /// Fails with `Overflow` below 0, which can't happen while the total is the sum of all
    /// positions.
    pub(crate) fn record_unstake(&mut self, amount: u64) -> Result<()> {
        self.total_staked = self
            .total_staked
            .checked_sub(amount)
            .ok_or(StakingError::Overflow)?;
        Ok(())
    }

    /// When a wait that starts now ends, in Unix seconds.
    ///
    /// Fails with `Overflow` if that doesn't fit, which no real clock and cooldown reach.
    pub(crate) fn unlock_time(&self) -> Result<i64> {
        Clock::get()?
            .unix_timestamp
            .checked_add(self.cooldown_secs)
            .ok_or(StakingError::Overflow.into())
    }
}
