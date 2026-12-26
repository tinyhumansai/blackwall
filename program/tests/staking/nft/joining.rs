//! Who gets into the collection: every new lock's NFT, and nothing else.

use super::collection::sign_only_as;
use super::*;

/// The number an NFT has in the collection.
fn number(env: &Env, nft: &Pubkey) -> u64 {
    let data = env.data(nft);
    let mint = StateWithExtensions::<MintState>::unpack(&data).unwrap();
    let member = mint.get_extension::<TokenGroupMember>().unwrap();
    assert_eq!((member.mint, member.group), (*nft, collection_key()));
    member.member_number.into()
}

/// Different people, no slot between them, and then both in one transaction.
#[test]
fn mints_in_the_same_block_all_join() {
    let mut env = Env::ready(Kind::Legacy);
    let (one, two) = (env.user(), env.user());
    env.mint_ram(&one, 0, RAM, FUNDS).unwrap();
    env.mint_ram(&two, 0, RAM, FUNDS).unwrap();
    let ixs = [1, 2].map(|id| {
        let ram = RAM;
        instruction(
            env.mint_ram_accounts(&one, id),
            args::MintRam {
                id: full_id(id),
                ram,
                max_tiny: FUNDS,
            },
        )
    });
    env.send(&ixs, &[&one.key]).unwrap();
    let numbers = [(&one, 0), (&two, 0), (&one, 1), (&one, 2)]
        .map(|(user, id)| number(&env, &nft_key(&user.pk(), id)));
    assert_eq!(numbers, [1, 2, 3, 4]);
}

/// A made-up NFT with everything a member needs, but for the config's signature.
#[test]
fn nobody_can_put_another_nft_into_the_collection() {
    let mut env = Env::ready(Kind::Legacy);
    let (thief, deployer) = (env.user(), env.deployer.insecure_clone());
    let (program, group) = (spl_token_2022::ID, collection_key());
    let types = [ExtensionType::GroupMemberPointer];
    let space = ExtensionType::try_calculate_account_len::<MintState>(&types).unwrap();
    let before = env.data(&group);
    for key in [&thief.key, &deployer] {
        let me = key.pubkey();
        let mint = env.blank(program, space);
        env.svm.airdrop(&mint, 100_000_000).unwrap();
        let ixs = [
            group_member_pointer::instruction::initialize(&program, &mint, None, Some(mint))
                .unwrap(),
            token_ix::initialize_mint2(&program, &mint, &me, None, 0).unwrap(),
        ];
        env.send(&ixs, &[key]).unwrap();
        for authority in [me, config_key()] {
            let mut join = spl_token_group_interface::instruction::initialize_member(
                &program, &mint, &mint, &me, &group, &authority,
            );
            sign_only_as(&mut join, &me);
            assert!(env.send(&[join], &[key]).is_err());
        }
        // It can join a group of their own, so what stops them is only whose this one is.
        let own = env.blank(
            program,
            ExtensionType::try_calculate_account_len::<MintState>(&[ExtensionType::GroupPointer])
                .unwrap(),
        );
        env.svm.airdrop(&own, 100_000_000).unwrap();
        let ixs = [
            group_pointer::instruction::initialize(&program, &own, None, Some(own)).unwrap(),
            token_ix::initialize_mint2(&program, &own, &me, None, 0).unwrap(),
            spl_token_group_interface::instruction::initialize_group(
                &program,
                &own,
                &own,
                &me,
                Some(me),
                9,
            ),
            spl_token_group_interface::instruction::initialize_member(
                &program, &mint, &mint, &me, &own, &me,
            ),
        ];
        env.send(&ixs, &[key]).unwrap();
    }
    assert_eq!(env.data(&group), before);
}

/// Neither SOL on the collection nor a paused program gets in the way of leaving.
#[test]
fn nothing_about_the_collection_stops_an_exit() {
    let (mut env, seller, buyer, nft) = sale(Kind::Legacy);
    env.svm.airdrop(&collection_key(), 1_000_000).unwrap();
    env.mint_ram(&seller, 1, RAM, FUNDS).unwrap();
    env.pause(true);
    // Leaving doesn't even need it to be there.
    env.svm
        .set_account(collection_key(), Account::default())
        .unwrap();
    env.send_nft(&seller, &buyer, &nft);
    env.send_ram(&seller, &buyer, 10 * RAM);
    env.close_nft_account(&seller, &nft);
    env.burn_against(&buyer, &nft, 10 * RAM, 0).unwrap();
    env.wait(COOLDOWN);
    env.unlock_with(&buyer, &nft).unwrap();
    assert!(env.is_gone(&nft));
}
