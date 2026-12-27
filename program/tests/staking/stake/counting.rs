//! No RAM earns for two agents on one UTC day, however it moves. `Env::counts` is what a server
//! gives a position on a day, by its own clock.

use super::*;
use anchor_lang::AccountSerialize;

const MIDNIGHT: i64 = START - START % DAY + DAY;
const HOUR: i64 = 60 * 60;

/// Someone with `10 * MIN` staked for the first of some agents.
fn staker() -> (Env, User, [Pubkey; 4]) {
    let mut env = Env::ready(Kind::Legacy);
    let user = env.minter(RAM);
    let agents = std::array::from_fn(|_| Pubkey::new_unique());
    env.stake(&user, &agents[0], 10 * MIN).unwrap();
    (env, user, agents)
}

#[test]
fn it_counts_for_the_new_agent_from_midnight() {
    let (mut env, user, [a, b, ..]) = staker();
    let owner = user.pk();
    assert_eq!(env.counts(&owner, &a, START), 10 * MIN);
    env.move_stake(&user, &a, &b, 4 * MIN).unwrap();
    // The first agent loses it at once, and the second has to wait.
    assert_eq!(env.counts(&owner, &a, START), 6 * MIN);
    assert_eq!(env.counts(&owner, &b, MIDNIGHT - 1), 0);
    assert_eq!(env.counts(&owner, &b, MIDNIGHT), 4 * MIN);
}

#[test]
fn in_the_last_hour_it_waits_for_the_midnight_after() {
    for (now, want) in [
        (MIDNIGHT - DAY, MIDNIGHT),
        (MIDNIGHT - HOUR - 1, MIDNIGHT),
        (MIDNIGHT - HOUR, MIDNIGHT + DAY),
        (MIDNIGHT - 1, MIDNIGHT + DAY),
        (MIDNIGHT, MIDNIGHT + DAY),
    ] {
        let (mut env, user, [a, b, ..]) = staker();
        env.warp(now);
        env.move_stake(&user, &a, &b, 10 * MIN).unwrap();
        assert_eq!(env.arrival(&user.pk(), &b).counts_from, want);
        assert_eq!(env.counts(&user.pk(), &b, want - 1), 0);
    }
}

#[test]
fn a_fresh_stake_counts_at_once_beside_what_moved() {
    let (mut env, user, [a, b, ..]) = staker();
    env.move_stake(&user, &a, &b, 4 * MIN).unwrap();
    env.stake(&user, &b, 3 * MIN).unwrap();
    assert_eq!(env.counts(&user.pk(), &b, START), 3 * MIN);
    // What leaves for the wallet is taken from what counts, so it can't be the RAM that waits.
    env.unstake(&user, &b, 2 * MIN).unwrap();
    assert_eq!(env.counts(&user.pk(), &b, START), MIN);
    env.unstake(&user, &b, 3 * MIN).unwrap();
    assert_eq!(env.counts(&user.pk(), &b, START), 0);
    assert_eq!(env.counts(&user.pk(), &b, MIDNIGHT), 2 * MIN);
}

#[test]
fn going_through_many_agents_and_back_counts_for_none_of_them_today() {
    let (mut env, user, agents) = staker();
    let owner = user.pk();
    for i in 0..12 {
        env.move_stake(&user, &agents[i % 4], &agents[(i + 1) % 4], 10 * MIN)
            .unwrap();
        for agent in &agents {
            assert_eq!(env.counts(&owner, agent, MIDNIGHT - 1), 0);
        }
    }
    // Back where it was, and it counts there once more from midnight.
    assert_eq!(env.counts(&owner, &agents[0], MIDNIGHT), 10 * MIN);
}

#[test]
fn what_moves_on_leaves_what_counts() {
    let (mut env, user, [a, b, c, _]) = staker();
    let owner = user.pk();
    env.stake(&user, &b, 5 * MIN).unwrap();
    env.move_stake(&user, &a, &b, 4 * MIN).unwrap();
    // To the wrong one, and corrected: what `b` had goes on counting.
    env.move_stake(&user, &b, &c, 4 * MIN).unwrap();
    assert_eq!(env.counts(&owner, &b, START), 5 * MIN);
    assert_eq!(env.counts(&owner, &c, START), 0);
    assert_eq!(env.counts(&owner, &c, MIDNIGHT), 4 * MIN);
    // More than came goes on: the rest stops counting.
    env.move_stake(&user, &a, &b, MIN).unwrap();
    env.move_stake(&user, &b, &c, 3 * MIN).unwrap();
    assert_eq!(env.counts(&owner, &b, START), 3 * MIN);
    assert_eq!(env.counts(&owner, &c, START), 0);
}

/// Two moves around 23:00, or on either side of midnight, start on different days.
#[test]
fn moves_that_start_on_different_days_are_kept_apart() {
    let (mut env, user, [a, b, c, _]) = staker();
    let owner = user.pk();
    env.move_stake(&user, &a, &b, 2 * MIN).unwrap();
    env.warp(MIDNIGHT - 60);
    env.move_stake(&user, &a, &b, 3 * MIN).unwrap();
    // The chain is past midnight, and a server that is behind may not be.
    env.warp(MIDNIGHT + 10);
    env.move_stake(&user, &a, &b, MIN).unwrap();
    assert_eq!(env.counts(&owner, &b, MIDNIGHT - 1), 0);
    assert_eq!(env.counts(&owner, &b, MIDNIGHT), 2 * MIN);
    assert_eq!(env.counts(&owner, &b, MIDNIGHT + DAY), 6 * MIN);

    // What starts last moves on first, then what starts the day before.
    env.move_stake(&user, &b, &c, 3 * MIN).unwrap();
    assert_eq!(env.counts(&owner, &b, MIDNIGHT), 2 * MIN);
    env.move_stake(&user, &b, &c, 2 * MIN).unwrap();
    let arrival = env.arrival(&owner, &b);
    assert_eq!((arrival.amount, arrival.earlier), (0, MIN));
    assert_eq!(env.counts(&owner, &b, MIDNIGHT - 1), 0);
    assert_eq!(env.counts(&owner, &b, MIDNIGHT), MIN);
    assert_eq!(env.counts(&owner, &c, MIDNIGHT), 0);
}

#[test]
fn only_what_started_long_ago_is_forgotten() {
    let (mut env, user, [a, b, ..]) = staker();
    let owner = user.pk();
    env.move_stake(&user, &a, &b, 2 * MIN).unwrap();
    env.warp(MIDNIGHT + DAY);
    env.move_stake(&user, &a, &b, 3 * MIN).unwrap();
    let arrival = env.arrival(&owner, &b);
    assert_eq!((arrival.amount, arrival.earlier), (3 * MIN, 0));
    assert_eq!(env.counts(&owner, &b, MIDNIGHT + DAY), 2 * MIN);
    assert_eq!(env.counts(&owner, &b, MIDNIGHT + 2 * DAY), 5 * MIN);
}

/// Without the account that says what came, less counts, and never more.
#[test]
fn hiding_what_came_gains_nothing() {
    let (mut env, user, [a, b, c, _]) = staker();
    let owner = user.pk();
    env.move_stake(&user, &a, &b, 10 * MIN).unwrap();
    let mut accounts = env.move_accounts(&user, &b, &c);
    accounts.from_arrival = None;
    let amount = 10 * MIN;
    env.call(accounts, args::MoveStake { amount }, &user.key)
        .unwrap();
    assert!(env.is_gone(&position_key(&owner, &b)));
    assert_eq!(env.counts(&owner, &c, MIDNIGHT - 1), 0);
    // What it says stays, and holds for whatever comes there next.
    env.stake(&user, &b, 12 * MIN).unwrap();
    assert_eq!(env.counts(&owner, &b, MIDNIGHT - 1), 2 * MIN);
    assert_eq!(env.counts(&owner, &b, MIDNIGHT), 12 * MIN);
}

/// Closing both accounts and opening them again is no way around it either.
#[test]
fn a_position_that_opens_again_counts_only_what_is_new() {
    let (mut env, user, [a, b, ..]) = staker();
    let owner = user.pk();
    env.move_stake(&user, &a, &b, 10 * MIN).unwrap();
    env.move_stake(&user, &b, &a, 10 * MIN).unwrap();
    assert!(env.is_gone(&arrival_key(&owner, &b)));
    env.stake(&user, &b, 2 * MIN).unwrap();
    env.move_stake(&user, &a, &b, 10 * MIN).unwrap();
    assert_eq!(env.counts(&owner, &a, START), 0);
    assert_eq!(env.counts(&owner, &b, START), 2 * MIN);
}

/// The way through the wallet still takes more than a day.
#[test]
fn a_move_is_no_shortcut_through_the_cooldown() {
    let (mut env, user, [a, b, c, _]) = staker();
    let authority = env.deployer.insecure_clone();
    let cooldown_secs = staking::MIN_COOLDOWN_SECS;
    env.admin(&authority, args::SetCooldown { cooldown_secs })
        .unwrap();
    env.move_stake(&user, &a, &b, 10 * MIN).unwrap();
    env.unstake(&user, &b, 10 * MIN).unwrap();
    env.wait(cooldown_secs - 1);
    fails(env.withdraw(&user, &b), code(StakingError::CoolingDown));
    env.wait(1);
    env.withdraw(&user, &b).unwrap();
    env.stake(&user, &c, 10 * MIN).unwrap();
    assert!(env.now() / DAY > START / DAY);
}

/// Whoever reads arrivals has to take `amount` and `earlier` from the right places. The server's
/// tests read the same file.
#[test]
fn an_arrival_is_written_as_the_example_says() {
    let example: serde_json::Value =
        serde_json::from_str(include_str!("../../../../arrival_example.json")).unwrap();
    let key = |name: &str| example[name].as_str().unwrap().parse::<Pubkey>().unwrap();
    let number = |name: &str| example[name].as_u64().unwrap();
    let arrival = Arrival {
        agent: key("agent"),
        owner: key("owner"),
        amount: number("amount"),
        earlier: number("earlier"),
        counts_from: number("counts_from") as i64,
        bump: number("bump") as u8,
    };
    let mut data = Vec::new();
    arrival.try_serialize(&mut data).unwrap();
    let hex: String = data.iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(hex, example["data"].as_str().unwrap());

    let mut env = Env::ready(Kind::Legacy);
    let (owner, agent) = (arrival.owner, arrival.agent);
    let user = env.minter(RAM);
    env.stake(&user, &agent, MIN).unwrap();
    let mut position = env.position(&user.pk(), &agent);
    position.owner = owner;
    position.staked = number("staked");
    let mut held = Vec::new();
    position.try_serialize(&mut held).unwrap();
    for (key, data) in [
        (position_key(&owner, &agent), held),
        (arrival_key(&owner, &agent), data),
    ] {
        let mut account = env
            .svm
            .get_account(&position_key(&user.pk(), &agent))
            .unwrap();
        account.data = data;
        env.svm.set_account(key, account).unwrap();
    }
    for case in example["counts"].as_array().unwrap() {
        let at = case["at"].as_i64().unwrap();
        assert_eq!(
            env.counts(&owner, &agent, at),
            case["ram"].as_u64().unwrap(),
            "at {at}"
        );
    }
}
