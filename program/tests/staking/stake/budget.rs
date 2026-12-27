//! What the shared budget rests on: on any UTC day, all agents together are given no more than
//! one allowance for each RAM there is.
//!
//! Several people try random moves, stakes and withdrawals, often around midnight. After every
//! step a server looks at what counts for each agent, by a clock of its own that is up to an hour
//! off. An agent can have spent the most it was ever given on a day.

use std::collections::BTreeMap;

use super::*;

const PEOPLE: usize = 3;
const AGENTS: usize = 4;
/// How much RAM there is.
const ALL: u64 = 12 * MIN;

struct Server {
    /// How far its clock is ahead of the chain's, in seconds.
    ahead: i64,
    /// The most each agent was given on a day.
    given: BTreeMap<i64, [u64; AGENTS]>,
}

impl Server {
    fn look(&mut self, env: &Env, people: &[User], agents: &[Pubkey; AGENTS]) {
        let now = env.now() + self.ahead;
        let given = self.given.entry(now.div_euclid(DAY)).or_default();
        for (agent, most) in agents.iter().zip(given.iter_mut()) {
            let counts = people.iter().map(|p| env.counts(&p.pk(), agent, now));
            *most = counts.sum::<u64>().max(*most);
        }
        let all: u64 = given.iter().sum();
        assert!(all <= ALL, "{given:?} on one day, of {ALL}");
    }
}

/// Steps that worked, by kind.
fn run(seed: u64, ahead: i64) -> ([usize; 5], Server) {
    let mut rng = Rng(seed);
    let mut env = Env::ready(Kind::Legacy);
    let authority = env.deployer.insecure_clone();
    // The shortest wait there can be.
    let cooldown_secs = staking::MIN_COOLDOWN_SECS;
    env.admin(&authority, args::SetCooldown { cooldown_secs })
        .unwrap();
    let people: Vec<User> = std::iter::once(env.minter(ALL))
        .chain((1..PEOPLE).map(|_| env.user()))
        .collect();
    let agents: [Pubkey; AGENTS] = std::array::from_fn(|_| Pubkey::new_unique());
    let mut server = Server {
        ahead,
        given: BTreeMap::new(),
    };
    let mut done = [0; 5];
    for _ in 0..600 {
        let mut pick = |n: usize| rng.below(n as u64) as usize;
        let (first, b, kind) = (pick(PEOPLE * AGENTS), pick(AGENTS), pick(12));
        let next = &people[pick(PEOPLE)];
        let mut part = |most: u64| match rng.below(3) {
            0 => 1 + rng.below(most.max(1)),
            _ => most,
        };
        // Mostly somebody who has a stake there.
        let staked = |i: usize| {
            let (owner, agent) = (people[i / AGENTS].pk(), agents[i % AGENTS]);
            match env.is_gone(&position_key(&owner, &agent)) {
                true => 0,
                false => env.position(&owner, &agent).staked,
            }
        };
        let i = (0..PEOPLE * AGENTS)
            .map(|i| (first + i) % (PEOPLE * AGENTS))
            .find(|&i| kind <= 6 && staked(i) > 0)
            .unwrap_or(first);
        let (person, a, staked) = (&people[i / AGENTS], i % AGENTS, staked(i));
        let in_wallet = env.balance(&person.ram);
        let (what, worked) = match kind {
            0..=5 => {
                let amount = part(staked);
                let mut accounts = env.move_accounts(person, &agents[a], &agents[b]);
                // Leaving it out is allowed, so somebody will.
                if part(8) == 1 {
                    accounts.from_arrival = None;
                }
                let args = args::MoveStake { amount };
                (0, env.call(accounts, args, &person.key).is_ok())
            }
            6 => (1, env.unstake(person, &agents[a], part(staked)).is_ok()),
            7 => (2, env.withdraw(person, &agents[a]).is_ok()),
            8 => (3, env.stake(person, &agents[a], part(in_wallet)).is_ok()),
            9 => {
                let amount = part(in_wallet);
                if in_wallet > 0 {
                    env.send_ram(person, next, amount);
                }
                (4, in_wallet > 0)
            }
            _ => {
                let now = env.now();
                let midnight = now - now % DAY + DAY;
                env.warp(
                    match part(8) {
                        1 => midnight - 60 * 60 - 1,
                        2 => midnight - 60 * 60,
                        3 => midnight - 1,
                        4 => midnight,
                        5 => now + 60 * 60,
                        6 | 7 => now + 20 * 60 * 60,
                        _ => now + 60,
                    }
                    .max(now),
                );
                (4, false)
            }
        };
        done[what] += usize::from(worked);
        server.look(&env, &people, &agents);
    }
    (done, server)
}

#[test]
fn no_ram_earns_twice_on_a_day() {
    let mut total = [0; 5];
    let (mut days, mut busy) = (0, 0);
    for (seed, ahead) in [0, 3600, -3600, 1800, -60, 30].into_iter().enumerate() {
        for round in 0..4 {
            let (done, server) = run(seed as u64 * 100 + round + 1, ahead);
            for (sum, n) in total.iter_mut().zip(done) {
                *sum += n;
            }
            days += server.given.len();
            // It would be no use if little ever counted.
            let nearly_all = |given: &&[u64; AGENTS]| given.iter().sum::<u64>() > ALL / 4 * 3;
            busy += server.given.values().filter(nearly_all).count();
        }
    }
    println!("{total:?} moves, unstakes, withdrawals, stakes and transfers in {days} days, {busy} of them busy");
    assert!(
        busy > 25 && total.iter().all(|&n| n > 50),
        "{busy} {total:?}"
    );
}
