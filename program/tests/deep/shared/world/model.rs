//! What the program should do, in plain Rust. `None` is an account that doesn't exist.

use staking::{
    MAX_COOLDOWN_SECS, MAX_RAM_URI_LEN, MIN_COOLDOWN_SECS, MIN_STAKE, MIN_TARGET,
    TARGET_INTERVAL_SECS,
};

use std::collections::BTreeSet;

use super::{
    super::price_rules::price,
    nfts::{Slots, NOT_YOURS, NO_FUNDS},
    op::{link, Place},
    *,
};
use StakingError as E;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stake {
    pub staked: u64,
    pub pending: u64,
    pub unlock_at: i64,
}

/// What came to a position from others.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Came {
    pub amount: u64,
    pub earlier: u64,
    pub counts_from: i64,
}

#[derive(Clone, Copy, Debug)]
pub struct Locked {
    pub locked: u64,
    pub minted: u64,
    pub pending: u64,
    pub unlock_at: i64,
    /// What the mint paid, and how much of it came back so far.
    pub paid: u64,
    pub returned: u64,
}

#[derive(Clone, Debug)]
pub struct Model {
    pub now: i64,
    pub target: u64,
    pub target_set_at: i64,
    pub cooldown: i64,
    pub paused: bool,
    pub authority: usize,
    pub pending_authority: Option<usize>,
    pub ram_uri: String,
    /// All the TINY and RAM there is.
    pub tiny_supply: u64,
    pub ram_supply: u64,
    pub total_staked: u64,
    pub tiny: [u64; USERS],
    pub ram: [u64; USERS],
    pub stakes: [[Option<Stake>; AGENTS]; USERS],
    pub came: [[Option<Came>; AGENTS]; USERS],
    pub locks: [Option<Locked>; LOCKS],
    /// The id of each lock, or of the last one there, or of one that could be next.
    pub ids: [u64; LOCKS],
    /// All that ever opened a lock, with their minters.
    pub used: BTreeSet<(usize, u64)>,
    /// How many locks there ever were, all of them members of the collection.
    pub opened: u64,
    pub slots: [Slots; LOCKS],
    /// Places with nothing but SOL that somebody sent there.
    pub junk: Vec<Place>,
    pub donated_tiny: u64,
    pub donated_ram: u64,
    pub burned_directly: u64,
}

fn no<T>(e: StakingError) -> Result<T, u32> {
    Err(code(e))
}

impl Model {
    fn is_ready(&self, pending: u64, unlock_at: i64) -> bool {
        pending > 0 && self.now >= unlock_at
    }

    /// The error for a place without an account.
    fn missing(&self, place: Place) -> u32 {
        if self.junk.contains(&place) {
            WRONG_OWNER
        } else {
            NOT_INITIALIZED
        }
    }

    fn created(&mut self, place: Place) {
        self.junk.retain(|&p| p != place);
    }

    pub fn exists(&self, place: Place) -> bool {
        match place {
            Place::Position(u, a) => self.stakes[u][a].is_some(),
            Place::Arrival(u, a) => self.came[u][a].is_some(),
            Place::Lock(n) | Place::Nft(n) => self.locks[n].is_some(),
            Place::Slot(n, s) => self.slots[n].0[s].is_some(),
        }
    }

    /// What `burn_ram` and `unlock` ask for: `by` has the NFT in `slot`, for sure.
    fn held_lock(&self, n: usize, slot: usize, by: usize) -> Result<Locked, u32> {
        let lock = self.locks[n].ok_or_else(|| self.missing(Place::Lock(n)))?;
        let slot = self.slots[n].0[slot].ok_or_else(|| self.missing(Place::Slot(n, slot)))?;
        if slot.owner != by {
            return Err(TOKEN_OWNER);
        }
        if slot.amount != 1 {
            return no(E::NotHolder);
        }
        if slot.delegate.is_some() {
            return no(E::Listed);
        }
        Ok(lock)
    }

    /// What `op` does, or the error it gives. Checks come in the program's order.
    pub fn apply(&mut self, op: Op) -> Result<(), u32> {
        match op {
            Op::Mint {
                u,
                k,
                id,
                ram,
                max_tiny,
            } => {
                let n = u * IDS.len() + k;
                if id != self.ids[n] {
                    // Another lock, at addresses where nothing is.
                    assert!(self.locks[n].is_none());
                    self.ids[n] = id;
                    self.slots[n] = Slots::default();
                    self.junk.retain(|place| !place.is_of(n));
                }
                // The associated token program refuses an account that is there.
                if self.locks[n].is_some() || self.slots[n].0[u].is_some() {
                    return Err(ANY);
                }
                if self.paused {
                    return no(E::Paused);
                }
                let time = i128::from(id >> 32);
                let window = i128::from(staking::LOCK_ID_WINDOW_SECS);
                if (time - window..=time + window).all(|at| at != i128::from(self.now)) {
                    return no(E::BadLockId);
                }
                if ram == 0 {
                    return no(E::ZeroAmount);
                }
                let after = u128::from(self.ram_supply) + u128::from(ram);
                if 2 * after > 3 * u128::from(self.target) {
                    return no(E::PastCurve);
                }
                let Some(tiny) = price(self.ram_supply, ram, self.target) else {
                    return no(E::Overflow);
                };
                if tiny > max_tiny {
                    return no(E::PriceMoved);
                }
                self.tiny[u] = self.tiny[u].checked_sub(tiny).ok_or(NO_FUNDS)?;
                self.ram[u] += ram;
                self.ram_supply += ram;
                self.locks[n] = Some(Locked {
                    locked: tiny,
                    minted: ram,
                    pending: 0,
                    unlock_at: 0,
                    paid: tiny,
                    returned: 0,
                });
                // No id ever opens two locks.
                assert!(self.used.insert((u, id)), "{id} was used before");
                self.opened += 1;
                self.slots[n].open(u, u);
                self.slots[n].0[u].as_mut().unwrap().amount = 1;
                for place in [Place::Lock(n), Place::Nft(n), Place::Slot(n, u)] {
                    self.created(place);
                }
            }
            Op::Burn {
                by,
                n,
                slot,
                ram,
                min_tiny,
            } => {
                let mut lock = self.held_lock(n, slot, by)?;
                if ram == 0 {
                    return no(E::ZeroAmount);
                }
                if self.is_ready(lock.pending, lock.unlock_at) {
                    return no(E::ClaimFirst);
                }
                if ram > lock.minted {
                    return no(E::MoreThanMinted);
                }
                let tiny = lock.share(ram);
                if tiny < min_tiny {
                    return no(E::FreesLess);
                }
                self.take_ram(by, ram)?;
                self.ram_supply -= ram;
                lock.minted -= ram;
                lock.locked -= tiny;
                lock.pending += tiny;
                lock.unlock_at = self.now + self.cooldown;
                self.locks[n] = Some(lock);
            }
            Op::Unlock { by, n, slot } => {
                let mut lock = self.held_lock(n, slot, by)?;
                if lock.pending == 0 {
                    return no(E::ZeroAmount);
                }
                if self.now < lock.unlock_at {
                    return no(E::CoolingDown);
                }
                self.tiny[by] += lock.pending;
                lock.returned += std::mem::take(&mut lock.pending);
                self.locks[n] = Some(lock);
                if lock.minted == 0 {
                    // Rule 9: a lock that is empty gave back all it took.
                    assert_eq!((lock.locked, lock.returned), (0, lock.paid));
                    let closer = self.slots[n].0[slot].unwrap().closer;
                    if closer.is_some_and(|closer| closer != by) {
                        return Err(NOT_YOURS);
                    }
                    self.locks[n] = None;
                    self.slots[n].0[slot] = None;
                }
            }
            Op::Stake { u, a, amount } => {
                if self.paused {
                    return no(E::Paused);
                }
                if amount == 0 {
                    return no(E::ZeroAmount);
                }
                let mut held = self.stakes[u][a].unwrap_or_default();
                let Some(staked) = held.staked.checked_add(amount) else {
                    return no(E::Overflow);
                };
                if staked < MIN_STAKE {
                    return no(E::StakeTooSmall);
                }
                let Some(total) = self.total_staked.checked_add(amount) else {
                    return no(E::Overflow);
                };
                self.take_ram(u, amount)?;
                self.total_staked = total;
                held.staked = staked;
                self.stakes[u][a] = Some(held);
                self.created(Place::Position(u, a));
            }
            Op::Unstake { u, a, amount } => {
                let mut held =
                    self.stakes[u][a].ok_or_else(|| self.missing(Place::Position(u, a)))?;
                if amount == 0 {
                    return no(E::ZeroAmount);
                }
                if self.is_ready(held.pending, held.unlock_at) {
                    return no(E::ClaimFirst);
                }
                if amount > held.staked {
                    return no(E::InsufficientStake);
                }
                held.staked -= amount;
                if held.staked > 0 && held.staked < MIN_STAKE {
                    return no(E::StakeTooSmall);
                }
                held.pending += amount;
                held.unlock_at = self.now + self.cooldown;
                self.total_staked -= amount;
                self.stakes[u][a] = Some(held);
            }
            Op::Move {
                u,
                a,
                b,
                amount,
                told,
            } => {
                let mut from =
                    self.stakes[u][a].ok_or_else(|| self.missing(Place::Position(u, a)))?;
                let mut left = self.came[u][a];
                if told && left.is_none() {
                    return Err(self.missing(Place::Arrival(u, a)));
                }
                if a == b {
                    return Err(DUPLICATE);
                }
                if self.paused {
                    return no(E::Paused);
                }
                if amount == 0 {
                    return no(E::ZeroAmount);
                }
                if amount > from.staked {
                    return no(E::InsufficientStake);
                }
                from.staked -= amount;
                let mut to = self.stakes[u][b].unwrap_or_default();
                to.staked += amount;
                if (1..MIN_STAKE).contains(&from.staked) || to.staked < MIN_STAKE {
                    return no(E::StakeTooSmall);
                }
                // The first midnight that isn't within the hour.
                let mut midnight = 0;
                while midnight <= self.now + 60 * 60 {
                    midnight += ((self.now - midnight) / DAY).max(1) * DAY;
                }
                let came = self.came[u][b].get_or_insert_default();
                *came = match (midnight - came.counts_from) / DAY {
                    0 => Came {
                        amount: came.amount + amount,
                        ..*came
                    },
                    days => Came {
                        amount,
                        earlier: if days == 1 { came.amount } else { 0 },
                        counts_from: midnight,
                    },
                };
                if let Some(left) = left.as_mut().filter(|_| told) {
                    let both = (left.amount + left.earlier).saturating_sub(amount);
                    left.earlier = left.earlier.min(both);
                    left.amount = both - left.earlier;
                }
                if from.staked == 0 && told {
                    left = None;
                }
                self.came[u][a] = left;
                self.stakes[u][b] = Some(to);
                self.stakes[u][a] = (from.staked + from.pending > 0).then_some(from);
                self.created(Place::Position(u, b));
                self.created(Place::Arrival(u, b));
            }
            Op::Withdraw { u, a } => {
                let mut held =
                    self.stakes[u][a].ok_or_else(|| self.missing(Place::Position(u, a)))?;
                if held.pending == 0 {
                    return no(E::ZeroAmount);
                }
                if self.now < held.unlock_at {
                    return no(E::CoolingDown);
                }
                self.ram[u] += std::mem::take(&mut held.pending);
                self.stakes[u][a] = (held.staked > 0).then_some(held);
            }
            Op::SendRam { u, to, amount } => {
                self.take_ram(u, amount)?;
                self.ram[to] += amount;
            }
            Op::BurnDirectly { u, amount } => {
                self.take_ram(u, amount)?;
                self.ram_supply -= amount;
                self.burned_directly += amount;
            }
            Op::DonateRam { u, amount } => {
                self.take_ram(u, amount)?;
                self.donated_ram += amount;
            }
            Op::DonateTiny { u, amount } => {
                self.tiny[u] = self.tiny[u].checked_sub(amount).ok_or(NO_FUNDS)?;
                self.donated_tiny += amount;
            }
            Op::BurnTiny { u, amount } => {
                self.tiny[u] = self.tiny[u].checked_sub(amount).ok_or(NO_FUNDS)?;
                self.tiny_supply -= amount;
            }
            Op::SendSol { place, .. } => {
                if !self.exists(place) && !self.junk.contains(&place) {
                    self.junk.push(place);
                }
            }
            Op::OpenSlot { n, slot, owner, .. } => {
                let there = self.slots[n].0[slot].is_some();
                if slot == LOOSE {
                    if there || self.locks[n].is_none() {
                        return Err(ANY);
                    }
                    self.slots[n].open(slot, owner);
                } else if !there {
                    if self.locks[n].is_none() {
                        return Err(ANY);
                    }
                    self.slots[n].open(slot, slot);
                    self.created(Place::Slot(n, slot));
                }
            }
            Op::SendNft { by, n, from, to } => {
                self.locks[n].ok_or(ANY)?;
                self.slots[n].send(from, to, by)?;
            }
            Op::BurnNft { by, n, slot } => {
                self.locks[n].ok_or(ANY)?;
                self.slots[n].burn(slot, by)?;
            }
            Op::Approve {
                by,
                n,
                slot,
                to,
                most,
            } => self.slots[n].approve(slot, by, to, most)?,
            Op::Revoke { by, n, slot } => self.slots[n].revoke(slot, by)?,
            Op::CloseSlot { by, n, slot } => self.slots[n].close(slot, by)?,
            Op::HandOver { by, n, slot, to } => self.slots[n].hand_over(slot, by, to)?,
            Op::SetCloser { by, n, slot, to } => self.slots[n].set_closer(slot, by, to)?,
            Op::SetTarget { by, target } => {
                self.only_the_authority(by)?;
                if target < MIN_TARGET {
                    return no(E::TargetTooLow);
                }
                if u128::from(target.abs_diff(self.target)) * 10 > u128::from(self.target) {
                    return no(E::TargetStep);
                }
                if self.now - self.target_set_at < TARGET_INTERVAL_SECS {
                    return no(E::TargetTooSoon);
                }
                if target > self.target {
                    if self.paused {
                        return no(E::Paused);
                    }
                    if price(0, target, target).is_none_or(|tiny| tiny > self.tiny_supply / 2) {
                        return no(E::TargetTooHigh);
                    }
                }
                self.target = target;
                self.target_set_at = self.now;
            }
            Op::SetPaused { by, paused } => {
                self.only_the_authority(by)?;
                if self.paused && !paused {
                    self.target_set_at = self.now;
                }
                self.paused = paused;
            }
            Op::SetCooldown { by, secs } => {
                self.only_the_authority(by)?;
                if !(MIN_COOLDOWN_SECS..=MAX_COOLDOWN_SECS).contains(&secs) {
                    return no(E::BadCooldown);
                }
                self.cooldown = secs;
            }
            Op::SetRamUri { by, ours, len } => {
                self.only_the_authority(by)?;
                if !ours {
                    return no(E::BadUriStart);
                }
                let uri = link(ours, len);
                if uri.len() > MAX_RAM_URI_LEN {
                    return no(E::UriTooLong);
                }
                self.ram_uri = uri;
            }
            Op::Propose { by, to } => {
                self.only_the_authority(by)?;
                self.pending_authority = Some(to);
            }
            Op::Initialize { .. } => return Err(ANY),
            Op::Accept { by } => {
                if self.pending_authority != Some(by) {
                    return no(E::NotPendingAuthority);
                }
                self.authority = by;
                self.pending_authority = None;
            }
        }
        Ok(())
    }

    fn take_ram(&mut self, u: usize, amount: u64) -> Result<(), u32> {
        self.ram[u] = self.ram[u].checked_sub(amount).ok_or(NO_FUNDS)?;
        Ok(())
    }

    fn only_the_authority(&self, by: usize) -> Result<(), u32> {
        if by == self.authority {
            Ok(())
        } else {
            Err(HAS_ONE)
        }
    }
}

impl Locked {
    /// What burning `ram` of what it owes frees.
    pub fn share(&self, ram: u64) -> u64 {
        (u128::from(self.locked) * u128::from(ram) / u128::from(self.minted)) as u64
    }
}
