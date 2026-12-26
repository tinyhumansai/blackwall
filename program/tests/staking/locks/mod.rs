//! The TINY side: `mint_ram`, `burn_ram` and `unlock`.

mod amounts;
mod closing;
mod compute;
mod ids;
mod mishaps;
mod prices;
mod round_trips;
mod waiting;

use crate::harness::*;
use staking::instruction as args;

/// What minting `ram` should cost now, in base units.
fn price(env: &Env, ram: u64) -> u64 {
    curve::cost(env.ram_supply(), ram, env.config().target).unwrap()
}
