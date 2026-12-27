//! What the program writes to the transaction log, for indexers. Nothing in this
//! repository reads these yet: the server and the site read the accounts.
//!
//! Amounts are base units, and both tokens have 6 decimals. `initialize`, `set_cooldown`,
//! `set_paused` and the authority instructions write no event.

use anchor_lang::prelude::*;

/// `set_target` moved the target.
#[event]
pub struct TargetSet {
    /// The target before, in RAM.
    pub old_target: u64,
    /// The target now, in RAM.
    pub target: u64,
}

/// `mint_ram` locked TINY and minted RAM.
#[event]
pub struct RamMinted {
    /// Who paid, and got the RAM and the NFT.
    pub minter: Pubkey,
    /// The mint of the lock's NFT, which names the lock from now on.
    pub nft: Pubkey,
    /// The number the minter chose for it.
    pub id: u64,
    /// RAM minted.
    pub ram: u64,
    /// TINY locked.
    pub tiny: u64,
}

/// `burn_ram` burned RAM and freed its share of a lock.
#[event]
pub struct RamBurned {
    /// Who burned the RAM, and holds the NFT now.
    pub holder: Pubkey,
    /// The mint of the lock's NFT.
    pub nft: Pubkey,
    /// RAM burned.
    pub ram: u64,
    /// TINY freed by this burn, which `unlock` pays out from `unlock_at`.
    pub tiny: u64,
    /// When all the TINY cooling down in this lock can be taken out, this burn's and any
    /// earlier. Unix time in seconds.
    pub unlock_at: i64,
}

/// `unlock` paid out TINY that had cooled down.
#[event]
pub struct Unlocked {
    /// Who held the NFT, and got the TINY.
    pub holder: Pubkey,
    /// The mint of the lock's NFT. It is gone if this was the last of the lock.
    pub nft: Pubkey,
    /// TINY paid out.
    pub tiny: u64,
}

/// `stake` moved RAM into the vault.
#[event]
pub struct Staked {
    /// Who staked, and can take it out again.
    pub owner: Pubkey,
    /// Who gets the inference for it.
    pub agent: Pubkey,
    /// RAM added.
    pub amount: u64,
    /// RAM now staked in this position, without what is cooling down.
    pub staked_after: u64,
}

/// `unstake` stopped RAM from counting and started its wait.
#[event]
pub struct Unstaked {
    /// Whose RAM it is.
    pub owner: Pubkey,
    /// Who it counted for.
    pub agent: Pubkey,
    /// RAM that stopped counting.
    pub amount: u64,
    /// When all the RAM cooling down in this position can be taken out, this and any
    /// earlier. Unix time in seconds.
    pub unlock_at: i64,
}

/// `move_stake` moved staked RAM from one agent to another.
#[event]
pub struct StakeMoved {
    /// Whose RAM it is.
    pub owner: Pubkey,
    /// Who it counted for until now.
    pub from: Pubkey,
    /// Who it counts for from `counts_from`.
    pub to: Pubkey,
    /// RAM moved.
    pub amount: u64,
    /// RAM now staked in the position for `to`, with this and any that doesn't count yet.
    pub staked_after: u64,
    /// When `amount` starts to count for `to`: the start of a UTC day, in Unix seconds.
    pub counts_from: i64,
}

/// `withdraw` returned RAM to its owner.
#[event]
pub struct Withdrawn {
    /// Who got the RAM.
    pub owner: Pubkey,
    /// Who it counted for before it was unstaked.
    pub agent: Pubkey,
    /// RAM returned.
    pub amount: u64,
}
