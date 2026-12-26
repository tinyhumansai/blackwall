//! Which mints can be TINY.

use super::*;

/// No instruction gives a mint other decimals, so this writes them into its account.
#[test]
fn tiny_must_have_the_decimals_the_curve_assumes() {
    const DECIMALS_OFFSET: usize = 44;
    let mut env = Env::new(Kind::Token2022, &[Ext::Metadata], false);
    let mut mint = env.svm.get_account(&env.mint).unwrap();
    assert_eq!(mint.data[DECIMALS_OFFSET], DECIMALS);
    mint.data[DECIMALS_OFFSET] = 9;
    env.svm.set_account(env.mint, mint).unwrap();
    fails(
        env.initialize(COOLDOWN, TARGET),
        code(StakingError::UnsupportedMint),
    );
}

/// One extension at a time, then a freeze authority. Nothing is created when it is
/// refused.
#[test]
fn mints_that_could_touch_the_vault_are_rejected() {
    let unsupported = code(StakingError::UnsupportedMint);
    for ext in [
        Ext::TransferFee,
        Ext::TransferHook,
        Ext::PermanentDelegate,
        Ext::CloseAuthority,
        Ext::NonTransferable,
        Ext::DefaultFrozen,
    ] {
        let mut env = Env::new(Kind::Token2022, &[ext], false);
        let (got, text) = env
            .initialize(COOLDOWN, TARGET)
            .expect_err(&format!("{ext:?} accepted"));
        assert_eq!(got, unsupported, "{ext:?}: {text}");
        assert!(env.svm.get_account(&config_key()).is_none());
    }
    // A harmless extension does not excuse a harmful one.
    let mut env = Env::new(Kind::Token2022, &[Ext::Metadata, Ext::TransferFee], false);
    fails(env.initialize(COOLDOWN, TARGET), unsupported);
    for kind in BOTH {
        let mut env = Env::new(kind, &[], true);
        fails(env.initialize(COOLDOWN, TARGET), unsupported);
    }
    // A plain Token-2022 mint is fine.
    Env::new(Kind::Token2022, &[], false)
        .initialize(COOLDOWN, TARGET)
        .unwrap();
}

/// The target is limited by half of all TINY, which means nothing if there can be more.
#[test]
fn a_mint_that_can_still_make_tiny_is_rejected() {
    for kind in BOTH {
        let mut env = Env::new(kind, &[], false);
        let mut mint = env.svm.get_account(&env.mint).unwrap();
        // An optional address: 1 for "there is one", then the address.
        mint.data[..4].copy_from_slice(&1u32.to_le_bytes());
        mint.data[4..36].copy_from_slice(env.mint_authority.pubkey().as_ref());
        env.svm.set_account(env.mint, mint).unwrap();
        fails(
            env.initialize(COOLDOWN, TARGET),
            code(StakingError::UnsupportedMint),
        );
    }
}
