//! The cooldown, the pause and the authority itself.

use super::*;

#[test]
fn cooldown_is_bounded_and_changes_apply_to_later_unstakes() {
    let (min, max) = (staking::MIN_COOLDOWN_SECS, staking::MAX_COOLDOWN_SECS);
    assert_eq!((min, max), (25 * 60 * 60, 14 * 24 * 60 * 60));
    for bad in [-1, 0, min - 1, max + 1, i64::MIN, i64::MAX] {
        let mut env = Env::new(Kind::Legacy, &[], false);
        fails(env.initialize(bad, TARGET), code(StakingError::BadCooldown));
    }
    let mut env = Env::new(Kind::Legacy, &[], false);
    env.initialize(min, TARGET).unwrap();
    let authority = env.deployer.insecure_clone();
    let user = env.minter(RAM);
    let agent = Pubkey::new_unique();
    env.stake(&user, &agent, 2 * STAKE).unwrap();
    env.unstake(&user, &agent, 2 * STAKE).unwrap();
    env.warp(env.now() + min);
    env.withdraw(&user, &agent).unwrap();

    let set = |cooldown_secs| SetCooldown { cooldown_secs };
    fails(
        env.admin(&authority, set(max + 1)),
        code(StakingError::BadCooldown),
    );
    fails(
        env.admin(&authority, set(min - 1)),
        code(StakingError::BadCooldown),
    );
    fails(env.admin(&user.key, set(min)), HAS_ONE);
    env.stake(&user, &agent, 2 * STAKE).unwrap();
    env.unstake(&user, &agent, STAKE).unwrap();
    env.burn_ram(&user, 0, 10, 0).unwrap();
    env.admin(&authority, set(max)).unwrap();
    // The earlier unstake and burn keep their times.
    env.warp(env.now() + min);
    env.withdraw(&user, &agent).unwrap();
    env.unlock(&user, 0).unwrap();
    env.unstake(&user, &agent, STAKE).unwrap();
    env.burn_ram(&user, 0, 10, 0).unwrap();
    assert_eq!(env.position(&user.pk(), &agent).unlock_at, env.now() + max);
    assert_eq!(env.lock(&user.pk(), 0).unlock_at, env.now() + max);
}

#[test]
fn authority_moves_in_two_steps() {
    let mut env = Env::ready(Kind::Legacy);
    let old = env.deployer.insecure_clone();
    let (new, stranger) = (env.wallet(), env.wallet());
    let propose = |new_authority| ProposeAuthority { new_authority };
    let pause = |paused| SetPaused { paused };

    fails(env.accept(&new), code(StakingError::NotPendingAuthority));
    fails(env.admin(&stranger, propose(stranger.pubkey())), HAS_ONE);
    env.admin(&old, propose(new.pubkey())).unwrap();
    assert_eq!(env.config().authority, old.pubkey());
    fails(
        env.accept(&stranger),
        code(StakingError::NotPendingAuthority),
    );
    fails(env.admin(&new, pause(true)), HAS_ONE);
    env.accept(&new).unwrap();
    let config = env.config();
    assert_eq!(config.authority, new.pubkey());
    assert_eq!(config.pending_authority, None);
    fails(env.admin(&old, pause(true)), HAS_ONE);
    env.admin(&new, pause(true)).unwrap();
    env.warp(START + DAY);
    fails(env.set_target(TARGET - 1), HAS_ONE);
    env.set_target_as(&new, env.mint, TARGET - 1).unwrap();
}

#[test]
fn pause_blocks_only_new_mints_and_stakes() {
    let mut env = Env::ready(Kind::Token2022);
    let user = env.minter(RAM);
    let agent = Pubkey::new_unique();
    env.stake(&user, &agent, STAKE).unwrap();
    fails(env.admin(&user.key, SetPaused { paused: true }), HAS_ONE);
    env.pause(true);

    let paused = code(StakingError::Paused);
    fails(env.stake(&user, &agent, STAKE), paused);
    fails(env.mint_ram(&user, 1, 1, FUNDS), paused);
    env.unstake(&user, &agent, STAKE).unwrap();
    env.warp(START + COOLDOWN);
    env.withdraw(&user, &agent).unwrap();
    env.burn_ram(&user, 0, RAM, 0).unwrap();
    env.warp(START + 2 * COOLDOWN);
    env.unlock(&user, 0).unwrap();
    assert_eq!(env.balance(&user.tiny), FUNDS);

    env.pause(false);
    env.mint_ram(&user, id_at(env.now(), 0), STAKE, FUNDS)
        .unwrap();
    env.stake(&user, &agent, STAKE).unwrap();
}
