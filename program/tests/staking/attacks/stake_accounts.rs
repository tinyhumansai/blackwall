//! Another account in place of the right one, in `stake`, `unstake`, `move_stake` and
//! `withdraw`.

use super::*;

#[test]
fn stake_rejects_substituted_accounts() {
    let Scene {
        mut env,
        thief,
        victim,
        fake_mint,
        fake_tokens,
        agent,
    } = scene(Kind::Legacy);
    substitute!(
        env,
        &thief.key,
        env.stake_accounts(&thief, &agent),
        args::Stake { amount: 1 },
        agent = victim.pk() => SEEDS,
        config = lock_key(&thief.pk(), 0) => DISCRIMINATOR,
        position = position_key(&victim.pk(), &agent) => SEEDS,
        ram_mint = fake_mint => SEEDS,
        ram_mint = env.mint => SEEDS,
        ram_vault = vault_key() => SEEDS,
        ram_vault = victim.ram => SEEDS,
        owner_ram = victim.ram => TOKEN_OWNER,
        owner_ram = ram_vault_key() => DUPLICATE,
        owner_ram = fake_tokens => TOKEN_MINT,
        ram_token_program = Kind::Legacy.program() => PROGRAM_ID,
    );
}

#[test]
fn unstake_rejects_other_accounts_as_the_position() {
    let Scene {
        mut env,
        thief,
        victim,
        agent,
        ..
    } = scene(Kind::Legacy);
    let theirs = position_key(&victim.pk(), &agent);
    fails(env.unstake_from(&thief.key, theirs, RAM), SEEDS);
    for other in [
        lock_key(&thief.pk(), 0),
        lock_key(&victim.pk(), 0),
        config_key(),
    ] {
        assert!(env.unstake_from(&thief.key, other, RAM).is_err());
    }
}

#[test]
fn withdraw_rejects_substituted_accounts() {
    let Scene {
        mut env,
        thief,
        victim,
        fake_mint,
        agent,
        ..
    } = scene(Kind::Token2022);
    let tiny = env.balance(&vault_key());
    substitute!(
        env,
        &thief.key,
        env.withdraw_accounts(&thief, &agent),
        args::Withdraw {},
        config = lock_key(&thief.pk(), 0) => DISCRIMINATOR,
        config = thief.ram => WRONG_OWNER,
        position = position_key(&victim.pk(), &agent) => SEEDS,
        position = lock_key(&thief.pk(), 0) => DISCRIMINATOR,
        ram_mint = fake_mint => SEEDS,
        ram_mint = env.mint => SEEDS,
        ram_vault = vault_key() => SEEDS,
        ram_vault = victim.ram => SEEDS,
        owner_ram = victim.ram => TOKEN_OWNER,
        owner_ram = ram_vault_key() => DUPLICATE,
        owner_ram = thief.tiny => TOKEN_MINT,
        ram_token_program = Kind::Legacy.program() => PROGRAM_ID,
    );
    // Not by asking for TINY with every RAM account swapped for its TINY one.
    let mut accounts = env.withdraw_accounts(&victim, &agent);
    accounts.ram_mint = env.mint;
    accounts.ram_vault = vault_key();
    accounts.owner_ram = victim.tiny;
    fails(env.call(accounts, args::Withdraw {}, &victim.key), SEEDS);
    assert_eq!(env.balance(&vault_key()), tiny);
}

#[test]
fn a_move_rejects_substituted_accounts() {
    let Scene {
        mut env,
        thief,
        victim,
        agent,
        ..
    } = scene(Kind::Legacy);
    let other = Pubkey::new_unique();
    // Both have moved some before, so each account has one like it of the other's.
    for user in [&thief, &victim] {
        env.move_stake(user, &agent, &other, RAM).unwrap();
        env.move_stake(user, &other, &agent, RAM / 2).unwrap();
    }
    let (mine, theirs) = (thief.pk(), victim.pk());
    let total = env.config().total_staked;
    substitute!(
        env,
        &thief.key,
        env.move_accounts(&thief, &agent, &other),
        args::MoveStake { amount: RAM / 4 },
        agent = theirs => SEEDS,
        agent = agent => SEEDS,
        config = lock_key(&mine, 0) => DISCRIMINATOR,
        from = position_key(&theirs, &agent) => SEEDS,
        from = position_key(&mine, &other) => DUPLICATE,
        from = arrival_key(&mine, &agent) => DISCRIMINATOR,
        from_arrival = Some(arrival_key(&theirs, &agent)) => SEEDS,
        from_arrival = Some(arrival_key(&mine, &other)) => DUPLICATE,
        from_arrival = Some(position_key(&mine, &agent)) => DISCRIMINATOR,
        to = position_key(&theirs, &other) => SEEDS,
        to = position_key(&mine, &agent) => SEEDS,
        to = arrival_key(&mine, &other) => SEEDS,
        to_arrival = arrival_key(&theirs, &other) => SEEDS,
        to_arrival = arrival_key(&mine, &agent) => SEEDS,
        to_arrival = position_key(&mine, &other) => SEEDS,
        system_program = ATA => PROGRAM_ID,
    );
    assert_eq!(env.config().total_staked, total);
}
