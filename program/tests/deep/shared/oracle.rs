//! The exact integral of the rate in docs/ram.md, between a lower and an upper bound
//! that are less than a billionth of a unit apart. Integers of any size, 200 bits after
//! the point, every step rounded outwards. Shares no code with the program.

use num_bigint::BigUint;

const BITS: u32 = 200;

/// Below and above the true value, in units of 2^-200 TINY base units.
pub struct Exact {
    below: BigUint,
    above: BigUint,
}

fn ceil_div(a: BigUint, b: &BigUint) -> BigUint {
    (a + b - 1u32) / b
}

/// The integral of `e^(2 t^3)` from 0 to `s / end`, at most 1.5, 200 bits after the point.
fn unit_integral(s: u64, end: u64) -> Exact {
    let end = BigUint::from(end);
    let x = BigUint::from(s) << BITS;
    let (x_below, x_above) = (&x / &end, ceil_div(x, &end));
    let up = |v: BigUint| ceil_div(v, &(BigUint::from(1u32) << BITS));
    let cube_below = (((&x_below * &x_below) >> BITS) * &x_below * 2u32) >> BITS;
    let cube_above = up(up(&x_above * &x_above) * &x_above * 2u32);
    let mut term_below = BigUint::from(1u32) << BITS;
    let mut term_above = term_below.clone();
    let (mut below, mut above) = (x_below.clone(), x_above.clone());
    // By n = 100 a term is below 6.75^100 / 100!, far less than 2^-200.
    for n in 1u32..=100 {
        term_below = ((term_below * &cube_below) >> BITS) / n;
        term_above = ceil_div(up(term_above * &cube_above), &BigUint::from(n));
        below += ((&term_below * &x_below) >> BITS) / (3 * n + 1);
        above += ceil_div(up(&term_above * &x_above), &BigUint::from(3 * n + 1));
    }
    // What the terms after it add up to.
    Exact {
        below,
        above: above + 2u32,
    }
}

/// TINY for the RAM between `from` and `to`.
pub fn integral(from: u64, to: u64, end: u64) -> Exact {
    let (a, b) = (unit_integral(from, end), unit_integral(to, end));
    let scale = BigUint::from(1_000_000u64) * end;
    Exact {
        below: if b.below > a.above {
            (b.below - a.above) * &scale
        } else {
            BigUint::from(0u32)
        },
        above: (b.above - a.below) * scale,
    }
}

impl Exact {
    /// How far `tiny` is below the true value, in whole units and rounded down.
    pub fn short(&self, tiny: u64) -> u64 {
        let tiny = BigUint::from(tiny) << BITS;
        if tiny >= self.below {
            return 0;
        }
        ((&self.below - tiny) >> BITS).try_into().unwrap()
    }

    /// How far `tiny` is above the true value, in whole units and rounded down.
    pub fn over(&self, tiny: u64) -> u64 {
        let tiny = BigUint::from(tiny) << BITS;
        if tiny <= self.above {
            return 0;
        }
        ((tiny - &self.above) >> BITS).try_into().unwrap()
    }

    /// `tiny` is certainly less than the true value.
    pub fn is_more_than(&self, tiny: u64) -> bool {
        (BigUint::from(tiny) << BITS) < self.below
    }

    /// `tiny` is certainly more than the true value.
    pub fn is_less_than(&self, tiny: u64) -> bool {
        (BigUint::from(tiny) << BITS) > self.above
    }
}
