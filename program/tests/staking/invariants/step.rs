//! One random action.

use super::*;

impl World {
    /// Runs one action for a random user, agent, lock and amount. Whoever burns against a lock
    /// or opens it is mostly its holder.
    ///
    /// - `rng`: where the choices come from.
    /// - `action`: 0 mint, 1 burn, 2 unlock, 3 stake, 4 unstake, 5 withdraw, 6 send RAM, 7
    ///   destroy RAM, 8 move the target, 9 pause or resume, 10 set the cooldown, 11 let time
    ///   pass, 12 send a lock's NFT, 13 move a stake.
    /// - `direct_burns`: whether RAM may be destroyed.
    ///
    /// Returns whether anything happened.
    pub(super) fn step(&mut self, rng: &mut Rng, action: usize, direct_burns: bool) -> bool {
        let u = rng.below(USERS as u64) as usize;
        let a = rng.below(AGENTS as u64) as usize;
        let l = rng.below(LOCKS as u64) as usize;
        let held = self.env.balance(&self.users[u].ram);
        // Often everything, so that accounts close.
        let mut part = |most: u64| match rng.below(3) {
            0 => most,
            _ => 1 + rng.below(most),
        };
        match action {
            0 => {
                let most = [10, RAM, 20 * RAM][part(3) as usize - 1];
                self.mint(u, l, part(most))
            }
            1 => {
                let by = self.actor(u, l, part(6));
                let held = self.env.balance(&self.users[by].ram);
                let most = held.min(self.locks[u][l].map_or(1, |lock| lock.minted));
                most > 0 && self.burn(by, (u, l), part(most), u64::from(part(6) == 1))
            }
            2 => {
                let by = self.actor(u, l, part(6));
                self.unlock(by, (u, l))
            }
            3 => held > 0 && self.stake(u, a, part(held)),
            4 => {
                let most = self.stakes[u][a].map_or(1, |position| position.active);
                most > 0 && self.unstake(u, a, part(most))
            }
            5 => self.withdraw(u, a),
            6 => {
                let to = part(USERS as u64) as usize - 1;
                if held == 0 || to == u {
                    return false;
                }
                let amount = part(held);
                self.env.send_ram(&self.users[u], &self.users[to], amount);
                true
            }
            7 => {
                if held == 0 || !direct_burns {
                    return false;
                }
                let amount = part(held.min(RAM));
                self.env.burn_directly(&self.users[u], amount);
                self.burned_directly += amount;
                true
            }
            8 => {
                let target = self.env.config().target;
                // Up to 11% either way.
                self.set_target(target / 100 * 89 + part(target / 100 * 22))
            }
            9 => {
                self.env.pause(part(5) == 5);
                true
            }
            10 => {
                let range = (MAX_COOLDOWN_SECS - MIN_COOLDOWN_SECS) as u64 / 6;
                self.set_cooldown(MIN_COOLDOWN_SECS + part(range) as i64);
                true
            }
            11 => {
                self.env.wait(part(COOLDOWN as u64) as i64);
                true
            }
            13 => {
                let to = part(AGENTS as u64) as usize - 1;
                let most = self.stakes[u][a].map_or(1, |position| position.active);
                most > 0 && self.move_stake(u, a, to, part(most))
            }
            _ => self.sell((u, l), part(USERS as u64) as usize - 1),
        }
    }

    /// Who tries to use the lock that `u` minted under `l`: its holder, or for a `roll` of 1
    /// the user after them.
    fn actor(&self, u: usize, l: usize, roll: u64) -> usize {
        (self.holders[u][l] + usize::from(roll == 1)) % USERS
    }
}
