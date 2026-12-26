//! Token accounts, and moving tokens around the staking program.

use super::*;

impl Env {
    /// Creates an account of zeroed bytes with plenty of SOL, owned by a token program.
    ///
    /// - `program`: that token program.
    /// - `space`: how many bytes.
    pub(super) fn blank(&mut self, program: Pubkey, space: usize) -> Pubkey {
        let key = Pubkey::new_unique();
        let account = Account {
            // Plenty, so that token metadata can grow the mint.
            lamports: 1_000_000_000,
            data: vec![0; space],
            owner: program,
            executable: false,
            rent_epoch: 0,
        };
        self.svm.set_account(key, account).unwrap();
        key
    }

    /// Creates an empty token account.
    ///
    /// - `program`: the mint's token program.
    /// - `mint`: of which token.
    /// - `owner`: whose.
    pub fn token_account(&mut self, program: Pubkey, mint: Pubkey, owner: &Pubkey) -> Pubkey {
        let key = self.blank(program, TokenState::LEN);
        let ix = token_ix::initialize_account3(&program, &key, &mint, owner).unwrap();
        let payer = self.deployer.insecure_clone();
        self.send(&[ix], &[&payer]).unwrap();
        key
    }

    /// An empty TINY account of `owner`'s.
    pub fn tiny_account(&mut self, owner: &Pubkey) -> Pubkey {
        self.token_account(self.kind.program(), self.mint, owner)
    }

    /// An empty RAM account of `owner`'s.
    pub fn ram_account(&mut self, owner: &Pubkey) -> Pubkey {
        self.token_account(spl_token_2022::ID, ram_key(), owner)
    }

    /// An account that refuses to be spent from inside another program, and to receive
    /// without a memo, for which there is `memo_ix`.
    ///
    /// - `mint`: a Token-2022 mint.
    /// - `owner`: whose.
    pub fn guarded_account(&mut self, mint: Pubkey, owner: &Keypair) -> Pubkey {
        let program = spl_token_2022::ID;
        let types = [ExtensionType::CpiGuard, ExtensionType::MemoTransfer];
        let space = ExtensionType::try_calculate_account_len::<TokenState>(&types).unwrap();
        let key = self.blank(program, space);
        let pk = owner.pubkey();
        let ixs = [
            token_ix::initialize_account3(&program, &key, &mint, &pk).unwrap(),
            cpi_guard::instruction::enable_cpi_guard(&program, &key, &pk, &[]).unwrap(),
            memo_transfer::instruction::enable_required_transfer_memos(&program, &key, &pk, &[])
                .unwrap(),
        ];
        self.send(&ixs, &[owner]).unwrap();
        key
    }

    /// Gives the account `to` another `amount` base units of TINY. Nobody can mint any, so
    /// this writes it into the account and into the mint's supply.
    pub fn issue_tiny(&mut self, to: Pubkey, amount: u64) {
        const SUPPLY: usize = 36;
        const BALANCE: usize = 64;
        for (key, offset) in [(self.mint, SUPPLY), (to, BALANCE)] {
            let mut account = self.svm.get_account(&key).unwrap();
            let bytes = &mut account.data[offset..offset + 8];
            let before = u64::from_le_bytes((&*bytes).try_into().unwrap());
            bytes.copy_from_slice(&(before + amount).to_le_bytes());
            self.svm.set_account(key, account).unwrap();
        }
    }

    /// Burns `amount` base units of TINY that aren't in the program, which lowers its supply.
    pub fn burn_treasury(&mut self, amount: u64) {
        let owner = self.mint_authority.insecure_clone();
        let ix = token_ix::burn(
            &self.kind.program(),
            &self.treasury,
            &self.mint,
            &owner.pubkey(),
            &[],
            amount,
        )
        .unwrap();
        let payer = self.deployer.insecure_clone();
        self.send(&[ix], &[&payer, &owner]).unwrap();
    }

    /// Moves RAM to another user, `amount` in base units. As far as the program can tell,
    /// a sale.
    pub fn send_ram(&mut self, from: &User, to: &User, amount: u64) {
        self.donate_ram(from, to.ram, amount);
    }

    /// Moves RAM to any RAM account, without telling the staking program. `amount` is in
    /// base units.
    pub fn donate_ram(&mut self, from: &User, to: Pubkey, amount: u64) {
        let program = spl_token_2022::ID;
        self.transfer(program, ram_key(), &from.key, from.ram, to, amount);
    }

    /// Moves TINY to any TINY account, without telling the staking program. `amount` is
    /// in base units.
    pub fn donate_tiny(&mut self, from: &User, to: Pubkey, amount: u64) {
        self.transfer(
            self.kind.program(),
            self.mint,
            &from.key,
            from.tiny,
            to,
            amount,
        );
    }

    /// A plain transfer, signed by the owner.
    ///
    /// - `program`, `mint`: which token.
    /// - `owner`: whose tokens.
    /// - `from`, `to`: token accounts.
    /// - `amount`: how much, in base units.
    fn transfer(
        &mut self,
        program: Pubkey,
        mint: Pubkey,
        owner: &Keypair,
        from: Pubkey,
        to: Pubkey,
        amount: u64,
    ) {
        let owner_key = owner.pubkey();
        let ix = token_ix::transfer_checked(
            &program,
            &from,
            &mint,
            &to,
            &owner_key,
            &[],
            amount,
            DECIMALS,
        )
        .unwrap();
        self.send(&[ix], &[owner]).unwrap();
    }

    /// Burns RAM through the token program, without telling the staking program. `amount`
    /// is in base units.
    pub fn burn_directly(&mut self, user: &User, amount: u64) {
        let ix = token_ix::burn(
            &spl_token_2022::ID,
            &user.ram,
            &ram_key(),
            &user.pk(),
            &[],
            amount,
        )
        .unwrap();
        self.send(&[ix], &[&user.key]).unwrap();
    }
}

/// A memo, which has to come right before a transfer to an account that asks for one.
pub fn memo_ix() -> Instruction {
    Instruction {
        program_id: Pubkey::from_str_const("MemoSq4gqABAXKb96qnH8TysNcWxMyWCqXgDLGmfcHr"),
        accounts: vec![],
        data: b"RAM".to_vec(),
    }
}
