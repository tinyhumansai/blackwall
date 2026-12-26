//! Checks that more than one place needs, or that would hide what an instruction does.
//! They only read, and give an error or nothing.
//!
//! - `holder`: whether the signer controls a lock.
//! - `lock_id`: whether an id may name a new lock.
//! - `settings`: the numbers the authority chooses.
//! - `tiny_mint`: whether a mint is safe to use as TINY.
//! - `waiting`: whether tokens have finished their wait.

mod holder;
mod lock_id;
mod settings;
mod tiny_mint;
mod waiting;

pub(crate) use holder::*;
pub(crate) use lock_id::*;
pub(crate) use settings::*;
pub(crate) use tiny_mint::*;
pub(crate) use waiting::*;
