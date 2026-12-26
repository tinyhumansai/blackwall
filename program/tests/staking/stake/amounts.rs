//! Which amounts are refused, and who they count for.

use super::*;

#[test]
fn bad_amounts_are_rejected() {
    let mut env = Env::ready(Kind::Legacy);
    let user = env.minter(RAM);
    let agent = Pubkey::new_unique();
    fails(env.stake(&user, &agent, 0), code(StakingError::ZeroAmount));
    env.stake(&user, &agent, 10 * MIN).unwrap();
    fails(
        env.unstake(&user, &agent, 0),
        code(StakingError::ZeroAmount),
    );
    fails(
        env.unstake(&user, &agent, 10 * MIN + 1),
        code(StakingError::InsufficientStake),
    );
    assert!(env.stake(&user, &agent, RAM).is_err());
    assert_eq!(env.position(&user.pk(), &agent).staked, 10 * MIN);
    assert_eq!(env.config().total_staked, 10 * MIN);
}

#[test]
fn a_stake_must_leave_at_least_the_minimum() {
    let mut env = Env::ready(Kind::Legacy);
    let user = env.minter(RAM);
    let agent = Pubkey::new_unique();
    let small = code(StakingError::StakeTooSmall);
    fails(env.stake(&user, &agent, 1), small);
    fails(env.stake(&user, &agent, MIN - 1), small);
    assert!(env.is_gone(&position_key(&user.pk(), &agent)));
    env.stake(&user, &agent, MIN).unwrap();
    // It is what the position holds that counts, not what is added.
    env.stake(&user, &agent, 1).unwrap();

    // Unstaking leaves the minimum or nothing, and what is cooling down doesn't
    // count.
    fails(env.unstake(&user, &agent, 2), small);
    fails(env.unstake(&user, &agent, MIN), small);
    env.unstake(&user, &agent, 1).unwrap();
    env.unstake(&user, &agent, MIN).unwrap();
    fails(env.stake(&user, &agent, MIN - 1), small);
    env.wait(COOLDOWN);
    env.withdraw(&user, &agent).unwrap();
    assert_eq!(env.balance(&user.ram), RAM);
}

#[test]
fn a_person_can_stake_for_other_agents() {
    let mut env = Env::ready(Kind::Token2022);
    let user = env.minter(RAM);
    let (a, b) = (Pubkey::new_unique(), Pubkey::new_unique());
    env.stake(&user, &a, MIN).unwrap();
    env.stake(&user, &b, 2 * MIN).unwrap();
    assert_eq!(env.position(&user.pk(), &a).staked, MIN);
    assert_eq!(env.position(&user.pk(), &b).staked, 2 * MIN);
    assert_eq!(env.config().total_staked, 3 * MIN);
    fails(
        env.unstake(&user, &a, MIN + 1),
        code(StakingError::InsufficientStake),
    );
}
