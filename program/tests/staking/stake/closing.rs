//! Closing an empty position, and what can follow it.

use super::*;

#[test]
fn an_empty_position_closes_and_returns_its_rent() {
    let mut env = Env::ready(Kind::Legacy);
    let user = env.minter(RAM);
    let (owner, agent) = (user.pk(), Pubkey::new_unique());
    let key = position_key(&owner, &agent);
    env.stake(&user, &agent, 3 * MIN).unwrap();
    let rent = env.lamports(&key);

    env.unstake(&user, &agent, MIN).unwrap();
    env.wait(COOLDOWN);
    env.withdraw(&user, &agent).unwrap();
    assert_eq!(env.position(&owner, &agent).staked, 2 * MIN);
    assert_eq!(env.lamports(&key), rent);

    env.unstake(&user, &agent, 2 * MIN).unwrap();
    env.wait(COOLDOWN);
    let before = env.lamports(&owner);
    let meta = env.withdraw(&user, &agent).unwrap();
    assert!(env.is_gone(&key));
    assert_eq!(env.lamports(&owner), before + rent - meta.fee);
}

/// Everything someone could put after the closing `withdraw` in one transaction.
#[test]
fn a_closed_position_stays_closed() {
    let mut env = Env::ready(Kind::Legacy);
    let (user, other) = (env.minter(RAM), env.minter(RAM));
    let (owner, agent) = (user.pk(), Pubkey::new_unique());
    let key = position_key(&owner, &agent);
    env.stake(&other, &agent, RAM).unwrap();
    env.stake(&user, &agent, 5 * MIN).unwrap();
    env.unstake(&user, &agent, 5 * MIN).unwrap();
    env.wait(COOLDOWN);

    let withdraw = instruction(env.withdraw_accounts(&user, &agent), args::Withdraw {});
    let unstake = instruction(
        staking::accounts::Unstake {
            owner,
            config: config_key(),
            position: key,
        },
        args::Unstake { amount: 1 },
    );
    let gift = system_instruction::transfer(&owner, &key, 10_000_000);
    for (attack, want) in [
        (vec![withdraw.clone(), withdraw.clone()], NOT_INITIALIZED),
        (
            vec![withdraw.clone(), gift.clone(), withdraw.clone()],
            WRONG_OWNER,
        ),
        (vec![withdraw.clone(), gift.clone(), unstake], WRONG_OWNER),
    ] {
        fails(env.send(&attack, &[&user.key]), want);
        assert_eq!(env.balance(&ram_vault_key()), RAM + 5 * MIN);
    }

    // Staking again opens a new position, gift or not.
    let stake = instruction(
        env.stake_accounts(&user, &agent),
        args::Stake { amount: 2 * MIN },
    );
    env.send(&[withdraw, gift, stake], &[&user.key]).unwrap();
    let position = env.position(&owner, &agent);
    assert_eq!((position.staked, position.pending), (2 * MIN, 0));
    assert_eq!(position.unlock_at, 0);
    assert_eq!(env.config().total_staked, RAM + 2 * MIN);
    fails(env.withdraw(&user, &agent), code(StakingError::ZeroAmount));
    env.unstake(&user, &agent, 2 * MIN).unwrap();
    env.wait(COOLDOWN);
    env.withdraw(&user, &agent).unwrap();
    assert!(env.is_gone(&key));
    assert_eq!(env.balance(&user.ram), RAM);
}
