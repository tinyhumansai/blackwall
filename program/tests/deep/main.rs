//! The rules the fuzzers check, on a fixed set of random inputs. See
//! verify/README.md. Needs the built program, like the `staking` tests.

#[allow(dead_code, unused_imports)]
mod shared;
// Where the harness looks for itself.
use shared::harness;

mod replay;
