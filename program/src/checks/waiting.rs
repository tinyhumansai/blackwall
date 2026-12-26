//! The wait before tokens can be taken out. The same two checks serve RAM cooling down in
//! a `Position` and TINY cooling down in a `Lock`.
//!
//! Time is the cluster's clock, in Unix seconds. It can be off by a little, which the
//! hour above a day in `MIN_COOLDOWN_SECS` allows for.

use anchor_lang::prelude::*;

use crate::StakingError;

/// Checks that tokens can be taken out now.
///
/// - `amount`: how much waits there, in base units.
/// - `unlock_at`: when the wait ends, in Unix seconds. That second counts as over.
///
/// Fails with `ZeroAmount` if nothing waits, and with `CoolingDown` if it is too early.
pub(crate) fn check_pending(amount: u64, unlock_at: i64) -> Result<()> {
    require!(amount > 0, StakingError::ZeroAmount);
    require!(
        Clock::get()?.unix_timestamp >= unlock_at,
        StakingError::CoolingDown
    );
    Ok(())
}

/// Checks that nothing there is ready to be taken out, before a new wait starts for all
/// of it. Restarting the clock must never lock again what can already be taken out.
///
/// - `pending`: how much waits there, in base units.
/// - `unlock_at`: when the wait ends, in Unix seconds.
///
/// Fails with `ClaimFirst` if something is ready.
pub(crate) fn check_none_ready(pending: u64, unlock_at: i64) -> Result<()> {
    require!(
        pending == 0 || Clock::get()?.unix_timestamp < unlock_at,
        StakingError::ClaimFirst
    );
    Ok(())
}
