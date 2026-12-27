//! From a fuzzer's bytes to the next transaction, with numbers that matter in the model.

use staking::{
    MAX_COOLDOWN_SECS, MAX_RAM_URI_LEN, MIN_COOLDOWN_SECS, MIN_STAKE, TARGET_INTERVAL_SECS,
};

use super::{op::Place, *};

pub struct Bytes<'a>(pub &'a [u8]);

impl Bytes<'_> {
    pub fn byte(&mut self) -> usize {
        let (first, rest) = self.0.split_first().unwrap_or((&0, &[]));
        self.0 = rest;
        usize::from(*first)
    }

    pub fn below(&mut self, n: usize) -> usize {
        self.byte() % n
    }

    pub fn word(&mut self) -> u64 {
        u64::from_le_bytes(std::array::from_fn(|_| self.byte() as u8))
    }

    /// An amount: often the most there is, one more, or right at the smallest stake.
    pub fn amount(&mut self, most: u64) -> u64 {
        match self.below(11) {
            10 => u64::MAX - self.below(2) as u64,
            0 => 0,
            1 => 1,
            2 | 3 => most,
            4 => most.saturating_add(1),
            5 => MIN_STAKE - 1 + self.below(3) as u64,
            6 => most.saturating_sub(MIN_STAKE - 1 + self.below(3) as u64),
            7 | 8 => (u128::from(most) * (self.byte() as u128 + 1) / 256) as u64,
            _ => self.word(),
        }
    }

    /// A limit around what it is compared with.
    fn limit(&mut self, right: u64, harmless: u64) -> u64 {
        match self.below(8) {
            0 => right.saturating_sub(1),
            1 => right,
            2 => right.saturating_add(1),
            3 => self.word(),
            _ => harmless,
        }
    }
}

/// A time that matters: when something is ready, or the target can move, or near those. Or when
/// what moves starts to count a day later.
pub fn time(m: &Model, bytes: &mut Bytes) -> i64 {
    let stakes = m.stakes.iter().flatten().flatten().map(|s| s.unlock_at);
    let locks = m.locks.iter().flatten().map(|l| l.unlock_at);
    let target = std::iter::once(m.target_set_at + TARGET_INTERVAL_SECS);
    let waits: Vec<i64> = stakes
        .chain(locks)
        .chain(target)
        .filter(|&at| at > m.now)
        .collect();
    let next = match waits.len() {
        0 => m.now,
        n => waits[bytes.below(n)],
    };
    let how = bytes.byte();
    match how % 6 {
        // The last second in which what moves counts from the next midnight, and the one after.
        _ if how >= 246 => {
            let last = m.now - m.now % DAY + DAY - staking::MOVE_MARGIN_SECS - 1;
            last + how as i64 % 2
        }
        5 => next + 1,
        0 => m.now + 1 + bytes.byte() as i64,
        1 => m.now + bytes.byte() as i64 * 60 * 60,
        2 | 3 => next,
        _ => next - 1,
    }
}

/// The next instruction.
pub fn op(m: &Model, bytes: &mut Bytes) -> Op {
    // From 240 on it is a move: so the inputs that were saved before there was one do the same.
    let (kind, who) = (bytes.byte(), bytes.byte());
    let kind = if kind < 240 { kind % 40 } else { 40 };
    let u = who % USERS;
    // Mostly someone who has what it takes.
    let likely = who < 224;
    match kind {
        0..=5 => mint(m, u, likely, bytes),
        6..=15 => {
            let (n, slot, by) = nft(m, likely, bytes, |m, n| {
                let lock = m.locks[n].unwrap();
                kind < 12 || lock.pending > 0
            });
            if kind >= 12 {
                return Op::Unlock { by, n, slot };
            }
            let lock = m.locks[n];
            let owed = lock.map_or(1, |lock| lock.minted);
            let most = match bytes.below(3) {
                0 => owed,
                _ => owed.min(m.ram[by]),
            };
            let ram = bytes.amount(most);
            let frees = lock
                .filter(|lock| ram <= lock.minted && ram > 0)
                .map_or(0, |lock| lock.share(ram));
            let min_tiny = bytes.limit(frees, 0);
            Op::Burn {
                by,
                n,
                slot,
                ram,
                min_tiny,
            }
        }
        16..=22 => stake(m, kind, u, likely, bytes),
        23..=26 => {
            let u = (0..USERS)
                .map(|i| (u + i) % USERS)
                .find(|&u| likely && m.ram[u] > 0)
                .unwrap_or(u);
            let amount = bytes.amount(m.ram[u]);
            match bytes.below(8) {
                0 => Op::BurnDirectly { u, amount },
                1 => Op::DonateRam { u, amount },
                2 => Op::DonateTiny {
                    u,
                    amount: bytes.word() % (m.tiny[u] / 1_000 + 1),
                },
                3 => Op::BurnTiny {
                    u,
                    amount: bytes.word() % (m.tiny[u] / 8 + 1),
                },
                _ => Op::SendRam {
                    u,
                    to: bytes.below(USERS),
                    amount,
                },
            }
        }
        27..=34 => with_nft(m, u, likely, bytes),
        35 => {
            let n = bytes.below(LOCKS);
            let place = match bytes.byte() {
                224.. => Place::Arrival(bytes.below(USERS), bytes.below(AGENTS)),
                b if b % 4 == 0 => Place::Position(bytes.below(USERS), bytes.below(AGENTS)),
                b if b % 4 == 1 => Place::Lock(n),
                b if b % 4 == 2 => Place::Nft(n),
                _ => Place::Slot(n, bytes.below(USERS)),
            };
            Op::SendSol { u, place }
        }
        36..=39 => settings(m, u, bytes),
        _ => {
            let a = bytes.below(AGENTS);
            let staked = |u: usize, a: usize| m.stakes[u][a].map_or(0, |held| held.staked);
            let found = (0..USERS * AGENTS)
                .map(|i| ((u + i / AGENTS) % USERS, (a + i) % AGENTS))
                .find(|&(u, a)| staked(u, a) > 0);
            if let (true, None) = (likely, found) {
                // So that there is something to move next time.
                return stake(m, 16, u, likely, bytes);
            }
            let (u, a) = found.filter(|_| likely).unwrap_or((u, a));
            let odd = bytes.below(16);
            Op::Move {
                u,
                a,
                b: if odd == 0 { a } else { 1 - a },
                amount: bytes.amount(m.stakes[u][a].map_or(0, |held| held.staked)),
                told: m.came[u][a].is_some() != (odd == 1),
            }
        }
    }
}

fn mint(m: &Model, u: usize, likely: bool, bytes: &mut Bytes) -> Op {
    // Mostly an id that is free.
    let free = |&(u, id): &(usize, usize)| {
        let n = u * IDS.len() + id;
        m.locks[n].is_none()
    };
    let first = bytes.below(IDS.len());
    let (u, k) = (0..LOCKS)
        .map(|i| {
            let n = (u * IDS.len() + first + i) % LOCKS;
            (n / IDS.len(), n % IDS.len())
        })
        .find(|lock| likely && free(lock))
        .unwrap_or((u, first));
    // What the user can pay for matters as much as what the curve allows.
    let end = m.target + m.target / 2;
    let room = end.saturating_sub(m.ram_supply);
    let most = match bytes.below(4) {
        0 => room,
        1 => room / 8,
        2 => m.target.saturating_sub(m.ram_supply),
        _ => 1 << bytes.below(24),
    };
    let n = u * IDS.len() + k;
    let id = if m.locks[n].is_some() {
        m.ids[n]
    } else {
        id(m, n, bytes)
    };
    let ram = bytes.amount(most);
    let price = staking::curve::cost(m.ram_supply, ram, m.target).unwrap_or(0);
    Op::Mint {
        u,
        k,
        id,
        ram,
        max_tiny: bytes.limit(price, u64::MAX),
    }
}

/// An id for a new lock `n`: mostly one that works, up to the last second of the window, or
/// one just past it, far off, or used before.
fn id(m: &Model, n: usize, bytes: &mut Bytes) -> u64 {
    let window = staking::LOCK_ID_WINDOW_SECS;
    let off = match bytes.below(16) {
        0 | 1 => return m.ids[n],
        2 => window,
        3 => -window,
        4 => window + 1,
        5 => -window - 1,
        // The harness takes an id below 2^32 for a short name.
        6 => {
            // Any that this lock ever had, or anything at all.
            let mine =
                |&&(u, id): &&(usize, u64)| u == n / IDS.len() && id as u32 == IDS[n % IDS.len()];
            let used: Vec<_> = m.used.iter().filter(mine).collect();
            if used.is_empty() || bytes.below(2) == 0 {
                return bytes.word() | 1 << 32;
            }
            return used[bytes.below(used.len())].1;
        }
        7 => bytes.byte() as i64 * 60 * 60,
        8..=10 => bytes.word() as i64 % (window + 1),
        _ => 0,
    };
    id_at(m.now + off, IDS[n % IDS.len()])
}

/// A lock, a token account of its NFT and who signs. Mostly the holder of one that `want`s.
fn nft(
    m: &Model,
    likely: bool,
    bytes: &mut Bytes,
    want: impl Fn(&Model, usize) -> bool,
) -> (usize, usize, usize) {
    let first = bytes.below(LOCKS);
    let mut open = (0..LOCKS)
        .map(|i| (first + i) % LOCKS)
        .filter(|&n| m.locks[n].is_some());
    let n = match likely {
        true => {
            let any = open.clone().next();
            open.find(|&n| want(m, n)).or(any).unwrap_or(first)
        }
        false => first,
    };
    let holder = m.slots[n].holder().filter(|_| likely);
    let (mut by, mut slot) = holder.unwrap_or((bytes.below(USERS), bytes.below(SLOTS)));
    match bytes.below(16) {
        0 => by = bytes.below(USERS),
        1 => slot = bytes.below(SLOTS),
        // Someone with an account of theirs for it that is empty.
        2 => (by, slot) = (by, by),
        _ => {}
    }
    (n, slot, by)
}

fn stake(m: &Model, kind: usize, u: usize, likely: bool, bytes: &mut Bytes) -> Op {
    let a = bytes.below(AGENTS);
    let want = |&(u, a): &(usize, usize)| {
        let held = m.stakes[u][a].unwrap_or_default();
        match kind {
            16..=18 => m.ram[u] > 0,
            19 | 20 => held.staked > 0,
            _ => held.pending > 0,
        }
    };
    let (u, a) = (0..USERS)
        .flat_map(|i| [((u + i) % USERS, a), ((u + i) % USERS, 1 - a)])
        .find(|place| likely && want(place))
        .unwrap_or((u, a));
    match kind {
        16..=18 => Op::Stake {
            u,
            a,
            amount: bytes.amount(m.ram[u]),
        },
        19 | 20 => Op::Unstake {
            u,
            a,
            amount: bytes.amount(m.stakes[u][a].map_or(0, |held| held.staked)),
        },
        _ => Op::Withdraw { u, a },
    }
}

/// What holders, buyers and marketplaces do with an NFT.
fn with_nft(m: &Model, u: usize, likely: bool, bytes: &mut Bytes) -> Op {
    let (n, slot, by) = nft(m, likely, bytes, |_, _| true);
    let (to, other) = (bytes.below(USERS), bytes.below(SLOTS));
    // Of the accounts that aren't the holder's, one that exists.
    let stale = (0..SLOTS)
        .map(|i| (other + i) % SLOTS)
        .find(|&s| likely && s != slot && m.slots[n].0[s].is_some())
        .unwrap_or(other);
    let owner_of = |s: usize| m.slots[n].0[s].map_or(by, |slot| slot.closer.unwrap_or(slot.owner));
    match bytes.below(16) {
        0..=2 => Op::OpenSlot {
            u,
            n,
            slot: other,
            owner: to,
        },
        3..=6 => {
            // By the delegate, if there is one who could.
            let delegate = m.slots[n].0[slot].and_then(|slot| slot.delegate);
            let by = match delegate {
                Some((delegate, _)) if bytes.below(2) == 0 => delegate,
                _ => by,
            };
            if likely && m.slots[n].0[stale].is_none() {
                let (slot, owner) = (stale, to);
                return Op::OpenSlot { u, n, slot, owner };
            }
            Op::SendNft {
                by,
                n,
                from: slot,
                to: stale,
            }
        }
        7 | 8 => Op::Approve {
            by: owner_of(slot),
            n,
            slot: if bytes.below(3) == 0 { stale } else { slot },
            to,
            most: bytes.below(3) as u64,
        },
        9 | 10 => Op::Revoke { by, n, slot },
        11 | 12 => Op::CloseSlot {
            by: owner_of(stale),
            n,
            slot: stale,
        },
        13 => {
            let (slot, by) = match m.slots[n].0[LOOSE] {
                Some(loose) if likely => (LOOSE, loose.owner),
                _ => (slot, by),
            };
            Op::HandOver { by, n, slot, to }
        }
        14 => Op::SetCloser {
            by: owner_of(slot),
            n,
            slot,
            to: (bytes.below(2) == 0).then_some(to),
        },
        // Rarely, since that is the end of the lock.
        _ if bytes.below(4) == 0 => Op::BurnNft { by, n, slot },
        _ => Op::Revoke { by: to, n, slot },
    }
}

fn settings(m: &Model, u: usize, bytes: &mut Bytes) -> Op {
    let by = if bytes.below(8) == 0 { u } else { m.authority };
    let secs = |bytes: &mut Bytes, at: i64| at - 1 + bytes.below(3) as i64;
    match bytes.below(17) {
        16 => Op::Initialize {
            by: bytes.below(USERS + 1),
        },
        0..=6 => {
            let step = m.target / 10;
            let target = match bytes.below(8) {
                0 => m.target - step,
                1 | 2 => m.target + step,
                3 => m.target + step + 1,
                4 => m.target - step - 1,
                5 => bytes.word(),
                _ => m.target - step + bytes.word() % (2 * step + 1),
            };
            Op::SetTarget { by, target }
        }
        7 => Op::SetRamUri {
            by,
            ours: bytes.below(8) > 0,
            len: match bytes.below(4) {
                0 => MAX_RAM_URI_LEN + 1,
                1 => MAX_RAM_URI_LEN,
                _ => bytes.below(MAX_RAM_URI_LEN),
            },
        },
        8..=10 => Op::SetPaused {
            by,
            paused: bytes.below(3) == 0,
        },
        11 => Op::SetCooldown {
            by,
            secs: secs(bytes, MIN_COOLDOWN_SECS),
        },
        12 => Op::SetCooldown {
            by,
            secs: secs(bytes, MAX_COOLDOWN_SECS),
        },
        13 => Op::SetCooldown {
            by,
            secs: bytes.word() as i64,
        },
        14 => Op::Propose {
            by,
            to: bytes.below(USERS + 1),
        },
        _ => Op::Accept {
            by: match m.pending_authority {
                Some(by) if bytes.below(4) > 0 => by,
                _ => bytes.below(USERS + 1),
            },
        },
    }
}
