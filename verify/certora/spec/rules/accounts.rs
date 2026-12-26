//! Accounts with any contents. `unwrap` ends the run, so what a constructor refuses is
//! what the runtime or Anchor would refuse too.

use anchor_lang::{prelude::*, AccountDeserialize, AccountSerialize, Owner};
use cvlr_solana::cvlr_new_account_info;

/// Rules end with the run, so nothing needs to be dropped.
///
/// Returns a raw pointer because a rule looks at the accounts again after a handler has
/// had them. Borrowed any other way, the compiler could think that they hadn't changed.
pub fn keep<T>(value: T) -> *mut T {
    Box::into_raw(Box::new(value))
}

/// Read what is there now.
pub fn now<T>(kept: *mut T) -> &'static T {
    unsafe { &*kept }
}

/// For a handler to change.
pub fn lend<T>(kept: *mut T) -> &'static mut T {
    unsafe { &mut *kept }
}

pub fn info() -> &'static AccountInfo<'static> {
    now(keep(cvlr_new_account_info()))
}

/// One of the program's own accounts, read by Anchor from any bytes.
pub fn any<T>() -> Account<'static, T>
where
    T: AccountSerialize + AccountDeserialize + Owner + Clone,
{
    Account::try_from_unchecked(info()).unwrap()
}

/// A token account or a mint, read by the token program's own code from any bytes.
pub fn any_token<T>() -> InterfaceAccount<'static, T>
where
    T: AccountSerialize + AccountDeserialize + anchor_lang::CheckOwner + Clone,
{
    InterfaceAccount::try_from_unchecked(info()).unwrap()
}
