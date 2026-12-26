//! The curve alone, without a chain. The program's own tests are in `tests/staking`.

use super::*;

/// About the largest target that half of any TINY supply allows.
const MAX_TARGET: u64 = 4_600_000_000_000;

/// Random numbers that are the same on every run. The seed must not be 0.
struct Rng(u64);

impl Rng {
    /// From 0 to `n`, both included.
    fn upto(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % (n + 1)
    }
}

/// `cost`, for a mint that must be possible.
fn price(supply: u64, ram: u64, target: u64) -> u64 {
    cost(supply, ram, target).unwrap()
}

/// The same results as an implementation written apart from this one.
#[test]
fn matches_every_vector() {
    let vectors: serde_json::Value =
        serde_json::from_str(include_str!("../../../curve_vectors.json")).unwrap();
    let vectors = vectors.as_array().unwrap();
    assert!(vectors.len() >= 60);
    for v in vectors {
        let n = |key: &str| v[key].as_str().unwrap().parse::<u64>().unwrap();
        assert_eq!(price(n("supply"), n("ram"), n("target")), n("tiny"), "{v}");
    }
}

#[test]
fn splitting_is_never_cheaper() {
    let mut rng = Rng(0x5eed);
    for i in 0..20_000 {
        let largest = if i % 2 == 0 {
            MAX_TARGET
        } else {
            1_000_000_000
        };
        let target = 1_000_000 + rng.upto(largest - 1_000_000);
        let end = target + target / 2;
        let from = rng.upto(end - 2);
        let ram = 2 + rng.upto(end - from - 2);
        let first = 1 + rng.upto(ram - 2);
        // u64::MAX stands for a mint that costs more TINY than can exist.
        let price = |s, r| u128::from(cost(s, r, target).unwrap_or(u64::MAX));
        assert!(
            price(from, first) + price(from + first, ram - first) >= price(from, ram),
            "{from} {first} {ram} {target}"
        );
    }
}

/// Not even for a single base unit of RAM, where rounding matters most.
#[test]
fn never_below_the_base_rate() {
    let mut rng = Rng(0xfeed);
    for _ in 0..20_000 {
        let target = 1_000_000 + rng.upto(1_000_000_000);
        let end = target + target / 2;
        let from = rng.upto(end - 1);
        let ram = 1 + rng.upto((end - from - 1).min(1_000));
        assert!(price(from, ram, target) >= ram * 1_000_000);
    }
}

#[test]
fn stops_at_150_percent() {
    let past = |s, r, t| cost(s, r, t).unwrap_err() == StakingError::PastCurve.into();
    price(0, 1_500_000, 1_000_000);
    price(1_499_999, 1, 1_000_000);
    assert!(past(0, 1_500_001, 1_000_000));
    assert!(past(1_500_000, 1, 1_000_000));
    // An odd target: 150% is 1,500,001.5.
    price(0, 1_500_001, 1_000_001);
    assert!(past(0, 1_500_002, 1_000_001));
    // Nothing overflows on the way to the refusal.
    assert!(past(u64::MAX, u64::MAX, 1_000_000));
}

#[test]
fn a_cost_beyond_u64_is_an_error() {
    let over = |s, r, t| cost(s, r, t).unwrap_err() == StakingError::Overflow.into();
    assert!(over(0, MAX_TARGET / 2 * 3, MAX_TARGET));
    assert!(over(0, u64::MAX, u64::MAX));
}
