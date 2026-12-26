//! `burn_ram`: burns RAM and starts the wait of its share of a lock's TINY, which `unlock`
//! pays out. It works while paused and under any target.

use anchor_lang::prelude::*;
use anchor_spl::token_interface::{burn, Burn, Mint, Token2022, TokenAccount};

use crate::{
    checks::{check_holder, check_none_ready},
    Config, Lock, RamBurned, StakingError, CONFIG_SEED, LOCK_SEED, RAM_SEED,
};

/// The accounts of `burn_ram`.
#[derive(Accounts)]
pub struct BurnRam<'info> {
    /// Who holds the lock's NFT, and whose RAM it is. Signs for the burn.
    pub holder: Signer<'info>,
    /// The program's settings, for the length of the wait.
    #[account(seeds = [CONFIG_SEED], bump = config.bump)]
    pub config: Account<'info, Config>,
    /// The lock to free TINY in. Writable, because its amounts change. The seeds
    /// name its NFT, so this and `nft_mint` always belong together.
    #[account(
        mut,
        seeds = [LOCK_SEED, nft_mint.key().as_ref()],
        bump = lock.bump,
    )]
    pub lock: Account<'info, Lock>,
    /// The mint of the lock's NFT, which `lock` is found from.
    pub nft_mint: InterfaceAccount<'info, Mint>,
    /// The signer's token account with the NFT: any of theirs, associated or not. The
    /// constraints pin the mint and the signer, and a token program that answers for both. The
    /// handler checks that the NFT is in it.
    #[account(
        token::mint = nft_mint,
        token::authority = holder,
        token::token_program = ram_token_program,
    )]
    pub holder_nft: InterfaceAccount<'info, TokenAccount>,
    /// The mint of RAM. Writable, because its supply changes.
    #[account(mut, seeds = [RAM_SEED], bump = config.ram_bump)]
    pub ram_mint: InterfaceAccount<'info, Mint>,
    /// The RAM to burn, in any token account of the holder's, wherever it came from. Writable,
    /// because its balance changes. Staked RAM is in the vault, so it can't be burned.
    #[account(mut, token::mint = ram_mint, token::authority = holder)]
    pub holder_ram: InterfaceAccount<'info, TokenAccount>,
    /// Token-2022, which RAM and the NFT are under.
    pub ram_token_program: Program<'info, Token2022>,
}

/// Frees the TINY for the RAM, starts its wait, and burns the RAM.
///
/// - `ram`: RAM to burn, in base units.
/// - `min_tiny`: the least TINY to accept for all of it, in base units. A burn can't be
///   undone, and this stops one against the wrong lock.
///
/// Fails with `NotHolder`, `Listed`, `ZeroAmount`, `ClaimFirst`, `MoreThanMinted` or
/// `FreesLess`, or with the token program's error if the holder has too little RAM. Writes
/// `RamBurned`.
pub(crate) fn burn_ram(ctx: Context<BurnRam>, ram: u64, min_tiny: u64) -> Result<()> {
    let accounts = ctx.accounts;
    check_holder(&accounts.holder_nft)?;
    require!(ram > 0, StakingError::ZeroAmount);
    let unlock_at = accounts.config.unlock_time()?;
    // One clock serves all that cools down here, so this must come before it is set again.
    check_none_ready(accounts.lock.pending, accounts.lock.unlock_at)?;
    let tiny = accounts.lock.free(ram, min_tiny, unlock_at)?;
    destroy(accounts, ram)?;

    emit!(RamBurned {
        holder: accounts.holder.key(),
        nft: accounts.lock.nft,
        ram,
        tiny,
        unlock_at,
    });
    Ok(())
}

/// Burns the holder's RAM. The holder signed the transaction.
///
/// - `accounts`: those of `burn_ram`.
/// - `ram`: how much, in base units.
fn destroy(accounts: &BurnRam, ram: u64) -> Result<()> {
    burn(
        CpiContext::new(
            accounts.ram_token_program.key(),
            Burn {
                mint: accounts.ram_mint.to_account_info(),
                from: accounts.holder_ram.to_account_info(),
                authority: accounts.holder.to_account_info(),
            },
        ),
        ram,
    )
}
