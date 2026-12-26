//! `set_paused`: stops people from getting in, never from getting out.

use anchor_lang::prelude::*;

use super::AuthorityOnly;

/// Pauses or resumes `mint_ram` and `stake`. Apart from raising the target, nothing else
/// looks at it.
///
/// - `paused`: true to pause, false to resume.
///
/// Opening again starts the target's interval, so that the authority can't open, raise the
/// target and mint before anyone else can. Saying it is open when it is changes nothing.
///
/// Never fails for the authority.
pub(crate) fn set_paused(ctx: Context<AuthorityOnly>, paused: bool) -> Result<()> {
    let config = &mut ctx.accounts.config;
    if config.paused && !paused {
        config.target_set_at = Clock::get()?.unix_timestamp;
    }
    config.paused = paused;
    Ok(())
}
