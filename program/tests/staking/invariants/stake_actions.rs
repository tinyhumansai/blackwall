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

    /// User `u` moves `amount` from agent `a` to agent `b`. Checks what it does to what counts, on
    /// every day that could matter.
    pub(super) fn move_stake(&mut self, u: usize, a: usize, b: usize, amount: u64) -> bool {
        let now = self.env.now();
        let left = self.stakes[u][a].map_or(0, |position| position.active - amount);
        let there = self.stakes[u][b].unwrap_or_default();
        let too_small = (left > 0 && left < MIN_STAKE) || there.active + amount < MIN_STAKE;
        let want = if self.stakes[u][a].is_none() {
            Err(NOT_INITIALIZED)
        } else if a == b {
            Err(DUPLICATE)
        } else if self.env.config().paused {
            refuse(StakingError::Paused)
        } else if too_small {
            refuse(StakingError::StakeTooSmall)
        } else {
            Ok(())
        };
        let today = now - now % DAY;
        let days: Vec<i64> = (-1..=3).map(|n| today + n * DAY).collect();
        let owner = self.users[u].pk();
        let counting = |env: &Env| -> Vec<[u64; 2]> {
            let count = |at: &i64| [a, b].map(|x| env.counts(&owner, &self.agents[x], *at));
            days.iter().map(count).collect()
        };
        let before = counting(&self.env);
        let (from, to) = (&self.agents[a], &self.agents[b]);
        let outcome = self.env.move_stake(&self.users[u], from, to, amount);
        if !expect(outcome, want) {
            return false;
        }
        let after = counting(&self.env);
        // More than an hour away, and no more than a day after that.
        let starts = (1..=2).map(|n| today + n * DAY);
        let starts = starts.filter(|at| at - now > 60 * 60).min().unwrap();
        for ((day, before), after) in days.iter().zip(before).zip(after) {
            assert!(after[0] <= before[0]);
            if *day < starts {
                assert_eq!(after[1], before[1]);
            } else {
                // From then on every RAM counts, for one of the two.
                assert_eq!(after[0] + after[1], before[0] + before[1]);
            }
        }

        let there = Held {
            active: there.active + amount,
            ..there
        };
        self.stakes[u][b] = Some(there);
        let mut rest = amount;
        if let Some(came) = &mut self.arrivals[u][a] {
            came.sort_by_key(|part| -part.1);
            for part in came {
                let taken = rest.min(part.0);
                part.0 -= taken;
                rest -= taken;
            }
        }
        self.arrivals[u][b]
            .get_or_insert_default()
            .push((amount, starts));
        let from = self.stakes[u][a].as_mut().unwrap();
        from.active -= amount;
        if from.active == 0 {
            self.arrivals[u][a] = None;
            self.stakes[u][a] = self.stakes[u][a].filter(|from| from.pending > 0);
        }
        true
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
