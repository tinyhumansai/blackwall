//! Setting up, and what the authority can do.

use crate::harness::*;

impl Env {
    /// The accounts of `initialize`, all of them right.
    ///
    /// - `authority`: who signs.
    pub fn initialize_accounts(&self, authority: Pubkey) -> staking::accounts::Initialize {
        staking::accounts::Initialize {
            authority,
            config: config_key(),
            tiny_mint: self.mint,
            vault: vault_key(),
            ram_mint: ram_key(),
            ram_vault: ram_vault_key(),
            lock_collection: collection_key(),
            program: staking::ID,
            program_data: program_data_key(),
            tiny_token_program: self.kind.program(),
            ram_token_program: spl_token_2022::ID,
            system_program: SYSTEM,
        }
    }

    /// `initialize`, signed by anyone.
    ///
    /// - `signer`: who signs.
    /// - `cooldown_secs`: the wait in seconds.
    /// - `target`: RAM in base units.
    pub fn initialize_as(&mut self, signer: &Keypair, cooldown_secs: i64, target: u64) -> Outcome {
        let args = staking::instruction::Initialize {
            cooldown_secs,
            target,
        };
        self.call(self.initialize_accounts(signer.pubkey()), args, signer)
    }

    /// `initialize`, signed by the deployer.
    pub fn initialize(&mut self, cooldown_secs: i64, target: u64) -> Outcome {
        let deployer = self.deployer.insecure_clone();
        self.initialize_as(&deployer, cooldown_secs, target)
    }

    /// Any instruction for the authority alone.
    ///
    /// - `signer`: who signs, the authority or not.
    /// - `args`: which instruction, from `staking::instruction`.
    pub fn admin(&mut self, signer: &Keypair, args: impl InstructionData) -> Outcome {
        let accounts = staking::accounts::AuthorityOnly {
            authority: signer.pubkey(),
            config: config_key(),
        };
        self.call(accounts, args, signer)
    }

    /// `set_paused`, signed by the deployer. It must work.
    pub fn pause(&mut self, paused: bool) {
        let authority = self.deployer.insecure_clone();
        self.admin(&authority, staking::instruction::SetPaused { paused })
            .unwrap();
    }

    /// `set_target`.
    ///
    /// - `signer`: who signs, the authority or not.
    /// - `mint`: which mint to pass as TINY.
    /// - `target`: RAM in base units.
    pub fn set_target_as(&mut self, signer: &Keypair, mint: Pubkey, target: u64) -> Outcome {
        let accounts = staking::accounts::SetTarget {
            authority: signer.pubkey(),
            config: config_key(),
            tiny_mint: mint,
        };
        self.call(accounts, staking::instruction::SetTarget { target }, signer)
    }

    /// `set_target`, signed by the deployer.
    pub fn set_target(&mut self, target: u64) -> Outcome {
        let authority = self.deployer.insecure_clone();
        self.set_target_as(&authority, self.mint, target)
    }

    /// The accounts of `set_ram_uri`, all of them right.
    ///
    /// - `authority`: who signs and pays.
    pub fn set_ram_uri_accounts(&self, authority: Pubkey) -> staking::accounts::SetRamUri {
        staking::accounts::SetRamUri {
            authority,
            config: config_key(),
            ram_mint: ram_key(),
            ram_token_program: spl_token_2022::ID,
            system_program: SYSTEM,
        }
    }

    /// `set_ram_uri`.
    ///
    /// - `signer`: who signs, the authority or not.
    /// - `mint`: which mint to pass as RAM's.
    /// - `uri`: the new link.
    pub fn set_ram_uri_as(&mut self, signer: &Keypair, mint: Pubkey, uri: &str) -> Outcome {
        let mut accounts = self.set_ram_uri_accounts(signer.pubkey());
        accounts.ram_mint = mint;
        let uri = uri.to_string();
        self.call(accounts, staking::instruction::SetRamUri { uri }, signer)
    }

    /// `set_ram_uri`, signed by the deployer.
    pub fn set_ram_uri(&mut self, uri: &str) -> Outcome {
        let authority = self.deployer.insecure_clone();
        self.set_ram_uri_as(&authority, ram_key(), uri)
    }

    /// `accept_authority`, signed by `signer`.
    pub fn accept(&mut self, signer: &Keypair) -> Outcome {
        let accounts = staking::accounts::AcceptAuthority {
            new_authority: signer.pubkey(),
            config: config_key(),
        };
        self.call(accounts, staking::instruction::AcceptAuthority {}, signer)
    }
}
