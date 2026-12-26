//! Whether an id may name a new lock.

use anchor_lang::prelude::*;

use crate::{StakingError, LOCK_ID_WINDOW_SECS};

/// Checks the time in a new lock's id: the first 32 bits, in Unix seconds. The other 32 are the
/// minter's, to tell apart what they open in the same second.
///
/// The address of a lock and its NFT come from the id, and are free again once both have
/// closed. That takes longer than an id works, so no address is ever used for two locks. The
/// assertion next to `LOCK_ID_WINDOW_SECS` keeps it that way.
///
/// - `id`: the id the minter chose.
/// - `now`: the chain's clock, in Unix seconds. Not cut to 32 bits, which would let old ids
///   work again after 2106. Instead nobody can mint from then on.
///
/// Fails with `BadLockId` if the two are further apart than the window.
pub(crate) fn check_lock_id(id: u64, now: i64) -> Result<()> {
    let time = i64::from((id >> 32) as u32);
    require!(
        now.abs_diff(time) <= LOCK_ID_WINDOW_SECS as u64,
        StakingError::BadLockId
    );
    Ok(())
}
