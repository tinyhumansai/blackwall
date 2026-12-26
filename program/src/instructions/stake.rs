//! `stake`: moves RAM into the vault, where it counts for an agent. The server turns what
//! counts into inference.

use anchor_lang::prelude::*;
use anchor_spl::token_interface::{Mint, Token2022, TokenAccount};

use crate::{
    tokens::pay_in, Config, Position, Staked, StakingError, CONFIG_SEED, RAM_SEED, RAM_VAULT_SEED,
    STAKE_SEED,
};

/// The accounts of `stake`.
#[derive(Accounts)]
pub struct Stake<'info> {
    /// Whose RAM it is and stays. Signs for the transfer, and pays the rent of a new position,
    /// so it is writable.
    #[account(mut)]
    pub owner: Signer<'info>,
    /// The wallet that gets the inference. It doesn't sign, so that anyone can stake for any
    /// agent.
    ///
    /// CHECK: any address will do. Nothing is read from it or sent to it.
    pub agent: UncheckedAccount<'info>,
    /// The program's settings and totals. Writable, because `total_staked` changes.
    #[account(mut, seeds = [CONFIG_SEED], bump = config.bump)]
    pub config: Account<'info, Config>,
    /// The owner's position for this agent, created if there is none open. Both addresses are
    /// in the seeds, so nobody can add to another's position or stake for the wrong agent.
    ///
    /// `init_if_needed` is safe here: an open one is added to, never reset, and a closed one
    /// is empty when it is created again.
    #[account(
        init_if_needed,
        payer = owner,
        space = 8 + Position::INIT_SPACE,
        seeds = [STAKE_SEED, owner.key().as_ref(), agent.key().as_ref()],
        bump,
    )]
    pub position: Account<'info, Position>,
    /// The mint of RAM, which the transfer names.
    #[account(seeds = [RAM_SEED], bump = config.ram_bump)]
    pub ram_mint: InterfaceAccount<'info, Mint>,
    /// The RAM vault, where the stake goes. Writable, because its balance changes.
    #[account(mut, seeds = [RAM_VAULT_SEED], bump)]
    pub ram_vault: InterfaceAccount<'info, TokenAccount>,
    /// The RAM to stake, in any token account of the owner's. Writable, because its balance
    /// changes.
    #[account(mut, token::mint = ram_mint, token::authority = owner)]
    pub owner_ram: InterfaceAccount<'info, TokenAccount>,
    /// Token-2022, which moves the RAM.
    pub ram_token_program: Program<'info, Token2022>,
    /// Creates the position.
    pub system_program: Program<'info, System>,
}

/// Adds RAM to the position and moves it into the vault. It counts at once, and it leaves
/// the clock of anything cooling down there alone.
///
/// - `amount`: RAM to stake, in base units.
///
/// Fails with `Paused`, `ZeroAmount`, with `StakeTooSmall` if the position would still hold
/// less than 0.01 RAM, or with the token program's error if the owner has too little RAM.
/// Writes `Staked`.
pub(crate) fn stake(ctx: Context<Stake>, amount: u64) -> Result<()> {
    let accounts = ctx.accounts;
    require!(!accounts.config.paused, StakingError::Paused);
    require!(amount > 0, StakingError::ZeroAmount);

    let (owner, agent) = (accounts.owner.key(), accounts.agent.key());
    accounts.position.open(owner, agent, ctx.bumps.position);
    accounts.position.record_stake(amount)?;
    accounts.config.record_stake(amount)?;

    pay_in(
        accounts.ram_token_program.key(),
        &accounts.ram_mint,
        &accounts.owner_ram,
        &accounts.ram_vault,
        &accounts.owner,
        amount,
    )?;

    emit!(Staked {
        owner,
        agent,
        amount,
        staked_after: accounts.position.staked,
    });
    Ok(())
}
