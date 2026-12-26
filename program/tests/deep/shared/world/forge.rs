//! Instructions that would work, but for one account that is another one or a signature that
//! is missing. They must fail, and `check` sees that nothing changed.

use anchor_lang::prelude::AccountMeta;
use staking::MIN_STAKE;

use super::*;

impl World {
    pub fn forge(&mut self, bytes: &mut Bytes) {
        let Some(op) = self.would_work(bytes) else {
            return;
        };
        let (mut ixs, _) = self.instructions(op);
        let ix = &mut ixs[0];
        let mut payer = bytes.below(USERS + 1);
        let how = bytes.below(6);
        let (strange, sets) = self.fakes();
        let what = if how >= 4 {
            // Several that fit together. Which of them is up to the bytes.
            let named = |(real, _): &(Pubkey, Pubkey)| {
                ix.accounts.iter().any(|account| account.pubkey == *real)
            };
            let fitting: Vec<_> = sets.iter().filter(|s| s.iter().any(named)).collect();
            if fitting.is_empty() {
                return;
            }
            let (set, some) = (fitting[bytes.below(fitting.len())], bytes.byte());
            let mut changed = 0;
            for account in ix.accounts.iter_mut().filter(|account| !account.is_signer) {
                let fake = set.iter().position(|(real, _)| *real == account.pubkey);
                if let Some(i) = fake.filter(|i| some >> i & 1 == 0) {
                    account.pubkey = set[i].1;
                    changed += 1;
                }
            }
            if changed == 0 || self.is_honest(op, &ix.accounts) {
                return;
            }
            let signer = ix.accounts[0].pubkey;
            payer = (0..=USERS)
                .find(|&i| self.wallet(i).pubkey() == signer)
                .unwrap();
            format!("{changed} accounts of {set:?}")
        } else if how == 0 {
            let signer = ix.accounts[0].pubkey;
            if self.wallet(payer).pubkey() == signer {
                payer = (payer + 1) % (USERS + 1);
            }
            ix.accounts[0].is_signer = false;
            "no signature".into()
        } else {
            let slot = bytes.below(ix.accounts.len());
            let owner = ix.accounts[0].pubkey;
            let account = &mut ix.accounts[slot];
            // Mostly one of the same kind, which is refused for what it is, not how it looks.
            let looks = |key: &Pubkey| {
                let found = self.env.svm.get_account(key);
                // A mint or a token account, whatever extensions it has.
                let is_mint = |data: &[u8]| match data.get(165) {
                    Some(kind) => *kind == 1,
                    None => data.len() == MintState::LEN,
                };
                found.map(|found| {
                    let size = match found.owner == spl_token_2022::ID {
                        true => is_mint(&found.data).into(),
                        false => found.data.len(),
                    };
                    (found.owner, size)
                })
            };
            let mut others = strange.clone();
            if how > 1 {
                let real = looks(&account.pubkey);
                others.retain(|other| *other != account.pubkey && looks(other) == real);
            }
            if others.is_empty() {
                return;
            }
            let other = others[bytes.below(others.len())];
            // `unstake` and `withdraw` take any position of their owner.
            let is_position = |key: &Pubkey| {
                self.agents
                    .iter()
                    .any(|agent| position_key(&owner, agent) == *key)
            };
            let same_kind = matches!(op, Op::Unstake { .. } | Op::Withdraw { .. })
                && is_position(&account.pubkey)
                && is_position(&other);
            if other == account.pubkey || same_kind {
                return;
            }
            let signer = std::mem::replace(&mut account.pubkey, other);
            let wallet = |key: Pubkey| (0..=USERS).find(|&i| self.wallet(i).pubkey() == key);
            if account.is_signer {
                // Another user can sign for themselves, but nobody for a PDA.
                match wallet(other) {
                    Some(i) => payer = i,
                    None => account.is_signer = false,
                }
            } else {
                payer = wallet(ix.accounts[0].pubkey).unwrap();
            }
            format!("{other} instead of {signer} as account {slot}")
        };
        let payer = self.wallet(payer).insecure_clone();
        let outcome = self.env.send(&ixs, &[&payer]);
        assert!(outcome.is_err(), "{op:?} worked with {what}");
        *self
            .seen
            .entry(format!("{} forged", op.name()))
            .or_default() += 1;
    }

    /// What to replace accounts with: one by one, and whole sets that fit together.
    fn fakes(&self) -> (Vec<Pubkey>, Vec<Fakes>) {
        let (mut strange, mut sets) = (self.strange.clone(), self.sets.clone());
        for (n, nft) in self.nfts.iter().enumerate() {
            let accounts = |nft: &Pubkey| -> Vec<Pubkey> {
                let slots = self.users.iter().map(|user| nft_account(&user.pk(), nft));
                [*nft, lock_of(nft)].into_iter().chain(slots).collect()
            };
            // Another lock and its NFT.
            let (own, other) = (accounts(nft), accounts(&self.nfts[(n + 1) % LOCKS]));
            sets.push(own.iter().copied().zip(other).collect());
            strange.extend(own);
            // An NFT as if it were RAM or the collection: the config could sign for its
            // metadata too, and for more members.
            sets.push(vec![(ram_key(), *nft)]);
            sets.push(vec![(collection_key(), *nft)]);
        }
        (strange, sets)
    }

    /// Whether these are the accounts of the same thing with another lock, whose NFT the
    /// signer has too.
    fn is_honest(&self, op: Op, accounts: &[AccountMeta]) -> bool {
        self.held().any(|(n, slot, by)| {
            let other = match op {
                Op::Burn { ram, min_tiny, .. } => Op::Burn {
                    by,
                    n,
                    slot,
                    ram,
                    min_tiny,
                },
                Op::Unlock { .. } => Op::Unlock { by, n, slot },
                _ => return false,
            };
            self.instructions(other).0[0].accounts == accounts
        })
    }

    /// Mostly something the model says works now. Small, since only the accounts matter.
    fn would_work(&self, bytes: &mut Bytes) -> Option<Op> {
        let m = &self.model;
        let u = bytes.below(USERS);
        let by = m.authority;
        let mut ops = Vec::new();
        match bytes.below(8) {
            0 => {
                let max_tiny = u64::MAX;
                ops.extend((0..LOCKS).filter_map(|n| {
                    let (u, k) = ((u + n / IDS.len()) % USERS, n % IDS.len());
                    m.locks[u * IDS.len() + k].is_none().then_some(Op::Mint {
                        u,
                        k,
                        id: id_at(m.now, IDS[k]),
                        ram: 1,
                        max_tiny,
                    })
                }));
            }
            1 | 2 => ops.extend(self.held().map(|(n, slot, by)| Op::Burn {
                by,
                n,
                slot,
                ram: 1,
                min_tiny: 0,
            })),
            3 | 4 => ops.extend(self.held().map(|(n, slot, by)| Op::Unlock { by, n, slot })),
            5 => ops.extend((0..USERS * AGENTS).flat_map(|i| {
                let (u, a) = ((u + i) % USERS, i % AGENTS);
                let staked = m.stakes[u][a].map_or(0, |held| held.staked);
                [
                    Op::Withdraw { u, a },
                    Op::Unstake {
                        u,
                        a,
                        amount: staked,
                    },
                ]
            })),
            6 => ops.extend((0..USERS).map(|i| Op::Stake {
                u: (u + i) % USERS,
                a: i % AGENTS,
                amount: MIN_STAKE,
            })),
            _ => {
                let target = m.target - 1;
                ops.push(Op::SetTarget { by, target });
                ops.push(Op::SetPaused { by, paused: true });
                // One in three each. `find` takes the first.
                let (ours, len) = (true, 64);
                ops.push(Op::SetRamUri { by, ours, len });
                let turn = bytes.below(ops.len());
                ops.rotate_left(turn);
            }
        }
        // A thief's own lock or position needn't be ready, only the other one that they name.
        let takes = |op: &Op| matches!(op, Op::Unlock { .. } | Op::Withdraw { .. });
        if ops.iter().any(takes) && bytes.below(2) == 0 {
            ops.retain(takes);
            return Some(ops[bytes.below(ops.len())]);
        }
        ops.into_iter().find(|&op| m.clone().apply(op).is_ok())
    }

    /// Every lock whose NFT is somewhere, with the slot and the holder.
    pub fn held(&self) -> impl Iterator<Item = (usize, usize, usize)> + '_ {
        (0..LOCKS).filter_map(|n| {
            self.model.locks[n]?;
            let (by, slot) = self.model.slots[n].holder()?;
            Some((n, slot, by))
        })
    }
}
