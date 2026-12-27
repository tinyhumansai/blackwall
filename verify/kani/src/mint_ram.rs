//! `mint_ram`.

use std::mem::ManuallyDrop;

use anchor_lang::{prelude::*, Discriminator};
use staking::{Config, Lock};

use crate::{accounts::*, proof, stubs::*, tokens::*};

const COUNT: usize = 15;
type Accounts = [AccountInfo<'static>; COUNT];

/// Room for a mint with all the extensions of a lock's NFT.
const NFT_ROOM: usize = 400;

fn any_accounts() -> Held<COUNT> {
    ManuallyDrop::new([
        no_data(),
        any_account::<{ 8 + Config::INIT_SPACE }>(),
        maybe_account::<NFT_ROOM>(),
        maybe_account::<{ 8 + Lock::INIT_SPACE }>(),
        maybe_account::<ATA_LEN>(),
        any_account::<MINT_LEN>(),
        any_account::<MINT_LEN>(),
        any_account::<ACCOUNT_LEN>(),
        any_account::<ACCOUNT_LEN>(),
        any_account::<MINT_LEN>(),
        any_account::<ACCOUNT_LEN>(),
        no_data(),
        no_data(),
        no_data(),
        no_data(),
    ])
}

/// Runs `mint_ram` as the chain does, and says whether it succeeded.
fn mint_ram(accounts: &'static Accounts, now: i64, id: u64, ram: u64, max_tiny: u64) -> bool {
    unsafe {
        NOW = now;
        PRICE = kani::any();
    }
    let data = three_numbers(
        staking::instruction::MintRam::DISCRIMINATOR,
        id,
        ram,
        max_tiny,
    );
    let result = staking::entry(&staking::ID, accounts, data);
    let done = result.is_ok();
    std::mem::forget(result);
    done
}

macro_rules! mint_proof {
    (fn $name:ident() $body:block) => {
        proof! {
            #[kani::stub(staking::curve::cost, cost)]
            #[kani::stub(<anchor_lang::prelude::Pubkey as std::fmt::Display>::fmt, show_key)]
            #[kani::stub(anchor_spl::associated_token::create, create_associated)]
            #[kani::stub(anchor_spl::token_interface::find_mint_account_size, mint_size)]
            #[kani::stub(spl_token_2022_interface::extension::try_get_new_account_len_for_extension_len, any_length)]
            #[kani::stub(anchor_spl::token_2022::initialize_mint2, initialize_mint2)]
            #[kani::stub(anchor_spl::token_2022::set_authority, set_authority)]
            #[kani::stub(anchor_spl::token_interface::mint_close_authority_initialize, close_authority)]
            #[kani::stub(anchor_spl::token_interface::group_member_pointer_initialize, member_pointer)]
            #[kani::stub(anchor_spl::token_interface::metadata_pointer_initialize, metadata_pointer)]
            #[kani::stub(anchor_spl::token_interface::token_metadata_initialize, write_name)]
            #[kani::stub(anchor_spl::token_interface::token_member_initialize, join_group)]
            fn $name() $body
        }
    };
}

mint_proof! {
    fn mint_locks_what_it_takes() {
        let held = any_accounts();
        let accounts = forever(&held);
        let [owner, config, nft_mint, lock, owner_nft, collection, _, vault, owner_tiny, ram_mint, owner_ram, ..] =
            accounts;
        let set = read_config(&mut &config.data.borrow()[..]);
        let (now, id, ram, max_tiny) = (kani::any(), kani::any(), kani::any(), kani::any());
        let supply = number(ram_mint, SUPPLY);
        let balances = [vault, owner_tiny, owner_ram].map(|account| number(account, AMOUNT));
        let there = [nft_mint, lock, owner_nft].map(|account| account.data_len() > 0);

        if mint_ram(accounts, now, id, ram, max_tiny) {
            let set = set.unwrap();
            let (asked, price) = unsafe { (ASKED, PRICE) };
            // Who and when.
            assert!(owner.is_signer);
            assert!(!set.paused && ram > 0);
            let off = i128::from(id >> 32) - i128::from(now);
            let window = i128::from(staking::LOCK_ID_WINDOW_SECS);
            assert!(-window <= off && off <= window);
            assert!(!there[0] && !there[1] && !there[2]);
            // The curve's price for this supply, and no more than allowed.
            assert!(asked == (supply, ram, set.target) && price <= max_tiny);
            // What moves.
            assert!(number(vault, AMOUNT) - balances[0] == price);
            assert!(balances[1] - number(owner_tiny, AMOUNT) == price);
            assert!(number(ram_mint, SUPPLY) - supply == ram);
            assert!(number(owner_ram, AMOUNT) - balances[2] == ram);
            // The lock.
            let new = new_lock();
            assert!(*lock.owner == staking::ID);
            assert!(new.nft == *nft_mint.key && new.minter == *owner.key && new.id == id);
            assert!(new.locked == price && new.minted == ram && new.pending == 0);
            // Its NFT: the only one, the owner's, and nobody can make another.
            assert!(number(nft_mint, SUPPLY) == 1 && byte(nft_mint, DECIMALS) == 0);
            assert!(byte(nft_mint, MINTER) == 0);
            assert!(number(owner_nft, AMOUNT) == 1 && byte(owner_nft, DELEGATE) == 0);
            assert!(key_at(owner_nft, OWNER) == *owner.key);
            let more = written();
            assert!(more.closer == Some(*config.key));
            assert!(more.group == Some(*collection.key));
            assert!(more.member_pointer == Some((None, Some(*nft_mint.key))));
            assert!(more.metadata_pointer == Some((None, Some(*nft_mint.key))));
            kani::cover!(ram == 1 && supply == 0, "the first unit there is");
            kani::cover!(price == max_tiny, "exactly the most");
            kani::cover!(off == -window, "the oldest id");
            kani::cover!(off == window, "the newest id");
        }
    }
}

mint_proof! {
    fn mint_takes_only_the_right_accounts() {
        let held = any_accounts();
        let accounts = forever(&held);
        let [owner, config, nft_mint, lock, owner_nft, collection, tiny_mint, vault, owner_tiny, ram_mint, owner_ram, tiny_program, ram_program, ata_program, system] =
            accounts;
        let set = read_config(&mut &config.data.borrow()[..]);
        let owners = [config, collection, tiny_mint, vault, owner_tiny, ram_mint, owner_ram].map(|a| *a.owner);
        one_account_for_each_address(accounts);
        let id: u64 = kani::any();

        if mint_ram(accounts, kani::any(), id, kani::any(), kani::any()) {
            let set = set.unwrap();
            // The program's own, at their addresses.
            let address = |seeds: &[&[u8]]| create_address(seeds, &staking::ID).unwrap();
            let found = |seeds: &[&[u8]]| find_address(seeds, &staking::ID).0;
            assert!(owners[0] == staking::ID);
            assert!(*config.key == address(&[b"config", &[set.bump]]));
            assert!(*ram_mint.key == address(&[staking::RAM_SEED, &[set.ram_bump]]));
            assert!(*vault.key == found(&[b"vault"]));
            assert!(*collection.key == found(&[b"lock_collection"]));
            // One NFT for each owner and id, and one lock for each NFT.
            assert!(*nft_mint.key == found(&[b"lock_nft", owner.key.as_ref(), &id.to_le_bytes()]));
            assert!(*lock.key == found(&[b"lock", nft_mint.key.as_ref()]));
            // The owner's accounts, for TINY and for RAM.
            assert!(*tiny_mint.key == set.tiny_mint);
            assert!(key_at(owner_tiny, OWNER) == *owner.key && key_at(owner_ram, OWNER) == *owner.key);
            assert!(key_at(owner_tiny, MINT) == *tiny_mint.key);
            assert!(key_at(owner_ram, MINT) == *ram_mint.key);
            // The real programs.
            assert!(*tiny_program.key == TOKEN || *tiny_program.key == TOKEN_2022);
            assert!(owners[2] == *tiny_program.key);
            assert!(*ram_program.key == TOKEN_2022 && *system.key == System::id());
            assert!(*ata_program.key == anchor_spl::associated_token::ID);
            // No two that may change are the same one.
            let changing = [nft_mint, lock, owner_nft, vault, owner_tiny, ram_mint, owner_ram];
            for i in 0..7 {
                for j in 0..i {
                    assert!(changing[i].key != changing[j].key);
                }
            }
            kani::cover!(true, "it can work");
        }
    }
}

mint_proof! {
    fn mint_costs_only_the_owner_sol() {
        let held = any_accounts();
        let accounts = forever(&held);
        one_account_for_each_address(accounts);
        let sol = accounts.each_ref().map(|account| account.lamports());

        if mint_ram(accounts, kani::any(), kani::any(), kani::any(), kani::any()) {
            // Only the owner pays, and only the three new accounts get something. That together they
            // get what the owner pays isn't asked here: the chain refuses an instruction that
            // changes the sum of all SOL. The settings stay.
            let now = accounts.each_ref().map(|account| account.lamports());
            for i in 0..COUNT {
                match i {
                    0 => assert!(now[0] <= sol[0]),
                    2..=4 => assert!(now[i] >= sol[i]),
                    _ => assert!(now[i] == sol[i]),
                }
            }
            assert!(!wrote()[0]);
            kani::cover!(sol[2] > 0, "SOL was sent to the NFT's address before");
            kani::cover!(now[0] < sol[0], "the owner pays");
        }
    }
}
