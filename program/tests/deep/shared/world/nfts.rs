//! The token accounts that a lock's NFT can be in, as Token-2022 treats them. The staking
//! program has no say in any of this, and must cope with all of it.

use super::*;

/// Stands for any error, where which one doesn't matter: only token programs are called.
pub const ANY: u32 = u32::MAX - 1;
/// The token program's "insufficient funds".
pub const NO_FUNDS: u32 = 1;
/// The token program's "owner does not match".
pub const NOT_YOURS: u32 = 4;
/// The token program's "non-native account can only be closed if its balance is zero".
const NOT_EMPTY: u32 = 11;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slot {
    pub owner: usize,
    pub amount: u64,
    /// Who may move how many.
    pub delegate: Option<(usize, u64)>,
    /// Who may close it instead of the owner.
    pub closer: Option<usize>,
}

/// All token accounts of one NFT, by slot.
#[derive(Clone, Copy, Debug, Default)]
pub struct Slots(pub [Option<Slot>; SLOTS]);

impl Slots {
    pub fn supply(&self) -> u64 {
        self.0.iter().flatten().map(|slot| slot.amount).sum()
    }

    /// Who has the NFT and in which slot, unless it is destroyed.
    pub fn holder(&self) -> Option<(usize, usize)> {
        let slot = (0..SLOTS).find(|&s| self.0[s].is_some_and(|slot| slot.amount == 1))?;
        Some((self.0[slot]?.owner, slot))
    }

    pub fn open(&mut self, slot: usize, owner: usize) {
        self.0[slot] = Some(Slot {
            owner,
            amount: 0,
            delegate: None,
            closer: None,
        });
    }

    fn get(&mut self, slot: usize) -> Result<&mut Slot, u32> {
        self.0[slot].as_mut().ok_or(ANY)
    }

    /// Takes the NFT out of a slot, by its owner or a delegate. `spend` is false when it goes
    /// back into the same one.
    fn take(&mut self, slot: usize, by: usize, spend: bool) -> Result<(), u32> {
        let from = self.get(slot)?;
        if from.amount == 0 {
            return Err(NO_FUNDS);
        }
        match from.delegate {
            // Also when the owner is their own delegate.
            Some((delegate, most)) if delegate == by => {
                if most == 0 {
                    return Err(NO_FUNDS);
                }
                if spend {
                    from.delegate = (most > 1).then_some((delegate, most - 1));
                }
            }
            _ if from.owner != by => return Err(NOT_YOURS),
            _ => {}
        }
        from.amount = 0;
        Ok(())
    }

    pub fn send(&mut self, from: usize, to: usize, by: usize) -> Result<(), u32> {
        self.get(to)?;
        self.take(from, by, from != to)?;
        self.get(to)?.amount = 1;
        Ok(())
    }

    pub fn burn(&mut self, slot: usize, by: usize) -> Result<(), u32> {
        self.take(slot, by, true)
    }

    pub fn approve(&mut self, slot: usize, by: usize, to: usize, most: u64) -> Result<(), u32> {
        let from = self.get(slot)?;
        if from.owner != by {
            return Err(NOT_YOURS);
        }
        from.delegate = Some((to, most));
        Ok(())
    }

    pub fn revoke(&mut self, slot: usize, by: usize) -> Result<(), u32> {
        let from = self.get(slot)?;
        if from.owner != by && from.delegate.is_none_or(|(delegate, _)| delegate != by) {
            return Err(NOT_YOURS);
        }
        from.delegate = None;
        Ok(())
    }

    pub fn close(&mut self, slot: usize, by: usize) -> Result<(), u32> {
        let from = self.get(slot)?;
        if from.amount > 0 {
            return Err(NOT_EMPTY);
        }
        if from.closer.unwrap_or(from.owner) != by {
            return Err(NOT_YOURS);
        }
        self.0[slot] = None;
        Ok(())
    }

    pub fn hand_over(&mut self, slot: usize, by: usize, to: usize) -> Result<(), u32> {
        let from = self.get(slot)?;
        if slot != LOOSE {
            return Err(ANY);
        }
        if from.owner != by {
            return Err(NOT_YOURS);
        }
        // Who may close it stays.
        (from.owner, from.delegate) = (to, None);
        Ok(())
    }

    pub fn set_closer(&mut self, slot: usize, by: usize, to: Option<usize>) -> Result<(), u32> {
        let from = self.get(slot)?;
        if from.closer.unwrap_or(from.owner) != by {
            return Err(NOT_YOURS);
        }
        from.closer = to;
        Ok(())
    }
}
