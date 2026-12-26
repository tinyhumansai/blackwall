//! Going around the program, straight to the RAM mint.

use super::*;
use anchor_lang::prelude::AccountMeta;

/// Token-2022's own instructions for minting, taking and freezing tokens and for changing a
/// mint and its metadata.
#[test]
fn nobody_can_change_the_ram_mint_through_the_token_program() {
    let Scene {
        mut env,
        thief,
        victim,
        ..
    } = scene(Kind::Legacy);
    let (program, mint, me) = (spl_token_2022::ID, ram_key(), thief.pk());
    let before = env.svm.get_account(&mint).unwrap();
    let held = (env.balance(&thief.ram), env.balance(&victim.ram));

    // As themselves, and naming the config PDA, which only the program can sign for.
    for authority in [me, config_key()] {
        let mut attacks = vec![
            token_ix::mint_to(&program, &mint, &thief.ram, &authority, &[], 1).unwrap(),
            token_ix::freeze_account(&program, &victim.ram, &mint, &authority, &[]).unwrap(),
            token_ix::burn(&program, &victim.ram, &mint, &authority, &[], 1).unwrap(),
            metadata_pointer::instruction::update(&program, &mint, &authority, &[], None).unwrap(),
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
        ];
        for kind in [
            token_ix::AuthorityType::MintTokens,
            token_ix::AuthorityType::FreezeAccount,
            token_ix::AuthorityType::CloseMint,
            token_ix::AuthorityType::PermanentDelegate,
            token_ix::AuthorityType::MetadataPointer,
        ] {
            attacks.push(
                token_ix::set_authority(&program, &mint, Some(&me), kind, &authority, &[]).unwrap(),
            );
        }
        for (i, mut attack) in attacks.into_iter().enumerate() {
            for meta in &mut attack.accounts {
                *meta = AccountMeta {
                    is_signer: meta.pubkey == me,
                    ..meta.clone()
                };
            }
            assert!(env.send(&[attack], &[&thief.key]).is_err(), "attack {i}");
        }
    }
    let after = env.svm.get_account(&mint).unwrap();
    assert_eq!((after.data, after.lamports), (before.data, before.lamports));
    assert_eq!((env.balance(&thief.ram), env.balance(&victim.ram)), held);
}

#[test]
fn set_ram_uri_rejects_substituted_accounts() {
    let Scene {
        mut env,
        thief,
        agent,
        fake_mint,
        ..
    } = scene(Kind::Token2022);
    let authority = env.deployer.insecure_clone();
    substitute!(
        env,
        &authority,
        env.set_ram_uri_accounts(authority.pubkey()),
        args::SetRamUri { uri: staking::RAM_URI.into() },
        config = position_key(&thief.pk(), &agent) => DISCRIMINATOR,
        config = lock_key(&thief.pk(), 0) => DISCRIMINATOR,
        ram_mint = env.mint => SEEDS,
        ram_mint = fake_mint => SEEDS,
        ram_mint = nft_key(&thief.pk(), 0) => SEEDS,
        ram_token_program = Kind::Legacy.program() => PROGRAM_ID,
        system_program = Kind::Legacy.program() => PROGRAM_ID,
    );
}
