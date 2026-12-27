//! RAM and tokens that go around the program, and harm nobody else.

use super::*;

#[test]
fn bought_ram_can_be_staked_but_frees_no_tiny() {
    let mut env = Env::ready(Kind::Token2022);
    let minter = env.minter(10 * RAM);
    let buyer = env.user();
    let agent = Pubkey::new_unique();
    env.send_ram(&minter, &buyer, 10 * RAM);

    env.stake(&buyer, &agent, 4 * RAM).unwrap();
    assert_eq!(env.position(&buyer.pk(), &agent).staked, 4 * RAM);
    // The buyer has no lock, so there is nothing to burn against.
    assert!(env.burn_ram(&buyer, 0, RAM, 0).is_err());
    // A tiny lock of their own frees only its own TINY.
    env.mint_ram(&buyer, 0, 5, FUNDS).unwrap();
    fails(
        env.burn_ram(&buyer, 0, 6, 0),
        code(StakingError::MoreThanMinted),
    );
    assert!(env.burn_ram(&minter, 0, 1, 0).is_err());

    // The minter buys back, whoever minted it.
    env.send_ram(&buyer, &minter, 6 * RAM);
    env.burn_ram(&minter, 0, 6 * RAM, 0).unwrap();
    env.unstake(&buyer, &agent, 4 * RAM).unwrap();
    env.warp(START + COOLDOWN);
    env.withdraw(&buyer, &agent).unwrap();
    env.unlock(&minter, 0).unwrap();
    env.send_ram(&buyer, &minter, 4 * RAM);
    env.burn_ram(&minter, 0, 4 * RAM, 0).unwrap();
    env.warp(START + 2 * COOLDOWN);
    env.unlock(&minter, 0).unwrap();
    assert_eq!(env.balance(&minter.tiny), FUNDS);
    assert_eq!(env.balance(&vault_key()), env.lock(&buyer.pk(), 0).locked);
}

#[test]
fn guarded_token_accounts_never_trap_anything() {
    let mut env = Env::ready(Kind::Token2022);
    let mut user = env.minter(5 * RAM);
    let agent = Pubkey::new_unique();
    let (tiny, ram) = (user.tiny, user.ram);
    let guarded_ram = env.guarded_account(ram_key(), &user.key);
    let guarded_tiny = env.guarded_account(env.mint, &user.key);
    env.stake(&user, &agent, 2 * RAM).unwrap();
    env.unstake(&user, &agent, 2 * RAM).unwrap();
    env.burn_ram(&user, 0, RAM, 0).unwrap();
    env.wait(COOLDOWN);

    // Token-2022 refuses these, and nothing in the program changes.
    user.ram = guarded_ram;
    user.tiny = guarded_tiny;
    assert!(env.withdraw(&user, &agent).is_err());
    assert!(env.unlock(&user, 0).is_err());
    let id = id_at(env.now(), 1);
    let args = args::MintRam {
        id,
        ram: RAM,
        max_tiny: FUNDS,
    };
    let mut accounts = env.mint_ram_accounts(&user, id);
    accounts.owner_tiny = tiny;
    env.call(accounts, args, &user.key).unwrap();
    assert!(env.stake(&user, &agent, RAM).is_err());
    assert_eq!(env.position(&user.pk(), &agent).pending, 2 * RAM);

    // Another account of the same owner works.
    user.ram = ram;
    user.tiny = tiny;
    env.withdraw(&user, &agent).unwrap();
    env.unlock(&user, 0).unwrap();
    // RAM in the guarded account can be burned once it is moved by hand.
    user.ram = guarded_ram;
    assert!(env.burn_ram(&user, 1, RAM, 0).is_err());
    let plain = User {
        key: user.key.insecure_clone(),
        tiny,
        ram,
    };
    env.send_ram(&user, &plain, RAM);
    env.burn_ram(&plain, id, RAM, 0).unwrap();
    env.burn_ram(&plain, 0, 4 * RAM, 0).unwrap();
    env.wait(COOLDOWN);
    env.unlock(&plain, 0).unwrap();
    env.unlock(&plain, id).unwrap();
    assert_eq!(env.balance(&tiny), FUNDS);
}

#[test]
fn burning_directly_lowers_the_price_but_not_the_debt() {
    let mut env = Env::ready(Kind::Legacy);
    let user = env.minter(50 * RAM);
    let before = env.lock(&user.pk(), 0);
    let dear = price(&env, RAM);
    env.burn_directly(&user, 20 * RAM);

    assert_eq!(env.ram_supply(), 30 * RAM);
    assert!(price(&env, RAM) < dear);
    let lock = env.lock(&user.pk(), 0);
    assert_eq!((lock.locked, lock.minted), (before.locked, before.minted));
    // What is left of the RAM frees its share and no more.
    env.burn_ram(&user, 0, 30 * RAM, 0).unwrap();
    let lock = env.lock(&user.pk(), 0);
    assert_eq!(lock.minted, 20 * RAM);
    assert_eq!(
        lock.pending,
        before.locked / 5 * 3 + before.locked % 5 * 3 / 5
    );
    // The rest needs RAM again.
    assert!(env.burn_ram(&user, 0, 1, 0).is_err());
    let other = env.minter(20 * RAM);
    env.send_ram(&other, &user, 20 * RAM);
    env.burn_ram(&user, 0, 20 * RAM, 0).unwrap();
    env.warp(START + COOLDOWN);
    env.unlock(&user, 0).unwrap();
    assert_eq!(env.balance(&user.tiny), FUNDS);
}

#[test]
fn donations_change_nothing() {
    let mut env = Env::ready(Kind::Token2022);
    let user = env.minter(20 * RAM);
    let (cost, locked) = (price(&env, RAM), env.lock(&user.pk(), 0).locked);
    env.donate_tiny(&user, vault_key(), 1_000 * RAM);
    env.donate_ram(&user, ram_vault_key(), RAM);
    assert_eq!(price(&env, RAM), cost);
    assert_eq!(env.lock(&user.pk(), 0).locked, locked);
    assert_eq!(env.config().total_staked, 0);
    env.burn_ram(&user, 0, 19 * RAM, 0).unwrap();
    assert_eq!(env.lock(&user.pk(), 0).pending, locked * 19 / 20);
}

/// Token-2022 looks at the delegate before the owner. So who names themselves the delegate can
/// spend only that amount from the account, until they take it back.
#[test]
fn a_holder_who_is_their_own_delegate_can_burn_after_revoking_it() {
    let mut env = Env::ready(Kind::Token2022);
    let user = env.minter(5 * RAM);
    let program = spl_token_2022::ID;
    let approve = token_ix::approve(&program, &user.ram, &user.pk(), &user.pk(), &[], RAM);
    env.send(&[approve.unwrap()], &[&user.key]).unwrap();

    assert!(env.burn_ram(&user, 0, RAM + 1, 0).is_err());
    assert_eq!(env.lock(&user.pk(), 0).minted, 5 * RAM);
    env.burn_ram(&user, 0, RAM, 0).unwrap();

    let approve = token_ix::approve(&program, &user.ram, &user.pk(), &user.pk(), &[], 1);
    env.send(&[approve.unwrap()], &[&user.key]).unwrap();
    assert!(env.burn_ram(&user, 0, 4 * RAM, 0).is_err());
    let revoke = token_ix::revoke(&program, &user.ram, &user.pk(), &[]);
    env.send(&[revoke.unwrap()], &[&user.key]).unwrap();
    env.burn_ram(&user, 0, 4 * RAM, 0).unwrap();
    env.wait(COOLDOWN);
    env.unlock(&user, 0).unwrap();
    assert_eq!(env.balance(&user.tiny), FUNDS);
}
