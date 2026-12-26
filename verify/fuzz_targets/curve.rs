//! 32 bytes: a supply, two amounts and a target. Every rule of `price_rules`.
#![no_main]

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    staking_fuzz::shared::price_rules::check_bytes(data);
});
