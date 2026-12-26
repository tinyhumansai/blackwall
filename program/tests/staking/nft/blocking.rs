//! Getting in the way of somebody's mint.

use super::*;

/// Anyone can send SOL to an address that doesn't exist yet.
#[test]
fn funding_the_new_accounts_first_blocks_nothing() {
    for lamports in [1, 1_000_000, 100_000_000] {
        let mut env = Env::ready(Kind::Legacy);
        let (user, attacker) = (env.user(), env.user());
        let nft = nft_key(&user.pk(), 0);
        let new = [nft, lock_of(&nft), nft_account(&user.pk(), &nft)];
        for key in &new {
            // An amount below the rent of an empty account can't be sent on a real chain.
            env.svm.airdrop(key, lamports.max(890_880)).unwrap();
        }
        env.mint_ram(&user, 0, RAM, FUNDS).unwrap();
        assert_eq!(env.nft_supply(&nft), 1);
        env.burn_ram(&user, 0, RAM, 0).unwrap();
        env.wait(COOLDOWN);
        env.unlock(&user, 0).unwrap();
        assert!(new.iter().all(|key| env.is_gone(key)));
        drop(attacker);
    }
}

/// The associated token program asks for the mint, which isn't there before the lock is.
#[test]
fn nobody_can_open_the_minters_account_before_the_mint() {
    let mut env = Env::ready(Kind::Legacy);
    let (user, attacker) = (env.user(), env.user());
    let nft = nft_key(&user.pk(), 0);
    let ix = open_nft_ix(&attacker.pk(), &user.pk(), &nft);
    assert!(env.send(&[ix], &[&attacker.key]).is_err());
    env.mint_ram(&user, 0, RAM, FUNDS).unwrap();
}

/// Once a lock is sold, anyone can put back the account that the minter closed. That blocks
/// this id after the lock closes, and nothing else, until the minter closes it again.
#[test]
fn an_account_opened_for_the_minter_only_blocks_the_old_id() {
    let (mut env, seller, buyer, nft) = sale(Kind::Legacy);
    env.send_nft(&seller, &buyer, &nft);
    env.send_ram(&seller, &buyer, 10 * RAM);
    env.close_nft_account(&seller, &nft);
    env.open_nft_account(&buyer, &seller.pk(), &nft);
    env.burn_against(&buyer, &nft, 10 * RAM, 0).unwrap();
    env.wait(COOLDOWN);
    env.unlock_with(&buyer, &nft).unwrap();

    assert!(env.mint_ram(&seller, 0, RAM, FUNDS).is_err());
    env.mint_ram(&seller, 1, RAM, FUNDS).unwrap();
    env.close_nft_account(&seller, &nft);
    env.mint_ram(&seller, 0, RAM, FUNDS).unwrap();
}
