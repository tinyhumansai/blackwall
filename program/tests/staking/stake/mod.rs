//! Staking RAM: `stake`, `unstake`, `move_stake` and `withdraw`.

mod amounts;
mod budget;
mod closing;
mod counting;
mod moving;
mod waiting;

use crate::harness::*;
use staking::instruction as args;

/// The smallest stake, in base units of RAM.
const MIN: u64 = staking::MIN_STAKE;
