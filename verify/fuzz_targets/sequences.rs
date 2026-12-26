//! A setup byte, then transactions against the built program. See `world`.
#![no_main]

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    staking_fuzz::shared::world::World::run(data);
});
