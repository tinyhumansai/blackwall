//! Another account in place of the right one, in `initialize`, in
//! `set_target` and on the TINY side.

use super::*;

#[test]
fn initialize_pins_the_token_programs() {
    for kind in BOTH {
        let mut env = Env::new(kind, &[], false);
        let deployer = env.deployer.insecure_clone();
        substitute!(
            env,
            &deployer,
            env.initialize_accounts(deployer.pubkey()),
            args::Initialize { cooldown_secs: COOLDOWN, target: TARGET },
            tiny_token_program = other_program(kind) => NO_CODE,
            ram_token_program = Kind::Legacy.program() => PROGRAM_ID,
            ram_mint = env.mint => SEEDS,
            lock_collection = ram_key() => SEEDS,
            program_data = config_key() => NOT_INITIALIZED,
        );
    }
}

#[test]
fn mint_ram_rejects_substituted_accounts() {
    for kind in BOTH {
        let Scene {
            mut env,
            thief,
            victim,
            fake_mint,
            fake_tokens,
            agent,
        } = scene(kind);
        let id = id_at(env.now(), 1);
        substitute!(
            env,
            &thief.key,
            env.mint_ram_accounts(&thief, id),
            args::MintRam { id, ram: RAM, max_tiny: FUNDS },
            config = position_key(&thief.pk(), &agent) => DISCRIMINATOR,
            nft_mint = nft_key(&victim.pk(), 0) => SEEDS,
            nft_mint = nft_key(&victim.pk(), id) => SEEDS,
            // Their own, but not the one the id names.
            nft_mint = nft_key(&thief.pk(), 0) => SEEDS,
            nft_mint = nft_key(&thief.pk(), id + 1) => SEEDS,
            nft_mint = fake_mint => SEEDS,
            lock = lock_key(&victim.pk(), 0) => SEEDS,
            lock = lock_key(&thief.pk(), 0) => SEEDS,
            lock = lock_key(&thief.pk(), id + 1) => SEEDS,
            owner_nft = nft_account(&thief.pk(), &nft_key(&thief.pk(), 0)) => NO_CODE,
            // A group of their own, and a member of the right one.
            lock_collection = fake_mint => SEEDS,
            lock_collection = nft_key(&victim.pk(), 0) => SEEDS,
            lock_collection = ram_key() => DUPLICATE,
            owner_nft = nft_account(&victim.pk(), &nft_key(&thief.pk(), id)) => NO_CODE,
            lock = position_key(&thief.pk(), &agent) => SEEDS,
            tiny_mint = fake_mint => HAS_ONE,
            vault = victim.tiny => SEEDS,
            vault = ram_vault_key() => SEEDS,
            owner_tiny = victim.tiny => TOKEN_OWNER,
            owner_tiny = vault_key() => DUPLICATE,
            owner_tiny = fake_tokens => TOKEN_MINT,
            ram_mint = fake_mint => SEEDS,
            ram_mint = env.mint => SEEDS,
            owner_ram = victim.ram => TOKEN_OWNER,
            owner_ram = ram_vault_key() => TOKEN_OWNER,
            owner_ram = fake_tokens => TOKEN_MINT,
            tiny_token_program = other_program(kind) => MINT_TOKEN_PROGRAM,
            tiny_token_program = SYSTEM => PROGRAM_ID,
            ram_token_program = Kind::Legacy.program() => PROGRAM_ID,
            associated_token_program = kind.program() => PROGRAM_ID,
            system_program = kind.program() => PROGRAM_ID,
        );
    }
}

#[test]
fn burn_ram_rejects_substituted_accounts() {
    let Scene {
        mut env,
        thief,
        victim,
        fake_mint,
        fake_tokens,
        agent,
    } = scene(Kind::Token2022);
    // What finished cooling down has to go first.
    env.unlock(&thief, 0).unwrap();
    substitute!(
        env,
        &thief.key,
        env.burn_ram_accounts(&thief, 0),
        args::BurnRam { ram: RAM, min_tiny: 0 },
        config = lock_key(&thief.pk(), 0) => DISCRIMINATOR,
        lock = lock_key(&victim.pk(), 0) => SEEDS,
        lock = position_key(&thief.pk(), &agent) => DISCRIMINATOR,
        nft_mint = nft_key(&victim.pk(), 0) => SEEDS,
        nft_mint = fake_mint => SEEDS,
        holder_nft = nft_account(&victim.pk(), &nft_key(&victim.pk(), 0)) => TOKEN_OWNER,
        holder_nft = thief.ram => TOKEN_MINT,
        ram_mint = fake_mint => SEEDS,
        ram_mint = env.mint => SEEDS,
        holder_ram = victim.ram => TOKEN_OWNER,
        holder_ram = ram_vault_key() => TOKEN_OWNER,
        holder_ram = fake_tokens => TOKEN_MINT,
        ram_token_program = Kind::Legacy.program() => PROGRAM_ID,
    );
}

#[test]
fn unlock_rejects_substituted_accounts() {
    for kind in BOTH {
        let Scene {
            mut env,
            thief,
            victim,
            fake_mint,
            fake_tokens,
            agent,
        } = scene(kind);
        let (before, owed) = (env.balance(&vault_key()), env.lock(&thief.pk(), 0).pending);
        substitute!(
            env,
            &thief.key,
            env.unlock_accounts(&thief, 0),
            args::Unlock {},
            config = position_key(&thief.pk(), &agent) => DISCRIMINATOR,
            config = lock_key(&thief.pk(), 0) => DISCRIMINATOR,
            config = thief.tiny => WRONG_OWNER,
            lock = lock_key(&victim.pk(), 0) => SEEDS,
            nft_mint = nft_key(&victim.pk(), 0) => SEEDS,
            nft_mint = fake_mint => SEEDS,
            holder_nft = nft_account(&victim.pk(), &nft_key(&victim.pk(), 0)) => TOKEN_OWNER,
            holder_nft = thief.ram => TOKEN_MINT,
            tiny_mint = fake_mint => HAS_ONE,
            tiny_mint = ram_key() => HAS_ONE,
            vault = victim.tiny => SEEDS,
            vault = ram_vault_key() => SEEDS,
            holder_tiny = victim.tiny => TOKEN_OWNER,
            holder_tiny = vault_key() => DUPLICATE,
            holder_tiny = fake_tokens => TOKEN_MINT,
            tiny_token_program = other_program(kind) => MINT_TOKEN_PROGRAM,
            ram_token_program = Kind::Legacy.program() => PROGRAM_ID,
        );
        assert_eq!(env.balance(&vault_key()), before - owed);
    }
}

#[test]
fn set_target_rejects_another_mint() {
    let Scene {
        mut env, fake_mint, ..
    } = scene(Kind::Legacy);
    let authority = env.deployer.insecure_clone();
    fails(
        env.set_target_as(&authority, fake_mint, TARGET + 1),
        HAS_ONE,
    );
    env.set_target(TARGET + 1).unwrap();
}
