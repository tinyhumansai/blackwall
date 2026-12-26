//! Staking RAM: `stake`, `unstake` and `withdraw`.

mod amounts;
mod closing;
mod waiting;

use crate::harness::*;
use staking::instruction as args;

/// The smallest stake, in base units of RAM.
const MIN: u64 = staking::MIN_STAKE;
