//! The collection of all locks' NFTs, so that wallets and marketplaces show them together. It is
//! a mint of its own with Token-2022's group extension, and no tokens. Nothing but showing them
//! relies on it.

use anchor_lang::prelude::*;
use anchor_spl::token_2022::spl_token_2022::{
    extension::{BaseStateWithExtensions, StateWithExtensions},
    instruction::AuthorityType,
    state::Mint as MintState,
};
use anchor_spl::token_interface::{
    set_authority, token_group_initialize, token_member_initialize, SetAuthority,
    TokenGroupInitialize, TokenMemberInitialize,
};
use spl_token_group_interface::state::{TokenGroup, TokenGroupMember};

use super::{pay_rent_for, write_metadata, Metadata};
use crate::{
    Initialize, MintRam, CONFIG_SEED, LOCK_COLLECTION_MAX_SIZE, LOCK_COLLECTION_NAME,
    LOCK_COLLECTION_URI, LOCK_NFT_SYMBOL,
};

/// Names the collection, makes it a group, and gives up the right to mint tokens of it.
///
/// - `accounts`: those of `initialize`, with the config filled in and the mint just created.
///
/// Only the config can add members or change the limit, and `join_collection` is all it signs
/// for. A group without such an authority could never take a member.
///
/// Fails if the authority can't pay the rent.
pub(crate) fn start_collection(accounts: &Initialize) -> Result<()> {
    let (config, mint) = (&accounts.config, &accounts.lock_collection);
    let token_program = &accounts.ram_token_program;
    let signer: &[&[&[u8]]] = &[&[CONFIG_SEED, &[config.bump]]];
    let metadata = Metadata {
        name: LOCK_COLLECTION_NAME.into(),
        symbol: LOCK_NFT_SYMBOL,
        uri: LOCK_COLLECTION_URI.into(),
    };
    write_metadata(config, mint, &accounts.authority, token_program, metadata)?;
    let info = mint.to_account_info();
    let size = StateWithExtensions::<MintState>::unpack(&info.try_borrow_data()?)?
        .try_get_new_account_len::<TokenGroup>()?;
    pay_rent_for(mint, &accounts.authority, size)?;
    token_group_initialize(
        CpiContext::new_with_signer(
            token_program.key(),
            TokenGroupInitialize {
                program_id: token_program.to_account_info(),
                group: mint.to_account_info(),
                mint: mint.to_account_info(),
                mint_authority: config.to_account_info(),
            },
            signer,
        ),
        Some(config.key()),
        LOCK_COLLECTION_MAX_SIZE,
    )?;
    set_authority(
        CpiContext::new_with_signer(
            token_program.key(),
            SetAuthority {
                current_authority: config.to_account_info(),
                account_or_mint: mint.to_account_info(),
            },
            signer,
        ),
        AuthorityType::MintTokens,
        None,
    )
}

/// Makes a new lock's NFT a member of the collection, for good.
///
/// - `accounts`: those of `mint_ram`, while the config is still the NFT's mint authority.
///
/// Fails if the owner can't pay the rent.
pub(super) fn join_collection(accounts: &MintRam) -> Result<()> {
    let (config, mint) = (&accounts.config, &accounts.nft_mint);
    let token_program = &accounts.ram_token_program;
    let info = mint.to_account_info();
    let size = StateWithExtensions::<MintState>::unpack(&info.try_borrow_data()?)?
        .try_get_new_account_len::<TokenGroupMember>()?;
    pay_rent_for(mint, &accounts.owner, size)?;
    token_member_initialize(CpiContext::new_with_signer(
        token_program.key(),
        TokenMemberInitialize {
            program_id: token_program.to_account_info(),
            member: mint.to_account_info(),
            member_mint: mint.to_account_info(),
            member_mint_authority: config.to_account_info(),
            group: accounts.lock_collection.to_account_info(),
            group_update_authority: config.to_account_info(),
        },
        &[&[CONFIG_SEED, &[config.bump]]],
    ))
}
