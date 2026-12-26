//! Everything that isn't the NFT, passed as if it were.

use super::*;

/// The thief has a real lock of their own, and wants the victim's TINY.
#[test]
fn another_locks_nft_opens_nothing() {
    let (mut env, victim, _, nft) = sale(Kind::Legacy);
    let thief = env.minter(10 * RAM);
    env.burn_ram(&victim, 0, RAM, 0).unwrap();
    env.wait(COOLDOWN);
    let own = nft_key(&thief.pk(), 0);

    let mut accounts = env.unlock_accounts_of(&thief, &nft);
    accounts.holder_nft = nft_account(&thief.pk(), &own);
    fails(env.call(accounts, args::Unlock {}, &thief.key), TOKEN_MINT);
    // Their own mint too, with the victim's lock.
    let mut accounts = env.unlock_accounts_of(&thief, &own);
    accounts.lock = lock_of(&nft);
    fails(env.call(accounts, args::Unlock {}, &thief.key), SEEDS);
    let mut accounts = env.burn_accounts_of(&thief, &own);
    accounts.lock = lock_of(&nft);
    let burn = args::BurnRam {
        ram: RAM,
        min_tiny: 0,
    };
    fails(env.call(accounts, burn, &thief.key), SEEDS);
}

/// The metadata proves nothing: anyone can copy all of it, even who may update it.
#[test]
fn a_copy_with_the_same_metadata_opens_nothing() {
    let (mut env, victim, thief, nft) = sale(Kind::Legacy);
    env.burn_ram(&victim, 0, RAM, 0).unwrap();
    env.wait(COOLDOWN);
    let (fake, tokens) = env.copy_nft(&thief, &nft);
    assert_eq!(env.balance(&tokens), 1);

    let mut accounts = env.unlock_accounts_of(&thief, &nft);
    accounts.holder_nft = tokens;
    fails(env.call(accounts, args::Unlock {}, &thief.key), TOKEN_MINT);
    let mut accounts = env.unlock_accounts_of(&thief, &nft);
    accounts.holder_nft = tokens;
    accounts.nft_mint = fake;
    fails(env.call(accounts, args::Unlock {}, &thief.key), SEEDS);
    // It has no lock of its own.
    let accounts = env.unlock_accounts_of(&thief, &fake);
    fails(
        env.call(accounts, args::Unlock {}, &thief.key),
        NOT_INITIALIZED,
    );
}

#[test]
fn an_empty_account_for_the_nft_opens_nothing() {
    let (mut env, victim, thief, nft) = sale(Kind::Legacy);
    env.burn_ram(&victim, 0, RAM, 0).unwrap();
    env.wait(COOLDOWN);
    env.open_nft_account(&thief, &thief.pk(), &nft);
    env.send_ram(&victim, &thief, RAM);
    fails(env.unlock_with(&thief, &nft), not_holder());
    fails(env.burn_against(&thief, &nft, RAM, 0), not_holder());
}

/// No token program would write such an account. If one did, only Token-2022's word counts.
#[test]
fn an_account_of_the_other_token_program_opens_nothing() {
    let (mut env, victim, thief, nft) = sale(Kind::Legacy);
    env.burn_ram(&victim, 0, RAM, 0).unwrap();
    env.wait(COOLDOWN);
    let real = env.token_account(spl_token_2022::ID, nft, &thief.pk());
    let mut account = env.svm.get_account(&real).unwrap();
    account.data[64] = 1;
    account.owner = Kind::Legacy.program();
    let forged = Pubkey::new_unique();
    env.svm.set_account(forged, account).unwrap();

    let mut accounts = env.unlock_accounts_of(&thief, &nft);
    accounts.holder_nft = forged;
    fails(
        env.call(accounts, args::Unlock {}, &thief.key),
        TOKEN_PROGRAM,
    );
    let mut accounts = env.burn_accounts_of(&thief, &nft);
    accounts.holder_nft = forged;
    let burn = args::BurnRam {
        ram: RAM,
        min_tiny: 0,
    };
    fails(env.call(accounts, burn, &thief.key), TOKEN_PROGRAM);
}

/// Only the one it is in counts, and it doesn't have to be the associated one.
#[test]
fn of_two_accounts_only_the_one_with_the_nft_opens_the_lock() {
    let (mut env, seller, _, nft) = sale(Kind::Token2022);
    let other = env.token_account(spl_token_2022::ID, nft, &seller.pk());
    let ix = send_nft_ix(&seller, &other, &nft);
    env.send(&[ix], &[&seller.key]).unwrap();
    fails(env.burn_ram(&seller, 0, RAM, 0), not_holder());

    let mut accounts = env.burn_ram_accounts(&seller, 0);
    accounts.holder_nft = other;
    let burn = args::BurnRam {
        ram: 10 * RAM,
        min_tiny: 0,
    };
    env.call(accounts, burn, &seller.key).unwrap();
    env.wait(COOLDOWN);
    fails(env.unlock(&seller, 0), not_holder());
    let mut accounts = env.unlock_accounts(&seller, 0);
    accounts.holder_nft = other;
    env.call(accounts, args::Unlock {}, &seller.key).unwrap();
    assert!(env.is_gone(&other) && env.is_gone(&nft));
    assert_eq!(env.balance(&seller.tiny), FUNDS);
}
