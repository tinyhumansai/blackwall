//! Rules 8 and 9: paused, and whatever the target is, everyone takes out all they have.

use staking::MAX_COOLDOWN_SECS;

use super::*;

impl World {
    pub fn everyone_gets_out(&mut self) {
        let by = self.model.authority;
        self.execute(&[Op::SetPaused { by, paused: true }]);
        self.unstake_all();
        self.clear_the_way();
        for round in 0..2 {
            self.pass_the_cooldown();
            for (n, slot, by) in self.held().collect::<Vec<_>>() {
                if self.model.locks[n].unwrap().pending > 0 {
                    self.execute(&[Op::Unlock { by, n, slot }]);
                }
            }
            self.check();
            if round == 0 {
                self.burn_all();
            }
        }
        let m = &self.model;
        assert_eq!((m.total_staked, m.stakes), (0, Default::default()));
        let gone = m.burned_directly + m.donated_ram;
        let lost = (0..LOCKS).any(|n| m.locks[n].is_some() && m.slots[n].supply() == 0);
        if lost {
            return;
        }
        // Only RAM that is gone keeps a lock from opening.
        let owed: u64 = m.locks.iter().flatten().map(|lock| lock.minted).sum();
        assert_eq!((owed, m.ram), (gone, [0; USERS]));
        if gone == 0 {
            assert!(m.locks.iter().all(Option::is_none));
            assert_eq!(self.env.balance(&vault_key()), m.donated_tiny);
            assert_eq!(self.env.ram_supply(), 0);
        }
    }

    fn pass_the_cooldown(&mut self) {
        self.model.now += MAX_COOLDOWN_SECS;
        self.env.warp(self.model.now);
    }

    fn unstake_all(&mut self) {
        for _ in 0..2 {
            self.pass_the_cooldown();
            for (u, a) in (0..USERS).flat_map(|u| (0..AGENTS).map(move |a| (u, a))) {
                let Some(held) = self.model.stakes[u][a] else {
                    continue;
                };
                if held.pending > 0 {
                    self.execute(&[Op::Withdraw { u, a }]);
                }
                if held.staked > 0 {
                    let amount = held.staked;
                    self.execute(&[Op::Unstake { u, a, amount }]);
                }
            }
            self.check();
        }
    }

    /// What a holder can do about a listing, and about somebody else who may close the
    /// account: take it back, and move the NFT to an account of their own.
    fn clear_the_way(&mut self) {
        for (n, slot, by) in self.held().collect::<Vec<_>>() {
            let state = self.model.slots[n].0[slot].unwrap();
            if state.delegate.is_some() {
                self.execute(&[Op::Revoke { by, n, slot }]);
            }
            if state.closer.is_none_or(|closer| closer == by) {
                continue;
            }
            let to = if slot == by { LOOSE } else { by };
            if let Some(there) = self.model.slots[n].0[to] {
                if there.owner != by || there.closer.is_some_and(|closer| closer != by) {
                    // Both are spoiled. Any other new account would do.
                    let closer = state.closer.unwrap();
                    let to = None;
                    self.execute(&[Op::SetCloser {
                        by: closer,
                        n,
                        slot,
                        to,
                    }]);
                    continue;
                }
                if there.delegate.is_some() {
                    self.execute(&[Op::Revoke { by, n, slot: to }]);
                }
            }
            if self.model.slots[n].0[to].is_none() {
                self.execute(&[Op::OpenSlot {
                    u: by,
                    n,
                    slot: to,
                    owner: by,
                }]);
            }
            self.execute(&[Op::SendNft {
                by,
                n,
                from: slot,
                to,
            }]);
        }
    }

    /// The holders get all the RAM there is, one after the other, and burn what they can.
    fn burn_all(&mut self) {
        for (n, slot, by) in self.held().collect::<Vec<_>>() {
            for u in 0..USERS {
                let amount = self.model.ram[u];
                if u != by && amount > 0 {
                    self.execute(&[Op::SendRam { u, to: by, amount }]);
                }
            }
            let ram = self.model.ram[by].min(self.model.locks[n].unwrap().minted);
            if ram > 0 {
                let min_tiny = 0;
                self.execute(&[Op::Burn {
                    by,
                    n,
                    slot,
                    ram,
                    min_tiny,
                }]);
            }
        }
    }
}
