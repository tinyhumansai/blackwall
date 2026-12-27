//! What minting costs, and where it stops.

use super::*;

#[test]
fn every_vector_costs_the_same_through_the_program() {
    let vectors: serde_json::Value =
        serde_json::from_str(include_str!("../../../../curve_vectors.json")).unwrap();
    for v in vectors.as_array().unwrap() {
        let n = |key: &str| v[key].as_str().unwrap().parse::<u64>().unwrap();
        let (supply, ram, tiny) = (n("supply"), n("ram"), n("tiny"));
        let mut env = Env::new(Kind::Legacy, &[], false);
        env.initialize(COOLDOWN, n("target")).unwrap();
        if supply > 0 {
            env.minter(supply);
        }
        let user = env.user();
        fails(
            env.mint_ram(&user, 0, ram, tiny - 1),
            code(StakingError::PriceMoved),
        );
        env.mint_ram(&user, 0, ram, tiny).unwrap();
        assert_eq!(env.balance(&user.tiny), FUNDS - tiny, "{v}");
        assert_eq!(env.lock(&user.pk(), 0).locked, tiny, "{v}");
    }
}

#[test]
fn many_small_mints_cost_no_less_than_one() {
    let mut env = Env::ready(Kind::Legacy);
    let user = env.user();
    let whole = price(&env, 90 * RAM);
    for i in 0..30 {
        env.mint_ram(&user, i, 3 * RAM + i % 2, FUNDS).unwrap();
    }
    assert!(env.ram_supply() >= 90 * RAM && env.balance(&vault_key()) >= whole);
}

#[test]
fn a_mint_that_got_dearer_is_refused() {
    let mut env = Env::ready(Kind::Legacy);
    let user = env.user();
    let quoted = price(&env, RAM);
    // Someone else goes first.
    env.minter(20 * RAM);
    let moved = code(StakingError::PriceMoved);
    fails(env.mint_ram(&user, 0, RAM, quoted), moved);
    fails(env.mint_ram(&user, 0, RAM, 0), moved);
    assert_eq!(env.balance(&user.tiny), FUNDS);
    let now = price(&env, RAM);
    assert!(now > quoted);
    fails(env.mint_ram(&user, 0, RAM, now - 1), moved);
    env.mint_ram(&user, 0, RAM, now).unwrap();
}

#[test]
fn a_mint_past_the_end_of_the_curve_is_refused() {
    let mut env = Env::ready(Kind::Legacy);
    let user = env.user();
    let past = code(StakingError::PastCurve);
    let end = TARGET / 2 * 3;
    for ram in [end + 1, u64::MAX] {
        fails(env.mint_ram(&user, 0, ram, u64::MAX), past);
    }
    env.mint_ram(&user, 0, end, u64::MAX).unwrap();
    fails(env.mint_ram(&user, 1, 1, u64::MAX), past);
    fails(env.mint_ram(&user, 1, u64::MAX, u64::MAX), past);
    // Burning makes room again.
    env.burn_ram(&user, 0, 1, 0).unwrap();
    env.mint_ram(&user, 1, 1, u64::MAX).unwrap();
}

#[test]
fn a_target_below_the_supply_changes_nobodys_lock() {
    let mut env = Env::ready(Kind::Legacy);
    let user = env.minter(140 * RAM);
    let locked = env.lock(&user.pk(), 0).locked;
    let before = price(&env, RAM);
    env.warp(START + staking::TARGET_INTERVAL_SECS);
    env.set_target(TARGET / 10 * 9).unwrap();
    // 140 is past 150% of 90.
    fails(
        env.mint_ram(&user, id_at(env.now(), 1), 1, u64::MAX),
        code(StakingError::PastCurve),
    );
    env.burn_ram(&user, 0, 6 * RAM, 0).unwrap();
    assert!(price(&env, RAM) > before);
    env.burn_ram(&user, 0, 134 * RAM, 0).unwrap();
    assert_eq!(env.lock(&user.pk(), 0).pending, locked);
}
