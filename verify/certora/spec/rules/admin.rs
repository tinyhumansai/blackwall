//! What the authority can do. None of these instructions is given a vault, a lock or a
//! position, so all they could spoil is the config: the rules say what stays, and within
//! which bounds the rest is.

use anchor_lang::{context::Context, prelude::*};
use cvlr::prelude::*;

use super::accounts::*;
use crate::*;

/// What no instruction for the authority may change.
fn fixed(config: &Config) -> (u64, u8, u8) {
    (config.total_staked, config.bump, config.ram_bump)
}

fn authority_only() -> *mut AuthorityOnly<'static> {
    keep(AuthorityOnly {
        authority: Signer::try_from(info()).unwrap(),
        config: any(),
    })
}

macro_rules! context {
    ($accounts:expr, $bumps:expr) => {
        Context::new(&crate::ID, lend($accounts), &[], $bumps)
    };
}

#[rule]
pub fn cooldown_stays_within_its_bounds() {
    let accounts = authority_only();
    let old = &now(accounts).config;
    let (kept, target, paused) = (fixed(old), old.target, old.paused);
    let secs: i64 = nondet();
    staking::set_cooldown(context!(accounts, AuthorityOnlyBumps::default()), secs).unwrap();
    let config = &now(accounts).config;
    cvlr_assert!(config.cooldown_secs == secs);
    cvlr_assert!(secs >= 25 * 3600 && secs <= 14 * 24 * 3600);
    cvlr_assert!(fixed(config) == kept && config.target == target && config.paused == paused);
}

#[rule]
pub fn pause_changes_nothing_else() {
    let accounts = authority_only();
    let old = &now(accounts).config;
    let (kept, target, secs) = (fixed(old), old.target, old.cooldown_secs);
    let (was, since) = (old.paused, old.target_set_at);
    let paused: bool = nondet();
    staking::set_paused(context!(accounts, AuthorityOnlyBumps::default()), paused).unwrap();
    let config = &now(accounts).config;
    let time = Clock::get().unwrap().unix_timestamp;
    cvlr_assert!(config.paused == paused);
    cvlr_assert!(fixed(config) == kept);
    cvlr_assert!(config.target == target && config.cooldown_secs == secs);
    cvlr_assert!(config.target_set_at == if was && !paused { time } else { since });
}

#[rule]
pub fn target_moves_by_a_tenth_a_day() {
    let accounts = keep(SetTarget {
        authority: Signer::try_from(info()).unwrap(),
        config: any(),
        tiny_mint: any_token(),
    });
    let old = &now(accounts).config;
    let (kept, secs, paused) = (fixed(old), old.cooldown_secs, old.paused);
    let (before, since) = (old.target, old.target_set_at);
    cvlr_assume!(before <= 4_627_548_467_154 && since >= 0);
    let target: u64 = nondet();
    staking::set_target(context!(accounts, SetTargetBumps::default()), target).unwrap();
    let config = &now(accounts).config;
    let time = Clock::get().unwrap().unix_timestamp;
    cvlr_assert!(config.target == target && target >= 1_000_000);
    cvlr_assert!(target <= before + before / 10 && target >= before - before / 10);
    cvlr_assert!(time - since >= 24 * 3600 && config.target_set_at == time);
    if target > before {
        cvlr_assert!(!paused);
    }
    cvlr_assert!(fixed(config) == kept);
    cvlr_assert!(config.cooldown_secs == secs && config.paused == paused);
}
