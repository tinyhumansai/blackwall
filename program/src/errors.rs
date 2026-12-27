//! What the program refuses, and when. Anchor numbers these from 6000 in this order, so
//! a new one goes at the end. Failed account constraints without an error of their own
//! give Anchor's numbers, and failed token transfers give the token program's.

use anchor_lang::prelude::*;

/// The program's own errors.
#[error_code]
pub enum StakingError {
    /// `initialize`: the signer isn't the program's upgrade authority, or the program
    /// data account isn't this program's.
    #[msg("Only the program's upgrade authority can initialize it")]
    NotDeployer,
    /// `accept_authority`: the signer wasn't proposed, or nobody was.
    #[msg("Signer is not the pending authority")]
    NotPendingAuthority,
    /// `initialize` and `set_cooldown`: outside `MIN_COOLDOWN_SECS` to
    /// `MAX_COOLDOWN_SECS`.
    #[msg("Cooldown must be between 25 hours and 14 days")]
    BadCooldown,
    /// `initialize`: TINY has a mint or freeze authority, other decimals, or an extension
    /// that isn't on the list in `check_mint`.
    #[msg("TINY must have 6 decimals and no mint authority, and must not freeze, move, tax or block the vault")]
    UnsupportedMint,
    /// `mint_ram`, `stake` and `move_stake`, while paused, and `set_target` when it raises the target
    /// then. Nothing that lets people out gives this.
    #[msg("Minting and staking are paused")]
    Paused,
    /// `mint_ram`, `burn_ram`, `stake`, `unstake` and `move_stake` with an amount of 0, and `unlock` and
    /// `withdraw` when nothing is cooling down.
    #[msg("Amount must be greater than zero")]
    ZeroAmount,
    /// `unstake` and `move_stake`: more than the position has staked. What cools down doesn't count.
    #[msg("Not enough staked RAM")]
    InsufficientStake,
    /// `withdraw` and `unlock`, before the wait is over.
    #[msg("The cooldown has not passed")]
    CoolingDown,
    /// `mint_ram`: a price above what a `u64` holds, which is more TINY than there can be.
    /// Every other sum is checked too, but those only fail if something else is wrong.
    #[msg("Arithmetic overflow")]
    Overflow,
    /// `mint_ram`: the RAM supply would pass 150% of the target, where the curve ends.
    #[msg("Supply would pass 150% of the target")]
    PastCurve,
    /// `mint_ram`: the price is above the caller's `max_tiny`.
    #[msg("Minting costs more TINY than the limit given")]
    PriceMoved,
    /// `burn_ram`: more RAM than the lock still owes. RAM from elsewhere doesn't raise that.
    #[msg("More RAM than was minted against this lock")]
    MoreThanMinted,
    /// `initialize` and `set_target`: below `MIN_TARGET`.
    #[msg("The target must be at least 1 RAM")]
    TargetTooLow,
    /// `initialize`, and `set_target` when it raises the target: minting up to it would take
    /// more than half of all TINY.
    #[msg("Reaching the target would lock more than half of all TINY")]
    TargetTooHigh,
    /// `set_target`: more than a tenth up or down from the target now.
    #[msg("The target can move by at most 10% at a time")]
    TargetStep,
    /// `set_target`: less than 24 hours since it last moved, or since a pause ended.
    #[msg("The target can move once in 24 hours")]
    TargetTooSoon,
    /// `burn_ram` and `unstake`, while something there has finished its wait. Starting a
    /// new wait would lock it again.
    #[msg("Take out what has finished cooling down first")]
    ClaimFirst,
    /// `stake`, `unstake` and `move_stake`: a position would hold less than `MIN_STAKE`, but
    /// not nothing.
    #[msg("A position must hold at least 0.01 RAM")]
    StakeTooSmall,
    /// `burn_ram`: less TINY than the caller's `min_tiny`. The burn can't be undone, and may
    /// be against another lock than they meant.
    #[msg("Burning frees less TINY than the limit given")]
    FreesLess,
    /// `burn_ram` and `unlock`: the token account passed for the lock's NFT is empty. The
    /// NFT was sold, sent away or destroyed, or it is in another account of the signer's.
    #[msg("This account does not hold the lock's NFT")]
    NotHolder,
    /// `burn_ram` and `unlock`: someone may move the NFT for its holder, as when it is listed
    /// for sale. Taking that back first makes them work again.
    #[msg("The lock's NFT is listed or delegated: revoke that first")]
    Listed,
    /// `set_ram_uri`: a link that doesn't start with `RAM_URI_START`.
    #[msg("The link must start with https://blackwall.fund/")]
    BadUriStart,
    /// `set_ram_uri`: a link longer than `MAX_RAM_URI_LEN`.
    #[msg("The link must be at most 100 bytes")]
    UriTooLong,
    /// `mint_ram`: the time in the id is more than `LOCK_ID_WINDOW_SECS` from now. So the id of
    /// a lock that has closed never works again.
    #[msg("The first 32 bits of the id must be the time now, in Unix seconds")]
    BadLockId,
}
