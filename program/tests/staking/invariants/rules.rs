//! What must hold after every step.

use super::*;

impl World {
    /// Reads every account and compares. The numbers in it are those of docs/ram.md, "What must
    /// always hold".
    pub(super) fn check(&self) {
        let env = &self.env;
        let (mut tiny, mut ram, mut counting, mut minted) = (0, 0, 0, 0);
        for (u, user) in self.users.iter().enumerate() {
            let owner = user.pk();
            for (l, id) in self.ids[u].into_iter().enumerate() {
                let Some(want) = self.locks[u][l] else {
                    assert!(env.is_gone(&lock_key(&owner, id)));
                    assert!(env.is_gone(&nft_key(&owner, id)));
                    continue;
                };
                let lock = env.lock(&owner, id);
                assert_eq!(
                    (lock.locked, lock.minted, lock.pending, lock.unlock_at),
                    (want.active, want.minted, want.pending, want.unlock_at)
                );
                tiny += lock.locked + lock.pending;
                minted += lock.minted;
                // Rule 7: one NFT, and it is where the model says.
                let nft = nft_key(&owner, id);
                let holder = self.users[self.holders[u][l]].pk();
                assert_eq!(env.nft_supply(&nft), 1);
                assert_eq!(env.balance(&nft_account(&holder, &nft)), 1);
            }
            for (a, agent) in self.agents.iter().enumerate() {
                self.check_arrival(u, a);
                let Some(want) = self.stakes[u][a] else {
                    assert!(env.is_gone(&position_key(&owner, agent)));
                    continue;
                };
                let position = env.position(&owner, agent);
                assert_eq!(
                    (position.staked, position.pending, position.unlock_at),
                    (want.active, want.pending, want.unlock_at)
                );
                // No open position ever holds less than the smallest stake.
                assert!(position.staked >= MIN_STAKE || position.staked == 0);
                // What cools down can be less, once the rest has moved to another agent.
                assert!(position.staked + position.pending > 0);
                ram += position.staked + position.pending;
                counting += position.staked;
            }
            // Rule 5: TINY only ever went to who held the lock.
            assert_eq!(env.balance(&user.tiny), self.tiny[u]);
        }
        // Rules 1 to 4. Nobody donates here, so the vaults match exactly.
        assert_eq!(env.balance(&vault_key()), tiny);
        assert_eq!(env.balance(&ram_vault_key()), ram);
        assert_eq!(env.config().total_staked, counting);
        assert_eq!(env.ram_supply(), minted - self.burned_directly);
    }

    /// Rule 12: what counts for the agent, today and on the days around it.
    fn check_arrival(&self, u: usize, a: usize) {
        let (env, owner, agent) = (&self.env, self.users[u].pk(), self.agents[a]);
        let there = !env.is_gone(&arrival_key(&owner, &agent));
        assert_eq!(there, self.arrivals[u][a].is_some());
        let staked = self.stakes[u][a].map_or(0, |held| held.active);
        let today = env.now() - env.now() % DAY;
        // Yesterday too, for a server whose clock is behind.
        for day in (-1..=2).map(|n| today + n * DAY) {
            let came = self.arrivals[u][a].iter().flatten();
            let later: u64 = came.filter(|part| day < part.1).map(|part| part.0).sum();
            let want = staked.saturating_sub(later);
            assert_eq!(env.counts(&owner, &agent, day), want);
        }
    }
}
