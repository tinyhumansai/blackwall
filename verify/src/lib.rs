//! The fuzzers check exactly what the normal `deep` tests replay.

#[allow(dead_code, unused_imports)]
#[path = "../../program/tests/deep/shared/mod.rs"]
pub mod shared;
// Where the harness looks for itself.
use shared::harness;
