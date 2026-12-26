//! `unlock`: pays out the TINY that `burn_ram` freed, once the wait is over. The only way TINY
//! leaves the vault. It works while paused.

use anchor_lang::prelude::*;
use anchor_spl::token_interface::{Mint, Token2022, TokenAccount, TokenInterface};

use crate::{
    checks::check_holder,
    tokens::{destroy_nft, pay_out},
    Config, Lock, Unlocked, CONFIG_SEED, LOCK_SEED, VAULT_SEED,
};

/// The accounts of `unlock`.
#[derive(Accounts)]
pub struct Unlock<'info> {
    /// Who holds the lock's NFT, and gets the TINY. Signs, so that nobody else chooses when
    /// and where it goes. Writable, because it gets the rent of what closes.
    #[account(mut)]
    pub holder: Signer<'info>,
    /// Signs for the vault. `has_one` pins `tiny_mint`.
    #[account(seeds = [CONFIG_SEED], bump = config.bump, has_one = tiny_mint)]
    pub config: Box<Account<'info, Config>>,
    /// The lock to take TINY out of. Writable, because it is emptied and maybe closed. The
    /// seeds name its NFT, so this and `nft_mint` always belong together.
    #[account(
        mut,
        seeds = [LOCK_SEED, nft_mint.key().as_ref()],
        bump = lock.bump,
    )]
    pub lock: Box<Account<'info, Lock>>,
    /// The mint of the lock's NFT, which `lock` is found from. Writable, because the last
    /// `unlock` closes it.
    #[account(mut)]
    pub nft_mint: Box<InterfaceAccount<'info, Mint>>,
    /// The signer's token account with the NFT: any of theirs, associated or not. The
    /// constraints pin the mint and the signer, and a token program that answers for both. The
    /// handler checks that the NFT is in it. Writable, because the last `unlock` empties and
    /// closes it.
    #[account(
        mut,
        token::mint = nft_mint,
        token::authority = holder,
        token::token_program = ram_token_program,
    )]
    pub holder_nft: Box<InterfaceAccount<'info, TokenAccount>>,
    /// The mint of TINY. The constraint makes `tiny_token_program` the one that owns it.
    #[account(mint::token_program = tiny_token_program)]
    pub tiny_mint: Box<InterfaceAccount<'info, Mint>>,
    /// The TINY vault, which pays. Writable, because its balance changes.
    #[account(mut, seeds = [VAULT_SEED], bump)]
    pub vault: Box<InterfaceAccount<'info, TokenAccount>>,
    /// Where the TINY goes. Any token account of the holder's, so one that can't be paid into
    /// never traps it. Writable, because its balance changes.
    #[account(mut, token::mint = tiny_mint, token::authority = holder)]
    pub holder_tiny: Box<InterfaceAccount<'info, TokenAccount>>,
    /// The token program of TINY: the original one or Token-2022.
    pub tiny_token_program: Interface<'info, TokenInterface>,
    /// Token-2022, which the NFT is under.
    pub ram_token_program: Program<'info, Token2022>,
}

/// Pays out all the TINY that cooled down. If nothing is left in the lock, its NFT is
/// burned, and the NFT's token account, its mint and the lock close. The holder gets the rent.
///
/// Fails with `NotHolder` or `Listed`, with `ZeroAmount` if nothing is cooling down, and with
/// `CoolingDown` before the wait is over. Writes `Unlocked`.
pub(crate) fn unlock(ctx: Context<Unlock>) -> Result<()> {
    let accounts = ctx.accounts;
    check_holder(&accounts.holder_nft)?;
    let tiny = accounts.lock.take_pending()?;

    pay_out(
        &accounts.config,
        accounts.tiny_token_program.key(),
        &accounts.tiny_mint,
        &accounts.vault,
        &accounts.holder_tiny,
        tiny,
    )?;

    emit!(Unlocked {
        holder: accounts.holder.key(),
        nft: accounts.lock.nft,
        tiny,
    });
    if accounts.lock.is_empty() {
        destroy_nft(accounts)?;
        // Last: once closed, the account is the system program's, and Anchor doesn't write
        // it back.
        accounts.lock.close(accounts.holder.to_account_info())?;
    }
    Ok(())
}
