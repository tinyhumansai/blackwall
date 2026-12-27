use std::{fs, path::PathBuf};

use crate::shared::{
    harness::Rng,
    price_rules,
    world::{Seen, World},
};

fn random(rng: &mut Rng, len: usize) -> Vec<u8> {
    (0..len).map(|_| rng.below(256) as u8).collect()
}

#[test]
fn random_sequences() {
    let mut rng = Rng(1);
    let mut seen = Seen::new();
    for _ in 0..360 {
        for (what, n) in World::run(&random(&mut rng, 400)) {
            *seen.entry(what).or_default() += n;
        }
    }
    // Everything that opens, moves or closes a lock happened, and was tried in vain.
    for what in [
        "Mint ok",
        "Mint 6009",
        "Mint 6010",
        "Burn ok",
        "Burn 6011",
        "Burn 6016",
        "Burn 6018",
        "Burn 6019",
        "Burn 6020",
        "Unlock ok",
        "Unlock 6007",
        "SendNft ok",
        "HandOver ok",
        "Approve ok",
        "Unstake ok",
        "Withdraw ok",
        "Move ok",
        "Move 2040",
        "Move 6006",
        "Move 6017",
        "Move forged",
        "SetTarget ok",
        "Several ok",
        "Mint forged",
        "Burn forged",
        "Unlock forged",
        "Unstake forged",
        "Withdraw forged",
        "Stake forged",
        "Initialize ok",
        "Initialize again",
        "Initialize forged",
        "Initialize 6002",
        "Initialize 6003",
        "Initialize 6012",
        "Initialize 6013",
    ] {
        assert!(seen.contains_key(what), "no {what} in {seen:#?}");
    }
}

/// What a fuzzer once failed on, and with `FUZZ_INPUTS` also all that it kept in that folder.
#[test]
fn every_saved_input() {
    let saved = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/deep/inputs").into();
    let folders = [Some(saved), std::env::var_os("FUZZ_INPUTS")];
    for folder in folders.into_iter().flatten().map(PathBuf::from) {
        for (name, run) in [
            ("sequences", (|data| drop(World::run(data))) as fn(&[u8])),
            ("curve", price_rules::check_bytes),
        ] {
            // Git has no empty folders.
            for file in fs::read_dir(folder.join(name)).into_iter().flatten() {
                let path = file.unwrap().path();
                println!("{}", path.display());
                run(&fs::read(&path).unwrap());
            }
        }
    }
}

#[test]
fn random_curve_points() {
    let mut rng = Rng(2);
    for _ in 0..500 {
        price_rules::check_bytes(&random(&mut rng, 32));
    }
}

/// `MAX_TARGET` is what the cap can accept at most: half of the most TINY there can be.
#[test]
fn it_is_the_largest_target() {
    let whole = |target| staking::curve::cost(0, target, target).unwrap();
    assert!(whole(price_rules::MAX_TARGET) <= u64::MAX / 2);
    assert!(whole(price_rules::MAX_TARGET + 1) > u64::MAX / 2);
}
