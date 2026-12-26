//! Which amounts are refused, and what `min_tiny` is for.

use super::*;

#[test]
fn zero_and_too_much_are_refused() {
    let mut env = Env::ready(Kind::Legacy);
    let user = env.minter(RAM);
    let rich = env.minter(5 * RAM);
    let zero = code(StakingError::ZeroAmount);
    fails(env.mint_ram(&user, 1, 0, FUNDS), zero);
    fails(env.burn_ram(&user, 0, 0, 0), zero);
    fails(env.unlock(&user, 0), zero);
    env.send_ram(&rich, &user, 2 * RAM);
    let more = code(StakingError::MoreThanMinted);
    fails(env.burn_ram(&user, 0, RAM + 1, 0), more);
    fails(env.burn_ram(&user, 0, u64::MAX, 0), more);
    // More than the wallet holds.
    assert!(env.burn_ram(&rich, 0, 4 * RAM, 0).is_err());
    // More TINY than the wallet holds.
    let poor = env.user();
    let mut accounts = env.mint_ram_accounts(&poor, 0);
    accounts.owner_tiny = env.tiny_account(&poor.pk());
    let args = staking::instruction::MintRam {
        id: 0,
        ram: 1,
        max_tiny: FUNDS,
    };
    assert!(env.call(accounts, args, &poor.key).is_err());
    assert_eq!(env.ram_supply(), 6 * RAM);
}

#[test]
fn a_burn_that_frees_less_than_asked_is_refused() {
    let mut env = Env::ready(Kind::Legacy);
    env.minter(80 * RAM);
    let user = env.minter(13);
    let owner = user.pk();
    let less = code(StakingError::FreesLess);
    let locked = env.lock(&owner, 0).locked;
    // 5 of 13 units don't divide the TINY evenly: the limit is the rounded down share.
    let share = locked * 5 / 13;
    assert_ne!(locked * 5 % 13, 0);
    for min_tiny in [share + 1, locked, u64::MAX] {
        fails(env.burn_ram(&user, 0, 5, min_tiny), less);
    }
    let lock = env.lock(&owner, 0);
    assert_eq!((lock.locked, lock.minted, lock.pending), (locked, 13, 0));
    assert_eq!(env.balance(&user.ram), 13);
    env.burn_ram(&user, 0, 5, share).unwrap();
    assert_eq!(env.lock(&owner, 0).pending, share);

    // 0 asks for nothing.
    env.burn_ram(&user, 0, 1, 0).unwrap();
    // It is this burn's TINY that counts, not all that is pending.
    let rest = env.lock(&owner, 0).locked;
    fails(env.burn_ram(&user, 0, 7, rest + 1), less);
    env.burn_ram(&user, 0, 7, rest).unwrap();
    assert_eq!(env.lock(&owner, 0).pending, locked);
}

#[test]
fn a_limit_stops_a_burn_against_the_wrong_lock() {
    let mut env = Env::ready(Kind::Legacy);
    let user = env.minter(RAM);
    env.minter(90 * RAM);
    env.mint_ram(&user, 1, RAM, FUNDS).unwrap();
    let owner = user.pk();
    let (cheap, dear) = (env.lock(&owner, 0).locked, env.lock(&owner, 1).locked);
    assert!(dear > cheap);

    // Meant for the dear lock, sent to the cheap one.
    fails(
        env.burn_ram(&user, 0, RAM, dear),
        code(StakingError::FreesLess),
    );
    assert_eq!(env.balance(&user.ram), 2 * RAM);
    assert_eq!(env.lock(&owner, 0).minted, RAM);
    env.burn_ram(&user, 1, RAM, dear).unwrap();
    assert_eq!(env.lock(&owner, 1).pending, dear);
}
