//! `burn_ram`.

use std::mem::ManuallyDrop;

use anchor_lang::{prelude::*, Discriminator};
use staking::{Config, Lock};

use crate::{accounts::*, layout::NFT_LEN, proof, stubs::*, tokens::*, unlock::*};

const COUNT: usize = 8;
type Accounts = [AccountInfo<'static>; COUNT];

fn any_accounts() -> Held<COUNT> {
    ManuallyDrop::new([
        no_data(),
        any_account::<{ 8 + Config::INIT_SPACE }>(),
        any_account::<{ 8 + Lock::INIT_SPACE }>(),
        // Mints with extensions, and associated token accounts.
        any_account::<NFT_LEN>(),
        any_account::<ATA_LEN>(),
        any_account::<NFT_LEN>(),
        any_account::<ATA_LEN>(),
        no_data(),
    ])
}

/// What `free` was asked, and what it freed.
static mut FREED: Option<([u64; 4], u64)> = None;

/// `Lock::free` as `verify/curve/lock.rs` proves it, for every lock and burn. The share is any
/// that keeps what is proven of it: no more than is locked, and all of it for the last RAM. So
/// what is shown with this holds for the real share too, and the solver is spared the division.
fn free(lock: &mut Lock, ram: u64, min_tiny: u64, unlock_at: i64) -> Result<u64> {
    assert!(ram > 0, "what the proof of `free` starts from");
    need(ram <= lock.minted);
    let tiny: u64 = kani::any();
    kani::assume(tiny <= lock.locked && (ram < lock.minted || tiny == lock.locked));
    need(tiny >= min_tiny);
    need(lock.pending.checked_add(tiny).is_some());
    unsafe { FREED = Some(([lock.locked, lock.minted, ram, min_tiny], tiny)) };
    lock.minted -= ram;
    lock.locked -= tiny;
    lock.pending += tiny;
    lock.unlock_at = unlock_at;
    Ok(tiny)
}

/// Runs `burn_ram` as the chain does, and says whether it succeeded.
fn burn_ram(accounts: &'static Accounts, now: i64, ram: u64, min_tiny: u64) -> bool {
    unsafe { NOW = now };
    let data = two_numbers(staking::instruction::BurnRam::DISCRIMINATOR, ram, min_tiny);
    let result = staking::entry(&staking::ID, accounts, data);
    let done = result.is_ok();
    std::mem::forget(result);
    done
}

proof! {
    #[kani::stub(staking::Lock::free, free)]
    fn burn_frees_the_share_of_the_lock() {
        let held = any_accounts();
        let accounts = forever(&held);
        let [_, config, lock, _, _, ram_mint, holder_ram, _] = accounts;
        let (now, ram, min_tiny): (i64, u64, u64) = (kani::any(), kani::any(), kani::any());
        let cooldown = read_config(&mut &config.data.borrow()[..]).map_or(0, |set| set.cooldown_secs);
        let [locked, minted, pending, unlock_at, id] = lock_in(lock);
        let [nft, minter] = [8, 40].map(|at| key_at(lock, at));
        let bump = byte(lock, BUMP);
        let (supply, theirs) = (number(ram_mint, SUPPLY), number(holder_ram, AMOUNT));
        let sol = [0, 1, 2, 3, 4, 5, 6, 7].map(|i| accounts[i].lamports());

        if burn_ram(accounts, now, ram, min_tiny) {
            assert!(0 < ram && ram <= minted);
            // Nothing that is ready gets locked again.
            assert!(pending == 0 || now < unlock_at as i64);
            // The RAM is gone, from the holder and for good.
            assert!(theirs - number(holder_ram, AMOUNT) == ram);
            assert!(supply - number(ram_mint, SUPPLY) == ram);
            // Its share of the TINY cools down. None is lost or made: what one gets, the other
            // loses. `verify/curve/lock.rs` proves that it is `locked * ram / minted`.
            let new = new_lock();
            let freed = locked - new.locked;
            assert!(unsafe { FREED } == Some(([locked, minted, ram, min_tiny], freed)));
            assert!(new.pending - pending == freed && freed >= min_tiny);
            assert!(new.minted == minted - ram);
            assert!(new.minted > 0 || new.locked == 0);
            assert!(i128::from(new.unlock_at) == i128::from(now) + i128::from(cooldown));
            assert!(new.nft == nft && new.minter == minter && new.id == id && new.bump == bump);
            assert!(!wrote()[0]);
            assert!([0, 1, 2, 3, 4, 5, 6, 7].map(|i| accounts[i].lamports()) == sol);
            kani::cover!(ram == 1 && minted > 1, "one unit");
            kani::cover!(ram == minted, "all of it");
            kani::cover!(freed == min_tiny && freed > 0, "exactly the least");
            kani::cover!(pending > 0, "while another cools down");
        }
    }
}

proof! {
    #[kani::stub(staking::Lock::free, free)]
    fn burn_takes_only_the_right_accounts() {
        let held = any_accounts();
        let accounts = forever(&held);
        let [holder, config, lock, nft_mint, holder_nft, ram_mint, holder_ram, program] = accounts;
        let set = read_config(&mut &config.data.borrow()[..]);
        let bump = byte(lock, BUMP);

        if burn_ram(accounts, kani::any(), kani::any(), kani::any()) {
            let set = set.unwrap();
            assert!(holder.is_signer);
            assert!(number(holder_nft, AMOUNT) == 1 && byte(holder_nft, DELEGATE) == 0);
            assert!(key_at(holder_nft, MINT) == *nft_mint.key);
            assert!(key_at(holder_nft, OWNER) == *holder.key);
            assert!(*holder_nft.owner == TOKEN_2022 && *program.key == TOKEN_2022);
            let address = |seeds: &[&[u8]]| create_address(seeds, &staking::ID).unwrap();
            assert!(*config.owner == staking::ID && *lock.owner == staking::ID);
            assert!(*config.key == address(&[b"config", &[set.bump]]));
            assert!(*lock.key == address(&[b"lock", nft_mint.key.as_ref(), &[bump]]));
            assert!(*ram_mint.key == address(&[staking::RAM_SEED, &[set.ram_bump]]));
            assert!(key_at(holder_ram, MINT) == *ram_mint.key);
            assert!(key_at(holder_ram, OWNER) == *holder.key);
            kani::cover!(byte(holder_ram, DELEGATE) != 0, "somebody else may spend their RAM");
        }
    }
}

proof! {
    #[kani::stub(staking::Lock::free, free)]
    fn burn_can_not_be_blocked() {
        let held = any_accounts();
        let accounts = forever(&held);
        let [holder, config, lock, nft_mint, holder_nft, ram_mint, holder_ram, program] = accounts;
        let (now, ram): (i64, u64) = (kani::any(), kani::any());
        // What the holder says in the transaction, as our site and any client does.
        kani::assume(holder.is_signer);
        for changing in [lock, ram_mint, holder_ram] {
            kani::assume(changing.is_writable);
        }
        kani::assume(*program.key == TOKEN_2022 && program.executable);
        // The program's accounts, at their addresses.
        let set = start_config(config);
        kani::assume(*lock.owner == staking::ID && starts_with(lock, Lock::DISCRIMINATOR));
        let seeds: &[&[u8]] = &[b"lock", nft_mint.key.as_ref(), &[byte(lock, BUMP)]];
        kani::assume(*lock.key == create_address(seeds, &staking::ID).unwrap());
        good_mint(ram_mint, &TOKEN_2022);
        kani::assume(*ram_mint.key == create_address(&[staking::RAM_SEED, &[set.ram_bump]], &staking::ID).unwrap());
        // The NFT and enough RAM, in accounts of the holder's. The one with the NFT isn't listed.
        good_mint(nft_mint, &TOKEN_2022);
        good_account(holder_nft, nft_mint, holder.key, &TOKEN_2022);
        kani::assume(number(holder_nft, AMOUNT) == 1 && byte(holder_nft, DELEGATE) == 0);
        good_account(holder_ram, ram_mint, holder.key, &TOKEN_2022);
        // Who names themselves the delegate of their own account can spend only that amount from
        // it, until they revoke it. The test `a_holder_who_is_their_own_delegate_can_burn_after_
        // revoking_it` shows that they get everything then. Any other delegate changes nothing.
        kani::assume(
            byte(holder_ram, DELEGATE) == 0 || !same_key(&key_at(holder_ram, DELEGATE + 4), holder.key),
        );
        // They are different accounts, as they hold different things.
        for i in 0..8 {
            for j in 0..i {
                kani::assume(!same_key(accounts[i].key, accounts[j].key));
            }
        }
        // The invariants: a lock's TINY fits into 64 bits together, all RAM is within its
        // supply, and the wait is within its bounds. The time is one of the next thousands of years.
        let [locked, minted, pending, unlock_at, _] = lock_in(lock);
        kani::assume(locked.checked_add(pending).is_some());
        kani::assume(number(holder_ram, AMOUNT) <= number(ram_mint, SUPPLY));
        kani::assume(set.cooldown_secs <= staking::MAX_COOLDOWN_SECS && set.cooldown_secs > 0);
        kani::assume(0 <= now && now < 1 << 40);
        // Any part of what the lock and the holder have. What is ready must be unlocked first,
        // and `unlock_can_not_be_blocked` says that it can be.
        kani::assume(0 < ram && ram <= minted && ram <= number(holder_ram, AMOUNT));
        kani::assume(pending == 0 || now < unlock_at as i64);
        unsafe { MUST_SUCCEED = true };
        let done = burn_ram(accounts, now, ram, 0);
        assert!(done);
        kani::cover!(done && set.paused, "while paused");
        kani::cover!(done && ram == minted, "all of it");
        kani::cover!(done && pending > 0, "while another cools down");
    }
}
