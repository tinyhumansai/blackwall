//! What a lock's id must be, so that no address is ever used for a second lock.

use super::*;
use staking::{LOCK_ID_WINDOW_SECS, MIN_COOLDOWN_SECS};

/// The refusal of an id whose time is too far from the chain's.
fn bad_id() -> u32 {
    code(StakingError::BadLockId)
}

#[test]
fn an_id_starts_with_the_time_now() {
    let mut env = Env::ready(Kind::Legacy);
    let user = env.user();
    env.wait(12_345);
    let now = env.now();
    assert_eq!(LOCK_ID_WINDOW_SECS, 1800);
    for (number, (time, works)) in [
        (now - 1801, false),
        (now - 1800, true),
        (now, true),
        (now + 1800, true),
        (now + 1801, false),
        // As far as the 32 bits go.
        (0, false),
        (i64::from(u32::MAX), false),
        (1 << 31, false),
    ]
    .into_iter()
    .enumerate()
    {
        for number in [number as u32, u32::MAX - number as u32] {
            let outcome = env.mint_ram(&user, id_at(time, number), RAM, FUNDS);
            if works {
                outcome.unwrap();
            } else {
                fails(outcome, bad_id());
            }
        }
    }
}

/// The time is signed on the chain. Before 1970 and from February 2106, when 32 bits no longer
/// hold it, nobody can mint. But nothing overflows into a time that would do, and everyone
/// still gets out.
#[test]
fn no_clock_makes_a_wrong_id_work() {
    let mut env = Env::ready(Kind::Legacy);
    let user = env.minter(RAM);
    env.burn_ram(&user, 0, RAM, 0).unwrap();
    for now in [
        i64::MIN,
        -1 << 32,
        -1801,
        u32::MAX as i64 + 1801,
        1 << 32 | START,
        i64::MAX,
    ] {
        env.warp(now);
        for time in [0, 1, START, i64::from(u32::MAX)] {
            fails(env.mint_ram(&user, id_at(time, 5), RAM, FUNDS), bad_id());
        }
    }
    env.unlock(&user, 0).unwrap();
}

/// The fastest anyone can close a lock: the shortest wait, a burn right after the mint, and
/// an id from as far ahead as it may be.
#[test]
fn a_closed_locks_id_never_works_again() {
    let mut env = Env::ready(Kind::Legacy);
    let deployer = env.deployer.insecure_clone();
    let cooldown_secs = MIN_COOLDOWN_SECS;
    let shortest = args::SetCooldown { cooldown_secs };
    env.admin(&deployer, shortest).unwrap();
    let (user, other) = (env.user(), env.user());
    let id = id_at(env.now() + LOCK_ID_WINDOW_SECS, 0);
    env.mint_ram(&user, id, RAM, FUNDS).unwrap();
    env.burn_ram(&user, id, RAM, 0).unwrap();
    env.wait(MIN_COOLDOWN_SECS - 1);
    fails(env.unlock(&user, id), code(StakingError::CoolingDown));
    env.wait(1);

    // In the same transaction, and then for good.
    let unlock = instruction(env.unlock_accounts(&user, id), args::Unlock {});
    let (ram, max_tiny) = (RAM, FUNDS);
    let mint = args::MintRam { id, ram, max_tiny };
    let mint = instruction(env.mint_ram_accounts(&user, id), mint);
    fails(env.send(&[unlock, mint], &[&user.key]), bad_id());
    env.unlock(&user, id).unwrap();
    let nft = nft_key(&user.pk(), id);
    for wait in [0, 1, 3600, MIN_COOLDOWN_SECS, 365 * 24 * 60 * 60] {
        env.wait(wait);
        fails(env.mint_ram(&user, id, RAM, FUNDS), bad_id());
        assert!(env.is_gone(&nft) && env.is_gone(&lock_of(&nft)));
    }
    // For somebody else the same id is another address, and just as old.
    assert_ne!(nft_key(&other.pk(), id), nft);
    fails(env.mint_ram(&other, id, RAM, FUNDS), bad_id());
    // A new one works.
    env.mint_ram(&user, id_at(env.now(), 0), RAM, FUNDS)
        .unwrap();
}

/// Two people can pick the same id at the same time.
#[test]
fn an_id_belongs_to_its_minter() {
    let mut env = Env::ready(Kind::Legacy);
    let (one, two) = (env.minter(RAM), env.minter(2 * RAM));
    assert_ne!(nft_key(&one.pk(), 0), nft_key(&two.pk(), 0));
    assert_eq!(env.lock(&one.pk(), 0).minted, RAM);
    assert_eq!(env.lock(&two.pk(), 0).minted, 2 * RAM);
}

/// The last second of the format, and the last one that its ids work in.
#[test]
fn minting_ends_in_2106() {
    let mut env = Env::ready(Kind::Legacy);
    let user = env.user();
    let last = i64::from(u32::MAX);
    env.warp(last + LOCK_ID_WINDOW_SECS);
    env.mint_ram(&user, id_at(last, 0), RAM, FUNDS).unwrap();
    env.wait(1);
    fails(env.mint_ram(&user, id_at(last, 1), RAM, FUNDS), bad_id());
    // Everything else goes on.
    env.stake(&user, &user.pk(), RAM).unwrap();
    env.unstake(&user, &user.pk(), RAM).unwrap();
    env.wait(COOLDOWN);
    env.withdraw(&user, &user.pk()).unwrap();
    env.burn_ram(&user, id_at(last, 0), RAM, 0).unwrap();
    env.wait(COOLDOWN);
    env.unlock(&user, id_at(last, 0)).unwrap();
}
