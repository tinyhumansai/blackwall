//! `set_cooldown`: how long a burn or an unstake waits.

use anchor_lang::prelude::*;

use super::AuthorityOnly;
use crate::checks::check_cooldown;

/// Sets the wait for later burns and unstakes. Those already waiting keep their time, but
/// someone who burns or unstakes again gets the new wait for all of it.
///
/// - `cooldown_secs`: the new wait, in seconds.
///
/// Fails with `BadCooldown` outside 25 hours to 14 days.
pub(crate) fn set_cooldown(ctx: Context<AuthorityOnly>, cooldown_secs: i64) -> Result<()> {
    check_cooldown(cooldown_secs)?;
    ctx.accounts.config.cooldown_secs = cooldown_secs;
    Ok(())
}
