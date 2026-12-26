//! Which mints can be TINY. The program holds other people's TINY, so nobody may be able
//! to freeze it, move it, tax it or stop it from being paid out.
//!
//! And nobody may be able to make more of it, because the target is limited by how much TINY
//! there is.
//!
//! `initialize` checks this once. That is enough: a mint can't get a mint or freeze authority
//! back, or other decimals or an extension that acts on its token accounts, and it can only be
//! closed and made again if it has a close authority, which is refused here.

use anchor_lang::prelude::*;
use anchor_spl::token_2022::spl_token_2022::{
    extension::{BaseStateWithExtensions, ExtensionType, StateWithExtensions},
    state::Mint as MintState,
};

use crate::{StakingError, TINY_DECIMALS};

/// Checks that a mint is safe to use as TINY.
///
/// - `mint`: the TINY mint, under either token program. The caller has checked that a
///   token program owns it.
///
/// Fails with `UnsupportedMint` if it has:
///
/// - a mint authority. `check_target_cap` measures the target against all the TINY there is,
///   which would mean nothing if more could be made.
/// - a freeze authority, which could freeze the vault.
/// - other than the 6 decimals the curve assumes.
/// - an extension that isn't listed here. The list says what is allowed, not what is
///   refused, so that extensions added to Token-2022 later are refused too. Those listed
///   only describe the token or put it in a group.
pub(crate) fn check_mint(mint: &AccountInfo) -> Result<()> {
    let data = mint.try_borrow_data()?;
    let state = StateWithExtensions::<MintState>::unpack(&data)
        .map_err(|_| error!(StakingError::UnsupportedMint))?;
    require!(
        state.base.mint_authority.is_none()
            && state.base.freeze_authority.is_none()
            && state.base.decimals == TINY_DECIMALS,
        StakingError::UnsupportedMint
    );
    let extensions = state
        .get_extension_types()
        .map_err(|_| error!(StakingError::UnsupportedMint))?;
    for extension in extensions {
        require!(
            matches!(
                extension,
                ExtensionType::MetadataPointer
                    | ExtensionType::TokenMetadata
                    | ExtensionType::GroupPointer
                    | ExtensionType::TokenGroup
                    | ExtensionType::GroupMemberPointer
                    | ExtensionType::TokenGroupMember
            ),
            StakingError::UnsupportedMint
        );
    }
    Ok(())
}
