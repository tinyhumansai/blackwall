//! Moving staked RAM to another agent: what changes, what doesn't, and what is refused.

use super::*;

/// Someone with `staked` RAM for the first agent, who can move it to the second.
fn staker(staked: u64) -> (Env, User, Pubkey, Pubkey) {
    let mut env = Env::ready(Kind::Token2022);
    let user = env.minter(RAM);
    let (a, b) = (Pubkey::new_unique(), Pubkey::new_unique());
    env.stake(&user, &a, staked).unwrap();
    (env, user, a, b)
}

/// The first midnight UTC after `START`, which is more than an hour before it.
const MIDNIGHT: i64 = START - START % DAY + DAY;

#[test]
fn all_of_it_moves_and_no_tokens_do() {
    let (mut env, user, a, b) = staker(10 * MIN);
    let owner = user.pk();
    let config = env.data(&config_key());
    let vault = env.data(&ram_vault_key());
    let before = env.lamports(&owner);
    let rent = env.lamports(&position_key(&owner, &a));

    let meta = env.move_stake(&user, &a, &b, 10 * MIN).unwrap();
    emitted(
        &meta,
        staking::StakeMoved {
            owner,
            from: a,
            to: b,
            amount: 10 * MIN,
            staked_after: 10 * MIN,
            counts_from: MIDNIGHT,
        },
    );
    assert!(!meta.logs.iter().any(|line| line.contains("Token")));
    let to = env.position(&owner, &b);
    assert_eq!((to.staked, to.pending, to.unlock_at), (10 * MIN, 0, 0));
    let arrival = env.arrival(&owner, &b);
    assert_eq!((arrival.amount, arrival.earlier), (10 * MIN, 0));
    assert_eq!(arrival.counts_from, MIDNIGHT);
    // The total is the same, and so is everything else in the config.
    assert_eq!(env.data(&config_key()), config);
    assert_eq!(env.data(&ram_vault_key()), vault);
    assert_eq!(env.config().total_staked, 10 * MIN);
    // The first position closed. Its rent pays for the new one, and the owner for the other
    // account, which is as long.
    assert!(env.is_gone(&position_key(&owner, &a)));
    assert_eq!(env.lamports(&position_key(&owner, &b)), rent);
    assert_eq!(env.lamports(&arrival_key(&owner, &b)), rent);
    assert_eq!(env.lamports(&owner), before - rent - meta.fee);
}

#[test]
fn what_moved_comes_out_like_any_other_stake() {
    let (mut env, user, a, b) = staker(10 * MIN);
    env.move_stake(&user, &a, &b, 10 * MIN).unwrap();
    // At once, long before it counts, and while paused.
    env.pause(true);
    env.unstake(&user, &b, 10 * MIN).unwrap();
    assert_eq!(env.config().total_staked, 0);
    fails(env.withdraw(&user, &b), code(StakingError::CoolingDown));
    env.wait(COOLDOWN);
    env.withdraw(&user, &b).unwrap();
    assert_eq!(env.balance(&user.ram), RAM);
    assert!(env.is_gone(&position_key(&user.pk(), &b)));
}

#[test]
fn a_part_can_move_to_an_agent_that_has_a_stake() {
    let (mut env, user, a, b) = staker(10 * MIN);
    env.stake(&user, &b, 2 * MIN).unwrap();
    let meta = env.move_stake(&user, &a, &b, 3 * MIN).unwrap();
    emitted(
        &meta,
        staking::StakeMoved {
            owner: user.pk(),
            from: a,
            to: b,
            amount: 3 * MIN,
            staked_after: 5 * MIN,
            counts_from: MIDNIGHT,
        },
    );
    assert_eq!(env.position(&user.pk(), &a).staked, 7 * MIN);
    assert_eq!(env.position(&user.pk(), &b).staked, 5 * MIN);
    assert_eq!(env.config().total_staked, 12 * MIN);
}

#[test]
fn both_sides_keep_the_smallest_stake() {
    let (mut env, user, a, b) = staker(10 * MIN);
    let small = code(StakingError::StakeTooSmall);
    // Too little arrives, and nothing is created for it.
    fails(env.move_stake(&user, &a, &b, MIN - 1), small);
    assert!(env.is_gone(&position_key(&user.pk(), &b)));
    assert!(env.is_gone(&arrival_key(&user.pk(), &b)));
    // Too little stays.
    fails(env.move_stake(&user, &a, &b, 9 * MIN + 1), small);
    env.move_stake(&user, &a, &b, 9 * MIN).unwrap();
    // It is what the other then holds that must be enough, not what moves.
    env.stake(&user, &a, 1).unwrap();
    env.move_stake(&user, &a, &b, 1).unwrap();
    fails(env.move_stake(&user, &a, &b, 1), small);
    env.move_stake(&user, &a, &b, MIN).unwrap();
    assert_eq!(env.position(&user.pk(), &b).staked, 10 * MIN + 1);
}

#[test]
fn bad_moves_are_refused() {
    let (mut env, user, a, b) = staker(10 * MIN);
    fails(
        env.move_stake(&user, &a, &b, 0),
        code(StakingError::ZeroAmount),
    );
    for amount in [10 * MIN + 1, u64::MAX] {
        fails(
            env.move_stake(&user, &a, &b, amount),
            code(StakingError::InsufficientStake),
        );
    }
    fails(env.move_stake(&user, &a, &a, 10 * MIN), DUPLICATE);
    fails(env.move_stake(&user, &b, &a, MIN), NOT_INITIALIZED);
    assert_eq!(env.position(&user.pk(), &a).staked, 10 * MIN);
}

/// Like `stake`, it starts something new. Nobody needs it to get out.
#[test]
fn nothing_moves_while_paused() {
    let (mut env, user, a, b) = staker(10 * MIN);
    env.pause(true);
    fails(
        env.move_stake(&user, &a, &b, MIN),
        code(StakingError::Paused),
    );
    env.unstake(&user, &a, MIN).unwrap();
    env.pause(false);
    env.move_stake(&user, &a, &b, MIN).unwrap();
}

#[test]
fn what_cools_down_stays_with_its_clock() {
    let (mut env, user, a, b) = staker(10 * MIN);
    let owner = user.pk();
    env.unstake(&user, &a, 4 * MIN).unwrap();
    env.wait(60);
    // It can't move.
    fails(
        env.move_stake(&user, &a, &b, 7 * MIN),
        code(StakingError::InsufficientStake),
    );
    env.move_stake(&user, &a, &b, 6 * MIN).unwrap();
    let left = env.position(&owner, &a);
    assert_eq!((left.staked, left.pending), (0, 4 * MIN));
    assert_eq!(left.unlock_at, START + COOLDOWN);
    assert_eq!(env.balance(&ram_vault_key()), 10 * MIN);

    env.warp(START + COOLDOWN);
    env.withdraw(&user, &a).unwrap();
    assert!(env.is_gone(&position_key(&owner, &a)));
    assert_eq!(env.balance(&user.ram), RAM - 6 * MIN);
}

/// Ready or not, and on either side: a move starts no wait, so it can't lock anything again.
#[test]
fn a_move_touches_no_clock() {
    let (mut env, user, a, b) = staker(10 * MIN);
    let owner = user.pk();
    env.stake(&user, &b, 2 * MIN).unwrap();
    for agent in [&a, &b] {
        env.unstake(&user, agent, MIN).unwrap();
    }
    env.warp(START + COOLDOWN);
    env.move_stake(&user, &a, &b, MIN).unwrap();
    for agent in [&a, &b] {
        let position = env.position(&owner, agent);
        assert_eq!(
            (position.pending, position.unlock_at),
            (MIN, START + COOLDOWN)
        );
        env.withdraw(&user, agent).unwrap();
    }
    assert_eq!(env.balance(&user.ram), RAM - 10 * MIN);
}

#[test]
fn a_move_can_be_part_of_any_transaction() {
    let (mut env, user, a, b) = staker(MIN);
    let c = Pubkey::new_unique();
    let step = |env: &Env, from: &Pubkey, to: &Pubkey, arrived: bool| {
        let mut accounts = env.move_accounts(&user, from, to);
        accounts.from_arrival = arrived.then(|| arrival_key(&user.pk(), from));
        instruction(accounts, args::MoveStake { amount: 3 * MIN })
    };
    let stake = instruction(
        env.stake_accounts(&user, &a),
        args::Stake { amount: 2 * MIN },
    );
    let unstake = instruction(
        staking::accounts::Unstake {
            owner: user.pk(),
            config: config_key(),
            position: position_key(&user.pk(), &a),
        },
        args::Unstake { amount: 3 * MIN },
    );
    let ixs = [
        stake,
        step(&env, &a, &b, false),
        step(&env, &b, &c, true),
        step(&env, &c, &a, true),
        unstake,
    ];
    env.send(&ixs, &[&user.key]).unwrap();
    // Round and back, it is in one place and counts nowhere.
    for agent in [&b, &c] {
        assert!(env.is_gone(&position_key(&user.pk(), agent)));
        assert!(env.is_gone(&arrival_key(&user.pk(), agent)));
    }
    let position = env.position(&user.pk(), &a);
    assert_eq!((position.staked, position.pending), (0, 3 * MIN));
    assert_eq!(env.config().total_staked, 0);
    assert_eq!(env.balance(&ram_vault_key()), 3 * MIN);
}

#[test]
fn rent_comes_back_when_ram_moves_on() {
    let (mut env, user, a, b) = staker(10 * MIN);
    let (owner, c) = (user.pk(), Pubkey::new_unique());
    env.move_stake(&user, &a, &b, 10 * MIN).unwrap();
    env.stake(&user, &c, MIN).unwrap();
    env.move_stake(&user, &c, &a, MIN).unwrap();
    // `a` has both of its accounts now, and so has `b`: nothing new has to be paid for.
    let rent = env.lamports(&position_key(&owner, &b));
    let before = env.lamports(&owner);
    let meta = env.move_stake(&user, &b, &a, 5 * MIN).unwrap();
    assert_eq!(env.lamports(&owner), before - meta.fee);
    assert!(!env.is_gone(&arrival_key(&owner, &b)));
    let meta = env.move_stake(&user, &b, &a, 5 * MIN).unwrap();
    assert_eq!(env.lamports(&owner), before + 2 * rent - 2 * meta.fee);
    for key in [position_key(&owner, &b), arrival_key(&owner, &b)] {
        assert!(env.is_gone(&key));
    }

    // With RAM cooling down there, the position stays, and only the other account closes.
    env.unstake(&user, &a, MIN).unwrap();
    env.move_stake(&user, &a, &b, 10 * MIN).unwrap();
    assert!(env.is_gone(&arrival_key(&owner, &a)));
    assert_eq!(env.position(&owner, &a).pending, MIN);
}

/// Anyone can send SOL to an address before there is an account.
#[test]
fn sol_that_somebody_sent_there_stops_nothing() {
    let (mut env, user, a, b) = staker(10 * MIN);
    for key in [position_key(&user.pk(), &b), arrival_key(&user.pk(), &b)] {
        let gift = system_instruction::transfer(&user.pk(), &key, 1_000_000);
        env.send(&[gift], &[&user.key]).unwrap();
    }
    env.move_stake(&user, &a, &b, 10 * MIN).unwrap();
    assert_eq!(env.position(&user.pk(), &b).staked, 10 * MIN);
}

/// Positions that are on the chain today were made without any of this, and stay as they are.
#[test]
fn a_position_that_never_moved_is_as_before() {
    let (mut env, user, a, _) = staker(10 * MIN);
    let owner = user.pk();
    let key = position_key(&owner, &a);
    // Its bytes, one by one: discriminator, agent, owner, staked, pending, unlock_at, bump.
    let data = env.data(&key);
    let seeds = [b"stake", owner.as_ref(), a.as_ref()];
    let (_, bump) = Pubkey::find_program_address(&seeds, &staking::ID);
    let want = [
        &[170, 188, 143, 228, 122, 64, 247, 208],
        a.as_ref(),
        owner.as_ref(),
        &(10 * MIN).to_le_bytes(),
        &[0; 16],
        &[bump],
    ];
    assert_eq!(data, want.concat());
    assert!(env.is_gone(&arrival_key(&user.pk(), &a)));
    env.unstake(&user, &a, 10 * MIN).unwrap();
    env.wait(COOLDOWN);
    env.withdraw(&user, &a).unwrap();
    assert_eq!(env.balance(&user.ram), RAM);
}
