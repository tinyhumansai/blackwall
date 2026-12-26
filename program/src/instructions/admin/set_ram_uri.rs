//! `set_ram_uri`: changes the link in the RAM mint's metadata. Indexers keep the picture they
//! found under a link, so a new picture needs a new link.

use anchor_lang::prelude::*;
use anchor_spl::token_interface::{Mint, Token2022};

use crate::{
    tokens::change_uri, Config, StakingError, CONFIG_SEED, MAX_RAM_URI_LEN, RAM_SEED, RAM_URI_START,
};

/// The accounts of `set_ram_uri`.
#[derive(Accounts)]
pub struct SetRamUri<'info> {
    /// The authority in `config`. Signs, and pays the rent if the mint grows, so it is
    /// writable.
    #[account(mut)]
    pub authority: Signer<'info>,
    /// The program's settings. It doesn't change, but signs for the metadata. `has_one` keeps
    /// everyone but the authority out.
    #[account(seeds = [CONFIG_SEED], bump = config.bump, has_one = authority)]
    pub config: Account<'info, Config>,
    /// The mint of RAM. Writable, because the metadata is in it. The config could sign for
    /// the NFT of any lock too, and the seeds are what keeps those out.
    #[account(mut, seeds = [RAM_SEED], bump = config.ram_bump)]
    pub ram_mint: InterfaceAccount<'info, Mint>,
    /// Token-2022, which RAM is always under.
    pub ram_token_program: Program<'info, Token2022>,
    /// Moves the rent.
    pub system_program: Program<'info, System>,
}

/// Changes the link, and nothing else of the mint. It works while paused.
///
/// - `uri`: the new link, on our own site.
///
/// Fails with `BadUriStart` for a link to anywhere else, with `UriTooLong` above 100 bytes,
/// or with the system program's error if the authority can't pay the rent.
pub(crate) fn set_ram_uri(ctx: Context<SetRamUri>, uri: String) -> Result<()> {
    require!(uri.starts_with(RAM_URI_START), StakingError::BadUriStart);
    require!(uri.len() <= MAX_RAM_URI_LEN, StakingError::UriTooLong);
    let accounts = ctx.accounts;
    change_uri(
        &accounts.config,
        &accounts.ram_mint,
        &accounts.authority,
        &accounts.ram_token_program,
        uri,
    )
}
