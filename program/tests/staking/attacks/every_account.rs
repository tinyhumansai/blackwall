//! Every account of every instruction, wrong in one way at a time. The list comes from
//! `idl/staking.json`, so an instruction or an account that is added later is tried too, and one
//! that loses its check no longer matches.

use super::*;
use serde_json::Value;

/// An instruction that works, and the chain on which it does.
struct Works {
    env: Env,
    ix: Instruction,
    /// Who signs it. Somebody else pays the fee, which would make their account writable.
    signer: Keypair,
    payer: Keypair,
    /// Its accounts in the interface.
    accounts: Vec<Value>,
}

impl Works {
    fn new(env: &Env, name: &str, ix: Instruction, signer: &Keypair, idl: &Value) -> Works {
        let mut env = env.copy();
        let mut all = idl["instructions"].as_array().unwrap().iter();
        let accounts = all.find(|ix| ix["name"] == name).unwrap()["accounts"].clone();
        let works = Works {
            payer: env.wallet(),
            env,
            ix,
            signer: signer.insecure_clone(),
            accounts: accounts.as_array().unwrap().clone(),
        };
        assert_eq!(works.accounts.len(), works.ix.accounts.len());
        works.send(&works.ix, |_| ()).unwrap();
        works
    }

    /// Sends it on a copy of the chain, after `change`.
    fn send(&self, ix: &Instruction, change: impl FnOnce(&mut Env)) -> Outcome {
        let mut env = self.env.copy();
        change(&mut env);
        let signs = ix.accounts.iter().any(|account| account.is_signer);
        let signers = [&self.payer, &self.signer];
        env.send(std::slice::from_ref(ix), &signers[..1 + usize::from(signs)])
    }

    /// Sends it with one account changed, and says what error that gave.
    fn with(&self, i: usize, change: impl FnOnce(&mut Instruction)) -> u32 {
        let mut ix = self.ix.clone();
        change(&mut ix);
        self.refused(i, self.send(&ix, |_| ()))
    }

    /// Sends it after a change to what is in one account.
    fn with_state(&self, i: usize, change: impl FnOnce(&mut Account)) -> u32 {
        self.refused(
            i,
            self.send(&self.ix, |env| {
                let key = self.ix.accounts[i].pubkey;
                let mut account = env.svm.get_account(&key).unwrap();
                change(&mut account);
                env.svm.set_account(key, account).unwrap();
            }),
        )
    }

    fn refused(&self, i: usize, outcome: Outcome) -> u32 {
        match outcome {
            Err((code, _)) => code,
            Ok(_) => panic!("{} {} worked", self.name(i), self.ix.accounts[i].pubkey),
        }
    }

    fn name(&self, i: usize) -> &str {
        self.accounts[i]["name"].as_str().unwrap()
    }

    fn is(&self, i: usize, what: &str) -> bool {
        self.accounts[i][what] == true
    }

    /// What is there before the instruction runs, unless it creates that itself.
    fn account(&self, i: usize) -> Option<Account> {
        let account = self.env.svm.get_account(&self.ix.accounts[i].pubkey);
        account.filter(|account| !account.data.is_empty() || account.executable)
    }

    fn is_program(&self, i: usize) -> bool {
        self.name(i) == "program" || self.name(i).ends_with("_program")
    }
}

/// Every instruction, just before it works.
fn all() -> Vec<Works> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../idl/staking.json");
    let idl: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let mut all = Vec::new();

    let env = Env::new(Kind::Legacy, &[], false);
    let deployer = env.deployer.insecure_clone();
    let args = args::Initialize {
        cooldown_secs: COOLDOWN,
        target: TARGET,
    };
    let ix = instruction(env.initialize_accounts(deployer.pubkey()), args);
    all.push(Works::new(&env, "initialize", ix, &deployer, &idl));

    let Scene {
        mut env,
        thief: user,
        agent,
        ..
    } = scene(Kind::Legacy);
    let authority = env.deployer.insecure_clone();
    env.admin(
        &authority,
        args::ProposeAuthority {
            new_authority: user.pk(),
        },
    )
    .unwrap();
    let admin = staking::accounts::AuthorityOnly {
        authority: authority.pubkey(),
        config: config_key(),
    };
    let id = id_at(env.now(), 1);
    let mut add = |env: &Env, name: &str, ix: Instruction, signer: &Keypair| {
        all.push(Works::new(env, name, ix, signer, &idl));
    };
    let args = args::SetCooldown {
        cooldown_secs: COOLDOWN,
    };
    add(&env, "set_cooldown", instruction(admin, args), &authority);
    let admin = |env: &Env| staking::accounts::AuthorityOnly {
        authority: env.deployer.pubkey(),
        config: config_key(),
    };
    let args = args::SetPaused { paused: true };
    add(
        &env,
        "set_paused",
        instruction(admin(&env), args),
        &authority,
    );
    let args = args::ProposeAuthority {
        new_authority: agent,
    };
    add(
        &env,
        "propose_authority",
        instruction(admin(&env), args),
        &authority,
    );
    let accounts = staking::accounts::AcceptAuthority {
        new_authority: user.pk(),
        config: config_key(),
    };
    let ix = instruction(accounts, args::AcceptAuthority {});
    add(&env, "accept_authority", ix, &user.key);
    let accounts = staking::accounts::SetTarget {
        authority: authority.pubkey(),
        config: config_key(),
        tiny_mint: env.mint,
    };
    let args = args::SetTarget { target: TARGET + 1 };
    add(&env, "set_target", instruction(accounts, args), &authority);
    let accounts = env.set_ram_uri_accounts(authority.pubkey());
    let uri = format!("{}, and longer", staking::RAM_URI);
    let ix = instruction(accounts, args::SetRamUri { uri });
    add(&env, "set_ram_uri", ix, &authority);

    let args = args::MintRam {
        id,
        ram: RAM,
        max_tiny: FUNDS,
    };
    let ix = instruction(env.mint_ram_accounts(&user, id), args);
    add(&env, "mint_ram", ix, &user.key);
    let ix = instruction(env.unlock_accounts(&user, 0), args::Unlock {});
    add(&env, "unlock", ix, &user.key);
    let ix = instruction(env.withdraw_accounts(&user, &agent), args::Withdraw {});
    add(&env, "withdraw", ix, &user.key);
    let ix = instruction(
        env.stake_accounts(&user, &agent),
        args::Stake { amount: RAM },
    );
    add(&env, "stake", ix, &user.key);
    // All four of its accounts are there before, so that something can be wrong with each.
    let other = Pubkey::new_unique();
    env.move_stake(&user, &agent, &other, RAM / 2).unwrap();
    env.move_stake(&user, &other, &agent, RAM / 4).unwrap();
    let accounts = env.move_accounts(&user, &agent, &other);
    let ix = instruction(accounts, args::MoveStake { amount: RAM });
    add(&env, "move_stake", ix, &user.key);
    // Both want what is ready to be taken out first.
    env.unlock(&user, 0).unwrap();
    env.withdraw(&user, &agent).unwrap();
    let args = args::BurnRam {
        ram: RAM,
        min_tiny: 0,
    };
    let ix = instruction(env.burn_ram_accounts(&user, 0), args);
    add(&env, "burn_ram", ix, &user.key);
    let accounts = staking::accounts::Unstake {
        owner: user.pk(),
        config: config_key(),
        position: position_key(&user.pk(), &agent),
    };
    let ix = instruction(accounts, args::Unstake { amount: RAM });
    add(&env, "unstake", ix, &user.key);

    assert_eq!(all.len(), idl["instructions"].as_array().unwrap().len());
    all
}

/// Runs a check on every account of every instruction, and counts how many it was for.
fn each(check: impl Fn(&Works, usize) -> bool) -> usize {
    let all = all();
    let accounts = all
        .iter()
        .flat_map(|works| (0..works.accounts.len()).map(move |i| (works, i)));
    accounts.filter(|(works, i)| check(works, *i)).count()
}

#[test]
fn each_signer_has_to_sign() {
    let tried = each(|works, i| {
        if !works.is(i, "signer") {
            return false;
        }
        let got = works.with(i, |ix| ix.accounts[i].is_signer = false);
        assert_eq!(got, NOT_SIGNER, "{}", works.name(i));
        true
    });
    assert_eq!(tried, 14);
}

/// Anchor doesn't save an account that isn't marked as writable, and says nothing.
#[test]
fn each_account_that_changes_has_to_be_writable() {
    const NOT_WRITABLE: u32 = 2000;
    let tried = each(|works, i| {
        assert_eq!(works.ix.accounts[i].is_writable, works.is(i, "writable"));
        if !works.is(i, "writable") {
            return false;
        }
        let got = works.with(i, |ix| ix.accounts[i].is_writable = false);
        // The runtime refuses to create one there, or to let one pay for others.
        let new = |i| works.is(i, "writable") && works.account(i).is_none();
        let pays = works.is(i, "signer") && (1..works.accounts.len()).any(new);
        let want = if pays || (new(i) && !works.is(i, "signer")) {
            NO_CODE
        } else {
            NOT_WRITABLE
        };
        assert_eq!(got, want, "{}", works.name(i));
        true
    });
    assert_eq!(tried, 47);
}

/// The same account at another address, down to the last byte. No transaction can make one, so
/// nothing but the address is wrong with it.
#[test]
fn each_account_of_the_program_has_to_be_at_its_address() {
    let tried = each(|works, i| {
        if works.accounts[i].get("pda").is_none() {
            return false;
        }
        let copy = Pubkey::new_unique();
        let mut ix = works.ix.clone();
        ix.accounts[i].pubkey = copy;
        let outcome = works.send(&ix, |env| {
            if let Some(account) = works.account(i) {
                env.svm.set_account(copy, account).unwrap();
            }
        });
        let got = works.refused(i, outcome);
        // That one is the associated token program's, which refuses it.
        let want = match works.name(i) {
            "owner_nft" => NO_CODE,
            _ => SEEDS,
        };
        assert_eq!(got, want, "{}", works.name(i));
        true
    });
    assert_eq!(tried, 40);
}

/// The right address, with something of another program there.
#[test]
fn each_account_has_to_belong_to_the_right_program() {
    let tried = each(|works, i| {
        if works.is_program(i) || works.account(i).is_none() {
            return false;
        }
        let got = works.with_state(i, |account| account.owner = Pubkey::new_unique());
        assert_eq!(got, WRONG_OWNER, "{}", works.name(i));
        true
    });
    assert_eq!(tried, 47);
}

/// The right address and program, with another type of account there.
#[test]
fn each_state_has_to_be_of_the_right_type() {
    let tried = each(|works, i| {
        let ours = works.account(i).is_some_and(|a| a.owner == staking::ID);
        if !ours {
            return false;
        }
        let got = works.with_state(i, |account| account.data[0] ^= 1);
        assert_eq!(got, DISCRIMINATOR, "{}", works.name(i));
        true
    });
    assert_eq!(tried, 22);
}

/// Another program, which exists and runs.
#[test]
fn each_program_has_to_be_the_right_one() {
    let tried = each(|works, i| {
        if !works.is_program(i) {
            return false;
        }
        let other = match works.name(i) {
            "associated_token_program" => Kind::Token2022.program(),
            _ => ATA,
        };
        let got = works.with(i, |ix| ix.accounts[i].pubkey = other);
        assert_eq!(got, PROGRAM_ID, "{}", works.name(i));
        true
    });
    assert_eq!(tried, 17);
}

/// `init` must not take over an account that is there, even if it is just as it would make it.
/// None of these can be there yet, so the test puts them there.
#[test]
fn nothing_is_created_over_an_account_that_exists() {
    let mut created = 0;
    for works in all() {
        let mut after = works.env.copy();
        let signers = [&works.payer, &works.signer];
        after
            .send(std::slice::from_ref(&works.ix), &signers)
            .unwrap();
        for i in 0..works.accounts.len() {
            if works.account(i).is_some() || !works.is(i, "writable") || works.is(i, "signer") {
                continue;
            }
            let key = works.ix.accounts[i].pubkey;
            let account = after.svm.get_account(&key).unwrap();
            let outcome = works.send(&works.ix, |env| env.svm.set_account(key, account).unwrap());
            let (_, logs) = outcome.err().unwrap();
            // The associated token program has words of its own for it.
            let why = match works.name(i) {
                "owner_nft" => "IllegalOwner",
                _ => "already in use",
            };
            assert!(logs.contains(why), "{}: {logs}", works.name(i));
            created += 1;
        }
    }
    // The config, two vaults and two mints, and then a lock, its NFT and an account for that.
    assert_eq!(created, 8);
}
