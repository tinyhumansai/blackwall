//! `initialize`: creates the config, both vaults, the RAM mint and the locks' collection. It works once, since they
//! have fixed addresses and can't be created twice.
//!
//! Someone could send SOL to those addresses first. That doesn't stop it.

use anchor_lang::prelude::*;
use anchor_spl::token_interface::{Mint, Token2022, TokenAccount, TokenInterface};

use crate::{
    checks::*,
    tokens::{start_collection, write_metadata, Metadata},
    Config, StakingError, CONFIG_SEED, LOCK_COLLECTION_SEED, RAM_DECIMALS, RAM_NAME, RAM_SEED,
    RAM_SYMBOL, RAM_URI, RAM_VAULT_SEED, VAULT_SEED,
};

/// The accounts of `initialize`. Until it has run, the only thing that says who may run it is
/// the program's upgrade authority, hence `program` and `program_data`.
#[derive(Accounts)]
pub struct Initialize<'info> {
    /// The upgrade authority, who becomes the program's authority. Signs, and pays the rent
    /// of everything created here, so it is writable.
    #[account(mut)]
    pub authority: Signer<'info>,
    /// Created here. `init` refuses one that exists, so settings and totals can't be reset.
    #[account(init, payer = authority, space = 8 + Config::INIT_SPACE, seeds = [CONFIG_SEED], bump)]
    pub config: Box<Account<'info, Config>>,
    /// The mint of TINY, kept in `config` for good. The handler checks that it is safe. The
    /// constraint makes `tiny_token_program` the one that owns it.
    #[account(mint::token_program = tiny_token_program)]
    pub tiny_mint: Box<InterfaceAccount<'info, Mint>>,
    /// Created here: the config's token account for all TINY, what is locked and what
    /// is cooling down.
    #[account(
        init,
        payer = authority,
        seeds = [VAULT_SEED],
        bump,
        token::mint = tiny_mint,
        token::authority = config,
        token::token_program = tiny_token_program,
    )]
    pub vault: Box<InterfaceAccount<'info, TokenAccount>>,
    /// Created here: the mint of RAM. Only the config can mint it. It has no freeze
    /// authority, and its one extension is a pointer to metadata in the mint itself, which
    /// the handler fills in.
    #[account(
        init,
        payer = authority,
        seeds = [RAM_SEED],
        bump,
        mint::decimals = RAM_DECIMALS,
        mint::authority = config,
        mint::token_program = ram_token_program,
        extensions::metadata_pointer::authority = config,
        extensions::metadata_pointer::metadata_address = ram_mint,
    )]
    pub ram_mint: Box<InterfaceAccount<'info, Mint>>,
    /// Created here: the config's token account for all staked RAM.
    #[account(
        init,
        payer = authority,
        seeds = [RAM_VAULT_SEED],
        bump,
        token::mint = ram_mint,
        token::authority = config,
        token::token_program = ram_token_program,
    )]
    pub ram_vault: Box<InterfaceAccount<'info, TokenAccount>>,
    /// Created here: the mint that stands for the collection of all locks' NFTs. It never has
    /// tokens, and nobody can close it: without it nobody could mint. Its extensions are
    /// pointers to the metadata and the group in the mint itself, which the handler fills in.
    #[account(
        init,
        payer = authority,
        seeds = [LOCK_COLLECTION_SEED],
        bump,
        mint::decimals = 0,
        mint::authority = config,
        mint::token_program = ram_token_program,
        extensions::metadata_pointer::metadata_address = lock_collection,
        extensions::group_pointer::group_address = lock_collection,
    )]
    pub lock_collection: Box<InterfaceAccount<'info, Mint>>,
    /// This program. The constraint finds its real program data account, so that nobody can
    /// pass one from a program of their own.
    #[account(constraint = program.programdata_address()? == Some(program_data.key()) @ StakingError::NotDeployer)]
    pub program: Program<'info, crate::program::Staking>,
    /// Where the loader keeps this program's upgrade authority. The constraint is what keeps
    /// everyone else from initializing first. A program that can't be upgraded any more has
    /// none, and can't be initialized.
    #[account(constraint = program_data.upgrade_authority_address == Some(authority.key()) @ StakingError::NotDeployer)]
    pub program_data: Box<Account<'info, ProgramData>>,
    /// The token program of TINY: the original one or Token-2022.
    pub tiny_token_program: Interface<'info, TokenInterface>,
    /// Token-2022, which RAM is always under.
    pub ram_token_program: Program<'info, Token2022>,
    /// Creates the accounts, and moves the rent for the metadata.
    pub system_program: Program<'info, System>,
}

/// Checks the settings, fills in the config, writes the RAM metadata and starts the collection.
///
/// - `cooldown_secs`: how long people wait to take tokens out, in seconds.
/// - `target`: the RAM supply the curve aims for at first, in base units.
///
/// Fails with `BadCooldown`, `UnsupportedMint`, `TargetTooLow` or `TargetTooHigh`, checked
/// in that order.
pub(crate) fn initialize(ctx: Context<Initialize>, cooldown_secs: i64, target: u64) -> Result<()> {
    check_cooldown(cooldown_secs)?;
    check_mint(&ctx.accounts.tiny_mint.to_account_info())?;
    // The floor comes before the cap, which divides by the target.
    check_target_floor(target)?;
    check_target_cap(target, ctx.accounts.tiny_mint.supply)?;
    ctx.accounts.config.set_inner(Config {
        authority: ctx.accounts.authority.key(),
        pending_authority: None,
        tiny_mint: ctx.accounts.tiny_mint.key(),
        cooldown_secs,
        total_staked: 0,
        target,
        target_set_at: Clock::get()?.unix_timestamp,
        paused: false,
        bump: ctx.bumps.config,
        ram_bump: ctx.bumps.ram_mint,
    });
    let accounts = ctx.accounts;
    write_metadata(
        &accounts.config,
        &accounts.ram_mint,
        &accounts.authority,
        &accounts.ram_token_program,
        Metadata {
            name: RAM_NAME.into(),
            symbol: RAM_SYMBOL,
            uri: RAM_URI.into(),
        },
    )?;
    start_collection(accounts)
}
