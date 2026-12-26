//! Everyone leaves.

use super::*;

impl World {
    /// Takes out everything that can come out.
    pub(super) fn claim_all(&mut self) {
        self.env.wait(MAX_COOLDOWN_SECS);
        for u in 0..USERS {
            for a in 0..AGENTS {
                self.withdraw(u, a);
            }
            for l in 0..IDS.len() {
                self.unlock(self.holders[u][l], (u, l));
            }
        }
        self.check();
    }

    /// Burns the RAM `u` holds against the locks they hold, then passes the rest on.
    pub(super) fn settle(&mut self, u: usize, next: Option<usize>) {
        for (minter, l) in (0..USERS).flat_map(|m| (0..IDS.len()).map(move |l| (m, l))) {
            if self.holders[minter][l] != u {
                continue;
            }
            let owed = self.locks[minter][l].map_or(0, |lock| lock.minted);
            let ram = self.env.balance(&self.users[u].ram).min(owed);
            if ram > 0 {
                assert!(self.burn(u, (minter, l), ram, 0));
            }
        }
        let rest = self.env.balance(&self.users[u].ram);
        if let (true, Some(next)) = (rest > 0, next) {
            self.env.send_ram(&self.users[u], &self.users[next], rest);
        }
        self.check();
    }

    /// Even while paused, everyone gets out, as far as there is RAM left.
    pub(super) fn everyone_gets_out(&mut self) {
        self.env.pause(true);
        self.claim_all();
        for u in 0..USERS {
            for a in 0..AGENTS {
                if let Some(position) = self.stakes[u][a] {
                    assert!(self.unstake(u, a, position.active));
                }
            }
        }
        self.claim_all();
        assert!(self.stakes.iter().flatten().all(Option::is_none));
        // All the RAM goes round the users, and back to those who were short.
        for u in 0..USERS {
            self.settle(u, Some(u + 1).filter(|&next| next < USERS));
        }
        for u in (0..USERS).rev() {
            self.settle(u, u.checked_sub(1));
        }
        self.claim_all();

        assert_eq!(self.env.ram_supply(), 0);
        assert_eq!(self.env.config().total_staked, 0);
        // Only RAM that was destroyed leaves a lock behind.
        let left = self.locks.iter().flatten().flatten();
        let owed: u64 = left.map(|lock| lock.minted).sum();
        assert_eq!(owed, self.burned_directly);
        if owed == 0 {
            assert_eq!(self.env.balance(&vault_key()), 0);
        }
    }
}
