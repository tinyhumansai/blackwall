//! Numbers that the program can't have written, put straight into its accounts. If one is ever
//! wrong all the same, the program must stop, and not go on with a sum that wrapped around.

use super::*;
use anchor_lang::{AccountDeserialize, AccountSerialize};

/// Changes an account of the program behind its back.
fn tamper<T: AccountDeserialize + AccountSerialize>(
    env: &mut Env,
    key: Pubkey,
    change: impl FnOnce(&mut T),
) {
    let mut account = env.svm.get_account(&key).unwrap();
    let mut state = T::try_deserialize(&mut account.data.as_slice()).unwrap();
    change(&mut state);
    let mut data = Vec::new();
    state.try_serialize(&mut data).unwrap();
    account.data[..data.len()].copy_from_slice(&data);
    env.svm.set_account(key, account).unwrap();
}

#[test]
fn a_wait_past_the_end_of_time_never_starts() {
    let mut env = Env::ready(Kind::Legacy);
    let (user, agent) = (env.minter(RAM), Pubkey::new_unique());
    env.stake(&user, &agent, RAM / 2).unwrap();
    let overflow = code(StakingError::Overflow);
    env.warp(i64::MAX - COOLDOWN + 1);
    fails(env.burn_ram(&user, 0, 1, 0), overflow);
    fails(env.unstake(&user, &agent, RAM / 2), overflow);
    env.warp(i64::MAX - COOLDOWN);
    env.burn_ram(&user, 0, 1, 0).unwrap();
    env.unstake(&user, &agent, RAM / 2).unwrap();
    assert_eq!(env.lock(&user.pk(), 0).unlock_at, i64::MAX);
    assert_eq!(env.position(&user.pk(), &agent).unlock_at, i64::MAX);
}

#[test]
fn a_wrong_total_never_wraps_around() {
    let mut env = Env::ready(Kind::Legacy);
    let (user, agent) = (env.minter(RAM), Pubkey::new_unique());
    env.stake(&user, &agent, RAM / 2).unwrap();
    let overflow = code(StakingError::Overflow);
    let total = |total| move |config: &mut Config| config.total_staked = total;

    tamper(&mut env, config_key(), total(u64::MAX));
    fails(env.stake(&user, &agent, 1), overflow);
    tamper(&mut env, config_key(), total(RAM / 2 - 1));
    fails(env.unstake(&user, &agent, RAM / 2), overflow);
    assert_eq!(env.config().total_staked, RAM / 2 - 1);
    assert_eq!(env.position(&user.pk(), &agent).staked, RAM / 2);
}

#[test]
fn a_wrong_position_never_wraps_around() {
    let mut env = Env::ready(Kind::Legacy);
    let (user, agent) = (env.minter(RAM), Pubkey::new_unique());
    env.stake(&user, &agent, RAM / 2).unwrap();
    env.unstake(&user, &agent, RAM / 4).unwrap();
    let key = position_key(&user.pk(), &agent);
    let overflow = code(StakingError::Overflow);

    tamper(&mut env, key, |position: &mut Position| {
        position.pending = u64::MAX
    });
    fails(env.unstake(&user, &agent, RAM / 4), overflow);
    tamper(&mut env, key, |position: &mut Position| {
        position.staked = u64::MAX
    });
    fails(env.stake(&user, &agent, 1), overflow);
    let position = env.position(&user.pk(), &agent);
    assert_eq!((position.staked, position.pending), (u64::MAX, u64::MAX));
}

#[test]
fn a_move_never_wraps_around() {
    let mut env = Env::ready(Kind::Legacy);
    let (user, a, b) = (env.minter(RAM), Pubkey::new_unique(), Pubkey::new_unique());
    env.stake(&user, &a, RAM / 2).unwrap();
    env.stake(&user, &b, RAM / 2).unwrap();
    let (owner, amount) = (user.pk(), RAM / 4);
    let overflow = code(StakingError::Overflow);

    // The last midnight there is, and the end of time.
    let last = i64::MAX - i64::MAX % DAY;
    let margin = staking::MOVE_MARGIN_SECS;
    for now in [last - margin, i64::MAX - margin, i64::MAX] {
        env.warp(now);
        fails(env.move_stake(&user, &a, &b, amount), overflow);
    }
    env.warp(last - margin - 1);
    env.copy().move_stake(&user, &a, &b, amount).unwrap();
    env.warp(START);

    let staked = |staked| move |position: &mut Position| position.staked = staked;
    tamper(&mut env, position_key(&owner, &b), staked(u64::MAX));
    fails(env.move_stake(&user, &a, &b, amount), overflow);
    tamper(&mut env, position_key(&owner, &b), staked(RAM / 2));
    env.move_stake(&user, &a, &b, amount).unwrap();
    tamper(
        &mut env,
        arrival_key(&owner, &b),
        |arrival: &mut Arrival| arrival.amount = u64::MAX,
    );
    fails(env.move_stake(&user, &a, &b, amount), overflow);
    assert_eq!(env.position(&owner, &a).staked, RAM / 4);
    assert_eq!(env.position(&owner, &b).staked, 3 * RAM / 4);
}

#[test]
fn a_wrong_lock_never_wraps_around_or_closes_with_a_debt() {
    let mut env = Env::ready(Kind::Legacy);
    let user = env.minter(RAM);
    env.burn_ram(&user, 0, RAM / 2, 0).unwrap();
    let key = lock_key(&user.pk(), 0);
    let right = env.lock(&user.pk(), 0);

    tamper(&mut env, key, |lock: &mut Lock| lock.pending = u64::MAX);
    fails(
        env.burn_ram(&user, 0, RAM / 2, 0),
        code(StakingError::Overflow),
    );
    assert_eq!(env.balance(&user.ram), RAM / 2);

    // It still owes RAM, so it stays, even with no TINY for it.
    tamper(&mut env, key, |lock: &mut Lock| {
        (lock.locked, lock.pending) = (0, right.pending)
    });
    env.wait(COOLDOWN);
    env.unlock(&user, 0).unwrap();
    let left = env.lock(&user.pk(), 0);
    let left = (left.locked, left.minted, left.pending);
    assert_eq!(left, (0, RAM / 2, 0));
    assert_eq!(env.nft_supply(&nft_key(&user.pk(), 0)), 1);
}

#[test]
fn a_ram_mint_without_metadata_gets_no_link() {
    let mut env = Env::ready(Kind::Legacy);
    let mut mint = env.svm.get_account(&ram_key()).unwrap();
    // The mint and its pointer, which is where the metadata begins.
    let types = [ExtensionType::MetadataPointer];
    let len = ExtensionType::try_calculate_account_len::<MintState>(&types).unwrap();
    mint.data.truncate(len);
    env.svm.set_account(ram_key(), mint).unwrap();
    // Refused before the authority pays for anything.
    let (_, text) = env.set_ram_uri(staking::RAM_URI).unwrap_err();
    assert!(text.contains("InvalidAccountData"), "{text}");
    assert!(!text.contains("invoke [2]"), "{text}");
}
