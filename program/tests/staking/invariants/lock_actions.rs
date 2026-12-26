//! Minting, burning, unlocking and selling locks. The methods named after an instruction return
//! whether it happened, and fail the test if the chain and the model disagree.

use super::expected::*;
use super::fair::integral_price;
use super::*;

impl World {
    /// The mint of the NFT of a lock, named by who minted it and which of theirs it is.
    pub(super) fn nft(&self, (u, l): (usize, usize)) -> Pubkey {
        nft_key(&self.users[u].pk(), IDS[l])
    }

    /// User `u` mints `ram` in their lock `l`.
    pub(super) fn mint(&mut self, u: usize, l: usize, ram: u64) -> bool {
        let config = self.env.config();
        let supply = self.env.ram_supply();
        let nft = self.nft((u, l));
        let leftover = !self.env.is_gone(&nft_account(&self.users[u].pk(), &nft));
        let user = &self.users[u];
        let before = self.env.balance(&user.tiny);
        let outcome = self.env.mint_ram(user, IDS[l], ram, FUNDS);
        if self.locks[u][l].is_some() {
            // The system program's "account already in use".
            return expect(outcome, Err(0));
        }
        if leftover {
            // They sold the last lock there. Their old account is in the way until it closes.
            self.env.close_nft_account(user, &nft);
            return expect(outcome, Err(NO_CODE));
        }
        let want = if config.paused {
            refuse(StakingError::Paused)
        } else if 2 * (supply + ram) > 3 * config.target {
            refuse(StakingError::PastCurve)
        } else {
            Ok(())
        };
        if !expect(outcome, want) {
            return false;
        }
        let paid = before - self.env.balance(&self.users[u].tiny);
        // Rule 6. The integer series is a few steps of 2^-56 off, at the steepest
        // rate, and rounds up to a whole unit.
        let fair = integral_price(supply, ram, config.target);
        let slack = 3.0 + config.target as f64 * 1e9 / 2f64.powi(56) + fair * 1e-12;
        assert!(
            (paid as f64 - fair).abs() <= slack,
            "{ram} on {supply} of {}: paid {paid}, fair {fair}",
            config.target
        );
        self.locks[u][l] = Some(Held {
            active: paid,
            minted: ram,
            ..Held::default()
        });
        self.holders[u][l] = u;
        self.tiny[u] -= paid;
        true
    }

    /// Whether `by` gets as far as the lock itself. Whoever isn't the holder is refused, for
    /// an empty account or for one that isn't there.
    fn can_open(&self, by: usize, (u, l): (usize, usize)) -> Result<(), u32> {
        let account = nft_account(&self.users[by].pk(), &self.nft((u, l)));
        if self.locks[u][l].is_none() || self.env.is_gone(&account) {
            Err(NOT_INITIALIZED)
        } else if self.holders[u][l] != by {
            refuse(StakingError::NotHolder)
        } else {
            Ok(())
        }
    }

    /// User `by` burns `ram` against a lock. `above` is how much more TINY to ask for than
    /// the burn frees.
    pub(super) fn burn(&mut self, by: usize, (u, l): (usize, usize), ram: u64, above: u64) -> bool {
        let (now, unlock_at) = (self.env.now(), self.unlock_at());
        let freed = self.locks[u][l].map_or(0, |lock| {
            (u128::from(lock.active) * u128::from(ram) / u128::from(lock.minted)) as u64
        });
        let want = self
            .can_open(by, (u, l))
            .and(can_release(self.locks[u][l], now))
            .and(if above > 0 {
                refuse(StakingError::FreesLess)
            } else {
                Ok(())
            });
        let nft = self.nft((u, l));
        let outcome = self
            .env
            .burn_against(&self.users[by], &nft, ram, freed + above);
        let done = expect(outcome, want);
        if let (true, Some(lock)) = (done, &mut self.locks[u][l]) {
            assert!(freed >= 1_000_000 * ram);
            lock.minted -= ram;
            lock.release(freed, unlock_at);
        }
        done
    }

    /// User `by` takes TINY out of a lock.
    pub(super) fn unlock(&mut self, by: usize, (u, l): (usize, usize)) -> bool {
        let want = self
            .can_open(by, (u, l))
            .and(can_claim(self.locks[u][l], self.env.now()));
        let nft = self.nft((u, l));
        let done = expect(self.env.unlock_with(&self.users[by], &nft), want);
        if done {
            self.tiny[by] += self.locks[u][l].map_or(0, |lock| lock.pending);
            self.locks[u][l] = claimed(self.locks[u][l]);
        }
        done
    }

    /// The holder of a lock sends its NFT to user `to`.
    pub(super) fn sell(&mut self, (u, l): (usize, usize), to: usize) -> bool {
        let from = self.holders[u][l];
        if self.locks[u][l].is_none() || from == to {
            return false;
        }
        let nft = self.nft((u, l));
        self.env.send_nft(&self.users[from], &self.users[to], &nft);
        self.holders[u][l] = to;
        true
    }
}
