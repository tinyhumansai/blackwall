//! How low and how high the target can be.

use super::*;

/// The largest target whose cost is at most half of `tiny_supply`, both in base units.
fn cap(tiny_supply: u64) -> u64 {
    let fits = |t: u64| curve::cost(0, t, t).is_ok_and(|c| c <= tiny_supply / 2);
    let (mut low, mut high) = (0, 1_000_000_000_000);
    while high - low > 1 {
        let middle = (low + high) / 2;
        if fits(middle) {
            low = middle;
        } else {
            high = middle;
        }
    }
    low
}

#[test]
fn the_first_target_has_a_floor_and_a_cap() {
    let start = |target| Env::new(Kind::Legacy, &[], false).initialize(COOLDOWN, target);
    let (low, high) = (
        code(StakingError::TargetTooLow),
        code(StakingError::TargetTooHigh),
    );
    let cap = cap(TINY_SUPPLY);
    // About 244 RAM, at TINY's supply.
    assert_eq!(cap / RAM, 244);
    start(RAM).unwrap();
    start(cap).unwrap();
    fails(start(0), low);
    fails(start(RAM - 1), low);
    fails(start(cap + 1), high);
    fails(start(u64::MAX), high);
}

#[test]
fn the_target_keeps_its_floor() {
    let mut env = Env::new(Kind::Legacy, &[], false);
    env.initialize(COOLDOWN, RAM + 1).unwrap();
    env.warp(START + DAY);
    fails(env.set_target(RAM - 1), code(StakingError::TargetTooLow));
    env.set_target(RAM).unwrap();
    env.warp(START + 2 * DAY);
    fails(env.set_target(RAM - 1), code(StakingError::TargetTooLow));
}

#[test]
fn the_cap_stops_raising_but_never_lowering() {
    let mut env = Env::new(Kind::Legacy, &[], false);
    let cap_now = cap(TINY_SUPPLY);
    env.initialize(COOLDOWN, cap_now - 1).unwrap();
    env.warp(START + DAY);
    let high = code(StakingError::TargetTooHigh);
    fails(env.set_target(cap_now + 1), high);
    env.set_target(cap_now).unwrap();

    // Most TINY is burned: the target is now far above the cap.
    env.burn_treasury(TINY_SUPPLY / 10 * 9);
    assert!(cap(TINY_SUPPLY / 10) < cap_now / 2);
    env.warp(START + 2 * DAY);
    fails(env.set_target(cap_now + 1), high);
    let lower = cap_now - cap_now / 10;
    env.set_target(lower).unwrap();
    // Still above the cap, so it can't go back up.
    env.warp(START + 3 * DAY);
    fails(env.set_target(lower + 1), high);
    env.set_target(lower - 1).unwrap();
}
