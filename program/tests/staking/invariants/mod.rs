//! Everything at once, in random order, against a model that says what must happen.
//!
//! A `World` has the chain and a simple model of it: who holds what, in plain numbers.
//! Each step picks a user and an action, works out from the model whether it must work,
//! tries it, and then checks the whole chain against the model.
//!
//! - `step`: picks and runs a random action.
//! - `lock_actions`, `stake_actions`: each instruction, with what the model says about it.
//! - `expected`: which error the model expects, if any.
//! - `rules`: what must hold after every step.
//! - `exit`: everyone leaves.
//! - `fair`: a second opinion on prices.

mod exit;
mod expected;
mod fair;
mod lock_actions;
mod rules;
mod stake_actions;
mod step;

use crate::harness::*;
use staking::{MAX_COOLDOWN_SECS, MIN_COOLDOWN_SECS, MIN_STAKE, TARGET_INTERVAL_SECS};

/// Few enough that they get in each other's way.
const USERS: usize = 4;
/// One of them is also a user.
const AGENTS: usize = 3;
/// How many locks each user has open at most. Few, so that they often close.
const LOCKS: usize = 3;

/// Actions of `World::step`, the ones that open and close accounts more often.
const OFTEN: [usize; 26] = [
    0, 0, 0, 1, 1, 1, 2, 2, 2, 3, 4, 4, 5, 5, 6, 7, 8, 9, 10, 11, 12, 12, 12, 13, 13, 13,
];

/// A lock or a position. `None` in the model is an account that doesn't exist.
#[derive(Clone, Copy, Default)]
struct Held {
    /// TINY locked, or RAM staked.
    active: u64,
    /// RAM owed. Always 0 for a position.
    minted: u64,
    pending: u64,
    unlock_at: i64,
}

impl Held {
    fn is_ready(&self, now: i64) -> bool {
        self.pending > 0 && now >= self.unlock_at
    }

    fn release(&mut self, amount: u64, unlock_at: i64) {
        self.active -= amount;
        self.pending += amount;
        self.unlock_at = unlock_at;
    }
}

/// What came to a position: how much each time, and from when it counts.
type Came = Vec<(u64, i64)>;

/// The chain, and what the model says must be on it. Amounts are base units.
struct World {
    /// The chain.
    env: Env,
    /// Everyone who acts.
    users: Vec<User>,
    /// Everyone who can be staked for.
    agents: [Pubkey; AGENTS],
    /// Each user's position for each agent.
    stakes: [[Option<Held>; AGENTS]; USERS],
    /// What came to each position from others and may not count yet. In full: the
    /// program only keeps two days of it.
    arrivals: [[Option<Came>; AGENTS]; USERS],
    /// The locks each user minted that are open.
    locks: [[Option<Held>; LOCKS]; USERS],
    /// The ids of those. One that closed keeps its id here until the next one opens.
    ids: [[u64; LOCKS]; USERS],
    /// How often a mint was tried, to tell ids of the same second apart.
    minted: u32,
    /// Who holds the NFT of each of those, while it is open.
    holders: [[usize; LOCKS]; USERS],
    /// The TINY each user has outside the program.
    tiny: [u64; USERS],
    /// RAM burned through the token program: gone, while the debt stays.
    burned_directly: u64,
}

impl World {
    /// Nothing minted yet, and everyone has `FUNDS` TINY.
    fn new(kind: Kind) -> World {
        let mut env = Env::ready(kind);
        let users: Vec<User> = (0..USERS).map(|_| env.user()).collect();
        let agents = [users[0].pk(), Pubkey::new_unique(), Pubkey::new_unique()];
        World {
            env,
            users,
            agents,
            stakes: Default::default(),
            arrivals: Default::default(),
            locks: Default::default(),
            ids: Default::default(),
            minted: 0,
            holders: Default::default(),
            tiny: [FUNDS; USERS],
            burned_directly: 0,
        }
    }
}

#[test]
fn the_invariants_hold_over_a_random_sequence() {
    for (kind, seed, direct_burns) in [
        (Kind::Legacy, 0x5eed, true),
        (Kind::Token2022, 0xfeed_face, false),
    ] {
        let mut world = World::new(kind);
        let mut rng = Rng(seed);
        let mut done = [0usize; 14];
        let mut closed = [0usize; 2];
        for _ in 0..5_000 {
            let action = OFTEN[rng.below(OFTEN.len() as u64) as usize];
            let open = |world: &World| {
                [
                    world.locks.iter().flatten().flatten().count(),
                    world.stakes.iter().flatten().flatten().count(),
                ]
            };
            let before = open(&world);
            done[action] += usize::from(world.step(&mut rng, action, direct_burns));
            let after = open(&world);
            for i in 0..2 {
                closed[i] += before[i].saturating_sub(after[i]);
            }
            world.check();
        }
        assert_eq!(done[7] > 0, direct_burns);
        done[7] = usize::MAX;
        assert!(
            done.iter().chain(&closed).all(|&n| n > 15),
            "too little happened: {done:?}, closed {closed:?}"
        );
        world.everyone_gets_out();
    }
}
