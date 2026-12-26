//! What must hold for the price of a mint at any point of the curve.

use super::oracle::{integral, Exact};
use staking::{curve::cost, MIN_TARGET};

/// The largest target that the program can accept: a mint up to it costs at most half of
/// the most TINY there can be. `it_is_the_largest_target` checks this.
pub const MAX_TARGET: u64 = 4_627_548_467_154;

/// How far a price may be below and above the exact integral, in whole units. Proven in
/// `verify/curve/Error.lean`, for every mint up to the target and up to 150% of it.
fn bounds(top: u64, target: u64) -> (u64, u64) {
    let (below, above) = if top <= target { (54, 69) } else { (365, 2075) };
    let steps = |n: u128| ((n * 1_000_000 * u128::from(target)) >> 56) as u64;
    (steps(below), steps(above) + 1)
}

/// The price, or nothing if a `u64` can't hold it.
pub fn price(from: u64, ram: u64, target: u64) -> Option<u64> {
    let tiny = cost(from, ram, target).ok();
    let exact: Exact = integral(from, from + ram, target);
    let (below, above) = bounds(from + ram, target);
    match tiny {
        Some(tiny) => {
            assert!(exact.short(tiny) <= below, "too low");
            assert!(exact.over(tiny) <= above, "too high");
            assert!(
                u128::from(tiny) >= 1_000_000 * u128::from(ram),
                "below the base"
            );
        }
        None => assert!(!exact.is_less_than(u64::MAX - above), "it does fit"),
    }
    tiny
}

/// `first` and `second` are two amounts minted one after the other from `supply`.
/// Needs `supply + first + second` to be at most 150% of the target.
pub fn check(supply: u64, first: u64, second: u64, target: u64) {
    let whole = price(supply, first + second, target);
    let a = price(supply, first, target);
    let b = price(supply + first, second, target);
    if let Some(whole) = whole {
        // More RAM never costs less, and neither does the same end from lower down.
        let (a, b) = (a.unwrap(), b.unwrap());
        assert!(whole >= a && whole >= b);
        assert!(
            u128::from(a) + u128::from(b) >= u128::from(whole),
            "splitting is cheaper"
        );
        // An accepted target can always be reached.
    } else if let (Some(a), Some(b)) = (a, b) {
        assert!(u128::from(a) + u128::from(b) > u128::from(u64::MAX));
        assert!(supply + first + second > target);
    }
}

/// Any numbers at all: an answer or an error, never a panic, and an error past the end.
pub fn never_panics(supply: u64, ram: u64, target: u64) {
    let past = 2 * (u128::from(supply) + u128::from(ram)) > 3 * u128::from(target);
    let tiny = cost(supply, ram, target);
    assert!(!past || tiny.is_err(), "past the end of the curve");
}

/// Turns any bytes into a point on an accepted curve and checks it.
pub fn check_bytes(data: &[u8]) {
    let word = |i: usize| {
        let mut bytes = [0; 8];
        let from = data.get(i * 8..).unwrap_or(&[]);
        let n = from.len().min(8);
        bytes[..n].copy_from_slice(&from[..n]);
        u64::from_le_bytes(bytes)
    };
    if word(3) != 0 {
        never_panics(word(0), word(1), word(3));
    }
    let pick = word(3) >> 3;
    let target = match word(3) % 4 {
        0 => 244_337_000,
        1 => MIN_TARGET + pick % 1_000,
        2 => MAX_TARGET - pick % 1_000,
        _ => MIN_TARGET + pick % (MAX_TARGET - MIN_TARGET + 1),
    };
    // Half of them stay below the target, where most mints will be.
    let end = if word(3) & 4 == 0 {
        target
    } else {
        target + target / 2
    };
    let supply = word(0) % (end + 1);
    let first = word(1) % (end - supply + 1);
    let second = word(2) % (end - supply - first + 1);
    check(supply, first, second, target);
    // Small amounts, where rounding is most of the price, and the last ones there are.
    check(supply, first % 1_000, second % 1_000, target);
    check(end - second % 1_000, second % 1_000, 0, target);
    let last = target + target / 2;
    assert!(
        cost(supply, last - supply + 1, target).is_err(),
        "past the end"
    );
}
