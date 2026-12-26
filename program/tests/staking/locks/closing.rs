//! Reusing a lock's id, before it closes and after. `nft/closing.rs` has the rest.

use super::*;

#[test]
fn a_mint_never_reuses_an_open_lock() {
    let mut env = Env::ready(Kind::Legacy);
    let user = env.minter(5 * RAM);
    let owner = user.pk();
    let before = env.lock(&owner, 0);
    assert!(env.mint_ram(&user, 0, RAM, FUNDS).is_err());
    // Not even once everything in it is cooling down.
    env.burn_ram(&user, 0, 5 * RAM, 0).unwrap();
    assert!(env.mint_ram(&user, 0, RAM, FUNDS).is_err());
    assert_eq!(env.lock(&owner, 0).pending, before.locked);
    // Other ids are free, and so is the same id for someone else.
    env.mint_ram(&user, 1, RAM, FUNDS).unwrap();
    env.minter(RAM);
}

/// Everything someone could put after the closing `unlock` in one transaction.
#[test]
fn a_closed_lock_stays_closed() {
    for kind in BOTH {
        let mut env = Env::ready(kind);
        let user = env.minter(2 * RAM);
        env.minter(RAM);
        env.mint_ram(&user, 1, RAM, FUNDS).unwrap();
        let (owner, key) = (user.pk(), lock_key(&user.pk(), 0));
        env.burn_ram(&user, 0, 2 * RAM, 0).unwrap();
        env.wait(COOLDOWN);

        let unlock = instruction(env.unlock_accounts(&user, 0), args::Unlock {});
        let burn = instruction(
            env.burn_ram_accounts(&user, 0),
            args::BurnRam {
                ram: 1,
                min_tiny: 0,
            },
        );
        let gift = system_instruction::transfer(&owner, &key, 10_000_000);
        // Paid twice, or burned against, with rent put back in between.
        for (attack, want) in [
            (vec![unlock.clone(), unlock.clone()], NOT_INITIALIZED),
            (
                vec![unlock.clone(), gift.clone(), unlock.clone()],
                WRONG_OWNER,
            ),
            (vec![unlock.clone(), gift.clone(), burn], WRONG_OWNER),
        ] {
            let vault = env.balance(&vault_key());
            fails(env.send(&attack, &[&user.key]), want);
            assert_eq!(env.balance(&vault_key()), vault);
        }

        // Its id opens a new lock, with nothing of the old one, gift or not.
        let tiny = price(&env, RAM);
        let mint = args::MintRam {
            id: 0,
            ram: RAM,
            max_tiny: tiny,
        };
        let mint = instruction(env.mint_ram_accounts(&user, 0), mint);
        env.send(&[unlock, gift, mint], &[&user.key]).unwrap();
        let lock = env.lock(&owner, 0);
        assert_eq!((lock.locked, lock.minted), (tiny, RAM));
        assert_eq!((lock.pending, lock.unlock_at), (0, 0));
        fails(env.unlock(&user, 0), code(StakingError::ZeroAmount));
        env.burn_ram(&user, 0, RAM, 0).unwrap();
        env.wait(COOLDOWN);
        env.unlock(&user, 0).unwrap();
        assert!(env.is_gone(&key));
        assert_eq!(env.balance(&user.tiny), FUNDS - env.lock(&owner, 1).locked);
    }
}
