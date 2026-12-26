//! `anchor-spl` with a model in place of each token program call the staking program
//! makes. A call moves exactly `amount`, or the transaction fails: what Token-2022 does
//! for mints without a fee, a hook or a freeze authority, and `initialize` accepts no
//! others. Authorities, mints and frozen accounts are the token program's to check, so
//! the model ignores them, which only allows more.
//!
//! `TokenAccount` and `Mint` are read straight from where their fields are, without the
//! token program's checks of the rest, which also only allows more. They have just the
//! fields the program uses, so it can't use another without this being told.

pub use real::*;

pub mod token_interface {
    pub use real::token_interface::*;

    use anchor_lang::{
        context::CpiContext, prelude::*, solana_program::program_option::COption,
        AccountDeserialize, AccountSerialize, Owners,
    };
    use cvlr_solana::token::{
        spl_mint_get_supply, spl_mint_set_supply, spl_token_account_get_amount,
        spl_token_account_set_amount,
    };

    static IDS: [Pubkey; 2] = [real::token::ID, real::token_2022::ID];

    /// The field at `at`. `try_deserialize_unchecked` has looked at the length.
    #[inline(always)]
    fn read<T: Copy>(data: &[u8], at: usize) -> T {
        unsafe { data.as_ptr().add(at).cast::<T>().read_unaligned() }
    }

    /// A key that may be there. Token-2022 refuses a tag that isn't 0 or 1, and `COption` has
    /// the same layout as its bytes. Without a branch, which would double the paths.
    #[inline(always)]
    fn read_option(data: &[u8], at: usize) -> COption<Pubkey> {
        cvlr::cvlr_assume!(read::<u32>(data, at) <= 1);
        read(data, at)
    }

    const _: () = assert!(std::mem::size_of::<COption<Pubkey>>() == 36);

    macro_rules! read_from {
        ($name:ident, $len:literal, $data:ident, $fields:expr) => {
            impl AccountDeserialize for $name {
                #[inline(always)]
                fn try_deserialize_unchecked(buf: &mut &[u8]) -> Result<Self> {
                    let $data: &[u8] = buf;
                    if $data.len() < $len {
                        return Err(ProgramError::InvalidAccountData.into());
                    }
                    Ok($fields)
                }
            }
            impl AccountSerialize for $name {}
            impl Owners for $name {
                fn owners() -> &'static [Pubkey] {
                    &IDS
                }
            }
        };
    }

    #[derive(Clone, Copy)]
    pub struct TokenAccount {
        pub mint: Pubkey,
        pub owner: Pubkey,
        pub amount: u64,
        pub delegate: COption<Pubkey>,
    }

    read_from!(
        TokenAccount,
        165,
        data,
        TokenAccount {
            mint: read(data, 0),
            owner: read(data, 32),
            amount: read(data, 64),
            delegate: read_option(data, 72),
        }
    );

    #[derive(Clone, Copy)]
    pub struct Mint {
        pub mint_authority: COption<Pubkey>,
        pub supply: u64,
        pub decimals: u8,
        pub freeze_authority: COption<Pubkey>,
    }

    read_from!(
        Mint,
        82,
        data,
        Mint {
            mint_authority: read_option(data, 0),
            supply: read(data, 36),
            decimals: read(data, 44),
            freeze_authority: read_option(data, 46),
        }
    );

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
    pub fn burn<'info>(ctx: CpiContext<'_, '_, '_, 'info, Burn<'info>>, amount: u64) -> Result<()> {
        let supply = spl_mint_get_supply(&ctx.accounts.mint).checked_sub(amount);
        spl_mint_set_supply(supply.ok_or_else(fail)?, &ctx.accounts.mint);
        take(&ctx.accounts.from, amount)
    }

    /// Rent is not modelled. Only an empty token account or an unused mint closes.
    #[inline(always)]
    pub fn close_account<'info>(
        ctx: CpiContext<'_, '_, '_, 'info, CloseAccount<'info>>,
    ) -> Result<()> {
        // A mint's supply and an account's balance are at different places. The rules read
        // the balance, and `burn` came first for both.
        let _ = ctx;
        Ok(())
    }

    /// The rules don't look at who may mint.
    #[inline(always)]
    pub fn set_authority<'info>(
        ctx: CpiContext<'_, '_, '_, 'info, SetAuthority<'info>>,
        _kind: real::token_2022::spl_token_2022::instruction::AuthorityType,
        _new: Option<Pubkey>,
    ) -> Result<()> {
        let _ = ctx;
        Ok(())
    }
}
