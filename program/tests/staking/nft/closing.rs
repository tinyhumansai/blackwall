//! The last `unlock` leaves nothing behind, and what can follow it.

use super::*;

#[test]
fn the_last_unlock_closes_all_three_and_returns_the_rent() {
    for kind in BOTH {
        let mut env = Env::ready(kind);
        let user = env.user();
        let before = env.lamports(&user.pk());
        let paid = env.mint_ram(&user, 0, 3 * RAM, FUNDS).unwrap().fee;
        let nft = nft_key(&user.pk(), 0);
        let accounts = [nft, lock_of(&nft), nft_account(&user.pk(), &nft)];
        let rent: u64 = accounts.iter().map(|key| env.lamports(key)).sum();
        println!("rent per lock: {rent} lamports");
        assert_eq!(env.lamports(&user.pk()), before - rent - paid);

        // Not while it owes anything, even after paying out.
        env.burn_ram(&user, 0, RAM, 0).unwrap();
        env.wait(COOLDOWN);
        env.unlock(&user, 0).unwrap();
        assert_eq!(env.nft_supply(&nft), 1);
        let left: u64 = accounts.iter().map(|key| env.lamports(key)).sum();
        assert_eq!(left, rent);

        env.burn_ram(&user, 0, 2 * RAM, 0).unwrap();
        env.wait(COOLDOWN);
        let before = env.lamports(&user.pk());
        let fee = env.unlock(&user, 0).unwrap().fee;
        assert!(accounts.iter().all(|key| env.is_gone(key)));
        assert_eq!(env.lamports(&user.pk()), before + rent - fee);
    }
}

/// Everyone who ever held it may still have an account for that mint, with or without a later
/// one from anybody. No other NFT ever comes to it.
#[test]
fn old_empty_accounts_of_a_closed_lock_are_worth_nothing() {
    let (mut env, seller, buyer, nft) = sale(Kind::Legacy);
    env.send_nft(&seller, &buyer, &nft);
    env.send_ram(&seller, &buyer, 10 * RAM);
    let other = env.token_account(spl_token_2022::ID, nft, &buyer.pk());
    env.send(&[send_nft_ix(&buyer, &other, &nft)], &[&buyer.key])
        .unwrap();
    let mut accounts = env.burn_accounts_of(&buyer, &nft);
    accounts.holder_nft = other;
    let burn = args::BurnRam {
        ram: 10 * RAM,
        min_tiny: 0,
    };
    env.call(accounts, burn, &buyer.key).unwrap();
    env.wait(COOLDOWN);
    let mut accounts = env.unlock_accounts_of(&buyer, &nft);
    accounts.holder_nft = other;
    env.call(accounts, args::Unlock {}, &buyer.key).unwrap();

    assert!(env.is_gone(&nft));
    assert_eq!(env.balance(&nft_account(&buyer.pk(), &nft)), 0);
    fails(env.unlock_with(&buyer, &nft), NOT_INITIALIZED);
    // The minter still has an account for it too. With it or without, the id is used up.
    assert!(env.mint_ram(&seller, 0, RAM, FUNDS).is_err());
    env.close_nft_account(&seller, &nft);
    fails(
        env.mint_ram(&seller, 0, RAM, FUNDS),
        code(StakingError::BadLockId),
    );
    env.mint_ram(&seller, id_at(env.now(), 0), RAM, FUNDS)
        .unwrap();
}

/// Its TINY stays locked for good, and nobody can get a second NFT. Other locks go on.
#[test]
fn a_destroyed_nft_is_never_replaced() {
    let (mut env, seller, other, nft) = sale(Kind::Legacy);
    env.mint_ram(&other, 0, RAM, FUNDS).unwrap();
    let account = nft_account(&seller.pk(), &nft);
    let locked = env.lock(&seller.pk(), 0).locked;
    let ix = token_ix::burn(&spl_token_2022::ID, &account, &nft, &seller.pk(), &[], 1);
    env.send(&[ix.unwrap()], &[&seller.key]).unwrap();
    assert_eq!(env.nft_supply(&nft), 0);

    fails(env.burn_ram(&seller, 0, RAM, 0), not_holder());
    env.close_nft_account(&seller, &nft);
    assert!(env.mint_ram(&seller, 0, RAM, FUNDS).is_err());
    let lock = env.lock(&seller.pk(), 0);
    assert_eq!((lock.locked, lock.minted), (locked, 10 * RAM));

    env.burn_ram(&other, 0, RAM, 0).unwrap();
    env.wait(COOLDOWN);
    env.unlock(&other, 0).unwrap();
    assert_eq!(env.balance(&vault_key()), locked);
}
