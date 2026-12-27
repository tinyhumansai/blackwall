//! Whether the tools calculate right. prove.py runs these first, and nothing else if one of them
//! isn't as expected.
//!
//! CBMC 6.11 writes signed additions and subtractions wrongly for SMT solvers, and prove.py
//! corrects that. Each operation is compared with the same one on wider numbers that can't
//! overflow, which is written another way.

macro_rules! same_as_wider {
    ($name:ident, $small:ty, $wide:ty) => {
        #[kani::proof]
        fn $name() {
            let (a, b): ($small, $small) = (kani::any(), kani::any());
            let (x, y) = (a as $wide, b as $wide);
            let fits = |z: $wide| (z as $small as $wide == z).then_some(z as $small);
            assert!(a.checked_add(b) == fits(x.wrapping_add(y)));
            assert!(a.checked_sub(b) == fits(x.wrapping_sub(y)));
            assert!(a.overflowing_add(b).0 as $wide == x.wrapping_add(y) as $small as $wide);
            assert!(a.overflowing_sub(b).0 as $wide == x.wrapping_sub(y) as $small as $wide);
            assert!((a < b) == (x < y) && (a == b) == (x == y));
            // The plain operators, whose checks are other ones.
            if let Some(sum) = fits(x.wrapping_add(y)) {
                assert!(a + b == sum);
                kani::cover!(sum == <$small>::MAX, "largest sum");
            }
            if let Some(difference) = fits(x.wrapping_sub(y)) {
                assert!(a - b == difference);
                kani::cover!(difference == <$small>::MIN, "smallest difference");
            }
        }
    };
}
same_as_wider!(i64_is_right, i64, i128);
same_as_wider!(u64_is_right, u64, u128);
same_as_wider!(isize_is_right, isize, i128);

/// 128 bits have no wider number: these are the ways in which the rules use them.
#[kani::proof]
fn i128_is_right() {
    let (a, b): (u64, i64) = (kani::any(), kani::any());
    let (x, y) = (i128::from(a), i128::from(b));
    let difference = x - y;
    assert!(difference == x.wrapping_sub(y) && difference + y == x);
    assert!((x + y) == x.wrapping_add(y) && (x + y) - x == y);
    assert!((difference < 0) == (x < y));
    kani::cover!(difference < 0, "below 0");
}

/// 8 bits, so that products are quick.
#[kani::proof]
fn products_are_right() {
    let (a, b): (i8, i8) = (kani::any(), kani::any());
    let wide = (a as i32).wrapping_mul(b as i32);
    assert!(a.checked_mul(b).map(i32::from) == (wide as i8 as i32 == wide).then_some(wide));
    let (a, b) = (a as u8, b as u8);
    let wide = (a as u32).wrapping_mul(b as u32);
    assert!(a.checked_mul(b).map(u32::from) == (wide as u8 as u32 == wide).then_some(wide));
    assert!(b == 0 || a / b * b + a % b == a);
    kani::cover!(b > 1 && a % b == 1, "a rest");
}

/// Wrong claims, each of which must fail.
#[kani::proof]
fn wrong_signed_sum() {
    let (a, b): (i32, i32) = (kani::any(), kani::any());
    kani::assume(a > -1000 && a < 1000 && b > -1000 && b < 1000);
    assert!(a + b != 17);
}
#[kani::proof]
fn wrong_signed_overflow() {
    let (a, b): (i64, i64) = (kani::any(), kani::any());
    kani::assume(a > 0 && b > 0);
    let _ = std::hint::black_box(a + b);
}
#[kani::proof]
fn wrong_unsigned_overflow() {
    let (a, b): (u64, u64) = (kani::any(), kani::any());
    let _ = std::hint::black_box(a - b);
}

/// Not arithmetic, but it too must be right before anything else is tried: a yes or no among the
/// arguments arrives as it was given.
#[kani::proof]
#[kani::unwind(34)]
fn a_flag_is_read_right() {
    let (name, flag): ([u8; 8], bool) = (kani::any(), kani::any());
    let data = crate::accounts::one_flag(&name, flag);
    assert!(data.len() == 9 && crate::accounts::bytes_at::<8>(data, 0) == name);
    let read = crate::stubs::read_bool(&mut &data[8..]);
    assert!(matches!(read, Ok(read) if read == flag));
    std::mem::forget(read);
    kani::cover!(flag, "yes");
    kani::cover!(!flag, "no");
}
