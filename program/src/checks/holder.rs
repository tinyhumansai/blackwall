//! Who controls a lock: whoever has its NFT, and nobody else may move it.

use anchor_lang::prelude::*;
use anchor_spl::token_interface::TokenAccount;

use crate::StakingError;

/// Checks that the lock's NFT is in this token account, and that only its owner can move it.
/// The accounts struct has already checked that the account is for this NFT, and that its
/// owner signs.
///
/// - `holder_nft`: the token account.
///
/// Fails with `NotHolder` if it is empty: anyone can open an account for a mint. Fails with
/// `Listed` if it has a delegate. Marketplaces list that way, and the lock could be emptied in
/// the moment before it sells.
pub(crate) fn check_holder(holder_nft: &TokenAccount) -> Result<()> {
    require!(holder_nft.amount == 1, StakingError::NotHolder);
    require!(holder_nft.delegate.is_none(), StakingError::Listed);
    Ok(())
}
