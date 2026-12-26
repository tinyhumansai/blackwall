//! TINY locked by one mint, and the RAM to burn to free it.
//!
//! Every mint makes its own lock, and locks never mix. Each is held as an NFT, and what is
//! in it goes wherever the NFT goes. So each gives back what its own mint paid, whatever the
//! price does and whoever else comes or goes.

use anchor_lang::prelude::*;

use crate::{checks::check_pending, StakingError};

/// TINY locked by one mint, at `[b"lock", nft]`. Whoever holds the NFT controls it, so no
/// field says who that is.
#[account]
#[derive(InitSpace)]
pub struct Lock {
    /// The mint of the lock's NFT.
    pub nft: Pubkey,
    /// Who minted. Only for the record: it gives them no power.
    pub minter: Pubkey,
    /// Tells this minter's locks apart. They chose it.
    pub id: u64,
    /// TINY locked for `minted`, in base units, without `pending`.
    pub locked: u64,
    /// RAM minted and not yet burned here, in base units.
    pub minted: u64,
    /// TINY freed and cooling down, in base units.
    pub pending: u64,
    /// When all of `pending` can be unlocked, in Unix seconds. Means nothing while
    /// `pending` is 0.
    pub unlock_at: i64,
    /// Bump of this account's address.
    pub bump: u8,
}

impl Lock {
    /// Frees the TINY for some of the RAM and starts its wait. What was already cooling down
    /// joins it, and waits as long. The caller has checked that none of that was ready.
    ///
    /// - `ram`: RAM that is burned, in base units, more than 0.
    /// - `min_tiny`: the least TINY the burner accepts, in base units.
    /// - `unlock_at`: when the wait ends, in Unix seconds.
    ///
    /// Returns the TINY it freed, in base units: `locked * ram / minted`, rounded down. The
    /// rounding stays in the lock, and burning the last of `minted` frees all of `locked`.
    ///
    /// Fails with `MoreThanMinted` if the lock owes less RAM, and with `FreesLess` if it
    /// would free less than `min_tiny`.
    pub(crate) fn free(&mut self, ram: u64, min_tiny: u64, unlock_at: i64) -> Result<u64> {
        // Also keeps the division from being by 0, as `ram` is more than 0.
        require!(ram <= self.minted, StakingError::MoreThanMinted);
        // Never zero: a mint locks at least 1,000,000 per unit of RAM, and rounding down
        // here only raises what is left per unit.
        let share = u128::from(self.locked) * u128::from(ram) / u128::from(self.minted);
        let tiny = u64::try_from(share).map_err(|_| StakingError::Overflow)?;
        require!(tiny >= min_tiny, StakingError::FreesLess);
        self.minted -= ram;
        self.locked -= tiny;
        self.pending = self
            .pending
            .checked_add(tiny)
            .ok_or(StakingError::Overflow)?;
        self.unlock_at = unlock_at;
        Ok(tiny)
    }

    /// Empties `pending`, once its wait is over.
    ///
    /// Returns the TINY to pay out, in base units. Fails with `ZeroAmount` if there is none,
    /// and with `CoolingDown` before `unlock_at`.
    pub(crate) fn take_pending(&mut self) -> Result<u64> {
        check_pending(self.pending, self.unlock_at)?;
        Ok(std::mem::take(&mut self.pending))
    }

    /// Whether nothing is left: no TINY, and no RAM owed.
    pub(crate) fn is_empty(&self) -> bool {
        self.locked == 0 && self.minted == 0 && self.pending == 0
    }
}
