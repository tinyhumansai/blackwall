//! `Lock::free` of the program, proven by Verus for every lock and every burn. `check.py`
//! sees to it that the arithmetic is the program's own.

use vstd::arithmetic::div_mod::*;
use vstd::prelude::*;

verus! {

pub enum Refused {
    MoreThanMinted,
    FreesLess,
    Overflow,
}

pub struct Lock {
    pub locked: u64,
    pub minted: u64,
    pub pending: u64,
    pub unlock_at: i64,
}

/// What burning `ram` frees: a share of what is locked, rounded down.
pub open spec fn share(locked: nat, ram: nat, minted: nat) -> nat {
    locked * ram / minted
}

impl Lock {
    /// RULE 9 and the rest of a burn's arithmetic, for every input.
    pub fn free(&mut self, ram: u64, min_tiny: u64, unlock_at: i64) -> (result: Result<u64, Refused>)
        requires ram > 0,
        ensures
            match result {
                Ok(tiny) => {
                    &&& ram <= old(self).minted
                    &&& tiny == share(old(self).locked as nat, ram as nat, old(self).minted as nat)
                    &&& tiny >= min_tiny
                    &&& final(self).minted == old(self).minted - ram
                    // Not a unit is lost or made: it only moves to `pending`.
                    &&& final(self).locked == old(self).locked - tiny
                    &&& final(self).pending == old(self).pending + tiny
                    &&& final(self).unlock_at == unlock_at
                    // The last burn frees all that is left.
                    &&& ram == old(self).minted ==> final(self).locked == 0
                    // A lock with at least a million per unit keeps that, and pays it.
                    &&& old(self).locked >= 1_000_000 * old(self).minted ==> {
                        &&& final(self).locked >= 1_000_000 * final(self).minted
                        &&& tiny >= 1_000_000 * ram
                    }
                },
                Err(Refused::MoreThanMinted) => ram > old(self).minted,
                Err(Refused::FreesLess) => ram <= old(self).minted
                    && share(old(self).locked as nat, ram as nat, old(self).minted as nat) < min_tiny,
                // More TINY than there can be.
                Err(Refused::Overflow) => old(self).pending + old(self).locked > u64::MAX,
            },
    {
        if !(ram <= self.minted) {
            return Err(Refused::MoreThanMinted);
        }
        proof {
            let (l, r, m) = (self.locked as int, ram as int, self.minted as int);
            assert(0 <= l * r <= 0xffff_ffff_ffff_ffff * 0xffff_ffff_ffff_ffff) by (nonlinear_arith)
                requires 0 <= l <= 0xffff_ffff_ffff_ffff, 0 <= r <= 0xffff_ffff_ffff_ffff;
            assert(l * r <= l * m) by (nonlinear_arith) requires 0 <= r <= m, 0 <= l;
            lemma_fundamental_div_mod(l * r, m);
            lemma_mod_bound(l * r, m);
            let t = l * r / m;
            assert(t <= l) by (nonlinear_arith) requires m * t <= l * r, l * r <= l * m, m > 0;
            if r == m {
                lemma_div_multiples_vanish(l, m);
                assert(l * r == m * l) by (nonlinear_arith) requires r == m;
            }
            if l >= 1_000_000 * m {
                assert(t >= 1_000_000 * r) by (nonlinear_arith)
                    requires l * r < m * t + m, l >= 1_000_000 * m, m > 0, r > 0;
                assert(l - t >= 1_000_000 * (m - r)) by (nonlinear_arith)
                    requires m * t <= l * r, l >= 1_000_000 * m, 0 < r <= m;
            }
        }
        let share = self.locked as u128 * ram as u128 / self.minted as u128;
        let tiny = share as u64;
        if !(tiny >= min_tiny) {
            return Err(Refused::FreesLess);
        }
        self.minted -= ram;
        self.locked -= tiny;
        self.pending = match self.pending.checked_add(tiny) {
            Some(pending) => pending,
            None => return Err(Refused::Overflow),
        };
        self.unlock_at = unlock_at;
        Ok(tiny)
    }
}

/// RULE. Burning in two parts never frees more, at that point, than burning both at once.
pub proof fn parts_never_free_more(locked: nat, minted: nat, a: nat, b: nat)
    requires 0 < a, 0 < b, a + b <= minted,
    ensures ({
        let first = share(locked, a, minted);
        &&& first <= locked
        &&& first + share((locked - first) as nat, b, (minted - a) as nat)
            <= share(locked, a + b, minted)
    }),
{
    let (l, m, a, b) = (locked as int, minted as int, a as int, b as int);
    let t = l * a / m;
    let u = m - a;
    lemma_fundamental_div_mod(l * a, m);
    lemma_mod_bound(l * a, m);
    assert(t <= l) by (nonlinear_arith) requires m * t <= l * a, a <= m, m > 0, l >= 0;
    let s = (l - t) * b / u;
    lemma_fundamental_div_mod((l - t) * b, u);
    lemma_mod_bound((l - t) * b, u);
    // Both sides times `u`.
    let c = m - a - b;
    assert(t * m * c <= l * a * c) by (nonlinear_arith) requires m * t <= l * a, c >= 0;
    assert(s * u * m <= (l - t) * b * m) by (nonlinear_arith)
        requires u * s <= (l - t) * b, m > 0;
    assert((t + s) * m * u == t * m * c + t * m * b + s * u * m) by (nonlinear_arith)
        requires u == c + b;
    assert(t * m * b + (l - t) * b * m == l * b * m) by (nonlinear_arith);
    assert(l * a * c + l * b * m == l * (a + b) * u) by (nonlinear_arith)
        requires c == m - a - b, u == m - a;
    assert((t + s) * m <= l * (a + b)) by (nonlinear_arith)
        requires (t + s) * m * u <= l * (a + b) * u, u > 0;
    lemma_div_is_ordered((t + s) * m, l * (a + b), m);
    lemma_div_multiples_vanish(t + s, m);
    assert((t + s) * m == m * (t + s)) by (nonlinear_arith);
}

fn main() {}

} // verus!
