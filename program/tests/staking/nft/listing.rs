//! An NFT that somebody else may move, as marketplaces ask for.

use super::*;

/// Otherwise the lock could be emptied in the moment before it sells.
#[test]
fn a_listed_lock_cannot_be_emptied() {
    let (mut env, seller, buyer, nft) = sale(Kind::Legacy);
    env.burn_ram(&seller, 0, RAM, 0).unwrap();
    env.wait(COOLDOWN);
    env.list_nft(&seller, &nft, &buyer.pk());
    let listed = code(StakingError::Listed);
    fails(env.unlock(&seller, 0), listed);
    fails(env.burn_ram(&seller, 0, RAM, 0), listed);
    // The marketplace isn't the holder either.
    let mut accounts = env.unlock_accounts_of(&buyer, &nft);
    accounts.holder_nft = nft_account(&seller.pk(), &nft);
    fails(env.call(accounts, args::Unlock {}, &buyer.key), TOKEN_OWNER);

    env.unlist_nft(&seller, &nft);
    env.unlock(&seller, 0).unwrap();
    env.burn_ram(&seller, 0, RAM, 0).unwrap();
}

/// The rule can't stop this, so a buyer has to look at the lock when they buy.
#[test]
fn a_seller_can_unlist_empty_and_list_again() {
    let (mut env, seller, buyer, nft) = sale(Kind::Token2022);
    env.list_nft(&seller, &nft, &buyer.pk());
    env.unlist_nft(&seller, &nft);
    env.burn_ram(&seller, 0, 10 * RAM - 1, 0).unwrap();
    env.wait(COOLDOWN);
    env.unlock(&seller, 0).unwrap();
    env.list_nft(&seller, &nft, &buyer.pk());
    assert_eq!(env.lock(&seller.pk(), 0).minted, 1);
    assert_eq!(env.nft_supply(&nft), 1);
}
