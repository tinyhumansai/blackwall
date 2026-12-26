//! What holders and marketplaces do with a lock's NFT, through the token programs only. The
//! staking program is told nothing.

use super::*;

impl Env {
    /// Creates `owner`'s associated token account for an NFT, unless it is there. Anyone can,
    /// and `payer` does.
    pub fn open_nft_account(&mut self, payer: &User, owner: &Pubkey, nft: &Pubkey) -> Pubkey {
        let ix = open_nft_ix(&payer.pk(), owner, nft);
        self.send(&[ix], &[&payer.key]).unwrap();
        nft_account(owner, nft)
    }

    /// Moves an NFT between two associated token accounts, creating the second. A sale, as far
    /// as the staking program can tell.
    pub fn send_nft(&mut self, from: &User, to: &User, nft: &Pubkey) {
        let ixs = [
            open_nft_ix(&from.pk(), &to.pk(), nft),
            send_nft_ix(from, &nft_account(&to.pk(), nft), nft),
        ];
        self.send(&ixs, &[&from.key]).unwrap();
    }

    /// Lets `delegate` move the NFT, as a marketplace asks for when it lists one.
    pub fn list_nft(&mut self, holder: &User, nft: &Pubkey, delegate: &Pubkey) {
        let account = nft_account(&holder.pk(), nft);
        let ix = token_ix::approve(
            &spl_token_2022::ID,
            &account,
            delegate,
            &holder.pk(),
            &[],
            1,
        );
        self.send(&[ix.unwrap()], &[&holder.key]).unwrap();
    }

    /// Takes back what `list_nft` gave.
    pub fn unlist_nft(&mut self, holder: &User, nft: &Pubkey) {
        let account = nft_account(&holder.pk(), nft);
        let ix = token_ix::revoke(&spl_token_2022::ID, &account, &holder.pk(), &[]);
        self.send(&[ix.unwrap()], &[&holder.key]).unwrap();
    }

    /// Makes an NFT that looks just like another: same name, symbol and uri, and the config
    /// PDA as the one who may update them. Naming it takes no signature.
    ///
    /// - `maker`: who makes it and gets it.
    /// - `nft`: the one to copy.
    ///
    /// Returns its mint and the maker's token account.
    pub fn copy_nft(&mut self, maker: &User, nft: &Pubkey) -> (Pubkey, Pubkey) {
        let data = self.data(nft);
        let state = StateWithExtensions::<MintState>::unpack(&data).unwrap();
        let like = state.get_variable_len_extension::<TokenMetadata>().unwrap();

        let (program, pk) = (spl_token_2022::ID, maker.pk());
        let types = [ExtensionType::MetadataPointer];
        let space = ExtensionType::try_calculate_account_len::<MintState>(&types).unwrap();
        let mint = self.blank(program, space);
        let ixs = [
            metadata_pointer::instruction::initialize(&program, &mint, None, Some(mint)).unwrap(),
            token_ix::initialize_mint2(&program, &mint, &pk, None, 0).unwrap(),
            spl_token_metadata_interface::instruction::initialize(
                &program,
                &mint,
                &config_key(),
                &mint,
                &pk,
                like.name,
                like.symbol,
                like.uri,
            ),
        ];
        self.send(&ixs, &[&maker.key]).unwrap();
        let tokens = self.token_account(program, mint, &pk);
        let ix = token_ix::mint_to(&program, &mint, &tokens, &pk, &[], 1).unwrap();
        self.send(&[ix], &[&maker.key]).unwrap();
        (mint, tokens)
    }

    /// Closes `owner`'s associated token account for an NFT, which must be empty.
    pub fn close_nft_account(&mut self, owner: &User, nft: &Pubkey) {
        let (account, pk) = (nft_account(&owner.pk(), nft), owner.pk());
        let ix = token_ix::close_account(&spl_token_2022::ID, &account, &pk, &pk, &[]);
        self.send(&[ix.unwrap()], &[&owner.key]).unwrap();
    }
}

/// Creates `owner`'s associated token account for an NFT, unless it is there.
///
/// - `payer`: who pays, and has to sign.
pub fn open_nft_ix(payer: &Pubkey, owner: &Pubkey, nft: &Pubkey) -> Instruction {
    ata::instruction::create_associated_token_account_idempotent(
        payer,
        owner,
        nft,
        &spl_token_2022::ID,
    )
}

/// Moves an NFT out of `from`'s associated token account, into the token account `to`.
pub fn send_nft_ix(from: &User, to: &Pubkey, nft: &Pubkey) -> Instruction {
    let (account, pk) = (nft_account(&from.pk(), nft), from.pk());
    token_ix::transfer_checked(&spl_token_2022::ID, &account, nft, to, &pk, &[], 1, 0).unwrap()
}
