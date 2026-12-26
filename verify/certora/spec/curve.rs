//! In place of the program's `curve.rs`. All it says about a price is what
//! `verify/curve` proves about the real one.
//!
//! `need(s)` stands for `curve::mint(0, s, end)`, the TINY that RAM up to supply `s`
//! needs: an unknown function, the same for the whole rule. Then
//!
//! ```text
//! need(0) = 0, and need(a) <= need(b) for a <= b
//! need(s + r) <= need(s) + mint(s, r)
//! need(s - r) + burn(s, r) <= need(s)
//! ```

use anchor_lang::prelude::*;
use cvlr::prelude::*;

use crate::StakingError;

/// The points of `need` that a rule looks at.
static mut POINTS: [(u64, u64); 2] = [(0, 0); 2];

/// Says at which supplies this rule needs `need`. Elsewhere it is anything.
#[inline(always)]
pub fn look_at(a: u64, b: u64) -> (u64, u64) {
    let (at_a, at_b): (u64, u64) = (nondet(), nondet());
    // A function, monotonic, and 0 at 0.
    cvlr_assume!(a != b || at_a == at_b);
    cvlr_assume!(a > b || at_a <= at_b);
    cvlr_assume!(b > a || at_b <= at_a);
    cvlr_assume!(a != 0 || at_a == 0);
    cvlr_assume!(b != 0 || at_b == 0);
    unsafe { POINTS = [(a, at_a), (b, at_b)] };
    (at_a, at_b)
}

#[inline(always)]
fn need(supply: u64) -> u64 {
    let [(a, at_a), (b, at_b)] = unsafe { POINTS };
    if supply == a {
        at_a
    } else if supply == b {
        at_b
    } else {
        nondet()
    }
}

#[inline(never)]
pub fn mint(supply: u64, ram: u64, end: u64) -> Result<u64> {
    let to = supply
        .checked_add(ram)
        .filter(|&to| to <= end)
        .ok_or(StakingError::OverCap)?;
    let tiny: u64 = nondet();
    cvlr_assume!(u128::from(need(to)) <= u128::from(need(supply)) + u128::from(tiny));
    Ok(tiny)
}

#[inline(never)]
pub fn burn(supply: u64, ram: u64, _end: u64) -> Result<u64> {
    let to = supply.checked_sub(ram).ok_or(StakingError::Overflow)?;
    let tiny: u64 = nondet();
    cvlr_assume!(u128::from(need(to)) + u128::from(tiny) <= u128::from(need(supply)));
    Ok(tiny)
}
