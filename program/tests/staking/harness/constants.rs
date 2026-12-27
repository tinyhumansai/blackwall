//! Amounts, times and error numbers that the tests share.

use super::*;

/// The wait `Env::ready` sets, in seconds: 50 hours. Not the shortest, so that a test can
/// tell the two apart.
pub const COOLDOWN: i64 = 2 * staking::MIN_COOLDOWN_SECS;
/// The time on a new chain, in Unix seconds.
pub const START: i64 = 1_700_000_000;
/// A UTC day, in seconds.
pub const DAY: i64 = 24 * 60 * 60;
/// Decimals of the test mint of TINY.
pub const DECIMALS: u8 = 6;
/// All the TINY there is before any `user`, in base units: 974M TINY.
pub const TINY_SUPPLY: u64 = 974_000_000_000_000;
/// The TINY each `user` starts with, in base units: enough for any mint.
pub const FUNDS: u64 = 100_000_000_000_000_000;
/// 1 RAM in base units.
pub const RAM: u64 = 1_000_000;
/// The target `Env::ready` sets, in base units of RAM.
pub const TARGET: u64 = 100 * RAM;
/// The associated token program.
pub const ATA: Pubkey = ata::program::ID;
/// The system program.
pub const SYSTEM: Pubkey = anchor_lang::system_program::ID;

// Anchor's own errors, for accounts it refuses before the handler runs.

/// Not the account that another one names, such as the authority in the config.
pub const HAS_ONE: u32 = 2001;
/// Not the address the seeds give.
pub const SEEDS: u32 = 2006;
/// A token account of another mint.
pub const TOKEN_MINT: u32 = 2014;
/// A token account of someone else.
pub const TOKEN_OWNER: u32 = 2015;
/// A token account under another token program than asked for.
pub const TOKEN_PROGRAM: u32 = 2021;
/// Another token program than the mint's.
pub const MINT_TOKEN_PROGRAM: u32 = 2022;
/// The same writable account in two places.
pub const DUPLICATE: u32 = 2040;
/// An account of this program, but of another type.
pub const DISCRIMINATOR: u32 = 3002;
/// An account of another program, or one that was closed and then sent SOL.
pub const WRONG_OWNER: u32 = 3007;
/// Another program than the one asked for.
pub const PROGRAM_ID: u32 = 3008;
/// Someone who had to sign didn't.
pub const NOT_SIGNER: u32 = 3010;
/// An account that doesn't exist.
pub const NOT_INITIALIZED: u32 = 3012;
/// The runtime or a token program refused, with an error that has no number.
pub const NO_CODE: u32 = u32::MAX;
