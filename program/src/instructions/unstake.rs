//! `unstake`: stops RAM from counting and starts its wait. It works while paused.
//!
//! No tokens move until `withdraw`, which is why no token account is needed here.

use anchor_lang::prelude::*;

use crate::{
    checks::check_none_ready, Config, Position, StakingError, Unstaked, CONFIG_SEED, STAKE_SEED,
};

/// The accounts of `unstake`.
#[derive(Accounts)]
pub struct Unstake<'info> {
    /// Whose position it is. Signs. The agent can't unstake.
    pub owner: Signer<'info>,
    /// The program's settings and totals. Writable, because `total_staked` changes.
    #[account(mut, seeds = [CONFIG_SEED], bump = config.bump)]
    pub config: Account<'info, Config>,
    /// The owner's position. Writable, because its amounts change. The signer's address is in
    /// the seeds, so nobody can pass another's. The agent comes from
    /// the position itself, which only `stake` creates, so it isn't an account here.
    #[account(
        mut,
        seeds = [STAKE_SEED, owner.key().as_ref(), position.agent.as_ref()],
        bump = position.bump,
    )]
    pub position: Account<'info, Position>,
}

/// Moves RAM from what counts to what cools down.
///
/// - `amount`: RAM to unstake, in base units.
///
/// Fails with `ZeroAmount`, `ClaimFirst`, `InsufficientStake`, or with `StakeTooSmall` if it
/// would leave less than 0.01 RAM but not nothing. Writes `Unstaked`.
pub(crate) fn unstake(ctx: Context<Unstake>, amount: u64) -> Result<()> {
    let Unstake {
        config, position, ..
    } = ctx.accounts;
    require!(amount > 0, StakingError::ZeroAmount);
    let unlock_at = config.unlock_time()?;
    // One clock serves all that cools down here, so this must come before it is set again.
    check_none_ready(position.pending, position.unlock_at)?;
    position.record_unstake(amount, unlock_at)?;
    config.record_unstake(amount)?;

    emit!(Unstaked {
        owner: position.owner,
        agent: position.agent,
        amount,
        unlock_at,
    });
    Ok(())
}
