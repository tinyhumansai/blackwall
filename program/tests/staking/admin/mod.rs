//! `initialize` and what the authority can do.

mod initialize;
mod ram_uri;
mod settings;
mod target;
mod target_limits;
mod tiny_mint;

use crate::harness::*;
use staking::instruction::{ProposeAuthority, SetCooldown, SetPaused, SetTarget};

/// How often the target can move, in seconds.
const DAY: i64 = staking::TARGET_INTERVAL_SECS;
/// The smallest stake, in base units of RAM.
const STAKE: u64 = staking::MIN_STAKE;
