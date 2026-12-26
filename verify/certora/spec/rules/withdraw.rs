//! `withdraw`: RAM leaves its vault only after the wait, and exactly what was pending.
//! That only the owner can ask for it is in the accounts struct, which no rule covers.

use anchor_lang::{context::Context, prelude::*};
use cvlr::prelude::*;
use cvlr_solana::token::spl_token_account_get_amount;

use super::accounts::*;
use crate::{staking, Withdraw, WithdrawBumps};

#[rule]
pub fn withdraw_waits_and_pays_what_is_pending() {
    let accounts = keep(Withdraw {
        owner: Signer::try_from(info()).unwrap(),
        config: any(),
        position: any(),
        ram_mint: any_token(),
        ram_vault: any_token(),
        owner_ram: any_token(),
        ram_token_program: Program::try_from(info()).unwrap(),
    });
    let old = now(accounts);
    let vault = old.ram_vault.to_account_info();
    let paid = old.owner_ram.to_account_info();
    cvlr_assume!(vault.key != paid.key);
    let (pending, unlock_at) = (old.position.pending, old.position.unlock_at);
    let staked = old.position.staked;
    let before = (
        spl_token_account_get_amount(&vault),
        spl_token_account_get_amount(&paid),
    );

    staking::withdraw(Context::new(
        &crate::ID,
        lend(accounts),
        &[],
        WithdrawBumps::default(),
    ))
    .unwrap();

    let after = (
        spl_token_account_get_amount(&vault),
        spl_token_account_get_amount(&paid),
    );
    cvlr_assert!(pending > 0);
    cvlr_assert!(Clock::get().unwrap().unix_timestamp >= unlock_at);
    cvlr_assert!(before.0 - after.0 == pending);
    cvlr_assert!(after.1 - before.1 == pending);
    let position = &now(accounts).position;
    cvlr_assert!(position.pending == 0);
    cvlr_assert!(position.staked == staked);
}
