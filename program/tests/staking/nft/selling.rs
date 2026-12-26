//! The NFT changes hands, and the lock with it.

use super::*;

/// The buyer brings the RAM, and gets the TINY and the rent.
#[test]
fn a_buyer_can_act_at_once_and_gets_everything() {
    for kind in BOTH {
        let (mut env, seller, buyer, nft) = sale(kind);
        let locked = env.lock(&seller.pk(), 0).locked;
        env.send_nft(&seller, &buyer, &nft);
        env.send_ram(&seller, &buyer, 10 * RAM);
        let meta = env.burn_against(&buyer, &nft, 10 * RAM, locked).unwrap();
        emitted(
            &meta,
            staking::RamBurned {
                holder: buyer.pk(),
                nft,
                ram: 10 * RAM,
                tiny: locked,
                unlock_at: START + COOLDOWN,
            },
        );
        env.wait(COOLDOWN);
        let meta = env.unlock_with(&buyer, &nft).unwrap();
        emitted(
            &meta,
            staking::Unlocked {
                holder: buyer.pk(),
                nft,
                tiny: locked,
            },
        );
        assert_eq!(env.balance(&buyer.tiny), FUNDS + locked);
        assert_eq!(env.balance(&seller.tiny), FUNDS - locked);
        assert!(env.is_gone(&nft));
    }
}

#[test]
fn a_minter_who_sold_has_no_power_left() {
    let (mut env, seller, buyer, nft) = sale(Kind::Token2022);
    env.burn_ram(&seller, 0, RAM, 0).unwrap();
    env.send_nft(&seller, &buyer, &nft);
    env.wait(COOLDOWN);
    // With their own empty account, and with the buyer's.
    fails(env.unlock(&seller, 0), not_holder());
    fails(env.burn_ram(&seller, 0, RAM, 0), not_holder());
    let mut accounts = env.unlock_accounts(&seller, 0);
    accounts.holder_nft = nft_account(&buyer.pk(), &nft);
    fails(
        env.call(accounts, args::Unlock {}, &seller.key),
        TOKEN_OWNER,
    );
    // Nor can they open the same lock again.
    assert!(env.mint_ram(&seller, 0, RAM, FUNDS).is_err());
    env.unlock_with(&buyer, &nft).unwrap();
}

/// What cools down moves with the NFT, and so does its clock.
#[test]
fn a_sale_in_the_middle_of_a_cooldown_moves_the_pending_tiny() {
    let (mut env, seller, buyer, nft) = sale(Kind::Legacy);
    env.burn_ram(&seller, 0, 4 * RAM, 0).unwrap();
    let pending = env.lock(&seller.pk(), 0).pending;
    env.wait(COOLDOWN / 2);
    env.send_nft(&seller, &buyer, &nft);
    fails(
        env.unlock_with(&buyer, &nft),
        code(StakingError::CoolingDown),
    );
    env.warp(START + COOLDOWN);
    fails(env.unlock(&seller, 0), not_holder());
    env.unlock_with(&buyer, &nft).unwrap();
    assert_eq!(env.balance(&buyer.tiny), FUNDS + pending);
}

/// One transaction can't make two people holders at the same time, or anyone twice.
#[test]
fn sending_it_away_and_back_in_one_transaction_gains_nothing() {
    let (mut env, seller, buyer, nft) = sale(Kind::Legacy);
    env.burn_ram(&seller, 0, 4 * RAM, 0).unwrap();
    let before = env.lock(&seller.pk(), 0);
    env.wait(COOLDOWN);
    env.open_nft_account(&seller, &buyer.pk(), &nft);
    let away = send_nft_ix(&seller, &nft_account(&buyer.pk(), &nft), &nft);
    let back = send_nft_ix(&buyer, &nft_account(&seller.pk(), &nft), &nft);
    let by =
        |env: &Env, user: &User| instruction(env.unlock_accounts_of(user, &nft), args::Unlock {});
    let (first, second) = (by(&env, &seller), by(&env, &buyer));
    let both = [&seller.key, &buyer.key];
    // Paid out twice, once to each.
    let zero = code(StakingError::ZeroAmount);
    fails(
        env.send(&[first.clone(), away.clone(), second], &both),
        zero,
    );
    // Used while it is away.
    fails(
        env.send(&[away.clone(), first.clone(), back.clone()], &both),
        not_holder(),
    );
    env.send(&[away, back, first], &both).unwrap();
    let after = env.lock(&seller.pk(), 0);
    assert_eq!((after.locked, after.minted), (before.locked, before.minted));
    assert_eq!(env.balance(&seller.tiny), FUNDS - before.locked);
    assert_eq!(env.balance(&buyer.tiny), FUNDS);
}
