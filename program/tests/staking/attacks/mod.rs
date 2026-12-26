//! Wrong accounts, wrong signers, and going around the program.

use crate::harness::*;
use staking::instruction as args;

/// Runs an instruction of the thief's with one field changed at a time, and then
/// unchanged, when it must work: otherwise every refusal could have the same other cause.
///
/// Takes the chain, the signer, the accounts, the arguments, and then `field = value =>
/// error` for each account to swap.
macro_rules! substitute {
    ($env:expr, $signer:expr, $accounts:expr, $args:expr, $($field:ident = $value:expr => $want:expr),+ $(,)?) => {
        $({
            let mut accounts = $accounts;
            accounts.$field = $value;
            let (got, text) = $env
                .call(accounts, $args, $signer)
                .expect_err(concat!("took another ", stringify!($field)));
            assert_eq!(got, $want, "{}: {text}", stringify!($field));
        })+
        // Unchanged, it works.
        $env.call($accounts, $args, $signer).unwrap();
    };
}

// After the macro, so that they can use it.
mod broken_state;
mod every_account;
mod lock_accounts;
mod ram_mint;
mod signers;
mod stake_accounts;

/// Two users who both hold TINY, RAM, a lock and a position for the same agent, and have
/// TINY and RAM ready to take out.
struct Scene {
    /// The chain, at the moment what waits is ready.
    env: Env,
    thief: User,
    victim: User,
    /// The agent both staked for.
    agent: Pubkey,
    /// A mint that isn't TINY or RAM.
    fake_mint: Pubkey,
    /// The thief's empty account of it.
    fake_tokens: Pubkey,
}

/// Sets the scene. `kind` is which token program TINY is under.
fn scene(kind: Kind) -> Scene {
    let mut env = Env::ready(kind);
    let (thief, victim) = (env.minter(10 * RAM), env.minter(10 * RAM));
    let agent = Pubkey::new_unique();
    for user in [&thief, &victim] {
        env.stake(user, &agent, 4 * RAM).unwrap();
        env.unstake(user, &agent, 2 * RAM).unwrap();
        env.burn_ram(user, 0, 2 * RAM, 0).unwrap();
    }
    env.warp(START + COOLDOWN);
    let fake_mint = env.create_mint(&[], false);
    let fake_tokens = env.token_account(kind.program(), fake_mint, &thief.pk());
    Scene {
        env,
        thief,
        victim,
        agent,
        fake_mint,
        fake_tokens,
    }
}

/// The token program that `kind` isn't.
fn other_program(kind: Kind) -> Pubkey {
    match kind {
        Kind::Legacy => Kind::Token2022.program(),
        Kind::Token2022 => Kind::Legacy.program(),
    }
}
