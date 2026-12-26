//! Another account in place of the right one, in `stake`, `unstake` and `withdraw`.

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
