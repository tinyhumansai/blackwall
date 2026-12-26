//! Who can initialize, with what, and what it creates.

use super::*;

/// People recognise the program and the token by these, and the server and the site must use
/// the same ones.
#[test]
fn the_program_and_the_ram_mint_are_at_their_published_addresses() {
    let program = "BLACKXmWPxZR4pj3Rr7sj7ingdpTTsm3xpELzX2RadwY";
    let ram_mint = "BLKZ7mAXfXZ8MPwejngAPgDLrAsdDWCKqt93JTFRRRAM";
    assert_eq!(staking::ID.to_string(), program);
    assert_eq!(ram_key().to_string(), ram_mint);
    // And that is where `initialize` puts it.
    let env = Env::ready(Kind::Legacy);
    let (_, bump) = Pubkey::find_program_address(&[staking::RAM_SEED], &staking::ID);
    assert_eq!(env.config().ram_bump, bump);
    assert!(!env.is_gone(&ram_mint.parse().unwrap()));
}

#[test]
fn only_the_deployer_initializes_and_only_once() {
    let mut env = Env::new(Kind::Legacy, &[], false);
    let other = env.wallet();
    fails(
        env.initialize_as(&other, COOLDOWN, TARGET),
        code(StakingError::NotDeployer),
    );
    env.initialize(COOLDOWN, TARGET).unwrap();
    let config = env.config();
    assert_eq!(config.authority, env.deployer.pubkey());
    assert_eq!(config.tiny_mint, env.mint);
    assert_eq!(config.cooldown_secs, COOLDOWN);
    assert_eq!(config.pending_authority, None);
    assert_eq!((config.target, config.target_set_at), (TARGET, START));
    assert_eq!(config.total_staked, 0);
    assert!(!config.paused);
    assert!(env.initialize(COOLDOWN, TARGET).is_err());
}

#[test]
fn initialize_creates_a_ram_mint_only_the_program_controls() {
    // Someone can send SOL to the addresses first; it must not get in the way.
    for gift in [0, 1_000_000, 1_000_000_000] {
        let mut env = Env::new(Kind::Legacy, &[], false);
        if gift > 0 {
            let new = [
                config_key(),
                vault_key(),
                ram_key(),
                ram_vault_key(),
                collection_key(),
            ];
            for key in new {
                env.svm.airdrop(&key, gift).unwrap();
            }
        }
        env.initialize(COOLDOWN, TARGET).unwrap();

        let account = env.svm.get_account(&ram_key()).unwrap();
        assert_eq!(account.owner, spl_token_2022::ID);
        let needed = env
            .svm
            .minimum_balance_for_rent_exemption(account.data.len());
        assert_eq!(account.lamports, needed.max(gift));

        let mint = StateWithExtensions::<MintState>::unpack(&account.data).unwrap();
        assert_eq!(mint.base.mint_authority, Some(config_key()).into());
        assert_eq!(mint.base.freeze_authority, None.into());
        assert_eq!((mint.base.supply, mint.base.decimals), (0, 6));
        assert_eq!(
            mint.get_extension_types().unwrap(),
            [ExtensionType::MetadataPointer, ExtensionType::TokenMetadata]
        );
        let pointer = mint.get_extension::<MetadataPointer>().unwrap();
        assert_eq!(Option::from(pointer.authority), Some(config_key()));
        assert_eq!(Option::from(pointer.metadata_address), Some(ram_key()));
        let metadata = mint.get_variable_len_extension::<TokenMetadata>().unwrap();
        assert_eq!(Option::from(metadata.update_authority), Some(config_key()));
        assert_eq!(metadata.mint, ram_key());
        assert_eq!((&*metadata.name, &*metadata.symbol), ("RAM", "RAM"));
        assert_eq!(metadata.uri, "https://blackwall.fund/ram.json");
        assert!(metadata.additional_metadata.is_empty());
    }
}
