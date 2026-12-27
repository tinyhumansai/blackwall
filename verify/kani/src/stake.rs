//! `stake`, `unstake` and `withdraw`.

use std::mem::ManuallyDrop;

use anchor_lang::{prelude::*, Discriminator};
use staking::{instruction, Config, Position};

use crate::{accounts::*, layout::NFT_LEN, proof, stubs::*, tokens::*};

const CONFIG_LEN: usize = 8 + Config::INIT_SPACE;
const POSITION_LEN: usize = 8 + Position::INIT_SPACE;

fn run(accounts: &'static [AccountInfo<'static>], data: &'static [u8], now: i64) -> bool {
    unsafe { NOW = now };
    let result = staking::entry(&staking::ID, accounts, data);
    let done = result.is_ok();
    std::mem::forget(result);
    done
}

/// Any contents, also of the wrong kind, which the program must refuse.
fn position_in(info: &AccountInfo) -> Position {
    read_new_position(&mut &info.data.borrow()[..]).unwrap()
}

fn config_in(info: &AccountInfo) -> Config {
    let config = read_config(&mut &info.data.borrow()[..]);
    kani::assume(config.is_ok());
    config.unwrap()
}

fn address(seeds: &[&[u8]]) -> Pubkey {
    create_address(seeds, &staking::ID).unwrap()
}

/// The config is the program's, and changes only in how much is staked.
fn only_the_total(info: &AccountInfo, old: &Config, total: u64) {
    assert!(*info.owner == staking::ID && *info.key == address(&[b"config", &[old.bump]]));
    let new = new_config();
    assert!(new.total_staked == total);
    assert!(new.authority == old.authority && new.pending_authority == old.pending_authority);
    assert!(new.tiny_mint == old.tiny_mint && new.cooldown_secs == old.cooldown_secs);
    assert!(new.target == old.target && new.target_set_at == old.target_set_at);
    assert!(new.paused == old.paused && new.bump == old.bump && new.ram_bump == old.ram_bump);
}

fn for_stake() -> Held<9> {
    ManuallyDrop::new([
        no_data(),
        no_data(),
        any_account::<CONFIG_LEN>(),
        maybe_account::<POSITION_LEN>(),
        any_account::<NFT_LEN>(),
        any_account::<ACCOUNT_LEN>(),
        any_account::<ATA_LEN>(),
        no_data(),
        no_data(),
    ])
}

proof! {
    fn stake_moves_the_owners_ram_into_the_vault() {
        let held = for_stake();
        let accounts = forever(&held);
        let [owner, agent, config, position, ram_mint, vault, owner_ram, program, _] = accounts;
        let set = config_in(config);
        let is_new = position.data_len() == 0;
        // Read only if it is there, and then not used for a new one.
        let old = if is_new { position_in(&any_account::<POSITION_LEN>()) } else { position_in(position) };
        let amount: u64 = kani::any();
        let balances = [vault, owner_ram].map(|account| number(account, AMOUNT));

        if run(accounts, one_number(instruction::Stake::DISCRIMINATOR, amount), kani::any()) {
            assert!(owner.is_signer && !set.paused && amount > 0);
            // What moves, from whom and where to.
            assert!(balances[1] - number(owner_ram, AMOUNT) == amount);
            assert!(number(vault, AMOUNT) - balances[0] == amount);
            assert!(key_at(owner_ram, OWNER) == *owner.key && key_at(owner_ram, MINT) == *ram_mint.key);
            assert!(*vault.key == find_address(&[b"ram_vault"], &staking::ID).0);
            assert!(*ram_mint.key == address(&[staking::RAM_SEED, &[set.ram_bump]]));
            assert!(*program.key == TOKEN_2022);
            // What counts, and for whom.
            only_the_total(config, &set, set.total_staked + amount);
            let new = new_position();
            assert!(new.staked >= staking::MIN_STAKE);
            let seeds: &[&[u8]] = &[b"stake", owner.key.as_ref(), agent.key.as_ref()];
            assert!(*position.key == find_address(seeds, &staking::ID).0);
            if is_new {
                assert!(new.owner == *owner.key && new.agent == *agent.key);
                assert!(new.staked == amount && new.pending == 0);
            } else {
                assert!(new.staked == old.staked + amount);
                assert!(new.pending == old.pending && new.unlock_at == old.unlock_at);
                // Not of a position without an owner, which `stake` never leaves behind.
                if old.owner != Pubkey::default() {
                    assert!(new.owner == old.owner && new.agent == old.agent && new.bump == old.bump);
                }
            }
            kani::cover!(is_new && new.staked == staking::MIN_STAKE, "the smallest, in a new position");
            kani::cover!(!is_new && amount == 1, "one unit more");
            kani::cover!(number(owner_ram, AMOUNT) == 0, "everything");
        }
    }
}

fn for_unstake() -> Held<3> {
    ManuallyDrop::new([
        no_data(),
        any_account::<CONFIG_LEN>(),
        any_account::<POSITION_LEN>(),
    ])
}

proof! {
    fn unstake_starts_the_wait_of_what_it_takes() {
        let held = for_unstake();
        let accounts = forever(&held);
        let [owner, config, position] = accounts;
        let set = config_in(config);
        let old = position_in(position);
        let (now, amount): (i64, u64) = (kani::any(), kani::any());

        let its_own: &[&[u8]] = &[b"stake", old.owner.as_ref(), old.agent.as_ref(), &[old.bump]];
        let at_its_own = *position.key == address(its_own);
        kani::cover!(at_its_own && owner.is_signer && old.owner != *owner.key, "somebody else signs");
        if run(accounts, one_number(instruction::Unstake::DISCRIMINATOR, amount), now) {
            assert!(owner.is_signer);
            let seeds: &[&[u8]] = &[b"stake", owner.key.as_ref(), old.agent.as_ref(), &[old.bump]];
            assert!(*position.owner == staking::ID && *position.key == address(seeds));
            // Whose it is, as written in it. The program puts each at its own address.
            assert!(!at_its_own || old.owner == *owner.key);
            assert!(0 < amount && amount <= old.staked);
            // Nothing that is ready gets locked again.
            assert!(old.pending == 0 || now < old.unlock_at);
            let new = new_position();
            assert!(new.staked == old.staked - amount);
            assert!(new.staked == 0 || new.staked >= staking::MIN_STAKE);
            assert!(new.pending == old.pending + amount);
            assert!(i128::from(new.unlock_at) == i128::from(now) + i128::from(set.cooldown_secs));
            assert!(new.owner == old.owner && new.agent == old.agent && new.bump == old.bump);
            only_the_total(config, &set, set.total_staked - amount);
            kani::cover!(amount == 1, "one unit");
            kani::cover!(new.staked == 0, "everything");
            kani::cover!(new.staked == staking::MIN_STAKE, "all but the smallest stake");
            kani::cover!(old.pending > 0, "while another cools down");
            kani::cover!(set.paused, "while paused");
        }
    }
}

proof! {
    fn unstake_can_not_be_blocked() {
        let held = for_unstake();
        let accounts = forever(&held);
        let [owner, config, position] = accounts;
        let (now, amount): (i64, u64) = (kani::any(), kani::any());
        let set = start_config(config);
        kani::assume(owner.is_signer && config.is_writable && position.is_writable);
        kani::assume(*position.owner == staking::ID);
        kani::assume(starts_with(position, Position::DISCRIMINATOR));
        let old = position_in(position);
        let seeds: &[&[u8]] = &[b"stake", owner.key.as_ref(), old.agent.as_ref(), &[old.bump]];
        kani::assume(*position.key == address(seeds));
        kani::assume(!same_key(position.key, config.key));
        // The invariants: the total counts every stake, all RAM fits into its supply, and the
        // wait is within its bounds. The time is one of the next thousands of years.
        kani::assume(old.staked <= set.total_staked);
        kani::assume(old.staked.checked_add(old.pending).is_some());
        kani::assume(set.cooldown_secs <= staking::MAX_COOLDOWN_SECS && set.cooldown_secs > 0);
        kani::assume(0 <= now && now < 1 << 40);
        // What the owner can choose: any part that leaves enough, or everything.
        let left = old.staked.checked_sub(amount);
        kani::assume(amount > 0 && matches!(left, Some(left) if left == 0 || left >= staking::MIN_STAKE));
        kani::assume(old.pending == 0 || now < old.unlock_at);
        unsafe { MUST_SUCCEED = true };
        let done = run(accounts, one_number(instruction::Unstake::DISCRIMINATOR, amount), now);
        assert!(done);
        kani::cover!(done && set.paused, "while paused");
        kani::cover!(done && left == Some(0), "everything");
    }
}

fn for_withdraw() -> Held<7> {
    ManuallyDrop::new([
        no_data(),
        any_account::<CONFIG_LEN>(),
        any_account::<POSITION_LEN>(),
        any_account::<NFT_LEN>(),
        any_account::<ACCOUNT_LEN>(),
        any_account::<ATA_LEN>(),
        no_data(),
    ])
}

proof! {
    #[kani::stub(anchor_lang::solana_program::program_memory::sol_memset, no_growth)]
    fn withdraw_pays_the_owner_what_is_pending() {
        let held = for_withdraw();
        let accounts = forever(&held);
        let [owner, config, position, ram_mint, vault, owner_ram, program] = accounts;
        let set = config_in(config);
        let old = position_in(position);
        let now: i64 = kani::any();
        let balances = [vault, owner_ram].map(|account| number(account, AMOUNT));
        let sol = [owner, position].map(|account| account.lamports());

        let its_own: &[&[u8]] = &[b"stake", old.owner.as_ref(), old.agent.as_ref(), &[old.bump]];
        let at_its_own = *position.key == address(its_own);
        kani::cover!(at_its_own && owner.is_signer && old.owner != *owner.key, "somebody else signs");
        if run(accounts, instruction::Withdraw::DISCRIMINATOR, now) {
            assert!(owner.is_signer);
            assert!(old.pending > 0 && now >= old.unlock_at);
            // Whose it is, as written in it. The program puts each at its own address.
            assert!(!at_its_own || old.owner == *owner.key);
            let seeds: &[&[u8]] = &[b"stake", owner.key.as_ref(), old.agent.as_ref(), &[old.bump]];
            assert!(*position.key == address(seeds));
            assert!(*config.owner == staking::ID && *config.key == address(&[b"config", &[set.bump]]));
            assert!(balances[0] - number(vault, AMOUNT) == old.pending);
            assert!(number(owner_ram, AMOUNT) - balances[1] == old.pending);
            assert!(key_at(owner_ram, OWNER) == *owner.key && key_at(owner_ram, MINT) == *ram_mint.key);
            assert!(*vault.key == find_address(&[b"ram_vault"], &staking::ID).0);
            assert!(*ram_mint.key == address(&[staking::RAM_SEED, &[set.ram_bump]]));
            assert!(*program.key == TOKEN_2022);
            let [settings, _, written] = wrote();
            assert!(!settings);
            if old.staked == 0 {
                assert!(!written && position.lamports() == 0 && *position.owner == System::id());
                assert!(owner.lamports() == sol[0] + sol[1]);
            } else {
                let new = new_position();
                assert!(new.pending == 0 && new.staked == old.staked);
                assert!(new.owner == old.owner && new.agent == old.agent && new.bump == old.bump);
                assert!([owner, position].map(|account| account.lamports()) == sol);
            }
            kani::cover!(old.staked == 0, "the last of it");
            kani::cover!(old.staked > 0, "some is staked");
            kani::cover!(now == old.unlock_at, "the first second");
            kani::cover!(set.paused, "while paused");
        }
    }
}

proof! {
    #[kani::stub(anchor_lang::solana_program::program_memory::sol_memset, no_growth)]
    fn withdraw_can_not_be_blocked() {
        let held = for_withdraw();
        let accounts = forever(&held);
        let [owner, config, position, ram_mint, vault, owner_ram, program] = accounts;
        let now: i64 = kani::any();
        let set = start_config(config);
        kani::assume(owner.is_signer);
        for changing in [owner, position, vault, owner_ram] {
            kani::assume(changing.is_writable);
        }
        kani::assume(*program.key == TOKEN_2022 && program.executable);
        kani::assume(*position.owner == staking::ID);
        kani::assume(starts_with(position, Position::DISCRIMINATOR));
        let old = position_in(position);
        let seeds: &[&[u8]] = &[b"stake", owner.key.as_ref(), old.agent.as_ref(), &[old.bump]];
        kani::assume(*position.key == address(seeds));
        good_mint(ram_mint, &TOKEN_2022);
        kani::assume(*ram_mint.key == address(&[staking::RAM_SEED, &[set.ram_bump]]));
        good_account(vault, ram_mint, config.key, &TOKEN_2022);
        // Only the config could let somebody else spend from it, and no instruction does.
        kani::assume(byte(vault, DELEGATE) == 0);
        kani::assume(*vault.key == find_address(&[b"ram_vault"], &staking::ID).0);
        good_account(owner_ram, ram_mint, owner.key, &TOKEN_2022);
        for i in 0..7 {
            for j in 0..i {
                kani::assume(!same_key(accounts[i].key, accounts[j].key));
            }
        }
        // The wait is over, and the vault holds what is owed (the invariant).
        let (held, theirs) = (number(vault, AMOUNT), number(owner_ram, AMOUNT));
        kani::assume(old.pending > 0 && now >= old.unlock_at);
        kani::assume(held >= old.pending && theirs.checked_add(held).is_some());
        unsafe { MUST_SUCCEED = true };
        let done = run(accounts, instruction::Withdraw::DISCRIMINATOR, now);
        assert!(done);
        kani::cover!(done && set.paused, "while paused");
        kani::cover!(done && old.staked == 0, "the last of it");
        kani::cover!(done && old.staked > 0, "some is staked");
    }
}
