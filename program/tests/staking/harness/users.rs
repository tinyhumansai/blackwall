//! Wallets, with and without tokens.

use super::*;

/// A wallet and its token accounts.
pub struct User {
    /// The wallet.
    pub key: Keypair,
    /// Its TINY account.
    pub tiny: Pubkey,
    /// Its RAM account.
    pub ram: Pubkey,
}

impl User {
    /// The wallet's address.
    pub fn pk(&self) -> Pubkey {
        self.key.pubkey()
    }
}

impl Env {
    /// A wallet with SOL.
    pub fn wallet(&mut self) -> Keypair {
        let key = Keypair::new();
        self.svm.airdrop(&key.pubkey(), 10_000_000_000).unwrap();
        key
    }

    /// A wallet with SOL, `FUNDS` TINY and an empty RAM account.
    pub fn user(&mut self) -> User {
        let key = self.wallet();
        let tiny = self.tiny_account(&key.pubkey());
        let ram = self.ram_account(&key.pubkey());
        self.issue_tiny(tiny, FUNDS);
        User { key, tiny, ram }
    }

    /// A `user` who has minted `ram` base units, in their lock 0.
    pub fn minter(&mut self, ram: u64) -> User {
        let user = self.user();
        self.mint_ram(&user, 0, ram, FUNDS).unwrap();
        user
    }
}
