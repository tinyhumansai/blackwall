//! The chain: setting it up, sending transactions, and time.

use super::*;

/// The program as `anchor build` left it. The tests run that file and not the sources, so
/// build first.
fn program_bytes() -> Vec<u8> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../target/deploy/staking.so");
    std::fs::read(path).unwrap_or_else(|e| {
        panic!("cannot read {path}: {e}. Run `anchor build --ignore-keys` first.")
    })
}

/// A chain with the program on it.
pub struct Env {
    /// The chain itself, for what the methods here don't cover.
    pub svm: LiteSVM,
    /// Which token program TINY is under. RAM is always under Token-2022.
    pub kind: Kind,
    /// The upgrade authority, and the authority once initialized.
    pub deployer: Keypair,
    /// The mint of TINY.
    pub mint: Pubkey,
    /// Set up the mint of TINY, and gave up minting any. Holds the treasury.
    pub mint_authority: Keypair,
    /// The mint authority's own TINY.
    pub treasury: Pubkey,
}

impl Env {
    /// A deployed, uninitialized program and a TINY mint.
    ///
    /// - `kind`: which token program TINY is under.
    /// - `exts`: extensions to put on the mint. Only `Metadata` is accepted by the
    ///   program.
    /// - `freeze`: whether the mint has a freeze authority.
    pub fn new(kind: Kind, exts: &[Ext], freeze: bool) -> Env {
        let mut svm = LiteSVM::new();
        let deployer = Keypair::new();
        svm.airdrop(&deployer.pubkey(), 10_000_000_000).unwrap();
        svm.add_program(staking::ID, &program_bytes()).unwrap();

        // litesvm deploys with no upgrade authority; make it the deployer.
        let data_key = program_data_key();
        let mut data = svm.get_account(&data_key).unwrap();
        data.data[12] = 1;
        data.data[13..45].copy_from_slice(deployer.pubkey().as_ref());
        svm.set_account(data_key, data).unwrap();
        #[cfg(coverage)]
        native::install(&mut svm);

        let mut clock: Clock = svm.get_sysvar();
        clock.unix_timestamp = START;
        svm.set_sysvar(&clock);

        let mut env = Env {
            svm,
            kind,
            deployer,
            mint: Pubkey::default(),
            mint_authority: Keypair::new(),
            treasury: Pubkey::default(),
        };
        env.mint = env.create_mint(exts, freeze);
        // The other kinds are only there to be refused.
        if exts.iter().all(|e| matches!(e, Ext::Metadata)) {
            env.treasury = env.tiny_account(&env.mint_authority.pubkey());
            env.issue_tiny(env.treasury, TINY_SUPPLY);
        }
        env
    }

    /// A copy of the program at another address, as anyone can deploy one, and the account with
    /// its code.
    ///
    /// - `upgrader`: who can upgrade that one.
    pub fn deploy_their_own(&mut self, upgrader: Pubkey) -> (Pubkey, Pubkey) {
        let loader = anchor_lang::solana_program::bpf_loader_upgradeable::ID;
        let program = Pubkey::new_unique();
        let (code, _) = Pubkey::find_program_address(&[program.as_ref()], &loader);
        // The loader writes the kind of account first. Then a program has the address of its
        // code, and with that are a slot and who can upgrade it.
        let mut account = self.svm.get_account(&program_data_key()).unwrap();
        account.data[13..45].copy_from_slice(upgrader.as_ref());
        self.svm.set_account(code, account.clone()).unwrap();
        account.data = [&2u32.to_le_bytes(), code.as_ref()].concat();
        account.executable = true;
        self.svm.set_account(program, account).unwrap();
        (program, code)
    }

    /// Initialized, with `COOLDOWN` and `TARGET`.
    ///
    /// - `kind`: which token program TINY is under. Under Token-2022 it has metadata.
    pub fn ready(kind: Kind) -> Env {
        let exts: &[Ext] = match kind {
            Kind::Legacy => &[],
            Kind::Token2022 => &[Ext::Metadata],
        };
        let mut env = Env::new(kind, exts, false);
        env.initialize(COOLDOWN, TARGET).unwrap();
        env
    }

    /// The same chain once more. What happens on one doesn't happen on the other.
    pub fn copy(&self) -> Env {
        Env {
            svm: self.svm.clone(),
            kind: self.kind,
            deployer: self.deployer.insecure_clone(),
            mint: self.mint,
            mint_authority: self.mint_authority.insecure_clone(),
            treasury: self.treasury,
        }
    }

    /// Sends a transaction. The first signer pays the fee.
    ///
    /// Unless `ixs` says how many compute units it may use, it gets as many as a transaction can.
    /// With the default, a mint fails now and then for an unlucky wallet.
    ///
    /// - `ixs`: its instructions, which all happen or none.
    /// - `signers`: everyone who has to sign.
    pub fn send(&mut self, ixs: &[Instruction], signers: &[&Keypair]) -> Outcome {
        self.svm.expire_blockhash();
        let mut ixs = ixs.to_vec();
        if ixs.iter().all(|ix| ix.program_id != BUDGET) {
            // Last, so that the others keep their place.
            ixs.push(limit(1_400_000));
        }
        let message = Message::new(&ixs, Some(&signers[0].pubkey()));
        let tx = Transaction::new(signers, message, self.svm.latest_blockhash());
        self.svm.send_transaction(tx).map_err(|failed| {
            let text = format!("{:?}: {}", failed.err, failed.meta.logs.join("\n"));
            let code = text
                .split_once("Custom(")
                .and_then(|(_, rest)| rest.split_once(')'))
                .and_then(|(code, _)| code.parse().ok())
                .unwrap_or(NO_CODE);
            (code, text)
        })
    }

    /// Sends one instruction of the staking program.
    ///
    /// - `accounts`: from `staking::accounts`.
    /// - `args`: from `staking::instruction`.
    /// - `signer`: the one who signs and pays the fee.
    pub fn call(
        &mut self,
        accounts: impl ToAccountMetas,
        args: impl InstructionData,
        signer: &Keypair,
    ) -> Outcome {
        self.send(&[instruction(accounts, args)], &[signer])
    }

    /// Lets `secs` pass.
    pub fn wait(&mut self, secs: i64) {
        self.warp(self.now() + secs);
    }

    /// Sets the time to `to`, in Unix seconds.
    pub fn warp(&mut self, to: i64) {
        let mut clock: Clock = self.svm.get_sysvar();
        clock.unix_timestamp = to;
        self.svm.set_sysvar(&clock);
    }

    /// The time in Unix seconds.
    pub fn now(&self) -> i64 {
        self.svm.get_sysvar::<Clock>().unix_timestamp
    }

    /// Nothing is left of an account, not even rent.
    pub fn is_gone(&self, key: &Pubkey) -> bool {
        self.svm
            .get_account(key)
            .is_none_or(|a| a.lamports == 0 && a.data.is_empty())
    }

    /// SOL in an account, in lamports. 0 if there is none.
    pub fn lamports(&self, key: &Pubkey) -> u64 {
        self.svm.get_account(key).map_or(0, |a| a.lamports)
    }
}

/// One instruction of the staking program.
pub fn instruction(accounts: impl ToAccountMetas, args: impl InstructionData) -> Instruction {
    Instruction {
        program_id: staking::ID,
        accounts: accounts.to_account_metas(None),
        data: args.data(),
    }
}
