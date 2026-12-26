//! Handing over the authority: the old one proposes, the new one accepts. In one step, a
//! mistyped address would lose the role for good. The new one signing proves that somebody
//! holds that key.

use anchor_lang::prelude::*;

use super::AuthorityOnly;
use crate::{Config, StakingError, CONFIG_SEED};

/// The accounts of `accept_authority`.
#[derive(Accounts)]
pub struct AcceptAuthority<'info> {
    /// The wallet that was proposed. Signs, to show it can. The handler checks that it is
    /// the right one.
    pub new_authority: Signer<'info>,
    /// The program's settings. Writable, because the authority in them changes.
    #[account(mut, seeds = [CONFIG_SEED], bump = config.bump)]
    pub config: Account<'info, Config>,
}

/// Names who can take over. The current authority stays until they accept, and can name
/// someone else before that.
///
/// - `new_authority`: their wallet. Not checked, since accepting proves it.
///
/// Never fails for the authority.
pub(crate) fn propose_authority(ctx: Context<AuthorityOnly>, new_authority: Pubkey) -> Result<()> {
    ctx.accounts.config.pending_authority = Some(new_authority);
    Ok(())
}

/// Makes the signer the authority, and clears the proposal so that it works only once.
///
/// Fails with `NotPendingAuthority` if the signer wasn't proposed, or nobody was.
pub(crate) fn accept_authority(ctx: Context<AcceptAuthority>) -> Result<()> {
    let config = &mut ctx.accounts.config;
    let new_authority = ctx.accounts.new_authority.key();
    require!(
        config.pending_authority == Some(new_authority),
        StakingError::NotPendingAuthority
    );
    config.authority = new_authority;
    config.pending_authority = None;
    Ok(())
}
