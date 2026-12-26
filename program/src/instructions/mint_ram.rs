//! `mint_ram`: locks TINY, and mints RAM for it and the NFT that holds the lock. The only way
//! new RAM is made.

use anchor_lang::prelude::*;
use anchor_spl::{
    associated_token::AssociatedToken,
    token_interface::{mint_to, Mint, MintTo, Token2022, TokenAccount, TokenInterface},
};

use crate::{
    checks::check_lock_id,
    curve,
    tokens::{issue_nft, pay_in},
    Config, Lock, RamMinted, StakingError, CONFIG_SEED, LOCK_COLLECTION_SEED, LOCK_NFT_SEED,
    LOCK_SEED, RAM_SEED, VAULT_SEED,
};

/// The accounts of `mint_ram`.
#[derive(Accounts)]
#[instruction(id: u64)]
pub struct MintRam<'info> {
    /// Who pays the TINY, and gets the RAM and the NFT. Signs for the payment, and pays the
    /// rent of what is created here, so it is writable.
    #[account(mut)]
    pub owner: Signer<'info>,
    /// The program's settings, which also sign for the RAM mint. `has_one` pins `tiny_mint`,
    /// so that nobody pays with a token of their own.
    #[account(seeds = [CONFIG_SEED], bump = config.bump, has_one = tiny_mint)]
    pub config: Box<Account<'info, Config>>,
    /// Created here: the mint of the lock's NFT, one for each owner and id. `init` refuses one
    /// that exists, so no mint ever adds to an open lock or replaces it. It has no freeze
    /// authority. Its extensions are pointers to the metadata and the membership in the mint
    /// itself, which nobody can move, and the right of the config to close it, which only
    /// `unlock` uses.
    #[account(
        init,
        payer = owner,
        seeds = [LOCK_NFT_SEED, owner.key().as_ref(), &id.to_le_bytes()],
        bump,
        mint::decimals = 0,
        mint::authority = config,
        mint::token_program = ram_token_program,
        extensions::metadata_pointer::metadata_address = nft_mint,
        extensions::group_member_pointer::member_address = nft_mint,
        extensions::close_authority::authority = config,
    )]
    pub nft_mint: Box<InterfaceAccount<'info, Mint>>,
    /// Created here: the lock, found from its NFT.
    #[account(
        init,
        payer = owner,
        space = 8 + Lock::INIT_SPACE,
        seeds = [LOCK_SEED, nft_mint.key().as_ref()],
        bump,
    )]
    pub lock: Box<Account<'info, Lock>>,
    /// Created here: the owner's associated token account, where the NFT goes. There can't be
    /// an old one, as this mint has never existed before.
    #[account(
        init,
        payer = owner,
        associated_token::mint = nft_mint,
        associated_token::authority = owner,
        associated_token::token_program = ram_token_program,
    )]
    pub owner_nft: Box<InterfaceAccount<'info, TokenAccount>>,
    /// The collection the NFT joins. Writable, because it counts its members.
    #[account(mut, seeds = [LOCK_COLLECTION_SEED], bump)]
    pub lock_collection: Box<InterfaceAccount<'info, Mint>>,
    /// The mint of TINY. The constraint makes `tiny_token_program` the one that owns it.
    #[account(mint::token_program = tiny_token_program)]
    pub tiny_mint: Box<InterfaceAccount<'info, Mint>>,
    /// The TINY vault, where the payment goes. Writable, because its balance changes.
    #[account(mut, seeds = [VAULT_SEED], bump)]
    pub vault: Box<InterfaceAccount<'info, TokenAccount>>,
    /// The owner's TINY, which pays. Any token account of theirs, writable because its
    /// balance changes.
    #[account(mut, token::mint = tiny_mint, token::authority = owner)]
    pub owner_tiny: Box<InterfaceAccount<'info, TokenAccount>>,
    /// The mint of RAM. Writable, because its supply changes. That supply sets the price.
    #[account(mut, seeds = [RAM_SEED], bump = config.ram_bump)]
    pub ram_mint: Box<InterfaceAccount<'info, Mint>>,
    /// Where the RAM goes. Any token account of the owner's, writable because its balance
    /// changes.
    #[account(mut, token::mint = ram_mint, token::authority = owner)]
    pub owner_ram: Box<InterfaceAccount<'info, TokenAccount>>,
    /// The token program of TINY: the original one or Token-2022.
    pub tiny_token_program: Interface<'info, TokenInterface>,
    /// Token-2022, which RAM and the NFT are under.
    pub ram_token_program: Program<'info, Token2022>,
    /// Creates `owner_nft`.
    pub associated_token_program: Program<'info, AssociatedToken>,
    /// Creates the accounts, and moves the rent for the metadata.
    pub system_program: Program<'info, System>,
}

/// Prices the RAM, opens the lock, takes the TINY, and mints the RAM and the NFT.
///
/// - `id`: the time now in Unix seconds, times 2^32, plus any number below that. The owner must
///   not have used it before.
/// - `ram`: RAM to mint, in base units.
/// - `max_tiny`: the most TINY to lock for all of it, in base units. Others can mint first
///   and raise the price, and this limits what that costs.
///
/// Fails with `Paused`, `BadLockId`, `ZeroAmount`, `PastCurve` or `PriceMoved`, or with another program's
/// error if the id is taken or the owner has too little TINY or SOL. Writes `RamMinted`.
pub(crate) fn mint_ram(ctx: Context<MintRam>, id: u64, ram: u64, max_tiny: u64) -> Result<()> {
    let accounts = ctx.accounts;
    require!(!accounts.config.paused, StakingError::Paused);
    check_lock_id(id, Clock::get()?.unix_timestamp)?;
    require!(ram > 0, StakingError::ZeroAmount);
    let tiny = curve::cost(accounts.ram_mint.supply, ram, accounts.config.target)?;
    require!(tiny <= max_tiny, StakingError::PriceMoved);

    let (minter, nft) = (accounts.owner.key(), accounts.nft_mint.key());
    accounts.lock.set_inner(Lock {
        nft,
        minter,
        id,
        locked: tiny,
        minted: ram,
        pending: 0,
        unlock_at: 0,
        bump: ctx.bumps.lock,
    });
    pay_in(
        accounts.tiny_token_program.key(),
        &accounts.tiny_mint,
        &accounts.owner_tiny,
        &accounts.vault,
        &accounts.owner,
        tiny,
    )?;
    issue_ram(accounts, ram)?;
    issue_nft(accounts)?;

    emit!(RamMinted {
        minter,
        nft,
        id,
        ram,
        tiny,
    });
    Ok(())
}

/// Mints RAM to the owner. The config is the mint authority, so the program signs.
///
/// - `accounts`: those of `mint_ram`.
/// - `ram`: how much, in base units.
fn issue_ram(accounts: &MintRam, ram: u64) -> Result<()> {
    let config = &accounts.config;
    mint_to(
        CpiContext::new_with_signer(
            accounts.ram_token_program.key(),
            MintTo {
                mint: accounts.ram_mint.to_account_info(),
                to: accounts.owner_ram.to_account_info(),
                authority: config.to_account_info(),
            },
            &[&[CONFIG_SEED, &[config.bump]]],
        ),
        ram,
    )
}
