//! Whole transactions by several users against the built program, checked after every one
//! against a model that also says which error to expect.
//!
//! Every input is a list of bytes: the first picks the setup, and the rest are read as
//! transactions until they run out. So a fuzzer can make inputs, and any input is a test
//! that can be replayed.
//!
//! - `model`: what the program should do, in plain Rust.
//! - `nfts`: the same for the token accounts that a lock's NFT can be in.
//! - `op`: what a transaction is made of, and the instructions for it.
//! - `read`: from bytes to the next `Op`.
//! - `setup`: the chains that inputs start from.
//! - `check`: compares the chain with the model, and with the rules of docs/ram.md.
//! - `events`: what each one writes to the log.
//! - `forge`: instructions with wrong accounts, somebody else's, or a signature missing.
//! - `first`: `initialize`, on chains where it hasn't run yet.
//! - `leave`: everyone takes out all they can.

mod check;
mod events;
mod first;
mod forge;
mod leave;
mod model;
mod nfts;
mod op;
mod read;
mod setup;

use std::collections::BTreeMap;

use super::harness::*;
use model::Model;
use nfts::ANY;
use op::Op;
use read::Bytes;

/// Users have numbers below this, and the deployer has this one.
const USERS: usize = 3;
const AGENTS: usize = 2;
/// The part of an id that isn't the time, of the two locks that each user can have.
const IDS: [u32; 2] = [0, u32::MAX];
/// Locks, and with them NFTs, by minter and then by id.
const LOCKS: usize = USERS * IDS.len();
/// Token accounts for one NFT: each user's associated one, and one with a key of its own.
const SLOTS: usize = USERS + 1;
/// The one with a key of its own. Only that one can be handed to someone else.
const LOOSE: usize = USERS;
/// Enough for any interleaving that matters, and keeps an input fast.
const MAX_STEPS: usize = 64;

/// How often each kind of transaction worked or gave an error, to see that a fuzzer gets
/// around: "Burn ok", "Burn 6018".
pub type Seen = BTreeMap<String, usize>;

/// Accounts that fit together: what is real, and what stands in for it.
type Fakes = Vec<(Pubkey, Pubkey)>;

pub struct World {
    env: Env,
    users: Vec<User>,
    agents: [Pubkey; AGENTS],
    /// The mint of each lock's NFT, whether there is one or not. It comes from the id, so
    /// every new lock has another one.
    nfts: [Pubkey; LOCKS],
    /// The keys of the `LOOSE` accounts.
    loose: Vec<Keypair>,
    model: Model,
    /// Accounts an attacker could pass instead of the right one.
    strange: Vec<Pubkey>,
    /// Whole sets of them.
    sets: Vec<Fakes>,
    /// An NFT for each user that looks like a lock's, with their account that has it.
    copies: Vec<(Pubkey, Pubkey)>,
    seen: Seen,
}

/// Any key will do, as long as every NFT has another one.
fn loose_key(nft: &Pubkey) -> Keypair {
    Keypair::new_from_array(nft.to_bytes())
}

impl World {
    /// Runs one input and says what it reached.
    pub fn run(data: &[u8]) -> Seen {
        let mut bytes = Bytes(data);
        let setup = bytes.byte();
        if setup % 8 >= 6 {
            return first::run(&mut bytes);
        }
        let mut world = setup::world(setup);
        for _ in 0..MAX_STEPS {
            if bytes.0.is_empty() {
                break;
            }
            world.step(&mut bytes);
            world.check();
        }
        if setup >= 128 {
            world.everyone_gets_out();
        }
        world.seen
    }

    fn step(&mut self, bytes: &mut Bytes) {
        match bytes.below(16) {
            0..=2 => self.let_time_pass(bytes),
            3 => {
                // Several in one transaction: all of it happens or nothing.
                let mut ops = Vec::new();
                let mut model = self.model.clone();
                for _ in 0..2 + bytes.below(2) {
                    let op = read::op(&model, bytes);
                    let _ = model.apply(op);
                    ops.push(op);
                }
                self.execute(&ops);
            }
            4..=6 => self.forge(bytes),
            _ => {
                let op = read::op(&self.model, bytes);
                self.execute(&[op]);
            }
        }
    }

    fn let_time_pass(&mut self, bytes: &mut Bytes) {
        let now = self.model.now;
        // Clocks never go back.
        self.model.now = read::time(&self.model, bytes).max(now);
        self.env.warp(self.model.now);
    }

    /// The wallet with this number: a user, or the deployer after them.
    fn wallet(&self, i: usize) -> &Keypair {
        self.users
            .get(i)
            .map_or(&self.env.deployer, |user| &user.key)
    }

    /// From here on, `n` is the lock with this id.
    fn name_lock(&mut self, n: usize, id: u64) {
        self.nfts[n] = nft_key(&self.users[n / IDS.len()].pk(), id);
        self.loose[n] = loose_key(&self.nfts[n]);
    }

    /// The token account in this slot of an NFT.
    fn nft_slot(&self, n: usize, slot: usize) -> Pubkey {
        match self.users.get(slot) {
            Some(user) => nft_account(&user.pk(), &self.nfts[n]),
            None => self.loose[n].pubkey(),
        }
    }

    /// Sends `ops` in one transaction, which must do exactly what the model says.
    #[track_caller]
    fn execute(&mut self, ops: &[Op]) {
        let mut after = self.model.clone();
        let mut steps = vec![after.clone()];
        let want = ops.iter().try_for_each(|&op| {
            after.apply(op)?;
            steps.push(after.clone());
            Ok(())
        });
        let mut ixs = Vec::new();
        let mut signers: Vec<Keypair> = Vec::new();
        for &op in ops {
            if let Op::Mint { u, k, id, .. } = op {
                self.name_lock(u * IDS.len() + k, id);
            }
            let (more, by) = self.instructions(op);
            ixs.extend(more);
            for key in by {
                if signers.iter().all(|k| k.pubkey() != key.pubkey()) {
                    signers.push(key.insecure_clone());
                }
            }
        }
        let signers: Vec<&Keypair> = signers.iter().collect();
        let got = self.env.send(&ixs, &signers);
        let seen = match (&got, want) {
            (Ok(meta), Ok(())) => {
                for (i, &op) in ops.iter().enumerate() {
                    if let Some(data) = self.event(&steps[i], &steps[i + 1], op) {
                        logged(meta, &data);
                    }
                }
                self.model = after;
                "ok".into()
            }
            (Err((got, _)), Err(want)) if *got == want => want.to_string(),
            (Err(_), Err(ANY)) => "refused".into(),
            _ => panic!("{ops:?}: want {want:?}, got {got:?}"),
        };
        // A mint that failed opened nothing.
        for n in 0..LOCKS {
            let id = self.model.ids[n];
            if ops.iter().any(|op| matches!(op, Op::Mint { .. })) {
                self.name_lock(n, id);
            }
        }
        let name = match ops {
            [op] => op.name(),
            _ => "Several".into(),
        };
        *self.seen.entry(format!("{name} {seen}")).or_default() += 1;
    }
}
