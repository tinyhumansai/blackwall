//! The life of a lock's NFT: `mint_ram` issues it, and the last `unlock` destroys it. In
//! between only the token program moves it, and this one just looks who holds it.

use anchor_lang::prelude::*;
use anchor_spl::token_2022::spl_token_2022::instruction::AuthorityType;
use anchor_spl::token_interface::{
    burn, close_account, mint_to, set_authority, Burn, CloseAccount, MintTo, SetAuthority,
};

use super::{join_collection, write_metadata, Metadata};
use crate::{MintRam, Unlock, CONFIG_SEED, LOCK_NFT_NAME, LOCK_NFT_SYMBOL, LOCK_NFT_URI};

/// Names the NFT, puts it into the collection, mints the only one there will ever be to the owner, and gives up the right
/// to mint more.
///
/// - `accounts`: those of `mint_ram`, with the NFT's mint and the owner's account for it
///   just created.
///
/// Fails if the owner can't pay the rent of what is written into the mint.
pub(crate) fn issue_nft(accounts: &MintRam) -> Result<()> {
    let (config, mint) = (&accounts.config, &accounts.nft_mint);
    let token_program = &accounts.ram_token_program;
    let signer: &[&[&[u8]]] = &[&[CONFIG_SEED, &[config.bump]]];
    let metadata = Metadata {
        name: nft_name(&mint.key()),
        symbol: LOCK_NFT_SYMBOL,
        uri: format!("{LOCK_NFT_URI}{}.json", mint.key()),
    };
    // Before the mint authority goes, since it has to sign for both.
    write_metadata(config, mint, &accounts.owner, token_program, metadata)?;
    join_collection(accounts)?;
    mint_to(
        CpiContext::new_with_signer(
            token_program.key(),
            MintTo {
                mint: mint.to_account_info(),
                to: accounts.owner_nft.to_account_info(),
                authority: config.to_account_info(),
            },
            signer,
        ),
        1,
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

/// The name of a lock's NFT, such as `RAM Lock 75jJ…cVLx`, so that people can tell theirs apart.
/// The site makes the same one.
///
/// - `mint`: the address of its mint.
fn nft_name(mint: &Pubkey) -> String {
    let address = mint.to_string();
    // An address is at least 32 characters, all of them one byte.
    let (first, last) = (&address[..4], &address[address.len() - 4..]);
    format!("{LOCK_NFT_NAME} {first}…{last}")
}

/// Burns the NFT, then closes its token account and its mint. The holder signed, and gets
/// the rent of both.
///
/// - `accounts`: those of `unlock`. The NFT is in `holder_nft`.
///
/// Fails with the token program's error if the holder's account refuses to be burned from
/// inside another program, or if somebody else has the right to close it. The holder can then
/// move the NFT to another account of theirs and try again.
pub(crate) fn destroy_nft(accounts: &Unlock) -> Result<()> {
    let (config, holder) = (&accounts.config, &accounts.holder);
    let token_program = accounts.ram_token_program.key();
    burn(
        CpiContext::new(
            token_program,
            Burn {
                mint: accounts.nft_mint.to_account_info(),
                from: accounts.holder_nft.to_account_info(),
                authority: holder.to_account_info(),
            },
        ),
        1,
    )?;
    close_account(CpiContext::new(
        token_program,
        CloseAccount {
            account: accounts.holder_nft.to_account_info(),
            destination: holder.to_account_info(),
            authority: holder.to_account_info(),
        },
    ))?;
    // Token-2022 only closes a mint with no tokens left, hence the order.
    close_account(CpiContext::new_with_signer(
        token_program,
        CloseAccount {
            account: accounts.nft_mint.to_account_info(),
            destination: holder.to_account_info(),
            authority: config.to_account_info(),
        },
        &[&[CONFIG_SEED, &[config.bump]]],
    ))
}
