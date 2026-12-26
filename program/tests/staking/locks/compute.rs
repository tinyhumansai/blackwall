//! What the instructions cost to run.

use super::*;

#[test]
fn the_dearest_mint_fits_the_default_compute_budget() {
    let mut most = 0;
    for kind in BOTH {
        let mut env = Env::ready(kind);
        env.minter(TARGET / 2 * 3 - 20);
        // The cost of finding the lock's address differs between wallets.
        for _ in 0..20 {
            let user = env.user();
            let meta = env.mint_ram(&user, 0, 1, FUNDS).unwrap();
            most = most.max(meta.compute_units_consumed);
        }
    }
    println!("mint_ram near 150%: {most} compute units");
    assert!(most < 200_000, "{most}");
}
