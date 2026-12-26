//! Mints for TINY, good and bad.

use super::*;

/// The two token programs TINY can be under.
#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// The original one.
    Legacy,
    /// The one with extensions, which RAM is always under.
    Token2022,
}

impl Kind {
    /// Its address.
    pub fn program(self) -> Pubkey {
        match self {
            Kind::Legacy => anchor_spl::token::ID,
            Kind::Token2022 => spl_token_2022::ID,
        }
    }
}

/// For tests that must hold under either.
pub const BOTH: [Kind; 2] = [Kind::Legacy, Kind::Token2022];

/// Extensions to put on a test mint. The program accepts only the first.
#[derive(Clone, Copy, Debug)]
pub enum Ext {
    /// A name and a symbol in the mint itself. Harmless.
    Metadata,
    /// Keeps part of every transfer.
    TransferFee,
    /// Calls another program on every transfer.
    TransferHook,
    /// Someone who can move anyone's tokens.
    PermanentDelegate,
    /// Someone who can close the mint.
    CloseAuthority,
    /// Tokens that never move.
    NonTransferable,
    /// New token accounts start frozen.
    DefaultFrozen,
}

impl Ext {
    /// What the token program calls it.
    fn kind(self) -> ExtensionType {
        match self {
            Ext::Metadata => ExtensionType::MetadataPointer,
            Ext::TransferFee => ExtensionType::TransferFeeConfig,
            Ext::TransferHook => ExtensionType::TransferHook,
            Ext::PermanentDelegate => ExtensionType::PermanentDelegate,
            Ext::CloseAuthority => ExtensionType::MintCloseAuthority,
            Ext::NonTransferable => ExtensionType::NonTransferable,
            Ext::DefaultFrozen => ExtensionType::DefaultAccountState,
        }
    }

    /// The instruction that adds it to a mint, before the mint itself is initialized.
    ///
    /// - `program`: Token-2022.
    /// - `mint`: the mint.
    /// - `auth`: whoever the extension gives its power to.
    fn initialize(self, program: &Pubkey, mint: &Pubkey, auth: &Pubkey) -> Instruction {
        let some = Some(*auth);
        match self {
            Ext::Metadata => {
                metadata_pointer::instruction::initialize(program, mint, some, Some(*mint))
            }
            Ext::TransferFee => transfer_fee::instruction::initialize_transfer_fee_config(
                program,
                mint,
                Some(auth),
                Some(auth),
                100,
                1_000,
            ),
            Ext::TransferHook => transfer_hook::instruction::initialize(program, mint, some, None),
            Ext::PermanentDelegate => token_ix::initialize_permanent_delegate(program, mint, auth),
            Ext::CloseAuthority => {
                token_ix::initialize_mint_close_authority(program, mint, Some(auth))
            }
            Ext::NonTransferable => token_ix::initialize_non_transferable_mint(program, mint),
            Ext::DefaultFrozen => {
                default_account_state::instruction::initialize_default_account_state(
                    program,
                    mint,
                    &AccountState::Frozen,
                )
            }
        }
        .unwrap()
    }
}

impl Env {
    /// Creates a mint under the same token program as TINY. Like the real TINY, it has no mint
    /// authority, so its tokens come from `issue_tiny`.
    ///
    /// - `exts`: extensions to put on it.
    /// - `freeze`: whether it has a freeze authority.
    pub fn create_mint(&mut self, exts: &[Ext], freeze: bool) -> Pubkey {
        let program = self.kind.program();
        let types: Vec<ExtensionType> = exts.iter().map(|e| e.kind()).collect();
        let space = if types.is_empty() {
            MintState::LEN
        } else {
            ExtensionType::try_calculate_account_len::<MintState>(&types).unwrap()
        };
        let mint = self.blank(program, space);
        let auth = self.mint_authority.pubkey();
        // A default frozen state needs a freeze authority.
        let freeze = freeze || exts.iter().any(|e| matches!(e, Ext::DefaultFrozen));
        let mut ixs: Vec<Instruction> = exts
            .iter()
            .map(|e| e.initialize(&program, &mint, &auth))
            .collect();
        ixs.push(
            token_ix::initialize_mint2(&program, &mint, &auth, freeze.then_some(&auth), DECIMALS)
                .unwrap(),
        );
        let payer = self.deployer.insecure_clone();
        self.send(&ixs, &[&payer]).unwrap();
        if exts.iter().any(|e| matches!(e, Ext::Metadata)) {
            self.write_metadata(&mint);
        }
        let authority = self.mint_authority.insecure_clone();
        let kind = token_ix::AuthorityType::MintTokens;
        let give_up = token_ix::set_authority(&program, &mint, None, kind, &auth, &[]).unwrap();
        self.send(&[give_up], &[&payer, &authority]).unwrap();
        mint
    }

    /// Gives a mint with the `Metadata` extension a name.
    fn write_metadata(&mut self, mint: &Pubkey) {
        let authority = self.mint_authority.insecure_clone();
        let auth = authority.pubkey();
        let ix = spl_token_metadata_interface::instruction::initialize(
            &self.kind.program(),
            mint,
            &auth,
            mint,
            &auth,
            "Tiny".into(),
            "TINY".into(),
            "https://example.invalid/tiny.json".into(),
        );
        let payer = self.deployer.insecure_clone();
        self.send(&[ix], &[&payer, &authority]).unwrap();
    }
}
