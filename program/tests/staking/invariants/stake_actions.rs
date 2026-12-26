//! Staking, and what the authority does. The methods named after an instruction return
//! whether it happened, and fail the test if the chain and the model disagree.

use super::expected::*;
use super::*;

impl World {
    /// User `u` stakes `amount` for agent `a`.
    pub(super) fn stake(&mut self, u: usize, a: usize, amount: u64) -> bool {
        let position = self.stakes[u][a].unwrap_or_default();
        let want = if self.env.config().paused {
            refuse(StakingError::Paused)
        } else if position.active + amount < MIN_STAKE {
            refuse(StakingError::StakeTooSmall)
        } else {
            Ok(())
        };
        let outcome = self.env.stake(&self.users[u], &self.agents[a], amount);
        let done = expect(outcome, want);
        if done {
            self.stakes[u][a] = Some(Held {
                active: position.active + amount,
                ..position
            });
        }
        done
    }

    /// User `u` unstakes `amount` from agent `a`.
    pub(super) fn unstake(&mut self, u: usize, a: usize, amount: u64) -> bool {
        let (now, unlock_at) = (self.env.now(), self.unlock_at());
        let outcome = self.env.unstake(&self.users[u], &self.agents[a], amount);
        let left = self.stakes[u][a].map_or(0, |position| position.active - amount);
        let want = can_release(self.stakes[u][a], now).and(if left > 0 && left < MIN_STAKE {
            refuse(StakingError::StakeTooSmall)
        } else {
            Ok(())
        });
        let done = expect(outcome, want);
        if let (true, Some(position)) = (done, &mut self.stakes[u][a]) {
            position.release(amount, unlock_at);
        }
        done
    }

    /// User `u` takes out what cooled down for agent `a`.
    pub(super) fn withdraw(&mut self, u: usize, a: usize) -> bool {
        let want = can_claim(self.stakes[u][a], self.env.now());
        let done = expect(self.env.withdraw(&self.users[u], &self.agents[a]), want);
        if done {
            self.stakes[u][a] = claimed(self.stakes[u][a]);
        }
        done
    }

    /// The authority moves the target.
    pub(super) fn set_target(&mut self, target: u64) -> bool {
        let config = self.env.config();
        let want = if target.abs_diff(config.target) * 10 > config.target {
            refuse(StakingError::TargetStep)
        } else if self.env.now() < config.target_set_at + TARGET_INTERVAL_SECS {
            refuse(StakingError::TargetTooSoon)
        } else if target > config.target && config.paused {
            refuse(StakingError::Paused)
        } else {
            Ok(())
        };
        expect(self.env.set_target(target), want)
    }

    /// The authority sets the wait. It always works.
    pub(super) fn set_cooldown(&mut self, cooldown_secs: i64) {
        let authority = self.env.deployer.insecure_clone();
        let args = staking::instruction::SetCooldown { cooldown_secs };
        self.env.admin(&authority, args).unwrap();
    }
}
