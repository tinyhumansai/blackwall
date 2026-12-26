//! What the normal tests in `deep` and the fuzzers in `verify` share.

#[path = "../../staking/harness/mod.rs"]
pub mod harness;

pub mod oracle;
pub mod price_rules;
pub mod world;
