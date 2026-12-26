//! `initialize`, on chains where it hasn't run yet: by the wrong people, with wrong numbers and
//! mints, and with one wrong account. Then once more after it worked.

use std::cell::RefCell;

use anchor_lang::prelude::AccountMeta;

use staking::{MAX_COOLDOWN_SECS, MIN_COOLDOWN_SECS, MIN_TARGET};

use super::{
    super::price_rules::price,
    check::{check_collection, check_ram_mint},
    *,
};
use StakingError as E;

/// The mints that `Env` can make, and whether the program should take them.
const MINTS: [(Kind, &[Ext], bool, bool); 11] = [
    (Kind::Legacy, &[], false, true),
    (Kind::Token2022, &[Ext::Metadata], false, true),
    (Kind::Token2022, &[], false, true),
    (Kind::Legacy, &[], true, false),
    (Kind::Token2022, &[Ext::Metadata], true, false),
    (Kind::Token2022, &[Ext::TransferFee], false, false),
    (Kind::Token2022, &[Ext::TransferHook], false, false),
    (Kind::Token2022, &[Ext::PermanentDelegate], false, false),
    (Kind::Token2022, &[Ext::CloseAuthority], false, false),
    (Kind::Token2022, &[Ext::NonTransferable], false, false),
    (Kind::Token2022, &[Ext::DefaultFrozen], false, false),
];

thread_local! {
    /// Set up once, then copied for every input.
    static CHAINS: RefCell<[Option<Chain>; MINTS.len()]> = const { RefCell::new([const { None }; MINTS.len()]) };
}

struct Chain {
    env: Env,
    /// Somebody with a program of their own, and that program's data account, which says so.
    thief: Keypair,
    their_program: Pubkey,
    their_data: Pubkey,
}

impl Chain {
    fn new((kind, exts, freeze, _): (Kind, &[Ext], bool, bool)) -> Chain {
        let mut env = Env::new(kind, exts, freeze);
        let svm = std::mem::take(&mut env.svm);
        let svm = svm.with_log_bytes_limit(None);
        env.svm = svm.with_sigverify(false).with_transaction_history(0);
        let thief = env.wallet();
        let (their_program, their_data) = env.deploy_their_own(thief.pubkey());
        Chain {
            env,
            thief,
            their_program,
            their_data,
        }
    }

    fn copy(&self) -> Chain {
        Chain {
            env: self.env.copy(),
            thief: self.thief.insecure_clone(),
            ..*self
        }
    }
}

/// The highest target that takes at most half of this much TINY.
fn highest_target(supply: u64) -> u64 {
    let half = |tiny: u64| tiny <= supply / 2;
    let fits = |target| staking::curve::cost(0, target, target).is_ok_and(half);
    let (mut low, mut high) = (0, 1 << 43);
    while high - low > 1 {
        let middle = low + (high - low) / 2;
        match fits(middle) {
            true => low = middle,
            false => high = middle,
        }
    }
    // The program's own curve found it, which is quick, and the exact one agrees.
    let exact = |target| price(0, target, target).is_some_and(half);
    assert!((low == 0 || exact(low)) && !exact(high));
    low
}

/// One of these, or one less or more.
fn near(bytes: &mut Bytes, numbers: [i128; 2]) -> i128 {
    numbers[bytes.below(2)] - 1 + bytes.below(3) as i128
}

pub fn run(bytes: &mut Bytes) -> Seen {
    let which = bytes.below(2 * MINTS.len());
    // Mostly one that works.
    let which = if which < MINTS.len() {
        which
    } else {
        which % 3
    };
    let mut chain = CHAINS.with_borrow_mut(|chains| {
        chains[which]
            .get_or_insert_with(|| Chain::new(MINTS[which]))
            .copy()
    });
    let mut good = MINTS[which].3;
    good &= !spoil(&mut chain.env, bytes);

    let supply = chain.env.data(&chain.env.mint)[36..44].try_into().unwrap();
    let highest = highest_target(u64::from_le_bytes(supply));

    let mut seen = Seen::new();
    let mut done = false;
    for _ in 0..12 {
        if bytes.0.is_empty() {
            break;
        }
        let outcome = attempt(&mut chain, bytes, good, highest, &mut done);
        *seen.entry(format!("Initialize {outcome}")).or_default() += 1;
    }
    seen
}

/// Changes the mint in a way that no instruction could, now and then. Says if it is worse.
fn spoil(env: &mut Env, bytes: &mut Bytes) -> bool {
    let mut mint = env.svm.get_account(&env.mint).unwrap();
    let before = mint.data.clone();
    match bytes.below(8) {
        // Its decimals.
        0 => mint.data[44] = bytes.byte() as u8,
        // Whoever can make more.
        1 => {
            mint.data[..4].copy_from_slice(&1u32.to_le_bytes());
            mint.data[4..36].copy_from_slice(env.mint_authority.pubkey().as_ref());
        }
        // How much there is. That is never wrong by itself.
        2 => {
            mint.data[36..44].copy_from_slice(&bytes.word().to_le_bytes());
            env.svm.set_account(env.mint, mint).unwrap();
            return false;
        }
        _ => return false,
    }
    let worse = mint.data != before;
    env.svm.set_account(env.mint, mint).unwrap();
    worse
}

fn attempt(
    chain: &mut Chain,
    bytes: &mut Bytes,
    good: bool,
    highest: u64,
    done: &mut bool,
) -> String {
    let Chain {
        env,
        thief,
        their_program,
        their_data,
    } = chain;
    let cooldown_secs = match bytes.below(8) {
        0 | 1 => near(bytes, [MIN_COOLDOWN_SECS.into(), MAX_COOLDOWN_SECS.into()]) as i64,
        2 => bytes.word() as i64,
        _ => COOLDOWN,
    };
    let target = match bytes.below(8) {
        0..=2 => near(bytes, [MIN_TARGET.into(), i128::from(highest.max(1))]) as u64,
        4 => bytes.below(3) as u64,
        3 => bytes.amount(highest),
        _ => MIN_TARGET + highest.saturating_sub(MIN_TARGET) / 2,
    };
    if bytes.below(8) == 0 {
        // SOL where an account is going to be stops nothing.
        let new = [
            config_key(),
            vault_key(),
            ram_key(),
            ram_vault_key(),
            collection_key(),
        ];
        env.svm.airdrop(&new[bytes.below(5)], 1_000_000).unwrap();
    }

    let deployer = env.deployer.insecure_clone();
    let mut accounts = env.initialize_accounts(deployer.pubkey());
    let mut signer = &deployer;
    let mut forged = true;
    match bytes.below(16) {
        0 | 1 => {
            // The thief, who can prove that they may upgrade a program: another one.
            (accounts.authority, signer) = (thief.pubkey(), &*thief);
            let shown = bytes.below(6);
            if shown & 1 == 1 {
                accounts.program_data = *their_data;
            }
            if shown & 2 == 2 {
                accounts.program = *their_program;
            }
        }
        2 => accounts.program_data = *their_data,
        3 => accounts.program = *their_program,
        _ => forged = false,
    }
    let args = staking::instruction::Initialize {
        cooldown_secs,
        target,
    };
    let mut ix = instruction(accounts, args);
    if bytes.below(4) == 0 {
        forged = true;
        let (slot, copy) = (bytes.below(ix.accounts.len()), Pubkey::new_unique());
        let account = &mut ix.accounts[slot];
        match bytes.below(4) {
            0 if slot > 0 => account.is_writable = !account.is_writable,
            1 => {
                (account.is_signer, signer) = (false, &*thief);
                ix.accounts[0].is_signer = false;
            }
            2 if slot > 0 => {
                // The right account at a wrong address. For TINY that is just another mint.
                if account.pubkey == env.mint {
                    return "nothing".into();
                }
                if let Some(real) = env.svm.get_account(&account.pubkey) {
                    env.svm.set_account(copy, real).unwrap();
                }
                account.pubkey = copy;
            }
            _ => {
                let others = [
                    env.treasury,
                    env.mint_authority.pubkey(),
                    ATA,
                    BOTH[usize::from(env.kind == Kind::Legacy)].program(),
                    config_key(),
                    ram_key(),
                ];
                let other = others[bytes.below(others.len())];
                if slot == 0 || other == account.pubkey {
                    return "nothing".into();
                }
                account.pubkey = other;
            }
        }
        // More rights than it asks for do no harm.
        let real = env
            .initialize_accounts(signer.pubkey())
            .to_account_metas(None);
        let harmless = |(real, fake): (&AccountMeta, &AccountMeta)| {
            real.pubkey == fake.pubkey
                && real.is_signer == fake.is_signer
                && real.is_writable <= fake.is_writable
        };
        if signer.pubkey() == deployer.pubkey() && real.iter().zip(&ix.accounts).all(harmless) {
            forged = false;
        }
    }

    let want = if forged || *done {
        Err(ANY)
    } else if !(MIN_COOLDOWN_SECS..=MAX_COOLDOWN_SECS).contains(&cooldown_secs) {
        Err(code(E::BadCooldown))
    } else if !good {
        Err(code(E::UnsupportedMint))
    } else if target < MIN_TARGET {
        Err(code(E::TargetTooLow))
    } else if target > highest {
        Err(code(E::TargetTooHigh))
    } else {
        Ok(())
    };
    let text = format!("{ix:?} with {cooldown_secs} and {target}");
    match (env.send(&[ix], &[signer]), want) {
        (Ok(_), Ok(())) => {
            *done = true;
            check(env, cooldown_secs, target);
            "ok".into()
        }
        (Err(_), Err(ANY)) if *done => "again".into(),
        (Err(_), Err(ANY)) => "forged".into(),
        (Err((got, _)), Err(want)) if got == want => want.to_string(),
        (got, want) => panic!("{text}: want {want:?}, got {got:?}"),
    }
}

/// Everything that it creates.
fn check(env: &Env, cooldown_secs: i64, target: u64) {
    let config = env.config();
    assert_eq!(config.authority, env.deployer.pubkey());
    assert_eq!(config.pending_authority, None);
    assert_eq!(config.tiny_mint, env.mint);
    assert_eq!(
        (config.cooldown_secs, config.target),
        (cooldown_secs, target)
    );
    assert_eq!((config.target_set_at, config.total_staked), (env.now(), 0));
    assert!(!config.paused);
    check_ram_mint(env, staking::RAM_URI);
    check_collection(env, 0);
    for (vault, mint, program) in [
        (vault_key(), env.mint, env.kind.program()),
        (ram_vault_key(), ram_key(), spl_token_2022::ID),
    ] {
        let account = env.svm.get_account(&vault).unwrap();
        assert_eq!(account.owner, program);
        let tokens = StateWithExtensions::<TokenState>::unpack(&account.data).unwrap();
        let state = tokens.base;
        assert_eq!((state.mint, state.owner), (mint, config_key()));
        assert!(state.delegate.is_none() && state.close_authority.is_none());
        assert_eq!(state.amount, 0);
    }
}
