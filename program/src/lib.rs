//! Mint RAM with TINY, burn it for TINY, and stake it so that an agent gets inference.
//!
//! Not audited. The spec is `docs/ram.md`, and `README.md` in this
//! folder is a map of the modules.
//!
//! Every mint locks TINY at the price of the curve, in a lock of its own. Burning as much RAM
//! as it minted gives back exactly that TINY, after a wait. Any RAM will do, so whoever sells
//! theirs has to buy some to open the lock. Each lock is held as an NFT: whoever has it can
//! open the lock, so locks can be sold too.
//!
//! A staker gets back exactly the RAM they put in, after the same wait. The server reads the
//! staked RAM and turns it into a daily inference allowance. A position belongs to its
//! `owner` and names the `agent` that gets the allowance. They can be the same wallet, or a
//! person can stake for an agent.
//!
//! This file only lists the instructions. Each one is a file in `instructions/`, with its
//! accounts and the errors it gives. Amounts are base units, and both tokens have 6
//! decimals.

use anchor_lang::prelude::*;

// `missing_docs` can't cover the whole crate: Anchor makes public items without docs for
// `#[program]` and for every accounts struct.
#[warn(missing_docs)]
pub mod curve;

mod checks;
#[warn(missing_docs)]
mod constants;
#[warn(missing_docs)]
mod errors;
#[warn(missing_docs)]
mod events;
mod instructions;
// A program that builds this one in must not carry our contact.
#[cfg(not(feature = "no-entrypoint"))]
mod security;
#[warn(missing_docs)]
mod state;
mod tokens;

// Anchor looks for the accounts of every instruction at the root of the crate.
pub use constants::*;
pub use errors::*;
pub use events::*;
pub use instructions::*;
pub use state::*;

declare_id!("b1ackSG3xzgMDHqJu9sniUoMW6iHcfTFeehJP1SG5a5");

/// The instructions, in the order the spec explains them: setting up, what the authority
/// can do, locking TINY for RAM, and staking it.
#[program]
pub mod staking {
    use super::*;

    /// Creates the config, both vaults and the RAM mint. Only the program's upgrade
    /// authority can, and only once. The signer becomes the authority.
    ///
    /// - `cooldown_secs`: how long people wait to take tokens out, in seconds.
    /// - `target`: the RAM supply the curve aims for, in base units.
    pub fn initialize(ctx: Context<Initialize>, cooldown_secs: i64, target: u64) -> Result<()> {
        instructions::initialize(ctx, cooldown_secs, target)
    }

    /// Sets how long people wait. Applies to later unstakes and burns only.
    ///
    /// - `cooldown_secs`: the new wait, in seconds, from 25 hours to 14 days.
    pub fn set_cooldown(ctx: Context<AuthorityOnly>, cooldown_secs: i64) -> Result<()> {
        instructions::set_cooldown(ctx, cooldown_secs)
    }

    /// Pausing stops new mints and stakes. Nothing that lets people out checks it.
    ///
    /// - `paused`: true to pause, false to go on.
    pub fn set_paused(ctx: Context<AuthorityOnly>, paused: bool) -> Result<()> {
        instructions::set_paused(ctx, paused)
    }

    /// Moves the target of the curve, by at most a tenth and at most once in 24 hours. The
    /// price moves by much more than the target does. No lock changes.
    ///
    /// - `target`: the RAM supply the curve aims for, in base units.
    pub fn set_target(ctx: Context<SetTarget>, target: u64) -> Result<()> {
        instructions::set_target(ctx, target)
    }

    /// Names who can take over as the authority. Nothing changes until they accept.
    ///
    /// - `new_authority`: their wallet. It replaces whoever was named before.
    pub fn propose_authority(ctx: Context<AuthorityOnly>, new_authority: Pubkey) -> Result<()> {
        instructions::propose_authority(ctx, new_authority)
    }

    /// Takes over as the authority, signed by the wallet that was proposed.
    pub fn accept_authority(ctx: Context<AcceptAuthority>) -> Result<()> {
        instructions::accept_authority(ctx)
    }

    /// Changes the link in the RAM mint's metadata, where wallets and indexers find its
    /// description and picture. The name and symbol stay as they are.
    ///
    /// - `uri`: the new link, on our own site and at most 100 bytes.
    pub fn set_ram_uri(ctx: Context<SetRamUri>, uri: String) -> Result<()> {
        instructions::set_ram_uri(ctx, uri)
    }

    /// Locks TINY at the curve's price, at most `max_tiny`, and mints `ram` and the NFT that
    /// holds the lock.
    ///
    /// - `id`: the time in Unix seconds, times 2^32, plus any number below 2^32. The time must
    ///   be within 30 minutes of the chain's clock when this runs, so whoever signs later than
    ///   that needs a new id. The owner must not have used the id before.
    /// - `ram`: RAM to mint, in base units.
    /// - `max_tiny`: the most TINY to lock for all of it, in base units.
    pub fn mint_ram(ctx: Context<MintRam>, id: u64, ram: u64, max_tiny: u64) -> Result<()> {
        instructions::mint_ram(ctx, id, ram, max_tiny)
    }

    /// For whoever holds the lock's NFT: burns `ram` and starts the cooldown of its share of
    /// the lock's TINY, at least `min_tiny`. Any RAM counts, up to what the lock minted.
    /// Burning again adds to the pending TINY and restarts the clock for all of it, unless
    /// it is ready: then `unlock` first.
    ///
    /// - `ram`: RAM to burn, in base units.
    /// - `min_tiny`: the least TINY to accept for all of it, in base units.
    pub fn burn_ram(ctx: Context<BurnRam>, ram: u64, min_tiny: u64) -> Result<()> {
        instructions::burn_ram(ctx, ram, min_tiny)
    }

    /// Pays whoever holds the lock's NFT the pending TINY after the cooldown. If that was the
    /// last of the lock, it closes, and so does everything of its NFT.
    pub fn unlock(ctx: Context<Unlock>) -> Result<()> {
        instructions::unlock(ctx)
    }

    /// Moves RAM into the vault, where it counts for `agent`.
    ///
    /// - `amount`: RAM to stake, in base units. The position must then hold at least
    ///   0.01 RAM.
    pub fn stake(ctx: Context<Stake>, amount: u64) -> Result<()> {
        instructions::stake(ctx, amount)
    }

    /// Stops `amount` counting at once and starts its cooldown. Unstaking again
    /// adds to the pending amount and restarts the clock for all of it, unless it is
    /// ready: then `withdraw` first.
    ///
    /// - `amount`: RAM to unstake, in base units. It must leave at least 0.01 RAM, or
    ///   nothing.
    pub fn unstake(ctx: Context<Unstake>, amount: u64) -> Result<()> {
        instructions::unstake(ctx, amount)
    }

    /// Moves staked RAM from one agent to another, without the cooldown. It stops counting for
    /// the first at once, and counts for the second from the next midnight UTC that is more than
    /// an hour away.
    ///
    /// - `amount`: RAM to move, in base units. It must leave at least 0.01 RAM, or nothing, and
    ///   the other position must then hold at least 0.01 RAM.
    pub fn move_stake(ctx: Context<MoveStake>, amount: u64) -> Result<()> {
        instructions::move_stake(ctx, amount)
    }

    /// Returns the pending RAM after the cooldown, and closes the position if that
    /// was the last of it.
    pub fn withdraw(ctx: Context<Withdraw>) -> Result<()> {
        instructions::withdraw(ctx)
    }
}
