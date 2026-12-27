//! `move_stake`: moves staked RAM from one agent to another, without the wait. It counts for the
//! new agent from the next UTC day.
//!
//! No tokens move. Allowances are daily and the first agent may have used today's, so RAM must
//! never count for two agents on one day. `Arrival` keeps the new one from getting it too early.

use anchor_lang::prelude::*;

use crate::{
    start_after, Arrival, Config, Position, StakeMoved, StakingError, ARRIVAL_SEED, CONFIG_SEED,
    STAKE_SEED,
};

/// The accounts of `move_stake`. There is no token account or vault among them.
#[derive(Accounts)]
pub struct MoveStake<'info> {
    /// Whose RAM it is and stays. Signs: neither agent can move it. Writable, because it pays the
    /// rent of what is new and gets that of what closes.
    #[account(mut)]
    pub owner: Signer<'info>,
    /// The wallet that gets the inference from now on. It doesn't sign, as in `stake`.
    ///
    /// CHECK: any address will do. Nothing is read from it or sent to it.
    pub agent: UncheckedAccount<'info>,
    /// The program's settings, for the pause. Not writable: `total_staked` stays as it is.
    #[account(seeds = [CONFIG_SEED], bump = config.bump)]
    pub config: Account<'info, Config>,
    /// The owner's position that it leaves. The signer's address is in the seeds, so nobody can
    /// pass another's.
    #[account(
        mut,
        seeds = [STAKE_SEED, owner.key().as_ref(), from.agent.as_ref()],
        bump = from.bump,
    )]
    pub from: Account<'info, Position>,
    /// What came to that position before, if it has such an account. The program's own address
    /// stands for none. Leaving out one that is there only makes RAM count later than it could.
    #[account(
        mut,
        seeds = [ARRIVAL_SEED, owner.key().as_ref(), from.agent.as_ref()],
        bump = from_arrival.bump,
    )]
    pub from_arrival: Option<Account<'info, Arrival>>,
    /// The owner's position for the new agent, created if there is none open. As in `stake`,
    /// `init_if_needed` is safe here: an open one is added to, never reset. It can't be `from`:
    /// Anchor refuses the same account in both places, so nothing moves to the agent it is
    /// staked for already.
    #[account(
        init_if_needed,
        payer = owner,
        space = 8 + Position::INIT_SPACE,
        seeds = [STAKE_SEED, owner.key().as_ref(), agent.key().as_ref()],
        bump,
    )]
    pub to: Account<'info, Position>,
    /// From when that RAM counts there. Created if needed, and then kept for the next time.
    #[account(
        init_if_needed,
        payer = owner,
        space = 8 + Arrival::INIT_SPACE,
        seeds = [ARRIVAL_SEED, owner.key().as_ref(), agent.key().as_ref()],
        bump,
    )]
    pub to_arrival: Account<'info, Arrival>,
    /// Creates the accounts.
    pub system_program: Program<'info, System>,
}

/// Takes RAM out of one position's stake and adds it to another's. It stops counting for the first
/// agent at once. What cools down there stays, with its clock.
///
/// - `amount`: RAM to move, in base units.
///
/// Closes the first position if nothing is left in it, and its `Arrival` if nothing is staked
/// there. The rent of both goes to the owner.
///
/// Fails with `Paused`, `ZeroAmount`, `InsufficientStake`, or with `StakeTooSmall` if
/// it would leave less than 0.01 RAM but not nothing, or the new position would have less. Writes
/// `StakeMoved`.
pub(crate) fn move_stake(ctx: Context<MoveStake>, amount: u64) -> Result<()> {
    let accounts = ctx.accounts;
    require!(!accounts.config.paused, StakingError::Paused);
    require!(amount > 0, StakingError::ZeroAmount);
    let counts_from = start_after(Clock::get()?.unix_timestamp)?;

    let (owner, agent) = (accounts.owner.key(), accounts.agent.key());
    accounts.from.take_staked(amount)?;
    if let Some(arrival) = &mut accounts.from_arrival {
        arrival.take(amount);
    }
    accounts.to.open(owner, agent, ctx.bumps.to);
    accounts.to.record_stake(amount)?;
    accounts.to_arrival.open(owner, agent, ctx.bumps.to_arrival);
    accounts.to_arrival.add(amount, counts_from)?;

    let from = &accounts.from;
    emit!(StakeMoved {
        owner,
        from: from.agent,
        to: agent,
        amount,
        staked_after: accounts.to.staked,
        counts_from,
    });
    // Last, as in `unlock`. An `Arrival` is about what is staked, so without that it says nothing.
    if from.staked == 0 {
        if let Some(arrival) = &accounts.from_arrival {
            arrival.close(accounts.owner.to_account_info())?;
        }
        if from.pending == 0 {
            from.close(accounts.owner.to_account_info())?;
        }
    }
    Ok(())
}
