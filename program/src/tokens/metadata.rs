//! The name, symbol and link that Token-2022 keeps in a mint itself: the RAM mint's, those of
//! each lock's NFT and those of their collection. They are written once. After that only the RAM mint's link can
//! change, with `set_ram_uri`.

use anchor_lang::prelude::*;
use anchor_lang::system_program::{self, transfer, Transfer};
use anchor_spl::compat::spl_token_metadata_interface::state::{Field, TokenMetadata};
use anchor_spl::token_2022::spl_token_2022::{
    extension::{BaseStateWithExtensions, StateWithExtensions},
    state::Mint as MintState,
};
use anchor_spl::token_interface::{
    token_metadata_initialize, token_metadata_update_field, Mint, Token2022,
    TokenMetadataInitialize, TokenMetadataUpdateField,
};

use crate::{Config, CONFIG_SEED};

/// What to write.
pub(crate) struct Metadata {
    /// The name wallets show.
    pub name: String,
    /// The short name wallets show.
    pub symbol: &'static str,
    /// Where they find a description and a picture.
    pub uri: String,
}

/// Writes metadata into a new mint. The config is set as the one who can change it, and
/// only signs for that in `change_uri`.
///
/// - `config`: the mint authority, which signs.
/// - `mint`: the mint, with a metadata pointer to itself.
/// - `payer`: pays the rent, and signed the transaction.
/// - `token_program`: Token-2022.
/// - `metadata`: what to write.
///
/// Fails with the system program's error if the payer has too little SOL.
pub(crate) fn write_metadata<'info>(
    config: &Account<'info, Config>,
    mint: &InterfaceAccount<'info, Mint>,
    payer: &Signer<'info>,
    token_program: &Program<'info, Token2022>,
    metadata: Metadata,
) -> Result<()> {
    let metadata = TokenMetadata {
        name: metadata.name,
        symbol: metadata.symbol.into(),
        uri: metadata.uri,
        ..Default::default()
    };
    pay_for_metadata(mint, payer, &metadata)?;
    token_metadata_initialize(
        CpiContext::new_with_signer(
            token_program.key(),
            TokenMetadataInitialize {
                program_id: token_program.to_account_info(),
                metadata: mint.to_account_info(),
                update_authority: config.to_account_info(),
                mint_authority: config.to_account_info(),
                mint: mint.to_account_info(),
            },
            &[&[CONFIG_SEED, &[config.bump]]],
        ),
        metadata.name,
        metadata.symbol,
        metadata.uri,
    )
}

/// Changes the link in a mint's metadata and keeps the rest.
///
/// - `config`: the metadata's update authority, which signs.
/// - `mint`: the mint. The caller has checked which one it is.
/// - `payer`: pays the rent if the mint grows, and signed the transaction.
/// - `token_program`: Token-2022.
/// - `uri`: the new link.
///
/// Rent that a shorter link no longer needs stays in the mint, for a longer one later. Fails
/// with the system program's error if the payer has too little SOL.
pub(crate) fn change_uri<'info>(
    config: &Account<'info, Config>,
    mint: &InterfaceAccount<'info, Mint>,
    payer: &Signer<'info>,
    token_program: &Program<'info, Token2022>,
    uri: String,
) -> Result<()> {
    let mut metadata = read_metadata(mint)?;
    metadata.uri = uri;
    pay_for_metadata(mint, payer, &metadata)?;
    token_metadata_update_field(
        CpiContext::new_with_signer(
            token_program.key(),
            TokenMetadataUpdateField {
                program_id: token_program.to_account_info(),
                metadata: mint.to_account_info(),
                update_authority: config.to_account_info(),
            },
            &[&[CONFIG_SEED, &[config.bump]]],
        ),
        Field::Uri,
        metadata.uri,
    )
}

/// The metadata in a mint, all of it.
///
/// - `mint`: the mint.
///
/// Fails with Token-2022's error if there is none, which can't happen after `initialize`.
fn read_metadata(mint: &InterfaceAccount<Mint>) -> Result<TokenMetadata> {
    let mint = mint.to_account_info();
    let data = mint.try_borrow_data()?;
    let state = StateWithExtensions::<MintState>::unpack(&data)?;
    Ok(state.get_variable_len_extension::<TokenMetadata>()?)
}

/// Pays the rent for the metadata.
///
/// - `mint`: the mint, still without this metadata.
/// - `payer`: who pays.
/// - `metadata`: what is about to be written.
///
/// Fails with the system program's error if the payer has too little SOL.
fn pay_for_metadata<'info>(
    mint: &InterfaceAccount<'info, Mint>,
    payer: &Signer<'info>,
    metadata: &TokenMetadata,
) -> Result<()> {
    // The library's own length, because Token-2022 adds 2 bytes to one that would be the
    // same as a multisig account's.
    let size =
        StateWithExtensions::<MintState>::unpack(&mint.to_account_info().try_borrow_data()?)?
            .try_get_new_account_len_for_variable_len_extension(metadata)?;
    pay_rent_for(mint, payer, size)
}

/// Pays the rent for a mint that is about to grow. Token-2022 makes it longer when it writes
/// to it, but doesn't pay for that.
///
/// - `mint`: the mint.
/// - `payer`: who pays.
/// - `size`: how long the mint is going to be, in bytes.
///
/// Fails with the system program's error if the payer has too little SOL.
pub(super) fn pay_rent_for<'info>(
    mint: &InterfaceAccount<'info, Mint>,
    payer: &Signer<'info>,
    size: usize,
) -> Result<()> {
    let mint = mint.to_account_info();
    let rent = Rent::get()?.minimum_balance(size);
    // Someone may have sent SOL to this address before. Then less is missing, or nothing.
    let missing = rent.saturating_sub(mint.lamports());
    transfer(
        CpiContext::new(
            system_program::ID,
            Transfer {
                from: payer.to_account_info(),
                to: mint,
            },
        ),
        missing,
    )
}
