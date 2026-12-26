//! What the model says a transaction must give, and comparing that with the chain.

use super::*;

/// Checks the outcome against the model's and says whether it happened.
///
/// - `outcome`: what the chain did.
/// - `want`: nothing, or an error number.
#[track_caller]
pub(super) fn expect(outcome: Outcome, want: Result<(), u32>) -> bool {
    match want {
        Ok(()) => drop(outcome.unwrap()),
        Err(want) => fails(outcome, want),
    }
    want.is_ok()
}

/// The model says this error.
pub(super) fn refuse(e: StakingError) -> Result<(), u32> {
    Err(code(e))
}

/// Whether a payout works, and if not, why.
///
/// - `held`: what the model says is there.
/// - `now`: Unix seconds.
pub(super) fn can_claim(held: Option<Held>, now: i64) -> Result<(), u32> {
    match held {
        None => Err(NOT_INITIALIZED),
        Some(held) if held.pending == 0 => refuse(StakingError::ZeroAmount),
        Some(held) if !held.is_ready(now) => refuse(StakingError::CoolingDown),
        Some(_) => Ok(()),
    }
}

/// Whether starting a cooldown works, for an amount the account has.
///
/// - `held`: what the model says is there.
/// - `now`: Unix seconds.
pub(super) fn can_release(held: Option<Held>, now: i64) -> Result<(), u32> {
    match held {
        None => Err(NOT_INITIALIZED),
        Some(held) if held.is_ready(now) => refuse(StakingError::ClaimFirst),
        Some(_) => Ok(()),
    }
}

/// What is left after a payout: nothing at all if the account is empty.
pub(super) fn claimed(held: Option<Held>) -> Option<Held> {
    held.map(|held| Held { pending: 0, ..held })
        .filter(|held| held.active > 0 || held.minted > 0)
}

impl World {
    /// When a wait that starts now ends, in Unix seconds.
    pub(super) fn unlock_at(&self) -> i64 {
        self.env.now() + self.env.config().cooldown_secs
    }
}
