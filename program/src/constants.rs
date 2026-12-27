//! Fixed numbers: account seeds, what the RAM mint looks like, and the limits on what
//! the authority and stakers can choose.
//!
//! Changing a seed or a limit changes the program for everyone: the server
//! repeats the seeds and the smallest stake, and `docs/ram.md` lists them all.

/// Seed of the one `Config` account, whose address also signs for both vaults and the
/// RAM mint.
pub const CONFIG_SEED: &[u8] = b"config";
/// Seed of the TINY vault. It holds what is locked and what is cooling down.
pub const VAULT_SEED: &[u8] = b"vault";
/// Seed of the RAM mint. The odd ending has no meaning of its own: it was searched for, so
/// that the mint's address is `ramM97eWk3mZN8RQFA3w2fQzfa6YSJrXG4uJSf1Yram`. That takes no
/// secret, and leaves none behind. The address is derived from the program's, so no private
/// key for the token exists, and only this program can sign for it.
///
/// Another program id or seed gives another address.
pub const RAM_SEED: &[u8] = b"ram-1g6QKfdsP";
/// Seed of the RAM vault. It holds what is staked and what is cooling down.
pub const RAM_VAULT_SEED: &[u8] = b"ram_vault";
/// First seed of a `Position`, before the owner's and the agent's address.
pub const STAKE_SEED: &[u8] = b"stake";
/// First seed of an `Arrival`, before the owner's and the agent's address.
pub const ARRIVAL_SEED: &[u8] = b"arrival";
/// First seed of a `Lock`, before the mint of its NFT.
pub const LOCK_SEED: &[u8] = b"lock";
/// First seed of the mint of a lock's NFT, before the minter's address and the id they chose.
pub const LOCK_NFT_SEED: &[u8] = b"lock_nft";
/// Seed of the mint that stands for the collection all those NFTs are in.
pub const LOCK_COLLECTION_SEED: &[u8] = b"lock_collection";

/// Decimals TINY must have. The curve's price is in base units and assumes this.
pub const TINY_DECIMALS: u8 = 6;
/// Decimals of RAM. The same as TINY's, so the price of a base unit in base units is
/// also the price of 1 RAM in TINY.
pub const RAM_DECIMALS: u8 = 6;
/// Name in the RAM mint's metadata.
pub const RAM_NAME: &str = "RAM";
/// Symbol in the RAM mint's metadata.
pub const RAM_SYMBOL: &str = "RAM";
/// Where wallets find RAM's description and picture at first. `initialize` writes this, and
/// `set_ram_uri` can change it later. Indexers keep what they find, so the file has to be on
/// the site before `initialize` runs.
pub const RAM_URI: &str = "https://blackwall.fund/ram.json";
/// How every later link must start, so that a stolen authority can't point RAM at another
/// site. The last slash matters: without it, `blackwall.fund.example.com` would do.
pub const RAM_URI_START: &str = "https://blackwall.fund/";
/// Longest link `set_ram_uri` takes, in bytes. Plenty for one of ours, and it bounds the
/// rent.
pub const MAX_RAM_URI_LEN: usize = 100;

/// How far the time in a lock's id may be from now, either way, in seconds: 30 minutes. Plenty
/// for whoever takes the time from the chain's clock and signs within a minute or two.
pub const LOCK_ID_WINDOW_SECS: i64 = 30 * 60;
// A closed lock's id must never work again. The earliest a lock can close is the shortest wait
// after its mint, and its id was at most one window ahead then. It has to be more than one
// window behind by now, so the wait has to be longer than both together.
const _: () = assert!(2 * LOCK_ID_WINDOW_SECS < MIN_COOLDOWN_SECS);

/// How the name in the metadata of every lock's NFT begins. A short form of the address of its
/// mint follows.
pub const LOCK_NFT_NAME: &str = "RAM Lock";
/// Symbol in the metadata of every lock's NFT, and of their collection.
pub const LOCK_NFT_SYMBOL: &str = "RAMLOCK";
/// Where wallets find what a lock holds, and a picture. The address of the NFT's mint and
/// `.json` follow. Our server answers it, and nothing in the program relies on it.
pub const LOCK_NFT_URI: &str = "https://blackwall.fund/locks/";
/// Name of the collection.
pub const LOCK_COLLECTION_NAME: &str = "RAM Locks";
/// Where wallets find the collection's description and picture. It has to be on the site before
/// `initialize` runs, like `RAM_URI`, and it never changes.
pub const LOCK_COLLECTION_URI: &str = "https://blackwall.fund/locks.json";
/// How many NFTs the collection can take: no limit. Token-2022 counts everyone who ever joined
/// and never counts down, so with a limit that can be reached, someone could mint and unlock
/// tiny locks until nobody can mint any more.
pub const LOCK_COLLECTION_MAX_SIZE: u64 = u64::MAX;

/// Shortest wait, in seconds: 25 hours. Allowances are daily, so with less than a day
/// the same RAM could earn for two agents on one day. The extra hour is for clocks and
/// caches.
pub const MIN_COOLDOWN_SECS: i64 = 25 * 60 * 60;
/// A UTC day, in seconds. The server gives allowances by these.
pub const DAY_SECS: i64 = 24 * 60 * 60;
/// How long before midnight UTC RAM has to move to count from then, in seconds: an hour. Later in
/// the day it counts from the midnight after. It is the same hour that `MIN_COOLDOWN_SECS` has on
/// top of a day, and for the same: clocks and caches.
pub const MOVE_MARGIN_SECS: i64 = 60 * 60;
const _: () = assert!(DAY_SECS + MOVE_MARGIN_SECS == MIN_COOLDOWN_SECS);
/// Longest wait, in seconds: 14 days. The authority can't make anyone who leaves wait
/// longer than this.
pub const MAX_COOLDOWN_SECS: i64 = 14 * 24 * 60 * 60;

/// Least RAM a position can hold unless it is empty, in base units: 0.01 RAM. Tiny
/// positions would cheaply bury an agent's real ones.
pub const MIN_STAKE: u64 = 10_000;

/// Lowest target, in base units of RAM: 1 RAM. The curve divides by the target, so it must
/// not be 0, and a tenth of a very small one would round to no step at all.
pub const MIN_TARGET: u64 = 1_000_000;
/// The authority can move the target by a tenth, once in this many seconds: 24 hours. So
/// everyone has a day to act on a new price before the next one.
pub const TARGET_INTERVAL_SECS: i64 = 24 * 60 * 60;
