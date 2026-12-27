//! `unlock`.

use std::mem::ManuallyDrop;

use anchor_lang::{prelude::*, Discriminator};
use staking::{Config, Lock};

use crate::{accounts::*, layout::NFT_LEN, proof, stubs::*, tokens::*};

// Where things are in a lock.
const ID: usize = 72;
const LOCKED: usize = 80;
const MINTED: usize = 88;
const PENDING: usize = 96;
const UNLOCK_AT: usize = 104;
pub const BUMP: usize = 112;

const COUNT: usize = 10;
type Accounts = [AccountInfo<'static>; COUNT];

/// Accounts of any contents, at any addresses.
fn any_accounts() -> Held<COUNT> {
    ManuallyDrop::new([
        no_data(),
        any_account::<{ 8 + Config::INIT_SPACE }>(),
        any_account::<{ 8 + Lock::INIT_SPACE }>(),
        // As `mint_ram` makes them. The mint is longer still, with its name in it, but nothing
        // reads that part.
        any_account::<NFT_LEN>(),
        any_account::<ATA_LEN>(),
        any_account::<MINT_LEN>(),
        any_account::<ACCOUNT_LEN>(),
        any_account::<ACCOUNT_LEN>(),
        no_data(),
        no_data(),
    ])
}

/// Runs `unlock` as the chain does, and says whether it succeeded.
fn unlock(accounts: &'static Accounts, now: i64) -> bool {
    unsafe { NOW = now };
    let name = staking::instruction::Unlock::DISCRIMINATOR;
    let result = staking::entry(&staking::ID, accounts, name);
    let done = result.is_ok();
    std::mem::forget(result);
    done
}

/// The lock as it is in the account.
pub fn lock_in(lock: &AccountInfo) -> [u64; 5] {
    [LOCKED, MINTED, PENDING, UNLOCK_AT, ID].map(|at| number(lock, at))
}

proof! {
    fn unlock_pays_the_holder_what_is_pending() {
        let held = any_accounts();
        let accounts = forever(&held);
        let [holder, _, lock, _, holder_nft, _, vault, holder_tiny, _, _] = accounts;
        let now = kani::any();
        let [_, _, pending, unlock_at, _] = lock_in(lock);
        let balances = [vault, holder_tiny, holder_nft].map(|account| number(account, AMOUNT));
        let listed = byte(holder_nft, DELEGATE) != 0;

        if unlock(accounts, now) {
            assert!(holder.is_signer);
            assert!(balances[2] == 1 && !listed);
            assert!(pending > 0 && now >= unlock_at as i64);
            assert!(balances[0] - number(vault, AMOUNT) == pending);
            assert!(number(holder_tiny, AMOUNT) - balances[1] == pending);
            kani::cover!(now == unlock_at as i64, "the first second");
            kani::cover!(pending == 1, "one unit");
            kani::cover!(byte(holder_tiny, DELEGATE) != 0, "somebody else may spend their TINY");
        }
    }
}

proof! {
    fn unlock_closes_only_an_empty_lock() {
        let held = any_accounts();
        let accounts = forever(&held);
        let [holder, config, lock, nft_mint, holder_nft, tiny_mint, vault, holder_tiny, ..] =
            accounts;
        let [locked, minted, _, unlock_at, id] = lock_in(lock);
        let [nft, minter] = [8, 40].map(|at| key_at(lock, at));
        let bump = byte(lock, BUMP);
        let sol = [holder, lock, nft_mint, holder_nft].map(|account| account.lamports());
        let others = [config, tiny_mint, vault, holder_tiny];
        let others_sol = others.map(|account| account.lamports());
        let supply = number(nft_mint, SUPPLY);

        if unlock(accounts, kani::any()) {
            let [settings, written, _] = wrote();
            if locked == 0 && minted == 0 {
                // All three are gone, and their rent is the holder's.
                for gone in [lock, nft_mint, holder_nft] {
                    assert!(gone.lamports() == 0 && *gone.owner == System::id());
                }
                assert!(holder.lamports() == sol[0] + sol[1] + sol[2] + sol[3]);
                assert!(supply == 1 && !written);
                kani::cover!(true, "the last of it");
            } else {
                // The lock stays as it was, but for what was paid out.
                let new = new_lock();
                assert!(new.locked == locked && new.minted == minted && new.pending == 0);
                assert!(new.nft == nft && new.minter == minter && new.id == id);
                assert!(new.unlock_at == unlock_at as i64 && new.bump == bump);
                assert!(*lock.owner == staking::ID);
                assert!(number(nft_mint, SUPPLY) == supply && number(holder_nft, AMOUNT) == 1);
                assert!([holder, lock, nft_mint, holder_nft].map(|account| account.lamports()) == sol);
                kani::cover!(locked == 0, "only RAM is left to burn");
                kani::cover!(locked > 0, "some is left");
            }
            assert!(others.map(|account| account.lamports()) == others_sol);
            assert!(!settings);
        }
    }
}

proof! {
    fn unlock_takes_only_the_right_accounts() {
        let held = any_accounts();
        let accounts = forever(&held);
        let [holder, config, lock, nft_mint, holder_nft, tiny_mint, vault, holder_tiny, tiny_program, ram_program] =
            accounts;
        let owners = [config, lock, nft_mint, holder_nft, tiny_mint, vault, holder_tiny].map(|a| *a.owner);
        let config_bump = read_config(&mut &config.data.borrow()[..]).map_or(0, |config| config.bump);
        let lock_bump = byte(lock, BUMP);

        if unlock(accounts, kani::any()) {
            // The program's own, at their addresses.
            let address = |seeds: &[&[u8]]| create_address(seeds, &staking::ID).unwrap();
            assert!(owners[0] == staking::ID && owners[1] == staking::ID);
            assert!(*config.key == address(&[b"config", &[config_bump]]));
            assert!(*lock.key == address(&[b"lock", nft_mint.key.as_ref(), &[lock_bump]]));
            assert!(*vault.key == find_address(&[b"vault"], &staking::ID).0);
            // The holder's, for this NFT and for TINY.
            assert!(owners[3] == TOKEN_2022 && *ram_program.key == TOKEN_2022);
            assert!(key_at(holder_nft, MINT) == *nft_mint.key);
            assert!(key_at(holder_nft, OWNER) == *holder.key);
            assert!(key_at(holder_tiny, OWNER) == *holder.key);
            assert!(key_at(holder_tiny, MINT) == *tiny_mint.key);
            // The real token program, for the real TINY.
            assert!(*tiny_program.key == TOKEN || *tiny_program.key == TOKEN_2022);
            assert!(owners[4] == *tiny_program.key);
            // No two that may change are the same one.
            let changing = [lock, nft_mint, holder_nft, vault, holder_tiny];
            for i in 0..5 {
                for j in 0..i {
                    assert!(changing[i].key != changing[j].key);
                }
            }
            kani::cover!(true, "it can work");
        }
    }
}

/// Accounts that belong to a valid holder: what the chain has for somebody who holds the NFT
/// of a lock whose wait is over. Everything not said here is any value at all.
fn of_a_valid_holder(accounts: &'static Accounts, now: i64) {
    let [holder, config, lock, nft_mint, holder_nft, tiny_mint, vault, holder_tiny, tiny_program, ram_program] =
        accounts;
    // What the holder says in the transaction, as our site and any client does.
    kani::assume(holder.is_signer);
    for changing in [holder, lock, nft_mint, holder_nft, vault, holder_tiny] {
        kani::assume(changing.is_writable);
    }
    kani::assume(*ram_program.key == TOKEN_2022 && ram_program.executable);
    let tiny = if kani::any() { TOKEN } else { TOKEN_2022 };
    kani::assume(same_key(tiny_program.key, &tiny) && tiny_program.executable);
    // The program's accounts, at their addresses.
    let set = start_config(config);
    kani::assume(set.tiny_mint == *tiny_mint.key);
    kani::assume(*lock.owner == staking::ID && starts_with(lock, Lock::DISCRIMINATOR));
    let bump = byte(lock, BUMP);
    let seeds: &[&[u8]] = &[b"lock", nft_mint.key.as_ref(), &[bump]];
    kani::assume(*lock.key == create_address(seeds, &staking::ID).unwrap());
    // The NFT, in an account of the holder's that is neither frozen nor listed, which
    // nobody else may close.
    good_mint(nft_mint, &TOKEN_2022);
    good_account(holder_nft, nft_mint, holder.key, &TOKEN_2022);
    kani::assume(number(nft_mint, SUPPLY) == 1 && number(holder_nft, AMOUNT) == 1);
    kani::assume(byte(holder_nft, DELEGATE) == 0 && byte(holder_nft, CLOSER) == 0);
    // TINY, its vault, and an account of the holder's.
    good_mint(tiny_mint, &tiny);
    good_account(vault, tiny_mint, config.key, &tiny);
    // Only the config could let somebody else spend from it, and no instruction does.
    kani::assume(byte(vault, DELEGATE) == 0);
    kani::assume(*vault.key == find_address(&[b"vault"], &staking::ID).0);
    good_account(holder_tiny, tiny_mint, holder.key, &tiny);
    // They are different accounts, as they hold different things.
    for i in 0..10 {
        for j in 0..i {
            kani::assume(!same_key(accounts[i].key, accounts[j].key));
        }
    }
    // The wait is over, and the vault holds what is owed (the invariant). All TINY together
    // fits into 64 bits, as its supply does.
    let [_, _, pending, unlock_at, _] = lock_in(lock);
    let (held, theirs) = (number(vault, AMOUNT), number(holder_tiny, AMOUNT));
    kani::assume(pending > 0 && now >= unlock_at as i64);
    kani::assume(held >= pending && theirs.checked_add(held).is_some());
}

proof! {
    fn unlock_can_not_be_blocked() {
        let now = kani::any();
        let held = any_accounts();
        let accounts = forever(&held);
        of_a_valid_holder(accounts, now);
        let empty = { let [locked, minted, ..] = lock_in(&accounts[2]); locked == 0 && minted == 0 };
        let paused = read_config(&mut &accounts[1].data.borrow()[..]).unwrap().paused;
        unsafe { MUST_SUCCEED = true };
        let done = unlock(accounts, now);
        assert!(done);
        kani::cover!(done && empty, "the last of it");
        kani::cover!(done && !empty, "some is left");
        kani::cover!(done && paused, "while paused");
    }
}
