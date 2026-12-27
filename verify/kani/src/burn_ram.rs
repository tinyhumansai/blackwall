//! `burn_ram`.

use std::mem::ManuallyDrop;

use anchor_lang::{prelude::*, Discriminator};
use staking::{Config, Lock};

use crate::{accounts::*, proof, stubs::*, tokens::*, unlock::*};

const COUNT: usize = 8;
type Accounts = [AccountInfo<'static>; COUNT];

fn any_accounts() -> Held<COUNT> {
    ManuallyDrop::new([
        no_data(),
        any_account::<{ 8 + Config::INIT_SPACE }>(),
        any_account::<{ 8 + Lock::INIT_SPACE }>(),
        any_account::<MINT_LEN>(),
        any_account::<ACCOUNT_LEN>(),
        any_account::<MINT_LEN>(),
        any_account::<ACCOUNT_LEN>(),
        no_data(),
    ])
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
            // loses. `verify/curve/lock.rs` proves what the division means.
            let new = new_lock();
            let freed = locked - new.locked;
            assert!(u128::from(freed) == u128::from(locked) * u128::from(ram) / u128::from(minted));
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
            kani::cover!(true, "it can work");
        }
    }
}
