//! `set_target`: moves the curve, and with it the price of the next RAM.

use anchor_lang::prelude::*;
use anchor_spl::token_interface::Mint;

use crate::{
    checks::{check_target_cap, check_target_floor},
    Config, StakingError, TargetSet, CONFIG_SEED, TARGET_INTERVAL_SECS,
};

/// The accounts of `set_target`.
#[derive(Accounts)]
pub struct SetTarget<'info> {
    /// The authority in `config`. Signs, and that is all.
    pub authority: Signer<'info>,
    /// The program's settings. Writable, because the target is one. The first `has_one` keeps
    /// everyone but the authority out, the second pins `tiny_mint`.
    #[account(
        mut,
        seeds = [CONFIG_SEED],
        bump = config.bump,
        has_one = authority,
        has_one = tiny_mint,
    )]
    pub config: Account<'info, Config>,
    /// The mint of TINY, whose supply limits the target.
    pub tiny_mint: InterfaceAccount<'info, Mint>,
}

/// Moves the target by a bounded step. The price moves by much more than the target does, so
/// the steps are small and far apart. Locks that are open don't change.
///
/// - `target`: the RAM supply the curve aims for, in base units. It can be below the supply
///   there is, and then RAM is dear or can't be minted.
///
/// Fails, in this order, with `TargetTooLow`, with `TargetStep` for more than a tenth, with
/// `TargetTooSoon` within 24 hours of the last move or the end of a pause, and when raising
/// it with `Paused` or `TargetTooHigh`. Writes `TargetSet`.
pub(crate) fn set_target(ctx: Context<SetTarget>, target: u64) -> Result<()> {
    let now = Clock::get()?.unix_timestamp;
    let config = &mut ctx.accounts.config;
    let old_target = config.target;
    check_target_floor(target)?;
    require!(
        u128::from(target.abs_diff(old_target)) * 10 <= u128::from(old_target),
        StakingError::TargetStep
    );
    require!(
        now.saturating_sub(config.target_set_at) >= TARGET_INTERVAL_SECS,
        StakingError::TargetTooSoon
    );
    // Lowering skips the cap, so a shrinking TINY supply can't jam it.
    if target > old_target {
        // Or the authority could make RAM cheaper while nobody else can mint.
        require!(!config.paused, StakingError::Paused);
        check_target_cap(target, ctx.accounts.tiny_mint.supply)?;
    }
    config.target = target;
    config.target_set_at = now;

    emit!(TargetSet { old_target, target });
    Ok(())
}
