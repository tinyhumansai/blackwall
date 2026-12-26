//! `withdraw`: returns unstaked RAM once the wait is over. The only way RAM leaves the vault.
//! It works while paused.

use anchor_lang::prelude::*;
use anchor_spl::token_interface::{Mint, Token2022, TokenAccount};

use crate::{
    tokens::pay_out, Config, Position, Withdrawn, CONFIG_SEED, RAM_SEED, RAM_VAULT_SEED, STAKE_SEED,
};

/// The accounts of `withdraw`.
#[derive(Accounts)]
pub struct Withdraw<'info> {
    /// Whose RAM it is. Signs, so that nobody else chooses when and where it goes. Writable,
    /// because it gets the rent of a position that closes.
    #[account(mut)]
    pub owner: Signer<'info>,
    /// Signs for the vault. Not writable: `unstake` already took the RAM out of
    /// `total_staked`.
    #[account(seeds = [CONFIG_SEED], bump = config.bump)]
    pub config: Account<'info, Config>,
    /// The owner's position. Writable, because it is emptied and maybe closed. The signer's
    /// address is in the seeds, so nobody can pass another's.
    #[account(
        mut,
        seeds = [STAKE_SEED, owner.key().as_ref(), position.agent.as_ref()],
        bump = position.bump,
    )]
    pub position: Account<'info, Position>,
    /// The mint of RAM, which the transfer names.
    #[account(seeds = [RAM_SEED], bump = config.ram_bump)]
    pub ram_mint: InterfaceAccount<'info, Mint>,
    /// The RAM vault, which pays. Writable, because its balance changes.
    #[account(mut, seeds = [RAM_VAULT_SEED], bump)]
    pub ram_vault: InterfaceAccount<'info, TokenAccount>,
    /// Where the RAM goes. Any token account of the owner's, so one that can't be paid into
    /// never traps it. Writable, because its balance changes.
    #[account(mut, token::mint = ram_mint, token::authority = owner)]
    pub owner_ram: InterfaceAccount<'info, TokenAccount>,
    /// Token-2022, which moves the RAM.
    pub ram_token_program: Program<'info, Token2022>,
}

/// Pays out all the RAM that cooled down. If none is staked either, it closes the position,
/// whose rent goes to the owner.
///
/// Fails with `ZeroAmount` if nothing is cooling down, and with `CoolingDown` before the wait
/// is over. Writes `Withdrawn`.
pub(crate) fn withdraw(ctx: Context<Withdraw>) -> Result<()> {
    let accounts = ctx.accounts;
    let amount = accounts.position.take_pending()?;

    pay_out(
        &accounts.config,
        accounts.ram_token_program.key(),
        &accounts.ram_mint,
        &accounts.ram_vault,
        &accounts.owner_ram,
        amount,
    )?;

    let position = &accounts.position;
    emit!(Withdrawn {
        owner: position.owner,
        agent: position.agent,
        amount,
    });
    // Last, as in `unlock`.
    if position.staked == 0 {
        position.close(accounts.owner.to_account_info())?;
    }
    Ok(())
}
