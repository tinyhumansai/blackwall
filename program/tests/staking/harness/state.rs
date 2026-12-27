//! Reading the chain back.

use super::*;

impl Env {
    /// The bytes of an account that must exist.
    pub fn data(&self, key: &Pubkey) -> Vec<u8> {
        self.svm.get_account(key).unwrap().data
    }

    /// What a token account holds, in base units.
    pub fn balance(&self, key: &Pubkey) -> u64 {
        u64::from_le_bytes(self.data(key)[64..72].try_into().unwrap())
    }

    /// All the RAM there is, as the RAM mint counts it, in base units.
    pub fn ram_supply(&self) -> u64 {
        u64::from_le_bytes(self.data(&ram_key())[36..44].try_into().unwrap())
    }

    /// How many of an NFT there are.
    pub fn nft_supply(&self, nft: &Pubkey) -> u64 {
        let data = self.data(nft);
        StateWithExtensions::<MintState>::unpack(&data)
            .unwrap()
            .base
            .supply
    }

    /// The config. Checks its size too, which the server relies on.
    pub fn config(&self) -> Config {
        let data = self.data(&config_key());
        assert_eq!(data.len(), 8 + 32 + 33 + 32 + 4 * 8 + 3);
        Config::try_deserialize(&mut data.as_slice()).unwrap()
    }

    /// What `owner` staked for `agent`. Checks its size too, and that both addresses are
    /// where the server looks for them.
    pub fn position(&self, owner: &Pubkey, agent: &Pubkey) -> Position {
        let data = self.data(&position_key(owner, agent));
        assert_eq!(data.len(), 8 + 32 + 32 + 8 + 8 + 8 + 1);
        assert_eq!(&data[8..40], agent.as_ref());
        assert_eq!(&data[40..72], owner.as_ref());
        Position::try_deserialize(&mut data.as_slice()).unwrap()
    }

    /// What came to the position of `owner` for `agent` from other agents. Checks that it is as
    /// long as a position and has both addresses in the same places.
    pub fn arrival(&self, owner: &Pubkey, agent: &Pubkey) -> Arrival {
        let data = self.data(&arrival_key(owner, agent));
        assert_eq!(data.len(), 8 + 32 + 32 + 8 + 8 + 8 + 1);
        assert_eq!(&data[8..40], agent.as_ref());
        assert_eq!(&data[40..72], owner.as_ref());
        Arrival::try_deserialize(&mut data.as_slice()).unwrap()
    }

    /// The RAM of `owner` that counts for `agent` on the UTC day that `at` is in, as docs/ram.md
    /// says readers must work it out.
    ///
    /// - `at`: Unix seconds, by the reader's own clock.
    pub fn counts(&self, owner: &Pubkey, agent: &Pubkey, at: i64) -> u64 {
        if self.is_gone(&position_key(owner, agent)) {
            return 0;
        }
        let staked = self.position(owner, agent).staked;
        if self.is_gone(&arrival_key(owner, agent)) {
            return staked;
        }
        let arrival = self.arrival(owner, agent);
        let mut later = 0;
        if at < arrival.counts_from {
            later += arrival.amount;
        }
        if at < arrival.counts_from - DAY {
            later += arrival.earlier;
        }
        staked.saturating_sub(later)
    }

    /// The lock `minter` opened under `id`. Checks its size and the place of all three
    /// that name it too.
    pub fn lock(&self, minter: &Pubkey, id: u64) -> Lock {
        let data = self.data(&lock_key(minter, id));
        assert_eq!(data.len(), 8 + 32 + 32 + 5 * 8 + 1);
        assert_eq!(&data[8..40], nft_key(minter, id).as_ref());
        assert_eq!(&data[40..72], minter.as_ref());
        assert_eq!(data[72..80], full_id(id).to_le_bytes());
        Lock::try_deserialize(&mut data.as_slice()).unwrap()
    }
}
