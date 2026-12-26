//! `stake` and `unstake`: `config.total_staked` moves with the position, and RAM goes
//! into the vault for all of it.

use anchor_lang::{context::Context, prelude::*};
use cvlr::prelude::*;
use cvlr_solana::token::spl_token_account_get_amount;

use super::accounts::*;
use crate::{staking, Stake, StakeBumps, Unstake, UnstakeBumps};

#[rule]
pub fn unstake_moves_the_total_and_starts_the_wait() {
    let accounts = keep(Unstake {
        owner: Signer::try_from(info()).unwrap(),
        config: any(),
        position: any(),
    });
    let old = now(accounts);
    let (total, staked) = (old.config.total_staked, old.position.staked);
    let (pending, unlock_at) = (old.position.pending, old.position.unlock_at);
    let cooldown = old.config.cooldown_secs;
    let amount: u64 = nondet();

    staking::unstake(
        Context::new(&crate::ID, lend(accounts), &[], UnstakeBumps::default()),
        amount,
    )
    .unwrap();

    let (position, config) = (&now(accounts).position, &now(accounts).config);
    let now = Clock::get().unwrap().unix_timestamp;
    cvlr_assert!(amount > 0 && amount <= staked);
    cvlr_assert!(position.staked == staked - amount);
    cvlr_assert!(position.pending - pending == amount);
    cvlr_assert!(total - config.total_staked == amount);
    // `ClaimFirst`: nothing that was ready is locked again.
    if pending > 0 {
        cvlr_assert!(now < unlock_at);
    }
    cvlr_assert!(position.unlock_at == now + cooldown);
    if position.staked > 0 {
        cvlr_assert!(position.staked >= crate::MIN_STAKE);
    }
}

#[rule]
pub fn stake_moves_the_total_and_fills_the_vault() {
    let accounts = keep(Stake {
        owner: Signer::try_from(info()).unwrap(),
        agent: UncheckedAccount::try_from(info()),
        config: any(),
        position: any(),
        ram_mint: any_token(),
        ram_vault: any_token(),
        owner_ram: any_token(),
        ram_token_program: Program::try_from(info()).unwrap(),
        system_program: Program::try_from(info()).unwrap(),
    });
    let old = now(accounts);
    let vault = old.ram_vault.to_account_info();
    cvlr_assume!(vault.key != old.owner_ram.to_account_info().key);
    let (total, staked) = (old.config.total_staked, old.position.staked);
    let pending = old.position.pending;
    let before = spl_token_account_get_amount(&vault);
    let amount: u64 = nondet();

    staking::stake(
        Context::new(&crate::ID, lend(accounts), &[], StakeBumps::default()),
        amount,
    )
    .unwrap();

    let (position, config) = (&now(accounts).position, &now(accounts).config);
    cvlr_assert!(!config.paused);
    cvlr_assert!(position.staked - staked == amount);
    cvlr_assert!(position.staked >= crate::MIN_STAKE);
    cvlr_assert!(position.pending == pending);
    cvlr_assert!(config.total_staked - total == amount);
    cvlr_assert!(spl_token_account_get_amount(&vault) - before == amount);
}
