//! What `mint_ram` makes: one NFT, and nobody who can change it.

use super::*;

/// Only the token program's own rules decide what can happen to it, so this reads all of it.
#[test]
fn a_mint_makes_one_nft_for_good() {
    for kind in BOTH {
        let mut env = Env::ready(kind);
        let user = env.user();
        env.mint_ram(&user, 7, RAM, FUNDS).unwrap();
        let nft = nft_key(&user.pk(), 7);
        assert_eq!(env.balance(&nft_account(&user.pk(), &nft)), 1);
        let account = env.svm.get_account(&nft).unwrap();
        assert_eq!(account.owner, spl_token_2022::ID);
        let mint = StateWithExtensions::<MintState>::unpack(&account.data).unwrap();
        assert_eq!((mint.base.supply, mint.base.decimals), (1, 0));
        assert!(mint.base.mint_authority.is_none());
        assert!(mint.base.freeze_authority.is_none());
        // Nothing else: no permanent delegate, hook, fee or default state.
        let mut types = mint.get_extension_types().unwrap();
        types.sort_by_key(|&t| t as u16);
        assert_eq!(
            types,
            [
                ExtensionType::MintCloseAuthority,
                ExtensionType::MetadataPointer,
                ExtensionType::TokenMetadata,
                ExtensionType::GroupMemberPointer,
                ExtensionType::TokenGroupMember,
            ]
        );
        let close = mint.get_extension::<MintCloseAuthority>().unwrap();
        assert_eq!(Option::from(close.close_authority), Some(config_key()));
        let pointer = mint.get_extension::<MetadataPointer>().unwrap();
        assert_eq!(Option::<Pubkey>::from(pointer.authority), None);
        assert_eq!(Option::from(pointer.metadata_address), Some(nft));
        let metadata = mint.get_variable_len_extension::<TokenMetadata>().unwrap();
        // The site makes the same name, so the character between the two parts is this one.
        let address = nft.to_string();
        let (first, last) = (&address[..4], &address[address.len() - 4..]);
        assert_eq!(metadata.name, format!("RAM Lock {first}\u{2026}{last}"));
        assert_eq!(metadata.symbol, "RAMLOCK");
        assert_eq!(
            metadata.uri,
            format!("https://blackwall.fund/locks/{nft}.json")
        );
        assert_eq!(Option::from(metadata.update_authority), Some(config_key()));
        assert_eq!(metadata.mint, nft);
        assert!(metadata.additional_metadata.is_empty());
        let pointer = mint.get_extension::<GroupMemberPointer>().unwrap();
        assert_eq!(Option::<Pubkey>::from(pointer.authority), None);
        assert_eq!(Option::from(pointer.member_address), Some(nft));
        let member = mint.get_extension::<TokenGroupMember>().unwrap();
        assert_eq!((member.mint, member.group), (nft, collection_key()));
        assert_eq!(u64::from(member.member_number), 1);
        // It stays rent-free, with not a lamport too many.
        let rent = env
            .svm
            .minimum_balance_for_rent_exemption(account.data.len());
        assert_eq!(account.lamports, rent);
    }
}

#[test]
fn the_lock_names_its_nft_and_minter() {
    let (env, seller, _, nft) = sale(Kind::Legacy);
    let lock = env.lock(&seller.pk(), 0);
    assert_eq!(
        (lock.nft, lock.minter, lock.id),
        (nft, seller.pk(), full_id(0))
    );
}

/// The minter, the authority and the config PDA are all that could have some power left.
#[test]
fn nobody_can_mint_freeze_close_or_rename_an_nft() {
    let (mut env, seller, _, nft) = sale(Kind::Legacy);
    let program = spl_token_2022::ID;
    let account = nft_account(&seller.pk(), &nft);
    let deployer = env.deployer.insecure_clone();
    for key in [&seller.key, &deployer] {
        let pk = key.pubkey();
        for ix in [
            token_ix::mint_to(&program, &nft, &account, &pk, &[], 1),
            token_ix::freeze_account(&program, &account, &nft, &pk, &[]),
            token_ix::close_account(&program, &nft, &pk, &pk, &[]),
            token_ix::set_authority(
                &program,
                &nft,
                Some(&pk),
                token_ix::AuthorityType::CloseMint,
                &pk,
                &[],
            ),
            Ok(spl_token_metadata_interface::instruction::update_field(
                &program,
                &nft,
                &pk,
                spl_token_metadata_interface::state::Field::Uri,
                "https://example.com".into(),
            )),
        ] {
            assert!(env.send(&[ix.unwrap()], &[key]).is_err());
        }
    }
    assert_eq!(env.nft_supply(&nft), 1);
}
