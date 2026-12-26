//! In place of the program's `curve.rs`: any price at all. `verify/curve` proves
//! which price it is, and no rule here depends on that.

use anchor_lang::prelude::*;
use cvlr::prelude::*;

#[inline(always)]
pub fn cost(_supply: u64, _ram: u64, _target: u64) -> Result<u64> {
    Ok(nondet())
}
