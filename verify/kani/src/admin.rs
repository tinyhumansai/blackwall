//! What the authority can do.

use std::mem::ManuallyDrop;

use anchor_lang::{prelude::*, Discriminator};
use staking::{instruction, Config};

use crate::{accounts::*, proof, stubs::*, tokens::*};

const CONFIG_LEN: usize = 8 + Config::INIT_SPACE;

fn read(config: &AccountInfo) -> Config {
    read_config(&mut &config.data.borrow()[..]).unwrap()
}

fn run(accounts: &'static [AccountInfo<'static>], data: &'static [u8], now: i64) -> bool {
    unsafe { NOW = now };
    let result = staking::entry(&staking::ID, accounts, data);
    let done = result.is_ok();
    std::mem::forget(result);
    done
}

/// What holds for every one of them: the signer is who the config names, and the config is
/// the program's own.
fn right_signer(signer: &AccountInfo, named: &Pubkey, config: &AccountInfo, was: &Config) {
    assert!(signer.is_signer && signer.key == named);
    assert!(*config.owner == staking::ID && config.is_writable);
    let address = create_address(&[b"config", &[was.bump]], &staking::ID).unwrap();
    assert!(*config.key == address);
}

/// The config is as it was, but for what the rule set in `want`.
fn is(want: &Config) {
    let new = new_config();
    assert!(new.authority == want.authority);
    assert!(new.pending_authority == want.pending_authority);
    assert!(new.tiny_mint == want.tiny_mint);
    assert!(new.cooldown_secs == want.cooldown_secs);
    assert!(new.total_staked == want.total_staked);
    assert!(new.target == want.target && new.target_set_at == want.target_set_at);
    assert!(new.paused == want.paused);
    assert!(new.bump == want.bump && new.ram_bump == want.ram_bump);
}

fn two() -> Held<2> {
    ManuallyDrop::new([no_data(), any_account::<CONFIG_LEN>()])
}

proof! {
    fn set_cooldown_changes_only_the_wait() {
        let held = two();
        let accounts = forever(&held);
        let [signer, config] = accounts;
        let mut want = read(config);
        let secs: i64 = kani::any();
        if run(accounts, one_number(instruction::SetCooldown::DISCRIMINATOR, secs as u64), kani::any()) {
            right_signer(signer, &want.authority, config, &want);
            assert!(staking::MIN_COOLDOWN_SECS <= secs && secs <= staking::MAX_COOLDOWN_SECS);
            want.cooldown_secs = secs;
            is(&want);
            kani::cover!(secs == staking::MIN_COOLDOWN_SECS, "the shortest wait");
            kani::cover!(secs == staking::MAX_COOLDOWN_SECS, "the longest wait");
        }
    }
}

proof! {
    fn set_paused_changes_only_the_pause() {
        let held = two();
        let accounts = forever(&held);
        let [signer, config] = accounts;
        let mut want = read(config);
        let (paused, now): (bool, i64) = (kani::any(), kani::any());
        if run(accounts, one_flag(instruction::SetPaused::DISCRIMINATOR, paused), now) {
            right_signer(signer, &want.authority, config, &want);
            // The end of a pause starts the wait for the next move of the target.
            if want.paused && !paused {
                want.target_set_at = now;
            }
            kani::cover!(want.paused && !paused, "the end of a pause");
            want.paused = paused;
            is(&want);
        }
    }
}

proof! {
    #[kani::stub(<anchor_lang::prelude::Pubkey as anchor_lang::AnchorDeserialize>::deserialize_reader, read_key)]
    fn propose_authority_changes_only_who_is_named() {
        let held = two();
        let accounts = forever(&held);
        let [signer, config] = accounts;
        let mut want = read(config);
        let named: [u64; 4] = kani::any();
        if run(accounts, one_key(instruction::ProposeAuthority::DISCRIMINATOR, named), kani::any()) {
            right_signer(signer, &want.authority, config, &want);
            want.pending_authority = Some(key_of(named));
            is(&want);
            kani::cover!(true, "it can work");
        }
    }
}

proof! {
    fn accept_authority_needs_the_one_named() {
        let held = two();
        let accounts = forever(&held);
        let [signer, config] = accounts;
        let mut want = read(config);
        if run(accounts, instruction::AcceptAuthority::DISCRIMINATOR, kani::any()) {
            right_signer(signer, &want.pending_authority.unwrap(), config, &want);
            want.authority = *signer.key;
            want.pending_authority = None;
            is(&want);
            kani::cover!(true, "it can work");
        }
    }
}

// `set_target`. The price of all RAM up to the target is any number here: `verify/curve` proves
// what it is.

fn for_target() -> Held<3> {
    unsafe { PRICE = kani::any() };
    ManuallyDrop::new([
        no_data(),
        any_account::<CONFIG_LEN>(),
        any_account::<MINT_LEN>(),
    ])
}

proof! {
    #[kani::stub(staking::curve::cost, cost)]
    fn set_target_moves_it_a_little_once_a_day() {
        let held = for_target();
        let accounts = forever(&held);
        let [signer, config, tiny_mint] = accounts;
        let mut want = read(config);
        let (target, now): (u64, i64) = (kani::any(), kani::any());
        if run(accounts, one_number(instruction::SetTarget::DISCRIMINATOR, target), now) {
            right_signer(signer, &want.authority, config, &want);
            assert!(want.tiny_mint == *tiny_mint.key);
            assert!(*tiny_mint.owner == TOKEN || *tiny_mint.owner == TOKEN_2022);
            // At most 10 % up or down, and never under 1 RAM.
            let (new, old) = (i128::from(target), i128::from(want.target));
            assert!(10 * (new - old) <= old && 10 * (old - new) <= old);
            assert!(target >= staking::MIN_TARGET);
            let waited = i128::from(now) - i128::from(want.target_set_at);
            assert!(waited >= i128::from(staking::TARGET_INTERVAL_SECS));
            // Up only while people can mint, and only to where half of all TINY is locked.
            if target > want.target {
                let (asked, price) = unsafe { (ASKED, PRICE) };
                assert!(!want.paused && asked == (0, target, target));
                assert!(price <= number(tiny_mint, SUPPLY) / 2);
            }
            kani::cover!(waited == 86400, "exactly 24 hours");
            kani::cover!(10 * (new - old) == old, "exactly 10 % up");
            kani::cover!(10 * (old - new) == old, "exactly 10 % down");
            kani::cover!(target < want.target && want.paused, "down while paused");
            kani::cover!(target == want.target, "to what it is");
            want.target = target;
            want.target_set_at = now;
            is(&want);
        }
    }
}

// `set_ram_uri`. The rule ends where the program writes into the mint's metadata: `change_uri` only
// notes what it was asked. What it writes is tested, not proven.

const LINK_ROOM: usize = 104;
static mut LINK: [u8; LINK_ROOM] = [0; LINK_ROOM];
static mut LINK_LEN: usize = 0;
/// The mint, the payer, and the length and text of the link.
static mut CHANGED: Option<([Pubkey; 2], usize, [u64; LINK_ROOM / 8])> = None;

/// All of the room, in steps of 8 bytes.
fn whole(text: *const u8) -> [u64; LINK_ROOM / 8] {
    unsafe { std::ptr::read_unaligned(text as *const _) }
}

/// Any text up to `LINK_ROOM` bytes, in place of borsh's reader.
#[allow(static_mut_refs)]
fn read_link<R: std::io::Read>(_: &mut R) -> std::io::Result<String> {
    Ok(unsafe { String::from_raw_parts(LINK.as_mut_ptr(), LINK_LEN, LINK_ROOM) })
}

fn change_uri<'info>(
    _: &Account<'info, Config>,
    mint: &InterfaceAccount<'info, anchor_spl::token_interface::Mint>,
    payer: &Signer<'info>,
    _: &Program<'info, anchor_spl::token_interface::Token2022>,
    uri: String,
) -> Result<()> {
    // Another text could have less room, and then `whole` would read past it.
    assert!(uri.capacity() >= LINK_ROOM);
    unsafe { CHANGED = Some(([mint.key(), payer.key()], uri.len(), whole(uri.as_ptr()))) };
    std::mem::forget(uri);
    Ok(())
}

proof! {
    #[kani::stub(<std::string::String as anchor_lang::AnchorDeserialize>::deserialize_reader, read_link)]
    #[kani::stub(staking::tokens::change_uri, change_uri)]
    #[allow(static_mut_refs)]
    fn set_ram_uri_takes_only_links_to_the_site() {
        unsafe {
            LINK = kani::any();
            LINK_LEN = kani::any();
            kani::assume(LINK_LEN <= LINK_ROOM);
        }
        let held = ManuallyDrop::new([
            no_data(),
            any_account::<CONFIG_LEN>(),
            any_account::<MINT_LEN>(),
            no_data(),
            no_data(),
        ]);
        let accounts = forever(&held);
        let [signer, config, ram_mint, program, system] = accounts;
        let was = read(config);
        // The program gets `LINK` itself, so what it was is kept apart.
        let (given, given_len) = unsafe { (whole(LINK.as_ptr()), LINK_LEN) };
        let sol = accounts.each_ref().map(|account| account.lamports());
        if run(accounts, instruction::SetRamUri::DISCRIMINATOR, kani::any()) {
            assert!(signer.is_signer && *signer.key == was.authority);
            assert!(*config.owner == staking::ID);
            assert!(*config.key == create_address(&[b"config", &[was.bump]], &staking::ID).unwrap());
            let the_mint = create_address(&[staking::RAM_SEED, &[was.ram_bump]], &staking::ID).unwrap();
            assert!(*ram_mint.key == the_mint && ram_mint.is_writable);
            assert!(*program.key == TOKEN_2022 && *system.key == System::id());
            // The link goes into that mint and no other, whole and as it was given.
            let (keys, length, text) = unsafe { CHANGED.unwrap() };
            assert!(keys == [the_mint, *signer.key]);
            assert!(length == given_len);
            for i in 0..text.len() {
                assert!(text[i] == given[i]);
            }
            assert!(length <= 100);
            let start = b"https://blackwall.fund/";
            assert!(length >= start.len());
            for i in 0..start.len() {
                assert!(unsafe { LINK[i] } == start[i]);
            }
            // Before that call, the program itself changes nothing.
            assert!(!wrote()[0]);
            assert!(accounts.each_ref().map(|account| account.lamports()) == sol);
            kani::cover!(length == 100, "the longest");
            kani::cover!(length == start.len(), "only the site");
            kani::cover!(was.paused, "while paused");
        }
    }
}
