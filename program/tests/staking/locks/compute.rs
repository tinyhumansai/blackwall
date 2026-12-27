//! What the instructions cost to run.

use super::*;
use staking::instruction as args;

/// What docs/ram.md tells callers to set for `mint_ram`. The default, 200,000, is too little for
/// some of them.
const MINT_LIMIT: u32 = 300_000;

/// Finding an address takes 1,500 units for each bump that doesn't work, and how many don't is
/// luck, of the wallet and the id. So this looks for bad luck instead of hoping to meet it.
#[test]
fn the_dearest_mint_fits_the_limit_we_tell_callers_to_set() {
    for kind in BOTH {
        let mut env = Env::ready(kind);
        env.minter(TARGET / 2 * 3 - 20);
        let user = env.user();
        let (misses, id) = worst_id(&user);
        let args = args::MintRam {
            id,
            ram: 1,
            max_tiny: FUNDS,
        };
        let mint = instruction(env.mint_ram_accounts(&user, id), args);
        let used = env
            .send(&[limit(MINT_LIMIT), mint], &[&user.key])
            .unwrap()
            .compute_units_consumed;
        println!("mint_ram near 150%, {misses} bumps that don't work: {used} compute units");
        assert!(used < u64::from(MINT_LIMIT), "{used}");
    }
}

/// The other tests use random wallets, and must not fail once in a while because of one.
#[test]
fn bad_luck_with_a_wallet_fails_no_other_test() {
    let mut env = Env::ready(Kind::Token2022);
    env.minter(TARGET / 2 * 3 - 20);
    let user = env.user();
    let (misses, id) = worst_id(&user);
    let used = env.mint_ram(&user, id, 1, FUNDS).unwrap();
    // Which the default isn't enough for with 25 misses. The worst id here can have a few less.
    // Coverage runs without counting units.
    let unlucky = used.compute_units_consumed + 1_500 * u64::from(25_u32.saturating_sub(misses));
    assert!(cfg!(coverage) || unlucky > 200_000, "{unlucky}");
}

/// The id of 20,000 with which a mint costs the most, and how many bumps don't work with it.
fn worst_id(user: &User) -> (u32, u64) {
    let ids = (0..20_000).map(|number| id_at(START, number));
    ids.map(|id| (misses(&user.pk(), id), id)).max().unwrap()
}

/// How many bumps don't work for the three addresses that a mint creates.
fn misses(minter: &Pubkey, id: u64) -> u32 {
    let find = |seeds: &[&[u8]], program: &Pubkey| Pubkey::find_program_address(seeds, program);
    let (nft, first) = find(
        &[staking::LOCK_NFT_SEED, minter.as_ref(), &id.to_le_bytes()],
        &staking::ID,
    );
    let (_, second) = find(&[staking::LOCK_SEED, nft.as_ref()], &staking::ID);
    let holder = [minter.as_ref(), spl_token_2022::ID.as_ref(), nft.as_ref()];
    let (_, third) = find(&holder, &ATA);
    [first, second, third]
        .iter()
        .map(|bump| u32::from(u8::MAX - bump))
        .sum()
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
    let bytes = size(&user, &[limit(MINT_LIMIT), budget(&[3; 9]), account, ix]);
    println!("mint_ram with all around it: {bytes} bytes");
    assert!(bytes <= 1232, "{bytes}");
}

/// How long the signed transaction is, as it is sent.
fn size(user: &User, ixs: &[Instruction]) -> usize {
    let message = solana_message::Message::new(ixs, Some(&user.pk()));
    // One signature, and the count of them.
    1 + 64 + message.serialize().len()
}
