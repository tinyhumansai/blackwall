//! What stands in for library code that a prover can't get through, or needn't.

use std::mem::transmute_copy;
#[cfg(kani)]
use std::{
    alloc::Allocator,
    collections::HashSet,
    hash::{BuildHasher, Hash, RandomState},
};

#[cfg(not(kani))]
use crate::kani;

use anchor_lang::{
    error::{Error, ErrorCode},
    prelude::*,
    solana_program::pubkey::PubkeyError,
};
use staking::{Arrival, Config, Lock, Position};

#[cfg(kani)]
use crate::accounts::any_key;

// Texts of errors. No check reads them.

pub fn no_text(_: std::fmt::Arguments<'_>) -> String {
    String::new()
}

// An error ends the run where it is made: the program returns it, and the chain then changes
// nothing. The rules say what holds when the program succeeds, so what fails can't break them.
// If the program made an error and went on, a rule could miss that run. It does that in one
// place, `Config::unlock_time`, which makes an `Overflow` before it knows whether it needs it.
// So that one doesn't end the run, and the program returns it itself.

/// A rule about what must succeed sets this, and then a failure anywhere breaks the rule.
pub static mut MUST_SUCCEED: bool = false;

pub fn end() {
    need(false);
}

/// Goes on only if this holds.
pub fn need(condition: bool) {
    if unsafe { MUST_SUCCEED } {
        assert!(condition, "it failed, but it must succeed");
    }
    kani::assume(condition);
}

pub fn end_at_code(_: &ErrorCode) -> String {
    end();
    String::new()
}
pub fn end_at_error(error: &staking::StakingError) -> String {
    if *error as u32 != staking::StakingError::Overflow as u32 {
        end();
    }
    String::new()
}
/// A yes or no among the arguments. Borsh refuses all but 0 and 1, with an error that the
/// prover can't drop.
pub fn read_bool<R: std::io::Read>(from: &mut R) -> std::io::Result<bool> {
    let mut byte = [0];
    let read = from.read(&mut byte);
    need(matches!(read, Ok(1)) && byte[0] <= 1);
    std::mem::forget(read);
    Ok(byte[0] == 1)
}
/// An address among the arguments: 32 bytes, whichever they are.
pub fn read_key<R: std::io::Read>(from: &mut R) -> std::io::Result<Pubkey> {
    let mut bytes = [0; 32];
    let read = from.read(&mut bytes);
    need(matches!(read, Ok(32)));
    std::mem::forget(read);
    Ok(Pubkey::new_from_array(bytes))
}
/// The library clears what an account grows by. In `withdraw` and `move_stake` none grows.
pub fn no_growth(_: &mut [u8], _: u8, _: usize) {
    assert!(false, "an account grew");
}
/// Accounts that the library can't read.
pub fn unreadable<T>() -> Result<T> {
    end();
    Err(ProgramError::InvalidAccountData.into())
}
pub fn same_error<T: ToString>(error: Error, _: T) -> Error {
    end();
    error
}
pub fn no_log(_: &str) {}
pub fn no_error_log(_: &Error) {}
pub fn no_unlocked(_: &staking::Unlocked) -> Vec<u8> {
    Vec::new()
}
#[cfg(kani)]
pub fn random_state() -> RandomState {
    unsafe { std::mem::transmute([0u64; 2]) }
}

/// Compares two addresses in two steps instead of 32.
pub fn same_key(a: &Pubkey, b: &Pubkey) -> bool {
    let (a, b): ([u128; 2], [u128; 2]) = unsafe { (transmute_copy(a), transmute_copy(b)) };
    (a[0] == b[0]) & (a[1] == b[1])
}

// The set in which Anchor looks for accounts that are given twice. One is in use at a time.

#[cfg(kani)]
const MOST: usize = 12;
#[cfg(kani)]
static mut SEEN: [[u128; 2]; MOST] = [[0; 2]; MOST];
#[cfg(kani)]
static mut SEEN_LEN: usize = 0;

#[cfg(kani)]
pub fn new_set<T>() -> HashSet<T, RandomState> {
    unsafe { SEEN_LEN = 0 };
    HashSet::with_hasher(random_state())
}
#[cfg(kani)]
pub fn insert<T: Eq + Hash, S: BuildHasher, A: Allocator>(
    _: &mut HashSet<T, S, A>,
    key: T,
) -> bool {
    assert!(size_of::<T>() == 32);
    unsafe {
        let key: [u128; 2] = transmute_copy(&key);
        let mut found = false;
        for i in 0..MOST {
            if i < SEEN_LEN {
                found |= (SEEN[i][0] == key[0]) & (SEEN[i][1] == key[1]);
            }
        }
        SEEN[SEEN_LEN] = key;
        SEEN_LEN += 1;
        !found
    }
}

// Addresses that come from seeds: some address for each list of seeds, always the same one,
// and another one for another list. The chain has SHA-256 for that.

#[derive(Clone, Copy)]
struct Seeds {
    /// The length and the first bytes of the first seed, which tell all of them apart.
    kind: u64,
    first: [u128; 2],
    second: [u128; 2],
    bump: u8,
}

impl Seeds {
    const NONE: Seeds = Seeds {
        kind: 0,
        first: [0; 2],
        second: [0; 2],
        bump: 0,
    };

    /// Without shortcuts, so that a prover has one path here and not six.
    fn same(&self, other: &Seeds) -> bool {
        (self.kind == other.kind)
            & (self.bump == other.bump)
            & (self.first[0] == other.first[0])
            & (self.first[1] == other.first[1])
            & (self.second[0] == other.second[0])
            & (self.second[1] == other.second[1])
    }
}

/// The seeds of an associated token account have no name.
const ASSOCIATED: u64 = 0;

// Each call takes a new slot, and what it answers must fit all earlier ones. More than this
// many calls fail the proof. CBMC follows the parts of arrays up to that size one by one.
const CALLS: usize = 24;
static mut ASKED_FOR: [Seeds; CALLS] = [Seeds::NONE; CALLS];
static mut ANSWERS: [[u128; 2]; CALLS] = [[0; 2]; CALLS];
static mut ANSWERED: usize = 0;
static mut SEARCHED: [Seeds; CALLS] = [Seeds::NONE; CALLS];
static mut BUMPS: [u8; CALLS] = [0; CALLS];
static mut SEARCHES: usize = 0;

fn wide(seed: &[u8]) -> [u128; 2] {
    if seed.len() == 32 {
        unsafe { std::mem::transmute(crate::accounts::bytes_at::<32>(seed, 0)) }
    } else {
        // An id, in 8 bytes.
        assert!(seed.len() == 8);
        [
            u64::from_le_bytes(crate::accounts::bytes_at(seed, 0)) as u128,
            0,
        ]
    }
}

fn read(seeds: &[&[u8]], bump: u8, program: &Pubkey) -> Seeds {
    if same_key(program, &anchor_spl::associated_token::ID) {
        assert!(seeds.len() == 3 && wide(seeds[1]) == wide(crate::accounts::TOKEN_2022.as_ref()));
        return Seeds {
            kind: ASSOCIATED,
            first: wide(seeds[0]),
            second: wide(seeds[2]),
            bump,
        };
    }
    assert!(same_key(program, &staking::ID) && seeds.len() <= 3);
    let name = seeds[0];
    let kind = [
        name[0],
        name[1],
        name[2],
        name[3],
        name.len() as u8,
        0,
        0,
        0,
    ];
    let kind = u64::from_le_bytes(kind);
    let first = seeds.get(1).map_or([0; 2], |seed| wide(seed));
    let second = seeds.get(2).map_or([0; 2], |seed| wide(seed));
    Seeds {
        kind,
        first,
        second,
        bump,
    }
}

#[cfg(kani)]
fn address(seeds: Seeds) -> Pubkey {
    let new: [u128; 2] = [kani::any(), kani::any()];
    unsafe {
        for i in 0..CALLS {
            if i < ANSWERED {
                let same = (ANSWERS[i][0] == new[0]) & (ANSWERS[i][1] == new[1]);
                kani::assume(same == ASKED_FOR[i].same(&seeds));
            }
        }
        ASKED_FOR[ANSWERED] = seeds;
        ANSWERS[ANSWERED] = new;
        ANSWERED += 1;
        std::mem::transmute(new)
    }
}

/// The tests use the real addresses.
#[cfg(not(kani))]
pub use real::*;
#[cfg(not(kani))]
mod real {
    use super::*;
    pub fn create_address(
        seeds: &[&[u8]],
        program: &Pubkey,
    ) -> std::result::Result<Pubkey, PubkeyError> {
        Pubkey::create_program_address(seeds, program)
    }
    pub fn find_address(seeds: &[&[u8]], program: &Pubkey) -> (Pubkey, u8) {
        Pubkey::find_program_address(seeds, program)
    }
}

#[cfg(kani)]
pub fn create_address(
    seeds: &[&[u8]],
    program: &Pubkey,
) -> std::result::Result<Pubkey, PubkeyError> {
    let (bump, seeds) = seeds.split_last().unwrap();
    assert!(bump.len() == 1);
    Ok(address(read(seeds, bump[0], program)))
}

#[cfg(kani)]
pub fn find_address(seeds: &[&[u8]], program: &Pubkey) -> (Pubkey, u8) {
    let mut seeds = read(seeds, 0, program);
    let bump = kani::any();
    unsafe {
        for i in 0..CALLS {
            if i < SEARCHES {
                kani::assume(!SEARCHED[i].same(&seeds) | (BUMPS[i] == bump));
            }
        }
        SEARCHED[SEARCHES] = seeds;
        BUMPS[SEARCHES] = bump;
        SEARCHES += 1;
    }
    seeds.bump = bump;
    (address(seeds), bump)
}

// The chain's clock.

pub static mut NOW: i64 = 0;

pub fn clock() -> std::result::Result<Clock, ProgramError> {
    Ok(Clock {
        unix_timestamp: unsafe { NOW },
        ..Default::default()
    })
}

// The program's accounts, read and written the way borsh does. tests/layout.rs compares them.

struct Reader<'a>(&'a [u8], usize);

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> [u8; N] {
        let from = self.1;
        self.1 += N;
        crate::accounts::bytes_at(self.0, from)
    }
    fn key(&mut self) -> Pubkey {
        Pubkey::new_from_array(self.take())
    }
    fn u64(&mut self) -> u64 {
        u64::from_le_bytes(self.take())
    }
    fn i64(&mut self) -> i64 {
        i64::from_le_bytes(self.take())
    }
    fn byte(&mut self) -> u8 {
        self.take::<1>()[0]
    }
}

fn start<'a, T: Discriminator>(data: &'a [u8], size: usize) -> Result<Reader<'a>> {
    if data.len() < 8 + size || crate::accounts::bytes_at::<8>(data, 0) != *T::DISCRIMINATOR {
        return unreadable();
    }
    Ok(Reader(data, 8))
}

pub fn read_config(data: &mut &[u8]) -> Result<Config> {
    let mut r = start::<Config>(data, Config::INIT_SPACE)?;
    let authority = r.key();
    // Without a pending authority, all that follows is 32 bytes closer. Read each way at
    // fixed places, which is much easier to prove things about.
    match r.byte() {
        0 => read_rest(r, authority, None),
        1 => {
            let pending = r.key();
            read_rest(r, authority, Some(pending))
        }
        _ => unreadable(),
    }
}

fn read_rest(
    mut r: Reader,
    authority: Pubkey,
    pending_authority: Option<Pubkey>,
) -> Result<Config> {
    let tiny_mint = r.key();
    let [cooldown_secs, total_staked, target, target_set_at] = [r.u64(), r.u64(), r.u64(), r.u64()];
    let [paused, bump, ram_bump] = [r.byte(), r.byte(), r.byte()];
    if paused > 1 {
        return unreadable();
    }
    Ok(Config {
        authority,
        pending_authority,
        tiny_mint,
        cooldown_secs: cooldown_secs as i64,
        total_staked,
        target,
        target_set_at: target_set_at as i64,
        paused: paused == 1,
        bump,
        ram_bump,
    })
}

// What the program writes back at the end. The bytes of the account stay as they were, and
// the rules compare the values.

pub static mut NEW_CONFIG: Option<Config> = None;
pub static mut NEW_LOCK: Option<Lock> = None;
pub static mut NEW_POSITION: Option<Position> = None;
pub static mut EARLIER_POSITION: Option<Position> = None;
pub static mut NEW_ARRIVAL: Option<Arrival> = None;
pub static mut EARLIER_ARRIVAL: Option<Arrival> = None;

pub fn write_config<W: std::io::Write>(config: &Config, _: &mut W) -> Result<()> {
    unsafe { NEW_CONFIG = Some(config.clone()) };
    Ok(())
}
pub fn write_lock<W: std::io::Write>(lock: &Lock, _: &mut W) -> Result<()> {
    unsafe { NEW_LOCK = Some(lock.clone()) };
    Ok(())
}
pub fn write_position<W: std::io::Write>(position: &Position, _: &mut W) -> Result<()> {
    unsafe {
        EARLIER_POSITION = NEW_POSITION.take();
        NEW_POSITION = Some(position.clone());
    }
    Ok(())
}
pub fn write_arrival<W: std::io::Write>(arrival: &Arrival, _: &mut W) -> Result<()> {
    unsafe {
        EARLIER_ARRIVAL = NEW_ARRIVAL.take();
        NEW_ARRIVAL = Some(arrival.clone());
    }
    Ok(())
}
/// What was written before the last one, as `move_stake` writes two of each. Anchor writes the
/// accounts in the order in which the instruction names them.
#[allow(static_mut_refs)]
pub fn earlier() -> (Option<Position>, Option<Arrival>) {
    unsafe { (EARLIER_POSITION.clone(), EARLIER_ARRIVAL.clone()) }
}
#[allow(static_mut_refs)]
pub fn new_arrival() -> Arrival {
    unsafe { NEW_ARRIVAL.clone().unwrap() }
}
pub fn read_arrival(data: &mut &[u8]) -> Result<Arrival> {
    start::<Arrival>(data, Arrival::INIT_SPACE)?;
    read_new_arrival(data)
}
pub fn read_new_arrival(data: &mut &[u8]) -> Result<Arrival> {
    let mut r = Reader(data, 8);
    Ok(Arrival {
        agent: r.key(),
        owner: r.key(),
        amount: r.u64(),
        earlier: r.u64(),
        counts_from: r.i64(),
        bump: r.byte(),
    })
}
pub fn no_moved(_: &staking::StakeMoved) -> Vec<u8> {
    Vec::new()
}
#[allow(static_mut_refs)]
pub fn new_position() -> Position {
    unsafe { NEW_POSITION.clone().unwrap() }
}
/// Which of a config, a lock and a position the program wrote.
#[allow(static_mut_refs)]
pub fn wrote() -> [bool; 3] {
    unsafe {
        [
            NEW_CONFIG.is_some(),
            NEW_LOCK.is_some(),
            NEW_POSITION.is_some(),
        ]
    }
}
#[allow(static_mut_refs)]
pub fn new_config() -> Config {
    unsafe { NEW_CONFIG.clone().unwrap() }
}
#[allow(static_mut_refs)]
pub fn new_lock() -> Lock {
    unsafe { NEW_LOCK.clone().unwrap() }
}

pub fn read_lock(data: &mut &[u8]) -> Result<Lock> {
    start::<Lock>(data, Lock::INIT_SPACE)?;
    read_new_lock(data)
}

/// Without looking at the first 8 bytes, for an account that was just created.
pub fn read_new_lock(data: &mut &[u8]) -> Result<Lock> {
    let mut r = Reader(data, 8);
    Ok(Lock {
        nft: r.key(),
        minter: r.key(),
        id: r.u64(),
        locked: r.u64(),
        minted: r.u64(),
        pending: r.u64(),
        unlock_at: r.i64(),
        bump: r.byte(),
    })
}

pub fn read_position(data: &mut &[u8]) -> Result<Position> {
    start::<Position>(data, Position::INIT_SPACE)?;
    read_new_position(data)
}

pub fn read_new_position(data: &mut &[u8]) -> Result<Position> {
    let mut r = Reader(data, 8);
    Ok(Position {
        agent: r.key(),
        owner: r.key(),
        staked: r.u64(),
        pending: r.u64(),
        unlock_at: r.i64(),
        bump: r.byte(),
    })
}

/// The program's config, as it left it, at its address.
pub fn start_config(config: &AccountInfo) -> Config {
    kani::assume(*config.owner == staking::ID && starts_with(config, Config::DISCRIMINATOR));
    let option = crate::accounts::byte(config, 40);
    kani::assume(option <= 1);
    kani::assume(crate::accounts::byte(config, if option == 1 { 137 } else { 105 }) <= 1);
    let set = read_config(&mut &config.data.borrow()[..]).unwrap();
    let address = create_address(&[b"config", &[set.bump]], &staking::ID).unwrap();
    kani::assume(same_key(config.key, &address));
    set
}

pub fn starts_with(info: &AccountInfo, name: &[u8]) -> bool {
    crate::accounts::bytes_at::<8>(&info.data.borrow(), 0) == *name
}

pub fn rent() -> std::result::Result<Rent, ProgramError> {
    Ok(Rent::default())
}

/// What an account of this size must hold: any amount, as the chain sets the price and has
/// changed it before. It is less than all SOL there is.
#[cfg(kani)]
pub fn minimum_balance(_: &Rent, _: usize) -> u64 {
    let rent = kani::any();
    kani::assume(rent < 1 << 60);
    rent
}
/// The tests say what the chain asks for each byte.
#[cfg(not(kani))]
pub static RENT_FOR_A_BYTE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
#[cfg(not(kani))]
pub fn minimum_balance(_: &Rent, size: usize) -> u64 {
    (size as u64 + 128) * RENT_FOR_A_BYTE.load(std::sync::atomic::Ordering::Relaxed)
}

// The price. verify/curve proves what it is. Here it is any number, and the rules say what the
// program asked for and that it took exactly the answer.

pub static mut ASKED: (u64, u64, u64) = (0, 0, 0);
pub static mut PRICE: u64 = 0;

pub fn cost(supply: u64, ram: u64, target: u64) -> Result<u64> {
    unsafe {
        ASKED = (supply, ram, target);
        if kani::any() {
            Ok(PRICE)
        } else {
            unreadable()
        }
    }
}

// Texts and sizes of what is written into a mint. Only the rent depends on them.

pub fn show_key(_: &Pubkey, to: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    to.write_str("11111111111111111111111111111111")
}
pub fn no_minted(_: &staking::RamMinted) -> Vec<u8> {
    Vec::new()
}
pub fn no_target_set(_: &staking::TargetSet) -> Vec<u8> {
    Vec::new()
}
pub fn no_burned(_: &staking::RamBurned) -> Vec<u8> {
    Vec::new()
}
pub fn no_staked(_: &staking::Staked) -> Vec<u8> {
    Vec::new()
}
pub fn no_unstaked(_: &staking::Unstaked) -> Vec<u8> {
    Vec::new()
}
pub fn no_withdrawn(_: &staking::Withdrawn) -> Vec<u8> {
    Vec::new()
}
