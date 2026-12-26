//! Limits on the numbers the authority chooses in `initialize`, `set_cooldown` and
//! `set_target`.

use anchor_lang::prelude::*;

use crate::{curve, StakingError, MAX_COOLDOWN_SECS, MIN_COOLDOWN_SECS, MIN_TARGET};

/// Checks the wait before tokens can be taken out.
///
/// - `secs`: the wait in seconds.
///
/// Fails with `BadCooldown` outside 25 hours to 14 days.
pub(crate) fn check_cooldown(secs: i64) -> Result<()> {
    require!(
        (MIN_COOLDOWN_SECS..=MAX_COOLDOWN_SECS).contains(&secs),
        StakingError::BadCooldown
    );
    Ok(())
}

/// Checks the lowest target. It holds for every move, up or down.
///
/// - `target`: the RAM supply the curve aims for, in base units.
///
/// Fails with `TargetTooLow` below 1 RAM.
pub(crate) fn check_target_floor(target: u64) -> Result<()> {
    require!(target >= MIN_TARGET, StakingError::TargetTooLow);
    Ok(())
}

/// Checks the highest target: minting all the way to it must take at most half of all TINY.
/// A target too large for the maths is also too high.
///
/// - `target`: the RAM supply the curve aims for, in base units. Not 0.
/// - `tiny_supply`: all the TINY there is, in base units. `check_mint` has made sure that
///   there can't be more later. There can be less.
///
/// Fails with `TargetTooHigh`.
pub(crate) fn check_target_cap(target: u64, tiny_supply: u64) -> Result<()> {
    require!(
        curve::cost(0, target, target).is_ok_and(|tiny| tiny <= tiny_supply / 2),
        StakingError::TargetTooHigh
    );
    Ok(())
}
