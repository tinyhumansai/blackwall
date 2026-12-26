//! In and out again, and getting back exactly what was paid.

use super::*;

#[test]
fn the_whole_way_round_returns_exactly_the_tiny() {
    for kind in BOTH {
        let mut env = Env::ready(kind);
        let user = env.user();
        let (owner, agent) = (user.pk(), Pubkey::new_unique());
        let ram = 3 * RAM + 7;
        let tiny = price(&env, ram);

        let meta = env.mint_ram(&user, 0, ram, tiny).unwrap();
        emitted(
            &meta,
            staking::RamMinted {
                minter: owner,
                nft: nft_key(&owner, 0),
                id: full_id(0),
                ram,
                tiny,
            },
        );
        let lock = env.lock(&owner, 0);
        assert_eq!((lock.locked, lock.minted, lock.pending), (tiny, ram, 0));
        assert_eq!(env.balance(&vault_key()), tiny);
        assert_eq!(env.balance(&user.tiny), FUNDS - tiny);
        assert_eq!((env.balance(&user.ram), env.ram_supply()), (ram, ram));

        env.stake(&user, &agent, ram).unwrap();
        // Staked RAM can't be burned.
        assert!(env.burn_ram(&user, 0, 1, 0).is_err());
        env.unstake(&user, &agent, ram).unwrap();
        env.warp(START + COOLDOWN);
        env.withdraw(&user, &agent).unwrap();

        let meta = env.burn_ram(&user, 0, ram, tiny).unwrap();
        let unlock_at = START + 2 * COOLDOWN;
        emitted(
            &meta,
            staking::RamBurned {
                holder: owner,
                nft: nft_key(&owner, 0),
                ram,
                tiny,
                unlock_at,
            },
        );
        let lock = env.lock(&owner, 0);
        assert_eq!((lock.locked, lock.minted, lock.pending), (0, 0, tiny));
        assert_eq!((env.balance(&user.ram), env.ram_supply()), (0, 0));
        assert_eq!(env.balance(&vault_key()), tiny);

        env.warp(unlock_at - 1);
        fails(env.unlock(&user, 0), code(StakingError::CoolingDown));
        env.warp(unlock_at);
        let meta = env.unlock(&user, 0).unwrap();
        emitted(
            &meta,
            staking::Unlocked {
                holder: owner,
                nft: nft_key(&owner, 0),
                tiny,
            },
        );
        assert_eq!(env.balance(&user.tiny), FUNDS);
        assert_eq!(env.balance(&vault_key()), 0);
        assert!(env.is_gone(&lock_key(&owner, 0)));
        fails(env.unlock(&user, 0), NOT_INITIALIZED);
    }
}

#[test]
fn partial_burns_round_against_the_burner_until_the_last() {
    let mut env = Env::ready(Kind::Legacy);
    env.minter(80 * RAM);
    let user = env.minter(13);
    let locked = env.lock(&user.pk(), 0).locked;
    assert_ne!(locked % 13, 0);

    let (mut left, mut freed) = (locked, 0);
    for (i, ram) in [1, 3, 2, 5, 2].into_iter().enumerate() {
        let minted = [13, 12, 9, 7, 2][i];
        let share = left * ram / minted;
        assert!(share >= 1_000_000 * ram);
        env.burn_ram(&user, 0, ram, 0).unwrap();
        left -= share;
        freed += share;
        let lock = env.lock(&user.pk(), 0);
        assert_eq!((lock.locked, lock.pending), (left, freed));
    }
    assert_eq!((left, freed), (0, locked));
    env.warp(START + COOLDOWN);
    env.unlock(&user, 0).unwrap();
    assert_eq!(env.balance(&user.tiny), FUNDS);
}

#[test]
fn each_mint_gives_back_exactly_what_it_paid() {
    let mut env = Env::ready(Kind::Legacy);
    let (user, buyer) = (env.minter(9 * RAM), env.user());
    let owner = user.pk();
    let cheap = env.lock(&owner, 0).locked;
    env.send_ram(&user, &buyer, 9 * RAM);
    env.minter(90 * RAM);
    let last = id_at(START, u32::MAX);
    let dear = price(&env, RAM);
    env.mint_ram(&user, last, RAM, dear).unwrap();
    assert!(dear > 5 * cheap / 9);

    // The new RAM frees the new lock's TINY, and the old lock never notices.
    env.burn_ram(&user, last, RAM, 0).unwrap();
    env.wait(COOLDOWN);
    let before = env.balance(&user.tiny);
    env.unlock(&user, last).unwrap();
    assert_eq!(env.balance(&user.tiny), before + dear);
    assert!(env.is_gone(&lock_key(&owner, last)));
    let old = env.lock(&owner, 0);
    assert_eq!((old.locked, old.minted, old.pending), (cheap, 9 * RAM, 0));
}
