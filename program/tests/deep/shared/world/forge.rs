//! Instructions that would work, but for one account that is another one or a signature that
//! is missing. They must fail, and `check` sees that nothing changed.

use anchor_lang::prelude::AccountMeta;
use staking::MIN_STAKE;

use super::*;

/// How much another account has to be like the right one.
enum Alike {
    Not,
    Kind,
    Mint,
}

/// An instruction that must be refused.
struct Forged {
    ix: Instruction,
    payer: usize,
    what: String,
}

/// How many of `World::sets` somebody made for the purpose: false TINY, RAM and collection.
const MADE: usize = 3;

impl World {
    /// Several forgeries of one instruction, which are cheap once there is one that works.
    pub fn forge(&mut self, bytes: &mut Bytes) {
        let Some(op) = self.would_work(bytes) else {
            return;
        };
        for _ in 0..4 {
            let forged = match bytes.below(12) {
                0 => self.unsigned(op, bytes),
                1 => self.another(op, bytes, Alike::Not),
                2 | 3 => self.another(op, bytes, Alike::Kind),
                4 => self.another(op, bytes, Alike::Mint),
                5 => self.twice(op, bytes),
                6 => self.moved(op, bytes),
                7 | 8 => self.matching(op, bytes),
                _ => self.theft(op, bytes),
            };
            if let Some(forged) = forged {
                self.refused(op, forged);
            }
        }
    }

    /// Sends it. It must fail, and because of its accounts: if it gets past those, then a check
    /// is missing, even if a token program still stops it.
    fn refused(&mut self, op: Op, forged: Forged) {
        let Forged { ix, payer, what } = forged;
        if self.is_honest(op, &ix.accounts) {
            return;
        }
        let real = &self.instructions(op).0[0].accounts;
        let is_new = |key: &Pubkey| self.env.svm.get_account(key).is_none();
        let creates = real
            .iter()
            .zip(&ix.accounts)
            .any(|(real, fake)| real.pubkey != fake.pubkey && is_new(&real.pubkey));
        let payer = self.wallet(payer).insecure_clone();
        match self.env.send(&[ix], &[&payer]) {
            Ok(_) => panic!("{op:?} worked with {what}"),
            // Anchor's own errors, and then the program's.
            Err((2_000..4_000 | 6_000.., _)) if !creates => {}
            Err(_) if creates => {}
            Err((_, text)) => panic!("{op:?} with {what} got too far: {text}"),
        }
        let name = format!("{} forged", op.name());
        *self.seen.entry(name).or_default() += 1;
    }

    /// The number of the wallet that signs this.
    fn signer(&self, ix: &Instruction) -> usize {
        self.wallet_of(&ix.accounts[0].pubkey).unwrap()
    }

    fn wallet_of(&self, key: &Pubkey) -> Option<usize> {
        (0..=USERS).find(|&i| self.wallet(i).pubkey() == *key)
    }

    /// Somebody else sends it, and whose it is hasn't signed.
    fn unsigned(&self, op: Op, bytes: &mut Bytes) -> Option<Forged> {
        let mut ix = self.instructions(op).0.remove(0);
        let payer = (self.signer(&ix) + 1 + bytes.below(USERS)) % (USERS + 1);
        ix.accounts[0].is_signer = false;
        let what = "no signature".into();
        Some(Forged { ix, payer, what })
    }

    /// One account is another one.
    fn another(&self, op: Op, bytes: &mut Bytes, alike: Alike) -> Option<Forged> {
        let mut ix = self.instructions(op).0.remove(0);
        let slot = bytes.below(ix.accounts.len());
        let real = ix.accounts[slot].pubkey;
        let looks = self.looks(&real, &alike);
        let mut others = self.strange();
        others.retain(|other| *other != real && self.looks(other, &alike) == looks);
        if others.is_empty() {
            return None;
        }
        let other = others[bytes.below(others.len())];
        self.replaced(&mut ix, slot, other)
    }

    /// One account is in two places.
    fn twice(&self, op: Op, bytes: &mut Bytes) -> Option<Forged> {
        let mut ix = self.instructions(op).0.remove(0);
        let slot = bytes.below(ix.accounts.len());
        let other = ix.accounts[bytes.below(ix.accounts.len())].pubkey;
        if other == ix.accounts[slot].pubkey {
            return None;
        }
        self.replaced(&mut ix, slot, other)
    }

    fn replaced(&self, ix: &mut Instruction, slot: usize, other: Pubkey) -> Option<Forged> {
        let account = &mut ix.accounts[slot];
        let real = std::mem::replace(&mut account.pubkey, other);
        // Another user can sign for themselves, but nobody for a PDA.
        if account.is_signer && self.wallet_of(&other).is_none() {
            account.is_signer = false;
        }
        let payer = self.wallet_of(&ix.accounts[0].pubkey);
        Some(Forged {
            ix: ix.clone(),
            payer: payer.unwrap_or(0),
            what: format!("{other} instead of {real} as account {slot}"),
        })
    }

    /// One account is at another address, and the same down to the last byte. No transaction can
    /// make such a copy, so what refuses it is the check of the address, and nothing else.
    fn moved(&mut self, op: Op, bytes: &mut Bytes) -> Option<Forged> {
        let mut ix = self.instructions(op).0.remove(0);
        let (slot, copy) = (bytes.below(ix.accounts.len()), Pubkey::new_unique());
        let real = &ix.accounts[slot];
        let account = self.env.svm.get_account(&real.pubkey)?;
        let pinned = [config_key(), vault_key(), ram_key(), ram_vault_key()];
        if account.owner != staking::ID
            && !pinned.contains(&real.pubkey)
            && real.pubkey != collection_key()
        {
            return None;
        }
        self.env.svm.set_account(copy, account).unwrap();
        let forged = self.replaced(&mut ix, slot, copy).unwrap();
        self.refused(op, forged);
        self.env.svm.set_account(copy, Account::default()).unwrap();
        None
    }

    /// Several accounts are others that fit together, all of them or some.
    fn matching(&self, op: Op, bytes: &mut Bytes) -> Option<Forged> {
        let mut ix = self.instructions(op).0.remove(0);
        let sets = self.sets();
        let named = |(real, _): &(Pubkey, Pubkey)| {
            ix.accounts.iter().any(|account| account.pubkey == *real)
        };
        let mut fitting: Vec<_> = sets.iter().filter(|s| s.iter().any(named)).collect();
        if fitting.is_empty() {
            return None;
        }
        // The first are the ones that an attacker would make.
        if bytes.below(2) == 0 {
            fitting.truncate(MADE);
        }
        let set = fitting[bytes.below(fitting.len())];
        let some = if bytes.below(2) == 0 { 0 } else { bytes.byte() };
        let mut changed = 0;
        for account in ix.accounts.iter_mut().filter(|account| !account.is_signer) {
            let fake = set.iter().position(|(real, _)| *real == account.pubkey);
            if let Some(i) = fake.filter(|i| some >> i & 1 == 0) {
                account.pubkey = set[i].1;
                changed += 1;
            }
        }
        let payer = self.signer(&ix);
        let what = format!("{changed} accounts of {set:?}");
        (changed > 0).then_some(Forged { ix, payer, what })
    }

    /// Somebody else signs, and puts accounts of their own where they need them.
    fn theft(&self, op: Op, bytes: &mut Bytes) -> Option<Forged> {
        let mut ix = self.instructions(op).0.remove(0);
        let owner = self.signer(&ix);
        let thief = (owner + 1 + bytes.below(USERS)) % (USERS + 1);
        let mut swaps = vec![(ix.accounts[0].pubkey, self.wallet(thief).pubkey())];
        if let (Some(from), Some(to)) = (self.users.get(owner), self.users.get(thief)) {
            swaps.extend([(from.tiny, to.tiny), (from.ram, to.ram)]);
            for agent in &self.agents {
                let position = |user: &User| position_key(&user.pk(), agent);
                swaps.push((position(from), position(to)));
                let arrival = |user: &User| arrival_key(&user.pk(), agent);
                swaps.push((arrival(from), arrival(to)));
            }
            if let Op::Burn { n, slot, .. } | Op::Unlock { n, slot, .. } = op {
                // Their own lock, or else an NFT that looks like one.
                let own = self.held().find(|&(m, _, by)| by == thief && m != n);
                let (nft, account) = match own {
                    Some((m, slot, _)) => (self.nfts[m], self.nft_slot(m, slot)),
                    None => self.copies[thief],
                };
                let empty = nft_account(&to.pk(), &self.nfts[n]);
                let has_empty = self.env.svm.get_account(&empty).is_some();
                let account = match bytes.below(4) {
                    0 if has_empty => empty,
                    _ => account,
                };
                swaps.push((self.nft_slot(n, slot), account));
                swaps.push((self.nfts[n], nft));
                swaps.push((lock_of(&self.nfts[n]), lock_of(&nft)));
            }
        }
        swaps.retain(|(from, _)| ix.accounts.iter().any(|account| account.pubkey == *from));
        let wallet = |(from, _): &(Pubkey, Pubkey)| {
            let user = self.users.get(owner);
            user.is_some_and(|user| *from == user.tiny || *from == user.ram)
        };
        let first = swaps[0];
        let chosen: Vec<_> = match bytes.below(6) {
            // Takes what is the other's.
            0 => swaps.iter().filter(|s| **s == first || wallet(s)).collect(),
            // The same, and shows something of their own for it.
            1 => {
                let shown = |s: &(Pubkey, Pubkey)| match op {
                    Op::Burn { n, slot, .. } | Op::Unlock { n, slot, .. } => {
                        s.0 == self.nft_slot(n, slot)
                    }
                    _ => true,
                };
                let all = swaps.iter();
                all.filter(|s| **s == first || wallet(s) || shown(s))
                    .collect()
            }
            // The owner signs, but it goes to the thief.
            2 => swaps.iter().filter(|s| wallet(s)).collect(),
            // Their own instruction, with one thing of the other's.
            3 | 4 => {
                let but = bytes.below(swaps.len());
                let all = swaps.iter().enumerate();
                all.filter(|(i, _)| *i != but).map(|(_, s)| s).collect()
            }
            _ => {
                let some = bytes.byte();
                let all = swaps.iter().enumerate();
                all.filter(|(i, _)| some >> i & 1 == 0)
                    .map(|(_, s)| s)
                    .collect()
            }
        };
        if chosen.is_empty() {
            return None;
        }
        for account in &mut ix.accounts {
            if let Some((_, to)) = chosen.iter().find(|(from, _)| *from == account.pubkey) {
                account.pubkey = *to;
            }
        }
        let payer = self.signer(&ix);
        let what = format!("{chosen:?} by {thief}");
        Some(Forged { ix, payer, what })
    }

    /// What tells an account from another: nothing, its program and type, or its token too.
    fn looks(&self, key: &Pubkey, alike: &Alike) -> Option<(Pubkey, usize, Pubkey)> {
        if matches!(alike, Alike::Not) {
            return None;
        }
        let found = self.env.svm.get_account(key)?;
        if !BOTH.map(Kind::program).contains(&found.owner) {
            return Some((found.owner, found.data.len(), SYSTEM));
        }
        // A mint or a token account, whatever extensions it has.
        let is_mint = match found.data.get(TokenState::LEN) {
            Some(kind) => *kind == 1,
            None => found.data.len() == MintState::LEN,
        };
        let mint = match alike {
            Alike::Mint if !is_mint => Pubkey::try_from(&found.data[..32]).unwrap(),
            _ => SYSTEM,
        };
        Some((found.owner, is_mint.into(), mint))
    }

    /// The accounts of a lock: its NFT, itself, and the associated accounts for that.
    fn accounts_of(&self, nft: &Pubkey) -> Vec<Pubkey> {
        let slots = self.users.iter().map(|user| nft_account(&user.pk(), nft));
        [*nft, lock_of(nft)].into_iter().chain(slots).collect()
    }

    /// What to replace an account with.
    fn strange(&self) -> Vec<Pubkey> {
        let mut strange = self.strange.clone();
        strange.extend(self.nfts.iter().flat_map(|nft| self.accounts_of(nft)));
        strange
    }

    /// The same, but whole sets that fit together.
    fn sets(&self) -> Vec<Fakes> {
        let mut sets = self.sets.clone();
        for (n, nft) in self.nfts.iter().enumerate() {
            // Another lock and its NFT.
            let other = self.accounts_of(&self.nfts[(n + 1) % LOCKS]);
            sets.push(self.accounts_of(nft).into_iter().zip(other).collect());
            // An NFT as if it were RAM or the collection: the config could sign for its
            // metadata too, and for more members.
            sets.push(vec![(ram_key(), *nft)]);
            sets.push(vec![(collection_key(), *nft)]);
        }
        sets
    }

    /// Whether these are the accounts of the same thing for somebody else, or with another lock
    /// or position of the signer's.
    fn is_honest(&self, op: Op, accounts: &[AccountMeta]) -> bool {
        let everyone = 0..=USERS;
        let places = || (0..USERS).flat_map(|u| (0..AGENTS).map(move |a| (u, a)));
        let same: Vec<Op> = match op {
            Op::Burn { ram, min_tiny, .. } => self
                .held()
                .map(|(n, slot, by)| Op::Burn {
                    by,
                    n,
                    slot,
                    ram,
                    min_tiny,
                })
                .collect(),
            Op::Unlock { .. } => self
                .held()
                .map(|(n, slot, by)| Op::Unlock { by, n, slot })
                .collect(),
            Op::Mint {
                k,
                id,
                ram,
                max_tiny,
                ..
            } => (0..USERS)
                .map(|u| Op::Mint {
                    u,
                    k,
                    id,
                    ram,
                    max_tiny,
                })
                .collect(),
            Op::Stake { amount, .. } => places().map(|(u, a)| Op::Stake { u, a, amount }).collect(),
            Op::Unstake { amount, .. } => places()
                .map(|(u, a)| Op::Unstake { u, a, amount })
                .collect(),
            Op::Withdraw { .. } => places().map(|(u, a)| Op::Withdraw { u, a }).collect(),
            Op::Move { amount, .. } => places()
                .flat_map(|(u, a)| {
                    [true, false].map(|told| Op::Move {
                        u,
                        a,
                        b: 1 - a,
                        amount,
                        told,
                    })
                })
                .collect(),
            Op::Accept { .. } => everyone
                .filter(|&by| self.model.pending_authority == Some(by))
                .map(|by| Op::Accept { by })
                .collect(),
            // Only one can, and `op` is by them.
            _ => vec![op],
        };
        same.iter()
            .any(|&op| self.instructions(op).0[0].accounts == accounts)
    }

    /// Mostly something the model says works now. Small, since only the accounts matter.
    fn would_work(&mut self, bytes: &mut Bytes) -> Option<Op> {
        let m = &self.model;
        let u = bytes.below(USERS);
        let by = m.authority;
        let mut ops = Vec::new();
        // As in `read::op`, so that saved inputs do what they did.
        let what = bytes.byte();
        match if what < 224 { what % 8 } else { 8 } {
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
            8 => ops.extend((0..USERS * AGENTS).filter_map(|i| {
                let (u, a) = ((u + i) % USERS, i % AGENTS);
                let amount = m.stakes[u][a]?.staked;
                Some(Op::Move {
                    u,
                    a,
                    b: 1 - a,
                    amount,
                    told: m.came[u][a].is_some(),
                })
            })),
            _ => {
                let target = m.target - 1;
                let (ours, len) = (true, 64);
                ops.extend([
                    Op::SetTarget { by, target },
                    Op::SetPaused { by, paused: true },
                    Op::SetRamUri { by, ours, len },
                    Op::SetCooldown {
                        by,
                        secs: m.cooldown,
                    },
                    Op::Propose { by, to: u },
                ]);
                ops.extend(m.pending_authority.map(|by| Op::Accept { by }));
                // `find` takes the first.
                let turn = bytes.below(ops.len());
                ops.rotate_left(turn);
            }
        }
        // A thief's own lock or position needn't be ready, only the other one that they name.
        let takes = |op: &Op| matches!(op, Op::Unlock { .. } | Op::Withdraw { .. });
        if ops.iter().any(takes) {
            let any = bytes.below(4) == 0;
            if any {
                ops.retain(takes);
                return Some(ops[bytes.below(ops.len())]);
            }
            // Something to steal, now or as soon as it is ready.
            let waits = |op: &Op| match *op {
                Op::Unlock { n, .. } => m.locks[n].filter(|l| l.pending > 0).map(|l| l.unlock_at),
                Op::Withdraw { u, a } => {
                    let held = m.stakes[u][a].filter(|held| held.pending > 0);
                    held.map(|held| held.unlock_at)
                }
                _ => None,
            };
            if let Some(at) = ops.iter().filter_map(waits).min() {
                self.model.now = at.max(m.now);
                self.env.warp(self.model.now);
            }
        }
        let m = &self.model;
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
