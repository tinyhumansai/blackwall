//! Moving tokens into and out of the two vaults, for TINY and RAM alike.
//!
//! Both use `transfer_checked`, which also tells the token program the mint and its
//! decimals. Neither token can take a fee or call other code on a transfer: `check_mint`
//! refuses such a TINY, and RAM isn't made that way. So what is sent is what arrives.

use anchor_lang::prelude::*;
use anchor_spl::token_interface::{transfer_checked, Mint, TokenAccount, TransferChecked};

use crate::{Config, CONFIG_SEED};

/// Moves tokens from their owner into a vault. The owner signed the transaction.
///
/// - `token_program`: the token program of `mint`.
/// - `mint`: TINY or RAM.
/// - `from`: the owner's token account.
/// - `vault`: the vault for `mint`.
/// - `owner`: who pays, and signs.
/// - `amount`: how much, in base units.
///
/// Fails with the token program's error, for one if `from` holds less than `amount`.
pub(crate) fn pay_in<'info>(
    token_program: Pubkey,
    mint: &InterfaceAccount<'info, Mint>,
    from: &InterfaceAccount<'info, TokenAccount>,
    vault: &InterfaceAccount<'info, TokenAccount>,
    owner: &Signer<'info>,
    amount: u64,
) -> Result<()> {
    transfer_checked(
        CpiContext::new(
            token_program,
            TransferChecked {
                from: from.to_account_info(),
                mint: mint.to_account_info(),
                to: vault.to_account_info(),
                authority: owner.to_account_info(),
            },
        ),
        amount,
        mint.decimals,
    )
}

/// Moves tokens from a vault to their owner. This is the only way out of either vault, and
/// only `unlock` and `withdraw` use it.
///
/// - `config`: the vaults' authority, which signs.
/// - `token_program`: the token program of `mint`.
/// - `mint`: TINY or RAM.
/// - `vault`: the vault for `mint`.
/// - `to`: the owner's token account.
/// - `amount`: how much, in base units.
///
/// Fails with the token program's error, for one if `to` only takes transfers with a memo.
pub(crate) fn pay_out<'info>(
    config: &Account<'info, Config>,
    token_program: Pubkey,
    mint: &InterfaceAccount<'info, Mint>,
    vault: &InterfaceAccount<'info, TokenAccount>,
    to: &InterfaceAccount<'info, TokenAccount>,
    amount: u64,
) -> Result<()> {
    transfer_checked(
        CpiContext::new_with_signer(
            token_program,
            TransferChecked {
                from: vault.to_account_info(),
                mint: mint.to_account_info(),
                to: to.to_account_info(),
                authority: config.to_account_info(),
            },
            &[&[CONFIG_SEED, &[config.bump]]],
        ),
        amount,
        mint.decimals,
    )
}
