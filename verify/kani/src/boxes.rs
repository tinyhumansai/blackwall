//! Where boxes go: into static memory with a type. The heap is only bytes to CBMC, which then
//! loses track of the pointers in them. The program behaves the same wherever a box is.

use std::{
    alloc::{Global, Layout},
    mem::MaybeUninit,
    ptr::NonNull,
};

use anchor_lang::prelude::{Account, InterfaceAccount, Result};
use anchor_spl::token_interface::{Mint, TokenAccount};
use staking::{Config, Lock};

const MOST: usize = 5;

struct Pool<T>([MaybeUninit<T>; MOST], usize);

impl<T> Pool<T> {
    const fn new() -> Self {
        Pool([const { MaybeUninit::uninit() }; MOST], 0)
    }
}

static mut CONFIGS: Pool<Account<'static, Config>> = Pool::new();
static mut LOCKS: Pool<Account<'static, Lock>> = Pool::new();
static mut MINTS: Pool<InterfaceAccount<'static, Mint>> = Pool::new();
static mut TOKENS: Pool<InterfaceAccount<'static, TokenAccount>> = Pool::new();

/// A place for a `T` in this pool. That they are the same size, `new_box` has checked.
#[allow(static_mut_refs)]
unsafe fn place<T, P>(pool: *mut Pool<P>) -> *mut T {
    let pool = &mut *pool;
    let i = pool.1;
    pool.1 += 1;
    &raw mut pool.0[i] as *mut T
}

pub fn new_box<T>(value: T) -> Box<T> {
    let size = size_of::<T>();
    unsafe {
        let place: *mut T = if size == size_of::<Account<'static, Config>>() {
            place(&raw mut CONFIGS)
        } else if size == size_of::<Account<'static, Lock>>() {
            place(&raw mut LOCKS)
        } else if size == size_of::<InterfaceAccount<'static, Mint>>() {
            place(&raw mut MINTS)
        } else if size == size_of::<InterfaceAccount<'static, TokenAccount>>() {
            place(&raw mut TOKENS)
        } else if size == 0 {
            NonNull::dangling().as_ptr()
        } else {
            std::alloc::alloc(Layout::new::<T>()) as *mut T
        };
        place.write(value);
        Box::from_raw(place)
    }
}

/// The program's own allocator never frees anything either.
pub unsafe fn no_dealloc(_: *mut u8, _: Layout) {}
pub unsafe fn no_deallocate(_: &Global, _: NonNull<u8>, _: Layout) {}

/// `Result::map(Box::new)`, with which Anchor puts an account into a box. prove.py sends its
/// calls here.
pub fn boxed<T, F: FnOnce(T) -> Box<T>>(account: Result<T>, new: F) -> Result<Box<T>> {
    match account {
        Ok(account) => Ok(new(account)),
        Err(error) => {
            crate::stubs::end();
            Err(error)
        }
    }
}

/// Never set. Without a call the compiler would leave out the bodies of `boxed`, and a function
/// without a body returns anything.
static mut KEEP: bool = false;

pub fn keep() {
    fn one<T, F: FnOnce(T) -> Box<T>>(new: F) {
        let account = unsafe { std::mem::MaybeUninit::<Result<T>>::uninit().assume_init() };
        std::mem::forget(boxed(account, new));
    }
    if unsafe { KEEP } {
        one(Box::<Account<'static, Config>>::new);
        one(Box::<Account<'static, Lock>>::new);
        one(Box::<InterfaceAccount<'static, Mint>>::new);
        one(Box::<InterfaceAccount<'static, TokenAccount>>::new);
    }
}
