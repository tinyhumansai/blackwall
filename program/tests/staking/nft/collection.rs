//! The collection all locks' NFTs are in: what it is, and that nobody can change it.

use super::*;
use anchor_lang::prelude::AccountMeta;

/// The collection's mint, as the chain has it.
fn collection(env: &Env) -> Account {
    env.svm
        .get_account(&collection_key())
        .expect("there is no collection")
}

/// Its counter and its limit.
fn size(env: &Env) -> (u64, u64) {
    let account = collection(env);
    let mint = StateWithExtensions::<MintState>::unpack(&account.data).unwrap();
    let group = mint.get_extension::<TokenGroup>().unwrap();
    (group.size.into(), group.max_size.into())
}

/// Sets the counter, which would take ages to get there.
fn set_size(env: &mut Env, size: u64) {
    let mut account = collection(env);
    let limit = u64::MAX.to_le_bytes();
    let at = account
        .data
        .windows(8)
        .position(|bytes| bytes == limit)
        .unwrap();
    account.data[at - 8..at].copy_from_slice(&size.to_le_bytes());
    env.svm.set_account(collection_key(), account).unwrap();
}

#[test]
fn initialize_creates_a_collection_without_tokens() {
    for kind in BOTH {
        let env = Env::ready(kind);
        let account = collection(&env);
        assert_eq!(account.owner, spl_token_2022::ID);
        let rent = env
            .svm
            .minimum_balance_for_rent_exemption(account.data.len());
        assert_eq!(account.lamports, rent);
        let mint = StateWithExtensions::<MintState>::unpack(&account.data).unwrap();
        assert_eq!((mint.base.supply, mint.base.decimals), (0, 0));
        assert!(mint.base.mint_authority.is_none());
        assert!(mint.base.freeze_authority.is_none());
        // No close authority: without the collection nobody could mint.
        assert_eq!(
            mint.get_extension_types().unwrap(),
            [
                ExtensionType::GroupPointer,
                ExtensionType::MetadataPointer,
                ExtensionType::TokenMetadata,
                ExtensionType::TokenGroup,
            ]
        );
        let pointer = mint.get_extension::<MetadataPointer>().unwrap();
        assert_eq!(Option::<Pubkey>::from(pointer.authority), None);
        assert_eq!(
            Option::from(pointer.metadata_address),
            Some(collection_key())
        );
        let pointer = mint.get_extension::<GroupPointer>().unwrap();
        assert_eq!(Option::<Pubkey>::from(pointer.authority), None);
        assert_eq!(Option::from(pointer.group_address), Some(collection_key()));
        let metadata = mint.get_variable_len_extension::<TokenMetadata>().unwrap();
        assert_eq!(metadata.name, "RAM Locks");
        assert_eq!(metadata.symbol, "RAMLOCK");
        assert_eq!(metadata.uri, "https://blackwall.fund/locks.json");
        assert_eq!(Option::from(metadata.update_authority), Some(config_key()));
        let group = mint.get_extension::<TokenGroup>().unwrap();
        assert_eq!(Option::from(group.update_authority), Some(config_key()));
        assert_eq!(group.mint, collection_key());
        assert_eq!(size(&env).0, 0);
    }
}

/// Token-2022 only ever counts up, also when a member is gone. With a limit that can be
/// reached, someone could mint and unlock tiny locks until nobody can mint any more. This one
/// can't be: at a million mints a second it takes over 500,000 years.
#[test]
fn the_limit_is_the_highest_there_is_because_the_counter_never_goes_down() {
    let mut env = Env::ready(Kind::Legacy);
    let user = env.user();
    for round in 1..=3 {
        let id = id_at(env.now(), 0);
        env.mint_ram(&user, id, RAM, FUNDS).unwrap();
        env.burn_ram(&user, id, RAM, 0).unwrap();
        env.wait(COOLDOWN);
        env.unlock(&user, id).unwrap();
        assert_eq!(size(&env), (round, u64::MAX));
    }
    set_size(&mut env, u64::MAX - 1);
    let id = id_at(env.now(), 0);
    env.mint_ram(&user, id, RAM, FUNDS).unwrap();
    assert_eq!(size(&env), (u64::MAX, u64::MAX));
    // Even then everyone gets out.
    env.burn_ram(&user, id, RAM, 0).unwrap();
    env.wait(COOLDOWN);
    env.unlock(&user, id).unwrap();
}

/// Everything Token-2022 can do to a mint, its metadata and a group.
#[test]
fn nobody_can_change_the_collection() {
    let mut env = Env::ready(Kind::Legacy);
    let (thief, deployer) = (env.user(), env.deployer.insecure_clone());
    let (program, mint) = (spl_token_2022::ID, collection_key());
    let before = collection(&env);
    for key in [&thief.key, &deployer] {
        let me = key.pubkey();
        // As themselves, and naming the config PDA, which only the program can sign for.
        for authority in [me, config_key()] {
            let mut attacks = vec![
                spl_token_group_interface::instruction::update_group_max_size(
                    &program, &mint, &authority, 0,
                ),
                spl_token_group_interface::instruction::update_group_authority(
                    &program,
                    &mint,
                    &authority,
                    Some(me),
                ),
                spl_token_metadata_interface::instruction::update_field(
                    &program,
                    &mint,
                    &authority,
                    spl_token_metadata_interface::state::Field::Uri,
                    "https://example.invalid".into(),
                ),
                spl_token_metadata_interface::instruction::update_authority(
                    &program,
                    &mint,
                    &authority,
                    Some(me).try_into().unwrap(),
                ),
                group_pointer::instruction::update(&program, &mint, &authority, &[], None).unwrap(),
                metadata_pointer::instruction::update(&program, &mint, &authority, &[], None)
                    .unwrap(),
                token_ix::close_account(&program, &mint, &me, &authority, &[]).unwrap(),
            ];
            for kind in [
                token_ix::AuthorityType::MintTokens,
                token_ix::AuthorityType::FreezeAccount,
                token_ix::AuthorityType::CloseMint,
                token_ix::AuthorityType::GroupPointer,
                token_ix::AuthorityType::Pause,
            ] {
                attacks.push(
                    token_ix::set_authority(&program, &mint, Some(&me), kind, &authority, &[])
                        .unwrap(),
                );
            }
            for (i, mut attack) in attacks.into_iter().enumerate() {
                sign_only_as(&mut attack, &me);
                assert!(env.send(&[attack], &[key]).is_err(), "attack {i}");
            }
        }
    }
    let after = collection(&env);
    assert_eq!((after.data, after.lamports), (before.data, before.lamports));
}

/// Takes away every signature but `me`'s, so that an attack reaches the token program.
pub(super) fn sign_only_as(ix: &mut Instruction, me: &Pubkey) {
    for meta in &mut ix.accounts {
        *meta = AccountMeta {
            is_signer: meta.pubkey == *me,
            ..meta.clone()
        };
    }
}
