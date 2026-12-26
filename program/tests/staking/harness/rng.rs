//! Random numbers that are the same on every run, so that a failure can be run again.

/// The state. It must not start at 0.
pub struct Rng(pub u64);

impl Rng {
    /// From 0 to `n`, without `n`.
    pub fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}
