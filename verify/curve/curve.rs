//! The arithmetic of the program's `curve.rs`, proven by Verus for every input at once.
//! `check.py` sees to it that `integral` and the sums in `cost` are the program's own.
//!
//! What is proven, with `F` for `integral` and all numbers unbounded unless they say
//! otherwise, is in the `ensures` of `integral` and `cost` and in the lemmas marked RULE.

use vstd::arithmetic::div_mod::*;
use vstd::arithmetic::mul::*;
use vstd::prelude::*;

verus! {

const BASE: u128 = 1_000_000;

/// 2^56, written out because Verus wants a value here.
const ONE: u128 = 72_057_594_037_927_936;

pub enum Refused {
    PastCurve,
    Overflow,
}

// ---------------------------------------------------------------------------
// The same formulas on whole numbers of any size.
// ---------------------------------------------------------------------------

pub open spec fn cube_of(x: nat) -> nat {
    (x * x / 0x100_0000_0000_0000 * x) / 0x100_0000_0000_0000
}

/// The k-th term, `(2 x^3)^k / k!`.
pub open spec fn term_at(x: nat, k: nat) -> nat
    decreases k,
{
    if k == 0 {
        0x100_0000_0000_0000
    } else {
        term_at(x, (k - 1) as nat) * (2 * cube_of(x)) / 0x100_0000_0000_0000 / k
    }
}

pub open spec fn added_at(x: nat, k: nat) -> nat {
    term_at(x, k) * x / 0x100_0000_0000_0000 / (3 * k + 1)
}

/// What the loop has summed up after k rounds.
pub open spec fn sum_at(x: nat, k: nat) -> nat
    decreases k,
{
    if k == 0 {
        x
    } else {
        sum_at(x, (k - 1) as nat) + added_at(x, k)
    }
}

/// `k` rounds are enough: later ones add nothing.
pub open spec fn done_at(x: nat, k: nat) -> bool {
    term_at(x, k) == 0
}

pub open spec fn is_integral(x: nat, sum: nat) -> bool {
    exists|k: nat| #[trigger] done_at(x, k) && sum == sum_at(x, k)
}

pub open spec fn up(s: nat, target: nat) -> nat {
    ((s * 0x100_0000_0000_0000 + target - 1) / target as int) as nat
}

pub open spec fn down(s: nat, target: nat) -> nat {
    s * 0x100_0000_0000_0000 / target
}

/// `tiny` is the price of the RAM from `from` to `to`, before asking whether it fits.
pub open spec fn is_cost(from: nat, to: nat, target: nat, tiny: nat) -> bool {
    exists|a: nat, b: nat|
        #![trigger is_integral(down(from, target), a), is_integral(up(to, target), b)]
        {
            &&& is_integral(down(from, target), a)
            &&& is_integral(up(to, target), b)
            &&& a <= b
            &&& tiny == ceil_one(1_000_000 * target * (b - a) as nat)
        }
}

pub open spec fn ceil_one(v: nat) -> nat {
    ((v + 0x100_0000_0000_0000 - 1) / 0x100_0000_0000_0000) as nat
}

// ---------------------------------------------------------------------------
// Lemmas
// ---------------------------------------------------------------------------

proof fn mul_mono(a: nat, b: nat, c: nat, d: nat)
    requires a <= b, c <= d,
    ensures a * c <= b * d,
{
    lemma_mul_inequality(a as int, b as int, c as int);
    lemma_mul_inequality(c as int, d as int, b as int);
    lemma_mul_is_commutative(b as int, c as int);
    lemma_mul_is_commutative(b as int, d as int);
}

proof fn div_mono(a: nat, b: nat, d: nat)
    requires a <= b, d > 0,
    ensures a / d <= b / d,
{
    lemma_div_is_ordered(a as int, b as int, d as int);
}

proof fn cube_mono(x: nat, y: nat)
    requires x <= y,
    ensures cube_of(x) <= cube_of(y),
{
    mul_mono(x, y, x, y);
    div_mono(x * x, y * y, 0x100_0000_0000_0000);
    mul_mono(x * x / 0x100_0000_0000_0000, y * y / 0x100_0000_0000_0000, x, y);
    div_mono(
        x * x / 0x100_0000_0000_0000 * x,
        y * y / 0x100_0000_0000_0000 * y,
        0x100_0000_0000_0000,
    );
}

proof fn term_mono(x: nat, y: nat, k: nat)
    requires x <= y,
    ensures term_at(x, k) <= term_at(y, k),
    decreases k,
{
    if k > 0 {
        let j = (k - 1) as nat;
        term_mono(x, y, j);
        cube_mono(x, y);
        let (p, q) = (term_at(x, j) * (2 * cube_of(x)), term_at(y, j) * (2 * cube_of(y)));
        mul_mono(term_at(x, j), term_at(y, j), 2 * cube_of(x), 2 * cube_of(y));
        div_mono(p, q, 0x100_0000_0000_0000);
        div_mono(p / 0x100_0000_0000_0000, q / 0x100_0000_0000_0000, k);
    }
}

/// The sum grows at least as fast as `x`, which is its first part.
proof fn sum_mono(x: nat, y: nat, k: nat)
    requires x <= y,
    ensures sum_at(y, k) - sum_at(x, k) >= y - x,
    decreases k,
{
    if k > 0 {
        sum_mono(x, y, (k - 1) as nat);
        term_mono(x, y, k);
        let (p, q) = (term_at(x, k) * x, term_at(y, k) * y);
        mul_mono(term_at(x, k), term_at(y, k), x, y);
        div_mono(p, q, 0x100_0000_0000_0000);
        div_mono(p / 0x100_0000_0000_0000, q / 0x100_0000_0000_0000, 3 * k + 1);
    }
}

proof fn stays_done(x: nat, k: nat, j: nat)
    requires done_at(x, k), k <= j,
    ensures done_at(x, j), sum_at(x, j) == sum_at(x, k),
    decreases j,
{
    if j > k {
        let i = (j - 1) as nat;
        stays_done(x, k, i);
        assert(term_at(x, i) == 0);
        assert(0 * (2 * cube_of(x)) == 0);
        lemma_div_basics(j as int);
        assert(term_at(x, j) == 0);
        assert(0 * x == 0);
        lemma_div_basics((3 * j + 1) as int);
        assert(added_at(x, j) == 0);
    }
}

/// RULE. `F` never decreases, and grows at least as fast as `x`.
pub proof fn integral_mono(x: nat, y: nat, fx: nat, fy: nat)
    requires x <= y, is_integral(x, fx), is_integral(y, fy),
    ensures fy - fx >= y - x,
{
    let i = choose|k: nat| #[trigger] done_at(x, k) && fx == sum_at(x, k);
    let j = choose|k: nat| #[trigger] done_at(y, k) && fy == sum_at(y, k);
    let k = if i > j { i } else { j };
    stays_done(x, i, k);
    stays_done(y, j, k);
    sum_mono(x, y, k);
}

/// There is only one price.
pub proof fn cost_is_unique(from: nat, to: nat, target: nat, p: nat, q: nat)
    requires is_cost(from, to, target, p), is_cost(from, to, target, q),
    ensures p == q,
{
    let (a, b) = choose|a: nat, b: nat|
        #![trigger is_integral(down(from, target), a), is_integral(up(to, target), b)]
        is_integral(down(from, target), a) && is_integral(up(to, target), b) && a <= b
        && p == ceil_one(1_000_000 * target * (b - a) as nat);
    let (c, d) = choose|a: nat, b: nat|
        #![trigger is_integral(down(from, target), a), is_integral(up(to, target), b)]
        is_integral(down(from, target), a) && is_integral(up(to, target), b) && a <= b
        && q == ceil_one(1_000_000 * target * (b - a) as nat);
    integral_mono(down(from, target), down(from, target), a, c);
    integral_mono(down(from, target), down(from, target), c, a);
    integral_mono(up(to, target), up(to, target), b, d);
    integral_mono(up(to, target), up(to, target), d, b);
}

proof fn down_up(s: nat, target: nat)
    requires target > 0,
    ensures down(s, target) <= up(s, target),
{
    lemma_div_is_ordered(
        (s * 0x100_0000_0000_0000) as int,
        s * 0x100_0000_0000_0000 + target - 1,
        target as int,
    );
}

/// `ceil(v / 2^56)` is the smallest whole number that is enough.
proof fn ceil_one_is(v: nat)
    ensures
        v <= ceil_one(v) * 0x100_0000_0000_0000,
        ceil_one(v) * 0x100_0000_0000_0000 < v + 0x100_0000_0000_0000,
{
}

/// RULE. Splitting a mint is never cheaper.
pub proof fn splitting_is_never_cheaper(
    from: nat, middle: nat, to: nat, target: nat, first: nat, second: nat, whole: nat,
)
    requires
        target > 0, from <= middle <= to,
        is_cost(from, middle, target, first),
        is_cost(middle, to, target, second),
        is_cost(from, to, target, whole),
    ensures first + second >= whole,
{
    let (a, b) = choose|a: nat, b: nat|
        #![trigger is_integral(down(from, target), a), is_integral(up(middle, target), b)]
        is_integral(down(from, target), a) && is_integral(up(middle, target), b) && a <= b
        && first == ceil_one(1_000_000 * target * (b - a) as nat);
    let (c, d) = choose|a: nat, b: nat|
        #![trigger is_integral(down(middle, target), a), is_integral(up(to, target), b)]
        is_integral(down(middle, target), a) && is_integral(up(to, target), b) && a <= b
        && second == ceil_one(1_000_000 * target * (b - a) as nat);
    let (e, f) = choose|a: nat, b: nat|
        #![trigger is_integral(down(from, target), a), is_integral(up(to, target), b)]
        is_integral(down(from, target), a) && is_integral(up(to, target), b) && a <= b
        && whole == ceil_one(1_000_000 * target * (b - a) as nat);
    integral_mono(down(from, target), down(from, target), a, e);
    integral_mono(down(from, target), down(from, target), e, a);
    integral_mono(up(to, target), up(to, target), d, f);
    integral_mono(up(to, target), up(to, target), f, d);
    down_up(middle, target);
    integral_mono(down(middle, target), up(middle, target), c, b);
    let k = 1_000_000 * target;
    let (v, w, z) = (k * (b - a) as nat, k * (d - c) as nat, k * (f - e) as nat);
    assert(v + w == k * ((b - a) + (d - c)) as nat) by {
        lemma_mul_is_distributive_add(k as int, b - a, d - c);
    }
    assert(z <= v + w) by {
        mul_mono(k, k, (f - e) as nat, ((b - a) + (d - c)) as nat);
    }
    ceil_one_is(v);
    ceil_one_is(w);
    ceil_one_is(z);
}

/// RULE. More RAM never costs less, and neither does the same end from lower down.
pub proof fn cost_is_monotonic(
    from: nat, to: nat, from2: nat, to2: nat, target: nat, inner: nat, outer: nat,
)
    requires
        target > 0, from2 <= from, to <= to2,
        is_cost(from, to, target, inner),
        is_cost(from2, to2, target, outer),
    ensures inner <= outer,
{
    let (a, b) = choose|a: nat, b: nat|
        #![trigger is_integral(down(from, target), a), is_integral(up(to, target), b)]
        is_integral(down(from, target), a) && is_integral(up(to, target), b) && a <= b
        && inner == ceil_one(1_000_000 * target * (b - a) as nat);
    let (c, d) = choose|a: nat, b: nat|
        #![trigger is_integral(down(from2, target), a), is_integral(up(to2, target), b)]
        is_integral(down(from2, target), a) && is_integral(up(to2, target), b) && a <= b
        && outer == ceil_one(1_000_000 * target * (b - a) as nat);
    div_mono(from2 * 0x100_0000_0000_0000, from * 0x100_0000_0000_0000, target);
    lemma_div_is_ordered(
        to * 0x100_0000_0000_0000 + target - 1,
        to2 * 0x100_0000_0000_0000 + target - 1,
        target as int,
    );
    integral_mono(down(from2, target), down(from, target), c, a);
    integral_mono(up(to, target), up(to2, target), b, d);
    mul_mono(1_000_000 * target, 1_000_000 * target, (b - a) as nat, (d - c) as nat);
    let (v, w) = (1_000_000 * target * (b - a) as nat, 1_000_000 * target * (d - c) as nat);
    div_mono(
        (v + 0x100_0000_0000_0000 - 1) as nat,
        (w + 0x100_0000_0000_0000 - 1) as nat,
        0x100_0000_0000_0000,
    );
}

/// RULE. Never less than 1,000,000 per unit.
pub proof fn never_below_the_base(from: nat, to: nat, target: nat, tiny: nat)
    requires target > 0, from <= to, is_cost(from, to, target, tiny),
    ensures tiny >= 1_000_000 * (to - from),
{
    let (a, b) = choose|a: nat, b: nat|
        #![trigger is_integral(down(from, target), a), is_integral(up(to, target), b)]
        is_integral(down(from, target), a) && is_integral(up(to, target), b) && a <= b
        && tiny == ceil_one(1_000_000 * target * (b - a) as nat);
    ends_are_far_enough(from, to, target);
    let (x, y) = (down(from, target), up(to, target));
    integral_mono(x, y, a, b);
    let one = 0x100_0000_0000_0000nat;
    let v = 1_000_000 * target * (b - a) as nat;
    assert(target * (b - a) >= target * (y - x)) by {
        mul_mono(target, target, (y - x) as nat, (b - a) as nat);
    }
    assert(v == 1_000_000 * (target * (b - a))) by {
        lemma_mul_is_associative(1_000_000, target as int, b - a);
    }
    ceil_one_is(v);
}

proof fn ends_are_far_enough(from: nat, to: nat, target: nat)
    requires target > 0, from <= to,
    ensures
        down(from, target) <= up(to, target),
        target * (up(to, target) - down(from, target)) >= (to - from) * 0x100_0000_0000_0000,
{
    let one = 0x100_0000_0000_0000nat;
    let (x, y) = (down(from, target), up(to, target));
    let top = to * one + target - 1;
    lemma_fundamental_div_mod((from * one) as int, target as int);
    lemma_fundamental_div_mod(top, target as int);
    lemma_mod_bound((from * one) as int, target as int);
    lemma_mod_bound(top, target as int);
    assert(target * x <= from * one);
    assert(target * y >= to * one);
    lemma_div_is_ordered((from * one) as int, top, target as int);
    lemma_mul_is_distributive_sub(target as int, y as int, x as int);
}

// ---------------------------------------------------------------------------
// The program's code
// ---------------------------------------------------------------------------

/// How large a term can be, in units of 2^56, for x up to 1.5: `6.75^k / k!`, rounded up.
spec fn most(k: nat) -> nat {
    if k == 0 { 1 } else if k == 1 { 7 } else if k == 2 { 24 } else if k == 3 { 54 }
    else if k == 4 { 92 } else if k == 5 { 125 } else { 141 }
}

proof fn next_term(term: nat, c: nat, k: nat)
    requires
        k >= 1,
        term <= most((k - 1) as nat) * 0x100_0000_0000_0000,
        4 * (2 * c) <= 27 * 0x100_0000_0000_0000,
    ensures
        term * (2 * c) < 0x400_0000_0000_0000_0000_0000_0000_0000,
        term * (2 * c) / 0x100_0000_0000_0000 / k <= most(k) * 0x100_0000_0000_0000,
        k >= 7 && term > 0 ==> term * (2 * c) / 0x100_0000_0000_0000 / k < term,
        k >= 14 ==> 2 * (term * (2 * c) / 0x100_0000_0000_0000 / k) <= term,
{
    let one = 0x100_0000_0000_0000nat;
    let m = most((k - 1) as nat);
    let p = term * (2 * c);
    assert(4 * p <= 27 * one * term) by (nonlinear_arith)
        requires p == term * (2 * c), 4 * (2 * c) <= 27 * one;
    assert(4 * p <= 27 * 0x100_0000_0000_0000 * term) by (nonlinear_arith)
        requires 4 * p <= 27 * one * term, one == 0x100_0000_0000_0000;
    let q = p / 0x100_0000_0000_0000;
    lemma_fundamental_div_mod(p as int, 0x100_0000_0000_0000);
    assert(4 * q <= 27 * term) by (nonlinear_arith)
        requires 0x100_0000_0000_0000 * q <= p, 4 * p <= 27 * 0x100_0000_0000_0000 * term;
    let r = q / k;
    lemma_fundamental_div_mod(q as int, k as int);
    assert(k * r <= q);
    assert(4 * (k * r) <= 27 * term);
    assert(4 * k * r <= 27 * term) by (nonlinear_arith)
        requires k * r <= q, 4 * q <= 27 * term;
    if k == 1 {} else if k == 2 {} else if k == 3 {} else if k == 4 {} else if k == 5 {} else if k == 6 {}
    if k >= 7 {
        assert(28 * r <= 4 * k * r) by (nonlinear_arith) requires k >= 7;
    }
    if k >= 14 {
        assert(56 * r <= 4 * k * r) by (nonlinear_arith) requires k >= 14;
    }
}

pub assume_specification[ u128::div_ceil ](a: u128, b: u128) -> (r: u128)
    requires b > 0,
    ensures r as int == (a as int + b as int - 1) / b as int,
;

/// No product overflows, it ends, and the result is the formula's.
fn integral(x: u128) -> (result: u128)
    requires 2 * x <= 3 * ONE,
    ensures
        is_integral(x as nat, result as nat),
        x <= result <= 900 * ONE,
{
    proof {
        assert(ONE == 1u128 << 56) by (compute);
        cube_fits(x as nat);
        assert(x * x <= 0xffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff);
        let sq = (x * x) as u128;
        assert(sq >> 56 == sq / 0x100_0000_0000_0000) by (bit_vector);
        let cu = ((sq >> 56) * x) as u128;
        assert(cu >> 56 == cu / 0x100_0000_0000_0000) by (bit_vector);
    }
    let cube = (((x * x) >> 56) * x) >> 56;
    let mut term = ONE;
    let mut sum = x;
    let mut n: u128 = 0;
    while term > 0
        invariant
            2 * x <= 3 * ONE,
            cube as nat == cube_of(x as nat),
            4 * (2 * cube) <= 27 * ONE,
            term as nat == term_at(x as nat, n as nat),
            sum as nat == sum_at(x as nat, n as nat),
            term <= most(n as nat) * ONE,
            x <= sum,
            n <= 13 ==> sum <= (2 + 54 * n) * ONE,
            n >= 13 ==> sum + term <= 860 * ONE && n + term <= 13 + 141 * ONE,
        decreases (if n < 7 { 7 - n } else { 0 }), term,
    {
        n += 1;
        let ghost before = term as nat;
        proof {
            next_term(before, cube as nat, n as nat);
            let p = (term * (2 * cube)) as u128;
            assert(p >> 56 == p / 0x100_0000_0000_0000) by (bit_vector);
        }
        term = ((term * (2 * cube)) >> 56) / n;
        proof {
            assert(term as nat == term_at(x as nat, n as nat));
            assert(term * x <= 141 * ONE * 2 * ONE) by (nonlinear_arith)
                requires term <= 141 * ONE, x <= 2 * ONE;
            let q = (term * x) as u128;
            assert(q >> 56 == q / 0x100_0000_0000_0000) by (bit_vector);
            // What is added is at most 54, and at most the term from n = 13 on.
            let added = (q as nat / 0x100_0000_0000_0000 / (3 * n + 1) as nat) as int;
            assert(2 * q <= 3 * 0x100_0000_0000_0000 * term) by (nonlinear_arith)
                requires q == term * x, 2 * x <= 3 * 0x100_0000_0000_0000;
            let w = q as int / 0x100_0000_0000_0000;
            assert(2 * w <= 3 * term);
            lemma_fundamental_div_mod(w, 3 * n + 1);
            assert(4 * added <= (3 * n + 1) * added) by (nonlinear_arith)
                requires n >= 1, added >= 0;
            assert(4 * added <= w);
            assert(added == added_at(x as nat, n as nat));
        }
        sum += ((term * x) >> 56) / (3 * n + 1);
    }
    proof {
        assert(done_at(x as nat, n as nat));
    }
    sum
}

proof fn cube_fits(x: nat)
    requires 2 * x <= 3 * 0x100_0000_0000_0000,
    ensures
        x * x < 0x1_0000_0000_0000_0000_0000_0000_0000_0000,
        x * x / 0x100_0000_0000_0000 * x < 0x1_0000_0000_0000_0000_0000_0000_0000_0000,
        4 * (2 * cube_of(x)) <= 27 * 0x100_0000_0000_0000,
{
    let one = 0x100_0000_0000_0000nat;
    assert(4 * (x * x) <= 9 * one * one) by (nonlinear_arith) requires 2 * x <= 3 * one;
    let s = x * x / one;
    assert(4 * s <= 9 * one);
    assert(8 * (s * x) <= 27 * one * one) by (nonlinear_arith)
        requires 4 * s <= 9 * one, 2 * x <= 3 * one;
}

/// The price if it is Ok, and Overflow only when it wouldn't fit.
pub fn cost(supply: u64, ram: u64, target: u64) -> (result: Result<u64, Refused>)
    requires target > 0,
    ensures
        match result {
            Ok(tiny) => 2 * (supply + ram) <= 3 * target
                && is_cost(supply as nat, (supply + ram) as nat, target as nat, tiny as nat),
            Err(Refused::PastCurve) => 2 * (supply + ram) > 3 * target,
            Err(Refused::Overflow) => 2 * (supply + ram) <= 3 * target
                && exists|tiny: nat| tiny > u64::MAX
                    && #[trigger] is_cost(supply as nat, (supply + ram) as nat, target as nat, tiny),
        },
{
    let (from, target) = (supply as u128, target as u128);
    let to = from + ram as u128;
    if !(2 * to <= 3 * target) {
        return Err(Refused::PastCurve);
    }
    proof {
        let (f, t, g) = (from as nat, to as nat, target as nat);
        ends_are_far_enough(f, t, g);
        // Neither end is past 1.5: 2 * to <= 3 * target, and 1.5 * ONE is whole.
        let top = t * ONE + g - 1;
        assert(2 * (t * ONE) <= 3 * ONE * g) by (nonlinear_arith) requires 2 * t <= 3 * g;
        let limit = 3 * 0x80_0000_0000_0000int;
        assert(top < (limit + 1) * g) by (nonlinear_arith)
            requires top == t * ONE + g - 1, 2 * (t * ONE) <= 3 * ONE * g, 2 * limit == 3 * ONE;
        lemma_fundamental_div_mod(top, g as int);
        lemma_mod_bound(top, g as int);
        assert(up(t, g) <= limit) by (nonlinear_arith)
            requires g * up(t, g) <= top, top < (limit + 1) * g, g > 0;
    }
    let b = integral((to * ONE).div_ceil(target));
    let a = integral(from * ONE / target);
    proof {
        integral_mono(down(from as nat, target as nat), up(to as nat, target as nat), a as nat, b as nat);
    }
    let area = b - a;
    let ghost v = (1_000_000 * target * area) as nat;
    proof {
        ceil_one_is(v);
        assert(is_cost(from as nat, to as nat, target as nat, ceil_one(v)));
        // What doesn't fit on the way doesn't fit in the end.
        assert(v == (BASE * target) * area);
        assert(v > u128::MAX ==> ceil_one(v) > u64::MAX);
        assert(is_cost(supply as nat, (supply + ram) as nat, target as nat, ceil_one(v)));
    }
    let product = match (BASE * target).checked_mul(area) {
        Some(product) => product,
        None => {
            assert(ceil_one(v) > u64::MAX);
            return Err(Refused::Overflow);
        },
    };
    let tiny = product.div_ceil(ONE);
    assert(tiny as nat == ceil_one(v));
    if tiny > 0xffff_ffff_ffff_ffff {
        return Err(Refused::Overflow);
    }
    Ok(tiny as u64)
}

/// RULE. For a target that the cap allows, a mint up to the target always has a price.
pub proof fn mints_up_to_the_target_fit(
    from: nat, to: nat, target: nat, tiny: nat, half: nat, supply_of_tiny: nat,
)
    requires
        target > 0, from <= to <= target,
        is_cost(0, target, target, half), half <= supply_of_tiny / 2,
        supply_of_tiny <= 0xffff_ffff_ffff_ffff,
        is_cost(from, to, target, tiny),
    ensures tiny <= 0x7fff_ffff_ffff_ffff,
{
    cost_is_monotonic(from, to, 0, target, target, tiny, half);
}

fn main() {}

} // verus!
