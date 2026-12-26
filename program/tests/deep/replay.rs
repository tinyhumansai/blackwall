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
    for _ in 0..120 {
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
        "SetTarget ok",
        "Several ok",
        "Mint forged",
        "Burn forged",
        "Unlock forged",
    ] {
        assert!(seen.contains_key(what), "no {what} in {seen:#?}");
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
