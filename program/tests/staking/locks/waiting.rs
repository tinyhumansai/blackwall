//! The wait after a burn.

use super::*;

#[test]
fn a_second_burn_restarts_the_clock_for_all_of_it() {
    let mut env = Env::ready(Kind::Legacy);
    let user = env.minter(2 * RAM);
    env.burn_ram(&user, 0, RAM, 0).unwrap();
    env.warp(START + COOLDOWN - 10);
    env.burn_ram(&user, 0, RAM, 0).unwrap();
    env.warp(START + COOLDOWN);
    fails(env.unlock(&user, 0), code(StakingError::CoolingDown));
    env.warp(START + 2 * COOLDOWN - 10);
    env.unlock(&user, 0).unwrap();
    assert_eq!(env.balance(&user.tiny), FUNDS);
}

/// The first cooldown ends, then the owner burns again.
#[test]
fn unlocked_tiny_is_never_locked_again() {
    let mut env = Env::ready(Kind::Legacy);
    let user = env.minter(10 * RAM);
    env.burn_ram(&user, 0, 4 * RAM, 0).unwrap();
    let ready = env.lock(&user.pk(), 0);
    env.warp(ready.unlock_at);
    fails(env.burn_ram(&user, 0, 1, 0), code(StakingError::ClaimFirst));
    env.wait(COOLDOWN);
    fails(
        env.burn_ram(&user, 0, 6 * RAM, 0),
        code(StakingError::ClaimFirst),
    );
    assert_eq!(env.balance(&user.ram), 6 * RAM);

    env.unlock(&user, 0).unwrap();
    assert_eq!(
        env.balance(&user.tiny),
        FUNDS - ready.locked,
        "the ready part"
    );
    // The lock still holds the rest, and its old `unlock_at` stops nothing.
    env.burn_ram(&user, 0, 6 * RAM, 0).unwrap();
    fails(env.unlock(&user, 0), code(StakingError::CoolingDown));
    env.wait(COOLDOWN);
    env.unlock(&user, 0).unwrap();
    assert_eq!(env.balance(&user.tiny), FUNDS);
}
