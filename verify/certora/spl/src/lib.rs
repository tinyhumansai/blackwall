//! `anchor-spl` with a model in place of each token program call the staking program
//! makes. A call moves exactly `amount`, or the transaction fails: what Token-2022 does
//! for mints without a fee, a hook or a freeze authority, and `initialize` accepts no
//! others. Authorities, mints and frozen accounts are the token program's to check, so
//! the model ignores them, which only allows more.

pub use real::*;

pub mod token_interface {
    pub use real::token_interface::*;

    use anchor_lang::{context::CpiContext, prelude::*};
    use cvlr_solana::token::{
        spl_mint_get_supply, spl_mint_set_supply, spl_token_account_get_amount,
        spl_token_account_set_amount,
    };

    fn fail() -> Error {
        ProgramError::InsufficientFunds.into()
    }

    #[inline(always)]
    fn add(account: &AccountInfo, amount: u64) -> Result<()> {
        let after = spl_token_account_get_amount(account).checked_add(amount);
        spl_token_account_set_amount(after.ok_or_else(fail)?, account);
        Ok(())
    }

    #[inline(always)]
    fn take(account: &AccountInfo, amount: u64) -> Result<()> {
        let after = spl_token_account_get_amount(account).checked_sub(amount);
        spl_token_account_set_amount(after.ok_or_else(fail)?, account);
        Ok(())
    }

    #[inline(always)]
    pub fn transfer_checked<'info>(
        ctx: CpiContext<'_, '_, '_, 'info, TransferChecked<'info>>,
        amount: u64,
        _decimals: u8,
    ) -> Result<()> {
        take(&ctx.accounts.from, amount)?;
        add(&ctx.accounts.to, amount)
    }

    #[inline(always)]
    pub fn mint_to<'info>(
        ctx: CpiContext<'_, '_, '_, 'info, MintTo<'info>>,
        amount: u64,
    ) -> Result<()> {
        let supply = spl_mint_get_supply(&ctx.accounts.mint).checked_add(amount);
        spl_mint_set_supply(supply.ok_or_else(fail)?, &ctx.accounts.mint);
        add(&ctx.accounts.to, amount)
    }

    #[inline(always)]
    pub fn burn<'info>(
        ctx: CpiContext<'_, '_, '_, 'info, Burn<'info>>,
        amount: u64,
    ) -> Result<()> {
        let supply = spl_mint_get_supply(&ctx.accounts.mint).checked_sub(amount);
        spl_mint_set_supply(supply.ok_or_else(fail)?, &ctx.accounts.mint);
        take(&ctx.accounts.from, amount)
    }
}
