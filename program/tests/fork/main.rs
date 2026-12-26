//! The program against what is on mainnet: the real TINY mint, and Token-2022 as it is
//! deployed there. Saved by `mainnet/refresh.sh`, so the tests need no network. Nothing is
//! ever sent anywhere.

#[allow(dead_code, unused_imports)]
#[path = "../staking/harness/mod.rs"]
mod harness;

use harness::*;

const TINY: Pubkey = anchor_lang::prelude::pubkey!("2AF7CqwieUjUPALL7icuZtL3X7wENdjUjGBMmfV2pump");
const TINY_MINT: &[u8] = include_bytes!("mainnet/tiny_mint.bin");
const TOKEN_2022: &[u8] = include_bytes!("mainnet/token_2022.so");

/// The program isn't initialized yet.
fn mainnet() -> Env {
    let mut env = Env::new(Kind::Token2022, &[Ext::Metadata], false);
    env.svm.add_program(spl_token_2022::ID, TOKEN_2022).unwrap();
    let mut mint = env.svm.get_account(&env.mint).unwrap();
    mint.data = TINY_MINT.to_vec();
    env.svm.set_account(TINY, mint).unwrap();
    env.mint = TINY;
    env
}

#[test]
fn nobody_controls_the_real_mint() {
    let mint = StateWithExtensions::<MintState>::unpack(TINY_MINT).unwrap();
    assert_eq!(mint.base.decimals, DECIMALS);
    assert!(mint.base.mint_authority.is_none() && mint.base.freeze_authority.is_none());
    assert_eq!(
        mint.get_extension_types().unwrap(),
        [ExtensionType::MetadataPointer, ExtensionType::TokenMetadata]
    );
    let pointer = mint.get_extension::<MetadataPointer>().unwrap();
    assert!(Option::<Pubkey>::from(pointer.authority).is_none());
}
/// Nobody can issue the real TINY, so what a holder has is written into their account. The
/// mint's own numbers stay as they are.
fn holder(env: &mut Env, amount: u64) -> User {
    let key = env.wallet();
    let tiny = env.tiny_account(&key.pubkey());
    let ram = env.ram_account(&key.pubkey());
    let mut account = env.svm.get_account(&tiny).unwrap();
    account.data[64..72].copy_from_slice(&amount.to_le_bytes());
    env.svm.set_account(tiny, account).unwrap();
    User { key, tiny, ram }
}

/// Initialize, mint, stake, unstake, withdraw, sell the lock, burn, unlock, all closed.
#[test]
fn a_whole_life() {
    let mut env = mainnet();
    // Close to the largest target that half of the real supply allows.
    let target = 244_000_000;
    fails(
        env.initialize(COOLDOWN, 250_000_000),
        code(StakingError::TargetTooHigh),
    );
    env.initialize(COOLDOWN, target).unwrap();

    let funds = 50_000_000_000_000;
    let seller = holder(&mut env, funds);
    let buyer = holder(&mut env, 0);
    let (ram, id) = (20 * RAM, 7);
    let price = curve::cost(0, ram, target).unwrap();
    fails(
        env.mint_ram(&seller, id, ram, price - 1),
        code(StakingError::PriceMoved),
    );
    env.mint_ram(&seller, id, ram, price).unwrap();
    assert_eq!(env.balance(&seller.tiny), funds - price);
    assert_eq!(env.balance(&vault_key()), price);

    let agent = Pubkey::new_unique();
    env.stake(&seller, &agent, ram).unwrap();
    assert_eq!(env.balance(&ram_vault_key()), ram);
    env.unstake(&seller, &agent, ram).unwrap();
    env.wait(COOLDOWN - 1);
    fails(
        env.withdraw(&seller, &agent),
        code(StakingError::CoolingDown),
    );
    env.wait(1);
    env.withdraw(&seller, &agent).unwrap();
    assert_eq!(env.balance(&seller.ram), ram);
    assert!(env.is_gone(&position_key(&seller.pk(), &agent)));

    // The lock and its RAM go to another wallet, and the seller is out of it.
    let nft = nft_key(&seller.pk(), id);
    // A member of the collection, which must not keep mainnet's Token-2022 from closing it.
    let data = env.data(&nft);
    let mint = StateWithExtensions::<MintState>::unpack(&data).unwrap();
    let member = mint.get_extension::<TokenGroupMember>().unwrap();
    assert_eq!((member.mint, member.group), (nft, collection_key()));
    env.send_nft(&seller, &buyer, &nft);
    fails(
        env.burn_against(&seller, &nft, ram, 0),
        code(StakingError::NotHolder),
    );
    env.send_ram(&seller, &buyer, ram);
    env.burn_against(&buyer, &nft, ram / 3, 0).unwrap();
    env.burn_against(&buyer, &nft, ram - ram / 3, 0).unwrap();
    assert_eq!(env.ram_supply(), 0);
    env.wait(COOLDOWN - 1);
    fails(
        env.unlock_with(&buyer, &nft),
        code(StakingError::CoolingDown),
    );
    env.wait(1);
    env.unlock_with(&buyer, &nft).unwrap();

    assert_eq!(env.balance(&buyer.tiny), price);
    assert_eq!(env.balance(&vault_key()), 0);
    assert_eq!(env.config().total_staked, 0);
    for closed in [nft, lock_of(&nft), nft_account(&buyer.pk(), &nft)] {
        assert!(env.is_gone(&closed));
    }
    // Nothing here changes the TINY mint itself.
    assert_eq!(env.svm.get_account(&TINY).unwrap().data, TINY_MINT);
}
