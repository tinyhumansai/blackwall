//! What can keep a holder from the last `unlock`, and how they get out all the same.

use super::*;

/// Runs the last `unlock`, which is refused while the NFT is in `stuck`, and works once the
/// holder has moved it into their associated account.
fn moving_it_helps(env: &mut Env, holder: &User, nft: &Pubkey, stuck: Pubkey) {
    let mut accounts = env.burn_accounts_of(holder, nft);
    accounts.holder_nft = stuck;
    let burn = args::BurnRam {
        ram: 10 * RAM,
        min_tiny: 0,
    };
    env.call(accounts, burn, &holder.key).unwrap();
    env.wait(COOLDOWN);
    let mut accounts = env.unlock_accounts_of(holder, nft);
    accounts.holder_nft = stuck;
    let vault = env.balance(&vault_key());
    assert!(env.call(accounts, args::Unlock {}, &holder.key).is_err());
    assert_eq!(env.balance(&vault_key()), vault);

    let home = env.open_nft_account(holder, &holder.pk(), nft);
    let pk = holder.pk();
    let program = spl_token_2022::ID;
    let ix = token_ix::transfer_checked(&program, &stuck, nft, &home, &pk, &[], 1, 0);
    env.send(&[ix.unwrap()], &[&holder.key]).unwrap();
    env.unlock_with(holder, nft).unwrap();
    assert!(env.is_gone(nft));
}

/// The guard refuses a burn from inside another program, but not a transfer by hand.
#[test]
fn a_guarded_account_only_delays_the_last_unlock() {
    let (mut env, seller, buyer, nft) = sale(Kind::Legacy);
    let guarded = env.guarded_account(nft, &buyer.key);
    env.send_ram(&seller, &buyer, 10 * RAM);
    let memo = memo_ix();
    let ix = send_nft_ix(&seller, &guarded, &nft);
    env.send(&[memo, ix], &[&seller.key]).unwrap();
    moving_it_helps(&mut env, &buyer, &nft, guarded);
}

/// A seller can hand over the token account instead of the NFT, and stay the one who may
/// close it. That stops the closing, but not the transfer.
#[test]
fn a_kept_close_authority_only_delays_the_last_unlock() {
    let (mut env, seller, buyer, nft) = sale(Kind::Legacy);
    let (program, pk) = (spl_token_2022::ID, seller.pk());
    let account = env.token_account(program, nft, &pk);
    let set = |new: &Pubkey, kind| {
        token_ix::set_authority(&program, &account, Some(new), kind, &pk, &[]).unwrap()
    };
    let ixs = [
        send_nft_ix(&seller, &account, &nft),
        set(&pk, token_ix::AuthorityType::CloseAccount),
        set(&buyer.pk(), token_ix::AuthorityType::AccountOwner),
    ];
    env.send(&ixs, &[&seller.key]).unwrap();
    env.send_ram(&seller, &buyer, 10 * RAM);
    moving_it_helps(&mut env, &buyer, &nft, account);
}

/// Neither the pause nor any target is looked at on the way out.
#[test]
fn a_buyer_gets_out_while_paused() {
    let (mut env, seller, buyer, nft) = sale(Kind::Token2022);
    env.send_nft(&seller, &buyer, &nft);
    env.send_ram(&seller, &buyer, 10 * RAM);
    env.wait(staking::TARGET_INTERVAL_SECS);
    env.set_target(TARGET / 10 * 9).unwrap();
    env.pause(true);
    env.burn_against(&buyer, &nft, 10 * RAM, 0).unwrap();
    env.wait(COOLDOWN);
    env.unlock_with(&buyer, &nft).unwrap();
    assert!(env.is_gone(&nft));
}
