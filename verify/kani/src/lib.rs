//! Proofs with Kani, for all inputs, of the program's own source. Every proof calls
//! `staking::entry`, which is what the chain calls, with accounts of any contents: nothing
//! between the accounts coming in and going out is left out or rewritten.
//!
//! - `accounts`: accounts as the chain passes them, with any contents.
//! - `stubs`: what stands in for hashing, borsh, error texts and the like.
//! - `tokens`: what stands in for the token programs.
//! - `layout`: what the models take from the token programs, checked by `tests/models.rs`.
//! - `proof`: puts those in place.
//! - one file for each instruction.
//!
//! See `verify/README.md` for what they say and what they assume.
#![cfg_attr(kani, feature(allocator_api))]
#![recursion_limit = "8192"]

pub mod layout;

/// What the models need of Kani, for `tests/models.rs`, which runs them next to the real programs.
#[cfg(not(kani))]
pub mod kani {
    pub fn assume(holds: bool) {
        if !holds {
            std::panic::resume_unwind(Box::new("the model refuses"));
        }
    }
    pub fn any<T>() -> T {
        unimplemented!("only a proof has any value")
    }
}

pub mod accounts;
#[cfg(kani)]
mod admin;
#[cfg(kani)]
mod arithmetic;
#[cfg(kani)]
mod boxes;
#[cfg(kani)]
mod burn_ram;
#[cfg(kani)]
mod mint_ram;
#[cfg(kani)]
mod move_stake;
#[cfg(kani)]
mod proof;
#[cfg(kani)]
mod stake;
pub mod stubs;
pub mod tokens;
#[cfg(kani)]
mod unlock;
