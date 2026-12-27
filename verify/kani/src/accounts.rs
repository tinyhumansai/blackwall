//! Accounts as the chain passes them.
//!
//! They are in static memory, each part with its type. To CBMC the heap is only bytes, so it
//! would lose track of where a pointer in it goes, and try every place for each access.

use std::{cell::RefCell, mem::ManuallyDrop, rc::Rc};

use anchor_lang::prelude::*;

#[cfg(not(kani))]
use crate::kani;

pub const TOKEN_2022: Pubkey = anchor_spl::token_2022::ID;
pub const TOKEN: Pubkey = anchor_spl::token::ID;

/// How many accounts there can be, and how long their data can get.
const MOST: usize = 16;
const ROOM: usize = 400;

/// An account in memory. The program looks for the first length just before the key, and for
/// the second just before the data.
#[repr(C, align(8))]
#[derive(Clone, Copy)]
struct Raw {
    flags: u32,
    first_len: u32,
    key: Pubkey,
    owner: Pubkey,
    lamports: u64,
    len: u64,
    data: [u8; ROOM],
}

/// What an `Rc<RefCell<T>>` points to.
#[repr(C)]
struct Shared<T> {
    strong: usize,
    weak: usize,
    cell: RefCell<T>,
}

const fn shared<T>(value: T) -> Shared<T> {
    Shared {
        strong: 1,
        weak: 1,
        cell: RefCell::new(value),
    }
}

static mut RAW: [Raw; MOST] = [Raw {
    flags: 0,
    first_len: 0,
    key: Pubkey::new_from_array([0; 32]),
    owner: Pubkey::new_from_array([0; 32]),
    lamports: 0,
    len: 0,
    data: [0; ROOM],
}; MOST];
static mut LAMPORTS: [Shared<*mut u64>; MOST] = [const { shared(std::ptr::null_mut()) }; MOST];
static mut DATA: [Shared<*mut [u8]>; MOST] =
    [const { shared(std::ptr::slice_from_raw_parts_mut(std::ptr::null_mut(), 0)) }; MOST];
static mut MADE: usize = 0;

pub type Held<const N: usize> = ManuallyDrop<[AccountInfo<'static>; N]>;

/// For a rule, which holds its accounts to the end.
pub fn forever<const N: usize>(held: &Held<N>) -> &'static [AccountInfo<'static>; N] {
    #[cfg(kani)]
    crate::boxes::keep();
    unsafe { &*(&raw const **held) }
}

pub fn any_key() -> Pubkey {
    Pubkey::new_from_array(kani::any())
}

/// Any account at all, with `N` bytes.
#[allow(static_mut_refs)]
pub fn any_account<const N: usize>() -> AccountInfo<'static> {
    assert!(N <= ROOM);
    unsafe {
        let i = MADE;
        MADE += 1;
        let raw = &mut RAW[i];
        raw.first_len = N as u32;
        raw.key = any_key();
        raw.owner = any_key();
        raw.lamports = kani::any();
        raw.len = N as u64;
        raw.data = kani::any();
        // More SOL than there is can't be added up.
        kani::assume(raw.lamports < 1 << 60);
        *LAMPORTS[i].cell.get_mut() = &raw mut raw.lamports;
        *DATA[i].cell.get_mut() =
            std::ptr::slice_from_raw_parts_mut(&raw mut raw.data as *mut u8, N);
        #[allow(deprecated)]
        AccountInfo {
            key: &raw.key,
            lamports: Rc::from_raw((&raw const LAMPORTS[i].cell) as *const _),
            data: Rc::from_raw((&raw const DATA[i].cell) as *const _),
            owner: &raw.owner,
            is_signer: kani::any(),
            is_writable: kani::any(),
            executable: kani::any(),
            _unused: 0,
        }
    }
}

/// An account without data, as wallets and programs are to this program.
pub fn no_data() -> AccountInfo<'static> {
    any_account::<0>()
}

/// An account that may not exist yet: it has no data then. If it does, it has any `N` bytes.
/// `N` is also the room for what gets created there.
pub fn maybe_account<const N: usize>() -> AccountInfo<'static> {
    let info = any_account::<N>();
    if kani::any() {
        set_len(&info, 0);
    }
    info
}

/// An account that is given twice is the same one both times. Here each has its own memory, so
/// this says that they start with the same owner, SOL, length and rights. Whether the program
/// lets one through twice is what the rules show.
///
/// What the program does to one isn't seen in the other. So this is only for accounts of which it
/// can't take the same one twice. Where it can, as for the agent of `move_stake`, a rule has to
/// give the same memory twice.
pub fn one_account_for_each_address(accounts: &[AccountInfo]) {
    for i in 0..accounts.len() {
        for j in 0..i {
            let (a, b) = (&accounts[i], &accounts[j]);
            kani::assume(
                !crate::stubs::same_key(a.key, b.key)
                    | (crate::stubs::same_key(a.owner, b.owner)
                        & (a.lamports() == b.lamports())
                        & (a.data_len() == b.data_len())
                        & (a.is_signer == b.is_signer)
                        & (a.is_writable == b.is_writable)),
            );
        }
    }
}

/// Changes how long the data is. It stays where it is.
pub fn set_len(info: &AccountInfo, len: usize) {
    let mut data = info.data.borrow_mut();
    *data = unsafe { std::slice::from_raw_parts_mut(data.as_mut_ptr(), len) };
}

/// `N` bytes of the data, in one step.
pub fn bytes_at<const N: usize>(data: &[u8], at: usize) -> [u8; N] {
    assert!(at + N <= data.len());
    unsafe { *(data.as_ptr().add(at) as *const [u8; N]) }
}

pub fn put<const N: usize>(info: &AccountInfo, at: usize, bytes: [u8; N]) {
    let mut data = info.data.borrow_mut();
    assert!(at + N <= data.len());
    unsafe { *(data.as_mut_ptr().add(at) as *mut [u8; N]) = bytes };
}

/// A number in the data of an account.
pub fn number(info: &AccountInfo, at: usize) -> u64 {
    u64::from_le_bytes(bytes_at(&info.data.borrow(), at))
}

pub fn set_number(info: &AccountInfo, at: usize, to: u64) {
    put(info, at, to.to_le_bytes());
}

pub fn key_at(info: &AccountInfo, at: usize) -> Pubkey {
    Pubkey::new_from_array(bytes_at(&info.data.borrow(), at))
}

pub fn byte(info: &AccountInfo, at: usize) -> u8 {
    info.data.borrow()[at]
}

static mut GIVEN: [[u8; 8]; 5] = [[0; 8]; 5];

#[allow(static_mut_refs)]
fn eights<const N: usize>(parts: [[u8; 8]; N]) -> &'static [u8] {
    unsafe {
        for i in 0..N {
            GIVEN[i] = parts[i];
        }
        std::slice::from_raw_parts(GIVEN.as_ptr() as *const u8, 8 * N)
    }
}

/// The data of an instruction with numbers as its arguments.
pub fn one_number(name: &[u8], a: u64) -> &'static [u8] {
    eights([bytes_at(name, 0), a.to_le_bytes()])
}
pub fn two_numbers(name: &[u8], a: u64, b: u64) -> &'static [u8] {
    eights([bytes_at(name, 0), a.to_le_bytes(), b.to_le_bytes()])
}
pub fn three_numbers(name: &[u8], a: u64, b: u64, c: u64) -> &'static [u8] {
    eights([
        bytes_at(name, 0),
        a.to_le_bytes(),
        b.to_le_bytes(),
        c.to_le_bytes(),
    ])
}
/// The same with an address, in four parts.
pub fn one_key(name: &[u8], key: [u64; 4]) -> &'static [u8] {
    let [a, b, c, d] = key.map(u64::to_le_bytes);
    eights([bytes_at(name, 0), a, b, c, d])
}
pub fn key_of(parts: [u64; 4]) -> Pubkey {
    Pubkey::new_from_array(unsafe { std::mem::transmute(parts.map(u64::to_le_bytes)) })
}

static mut FLAG: [u64; 2] = [0; 2];

/// The same with a yes or no. CBMC reads a single byte in a row of `GIVEN` after the first from
/// the wrong place, so this one has no rows. `arithmetic::a_flag_is_read_right` checks it.
#[allow(static_mut_refs)]
pub fn one_flag(name: &[u8], flag: bool) -> &'static [u8] {
    unsafe {
        FLAG = [u64::from_le_bytes(bytes_at(name, 0)), flag as u64];
        std::slice::from_raw_parts(FLAG.as_ptr() as *const u8, 9)
    }
}
