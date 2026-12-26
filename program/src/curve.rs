//! What RAM costs in TINY. The Go client must give the same result to the unit:
//! both test against `contracts/curve_vectors.json`.
//!
//! At a supply of `s` RAM, 1 RAM costs `1,000,000 * e^(2 (s / target)^3)` TINY: a million
//! at first, 7.39 million at the target, and 854 million where the curve ends, at 150% of
//! the target. A mint pays the integral of that over the RAM it makes, or one large mint
//! would get everything at the starting price.
//!
//! There are no floats, whose results can differ between machines. Fractions of the target
//! are fixed-point numbers with 56 bits after the point, in a `u128`.

use anchor_lang::prelude::*;

use crate::StakingError;

/// The price at zero supply: TINY base units for 1 base unit of RAM. Both have 6 decimals,
/// so it is also TINY for 1 RAM.
const BASE: u128 = 1_000_000;
/// 1.0 in fixed point. With 56 bits, no product in `integral` overflows a `u128`.
const ONE: u128 = 1 << 56;

/// What it costs to mint.
///
/// - `supply`: RAM there is before, in base units.
/// - `ram`: RAM to mint on top of it, in base units.
/// - `target`: the supply the curve aims for, in base units. Not 0.
///
/// Returns TINY in base units. It takes the integral from a start that is rounded down to an
/// end that is rounded up, and rounds up again, so splitting a mint is never cheaper. Fails
/// with `PastCurve` if `supply + ram` is past 150% of `target`, and with `Overflow` for a
/// price that a `u64` can't hold, which is more TINY than there can be.
pub fn cost(supply: u64, ram: u64, target: u64) -> Result<u64> {
    let (from, target) = (u128::from(supply), u128::from(target));
    let to = from + u128::from(ram);
    // Comes first: it keeps `integral` from overflowing.
    require!(2 * to <= 3 * target, StakingError::PastCurve);

    let area = integral((to * ONE).div_ceil(target)) - integral(from * ONE / target);
    let tiny = (BASE * target)
        .checked_mul(area)
        .ok_or(StakingError::Overflow)?
        .div_ceil(ONE);
    u64::try_from(tiny).map_err(|_| StakingError::Overflow.into())
}

/// The integral of `e^(2 t^3)` from 0 to `x`, by its power series: the sum of
/// `(2 x^3)^n / n! * x / (3n + 1)` for n from 0.
///
/// - `x`: how far along the curve, in fixed point, at most `1.5 * ONE`. For such an `x`
///   every product is below 2^122.
///
/// Returns fixed point. Every step rounds down, and a larger `x` never gives less.
fn integral(x: u128) -> u128 {
    let cube = (((x * x) >> 56) * x) >> 56;
    // `term` is `(2 x^3)^n / n!`. The sum starts with the one for n = 0, which is `x`.
    let (mut term, mut sum, mut n) = (ONE, x, 0);
    while term > 0 {
        n += 1;
        term = ((term * (2 * cube)) >> 56) / n;
        sum += ((term * x) >> 56) / (3 * n + 1);
    }
    sum
}

#[cfg(test)]
mod tests;
