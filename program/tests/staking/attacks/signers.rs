//! Acting for someone else.

use super::*;

/// Sends the victim's instruction, paid and signed by the thief only. It must be refused.
///
/// - `accounts`: the victim's, whose first one should have signed.
/// - `data`: the instruction's bytes.
fn unsigned(env: &mut Env, thief: &User, accounts: impl ToAccountMetas, data: Vec<u8>) {
    let mut accounts = accounts.to_account_metas(None);
    accounts[0].is_signer = false;
    let ix = Instruction {
        program_id: staking::ID,
        accounts,
        data,
    };
    fails(env.send(&[ix], &[&thief.key]), NOT_SIGNER);
}

#[test]
fn every_instruction_needs_its_signature() {
    let Scene {
        mut env,
        thief,
        victim,
        agent,
        ..
    } = scene(Kind::Legacy);
    let (ram, amount) = (1, 1);
    let accounts = env.mint_ram_accounts(&victim, 0);
    let max_tiny = FUNDS;
    unsigned(
        &mut env,
        &thief,
        accounts,
        args::MintRam {
            id: 0,
            ram,
            max_tiny,
        }
        .data(),
    );
    let accounts = env.burn_ram_accounts(&victim, 0);
    unsigned(
        &mut env,
        &thief,
        accounts,
        args::BurnRam { ram, min_tiny: 0 }.data(),
    );
    let accounts = env.unlock_accounts(&victim, 0);
    unsigned(&mut env, &thief, accounts, args::Unlock {}.data());
    let accounts = env.stake_accounts(&victim, &agent);
    unsigned(&mut env, &thief, accounts, args::Stake { amount }.data());
    let accounts = env.withdraw_accounts(&victim, &agent);
    unsigned(&mut env, &thief, accounts, args::Withdraw {}.data());
    let accounts = staking::accounts::Unstake {
        owner: victim.pk(),
        config: config_key(),
        position: position_key(&victim.pk(), &agent),
    };
    unsigned(&mut env, &thief, accounts, args::Unstake { amount }.data());
    let accounts = env.move_accounts(&victim, &agent, &thief.pk());
    unsigned(
        &mut env,
        &thief,
        accounts,
        args::MoveStake { amount }.data(),
    );
    let accounts = staking::accounts::SetTarget {
        authority: env.deployer.pubkey(),
        config: config_key(),
        tiny_mint: env.mint,
    };
    unsigned(
        &mut env,
        &thief,
        accounts,
        args::SetTarget { target: TARGET }.data(),
    );
    let accounts = env.set_ram_uri_accounts(env.deployer.pubkey());
    let uri = staking::RAM_URI.to_string();
    unsigned(&mut env, &thief, accounts, args::SetRamUri { uri }.data());
}

#[test]
fn nobody_else_can_touch_a_position_or_a_lock() {
    let Scene {
        mut env,
        thief,
        victim,
        ..
    } = scene(Kind::Legacy);
    // Not the agent it is staked for, nor the authority.
    let agent = thief.pk();
    env.stake(&victim, &agent, RAM).unwrap();
    let position = position_key(&victim.pk(), &agent);
    let deployer = env.deployer.insecure_clone();
    for signer in [&thief.key, &deployer] {
        fails(env.unstake_from(signer, position, RAM), SEEDS);
        let mut accounts = env.move_accounts(&victim, &agent, &deployer.pubkey());
        accounts.owner = signer.pubkey();
        let args = args::MoveStake { amount: RAM };
        fails(env.call(accounts, args, signer), SEEDS);
        let mut accounts = env.unlock_accounts(&victim, 0);
        accounts.holder = signer.pubkey();
        fails(env.call(accounts, args::Unlock {}, signer), TOKEN_OWNER);
    }
    env.unstake(&victim, &agent, RAM).unwrap();
    env.warp(env.now() + COOLDOWN);
    env.withdraw(&victim, &agent).unwrap();
    env.unlock(&victim, 0).unwrap();
}
