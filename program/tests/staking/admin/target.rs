//! How far and how often the target moves.

use super::*;

#[test]
fn the_target_moves_by_a_tenth_once_a_day() {
    let mut env = Env::ready(Kind::Legacy);
    let (step, soon) = (
        code(StakingError::TargetStep),
        code(StakingError::TargetTooSoon),
    );
    let (up, down) = (TARGET / 10 * 11, TARGET / 10 * 9);

    fails(env.set_target(up), soon);
    env.warp(START + DAY - 1);
    fails(env.set_target(up), soon);
    env.warp(START + DAY);
    for bad in [up + 1, down - 1, u64::MAX] {
        fails(env.set_target(bad), step);
    }
    let meta = env.set_target(up).unwrap();
    emitted(
        &meta,
        staking::TargetSet {
            old_target: TARGET,
            target: up,
        },
    );
    let config = env.config();
    assert_eq!((config.target, config.target_set_at), (up, START + DAY));

    // The same day, not even back.
    fails(env.set_target(TARGET + 1), soon);
    env.warp(START + 2 * DAY);
    env.set_target(TARGET).unwrap();
    env.warp(START + 3 * DAY);
    env.set_target(down).unwrap();
    assert_eq!(env.config().target, down);

    let stranger = env.wallet();
    env.warp(START + 4 * DAY);
    fails(env.set_target_as(&stranger, env.mint, down), HAS_ONE);
}

#[test]
fn a_step_never_rounds_past_a_tenth() {
    let mut env = Env::new(Kind::Legacy, &[], false);
    env.initialize(COOLDOWN, RAM + 3).unwrap();
    let step = code(StakingError::TargetStep);
    env.warp(START + DAY);
    // A tenth of 1,000,003 is 100,000.3.
    fails(env.set_target(RAM + 3 + 100_001), step);
    env.set_target(RAM + 3 + 100_000).unwrap();
}

#[test]
fn the_target_only_goes_down_while_paused() {
    let mut env = Env::ready(Kind::Legacy);
    env.warp(START + DAY);
    env.pause(true);
    let paused = code(StakingError::Paused);
    fails(env.set_target(TARGET + 1), paused);
    fails(env.set_target(TARGET / 10 * 11), paused);
    env.set_target(TARGET / 10 * 9).unwrap();
    // Not even back to where it was.
    env.warp(START + 2 * DAY);
    fails(env.set_target(TARGET / 10 * 9 + 1), paused);
    // Opening again gives everyone a day before the next move, either way.
    env.pause(false);
    let soon = code(StakingError::TargetTooSoon);
    fails(env.set_target(TARGET / 10 * 9 + 1), soon);
    fails(env.set_target(TARGET / 10 * 9 - 1), soon);
    env.wait(DAY - 1);
    fails(env.set_target(TARGET / 10 * 9 + 1), soon);
    // Saying it is open when it is changes nothing.
    env.pause(false);
    env.wait(1);
    env.set_target(TARGET / 10 * 9 + 1).unwrap();
}

#[test]
fn admin_steps_in_one_transaction_keep_their_limits() {
    let mut env = Env::ready(Kind::Legacy);
    let authority = env.deployer.insecure_clone();
    let target = |env: &Env, target| {
        let accounts = staking::accounts::SetTarget {
            authority: env.deployer.pubkey(),
            config: config_key(),
            tiny_mint: env.mint,
        };
        instruction(accounts, SetTarget { target })
    };
    let pause = |env: &Env, paused| {
        let accounts = staking::accounts::AuthorityOnly {
            authority: env.deployer.pubkey(),
            config: config_key(),
        };
        instruction(accounts, SetPaused { paused })
    };
    let (up, more) = (TARGET / 10 * 11, TARGET / 10 * 12);
    env.warp(START + 5 * DAY);

    // Five days without a step don't add up, and one step hides no second.
    fails(
        env.send(&[target(&env, more)], &[&authority]),
        code(StakingError::TargetStep),
    );
    let two = [target(&env, up), target(&env, more)];
    fails(
        env.send(&two, &[&authority]),
        code(StakingError::TargetTooSoon),
    );
    let there_and_back = [target(&env, up), target(&env, TARGET)];
    fails(
        env.send(&there_and_back, &[&authority]),
        code(StakingError::TargetTooSoon),
    );
    let while_paused = [pause(&env, true), target(&env, up)];
    fails(
        env.send(&while_paused, &[&authority]),
        code(StakingError::Paused),
    );
    let config = env.config();
    assert_eq!((config.target, config.paused), (TARGET, false));

    // Opening for one transaction is not enough to raise.
    env.pause(true);
    let open_and_close = [pause(&env, false), target(&env, up), pause(&env, true)];
    fails(
        env.send(&open_and_close, &[&authority]),
        code(StakingError::TargetTooSoon),
    );
}
