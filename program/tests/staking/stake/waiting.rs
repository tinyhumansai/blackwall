//! The way in and out, and the wait between them.

use super::*;

#[test]
fn stake_unstake_withdraw_returns_exactly_the_stake() {
    for kind in BOTH {
        let mut env = Env::ready(kind);
        let user = env.minter(RAM);
        let (owner, agent) = (user.pk(), user.pk());
        let pool = env.balance(&vault_key());

        let meta = env.stake(&user, &agent, 6 * MIN).unwrap();
        emitted(
            &meta,
            staking::Staked {
                owner,
                agent,
                amount: 6 * MIN,
                staked_after: 6 * MIN,
            },
        );
        let meta = env.stake(&user, &agent, 4 * MIN).unwrap();
        emitted(
            &meta,
            staking::Staked {
                owner,
                agent,
                amount: 4 * MIN,
                staked_after: 10 * MIN,
            },
        );
        let position = env.position(&owner, &agent);
        assert_eq!((position.staked, position.pending), (10 * MIN, 0));
        assert_eq!(env.balance(&ram_vault_key()), 10 * MIN);
        assert_eq!(env.balance(&user.ram), RAM - 10 * MIN);
        assert_eq!(env.config().total_staked, 10 * MIN);

        let meta = env.unstake(&user, &agent, 10 * MIN).unwrap();
        let unlock_at = START + COOLDOWN;
        emitted(
            &meta,
            staking::Unstaked {
                owner,
                agent,
                amount: 10 * MIN,
                unlock_at,
            },
        );
        assert_eq!(env.config().total_staked, 0);
        assert_eq!(env.balance(&ram_vault_key()), 10 * MIN);

        env.warp(unlock_at);
        let meta = env.withdraw(&user, &agent).unwrap();
        emitted(
            &meta,
            staking::Withdrawn {
                owner,
                agent,
                amount: 10 * MIN,
            },
        );
        assert!(env.is_gone(&position_key(&owner, &agent)));
        assert_eq!(env.balance(&ram_vault_key()), 0);
        assert_eq!(env.balance(&user.ram), RAM);
        // Staking RAM never touches the TINY.
        assert_eq!(env.balance(&vault_key()), pool);
    }
}

#[test]
fn withdraw_waits_for_the_cooldown() {
    let mut env = Env::ready(Kind::Legacy);
    let user = env.minter(RAM);
    let agent = Pubkey::new_unique();
    env.stake(&user, &agent, 10 * MIN).unwrap();
    fails(env.withdraw(&user, &agent), code(StakingError::ZeroAmount));
    env.unstake(&user, &agent, 10 * MIN).unwrap();
    fails(env.withdraw(&user, &agent), code(StakingError::CoolingDown));
    env.warp(START + COOLDOWN - 1);
    fails(env.withdraw(&user, &agent), code(StakingError::CoolingDown));
    env.warp(START + COOLDOWN);
    env.withdraw(&user, &agent).unwrap();
    fails(env.withdraw(&user, &agent), NOT_INITIALIZED);
}

#[test]
fn a_second_unstake_restarts_the_clock_for_all_of_it() {
    let mut env = Env::ready(Kind::Legacy);
    let user = env.minter(RAM);
    let agent = Pubkey::new_unique();
    env.stake(&user, &agent, 10 * MIN).unwrap();
    env.unstake(&user, &agent, 4 * MIN).unwrap();
    env.warp(START + COOLDOWN - 10);
    env.unstake(&user, &agent, MIN).unwrap();

    let position = env.position(&user.pk(), &agent);
    assert_eq!((position.staked, position.pending), (5 * MIN, 5 * MIN));
    assert_eq!(position.unlock_at, START + 2 * COOLDOWN - 10);
    env.warp(START + COOLDOWN);
    fails(env.withdraw(&user, &agent), code(StakingError::CoolingDown));
    env.warp(position.unlock_at);
    env.withdraw(&user, &agent).unwrap();
    assert_eq!(env.balance(&user.ram), RAM - 5 * MIN);
}

#[test]
fn withdrawable_ram_is_never_locked_again() {
    let mut env = Env::ready(Kind::Legacy);
    let user = env.minter(RAM);
    let agent = Pubkey::new_unique();
    let first = code(StakingError::ClaimFirst);
    env.stake(&user, &agent, 10 * MIN).unwrap();
    env.unstake(&user, &agent, 4 * MIN).unwrap();
    env.warp(START + COOLDOWN);
    fails(env.unstake(&user, &agent, 1), first);
    env.wait(COOLDOWN);
    fails(env.unstake(&user, &agent, 6 * MIN), first);
    // Staking more is fine: it doesn't touch the clock.
    env.stake(&user, &agent, MIN).unwrap();

    env.withdraw(&user, &agent).unwrap();
    assert_eq!(env.balance(&user.ram), RAM - 7 * MIN);
    env.unstake(&user, &agent, 7 * MIN).unwrap();
    fails(env.withdraw(&user, &agent), code(StakingError::CoolingDown));
    env.wait(COOLDOWN);
    env.withdraw(&user, &agent).unwrap();
    assert_eq!(env.balance(&user.ram), RAM);
}
