//! What the instructions cost to run.

use super::*;
use staking::instruction as args;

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

/// A transaction holds 1232 bytes. The site also makes a RAM account and sets the compute
/// limit and price in this one.
#[test]
fn a_mint_leaves_room_in_its_transaction() {
    let mut env = Env::ready(Kind::Legacy);
    let user = env.user();
    let mint = args::MintRam {
        id: u64::MAX,
        ram: u64::MAX,
        max_tiny: u64::MAX,
    };
    let ix = instruction(env.mint_ram_accounts(&user, u64::MAX), mint);
    let bytes = size(&user, std::slice::from_ref(&ix));
    println!("mint_ram alone: {bytes} bytes");
    let account = open_nft_ix(&user.pk(), &user.pk(), &ram_key());
    let budget = |data: &[u8]| Instruction {
        program_id: "ComputeBudget111111111111111111111111111111"
            .parse()
            .unwrap(),
        accounts: vec![],
        data: data.to_vec(),
    };
    let bytes = size(&user, &[budget(&[2; 5]), budget(&[3; 9]), account, ix]);
    println!("mint_ram with all around it: {bytes} bytes");
    assert!(bytes <= 1232, "{bytes}");
}

/// How long the signed transaction is, as it is sent.
fn size(user: &User, ixs: &[Instruction]) -> usize {
    let message = solana_message::Message::new(ixs, Some(&user.pk()));
    // One signature, and the count of them.
    1 + 64 + message.serialize().len()
}
