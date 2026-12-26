//! The accounts are what the model says, and the rules of docs/ram.md hold, by their number
//! there, for what is on chain.

use super::{
    model::{Locked, Stake},
    nfts::{Slot, Slots},
    op::Place,
    *,
};

impl World {
    pub fn check(&self) {
        let (env, m) = (&self.env, &self.model);
        self.check_config();
        let (mut in_locks, mut owed) = (0u128, 0);
        for n in 0..LOCKS {
            if let Some((tiny, ram)) = self.check_lock(n) {
                in_locks += u128::from(tiny);
                owed += ram;
            }
        }
        let (mut in_positions, mut staked, mut held) = (0, 0, 0);
        for (u, user) in self.users.iter().enumerate() {
            // 5: only the model's `Unlock` adds TINY to anyone.
            assert_eq!(env.balance(&user.tiny), m.tiny[u]);
            assert_eq!(env.balance(&user.ram), m.ram[u]);
            held += m.ram[u];
            for a in 0..AGENTS {
                let stake = self.check_position(u, a);
                in_positions += stake.staked + stake.pending;
                staked += stake.staked;
            }
        }
        // 1 and 2, and exact but for donations.
        let vault = u128::from(env.balance(&vault_key()));
        assert_eq!(vault, in_locks + u128::from(m.donated_tiny));
        let ram_vault = env.balance(&ram_vault_key());
        assert_eq!(ram_vault, in_positions + m.donated_ram);
        // 3.
        assert_eq!(env.config().total_staked, staked);
        // 4, exact but for what was burned past the program, and every unit is somewhere.
        assert_eq!(env.ram_supply(), owed - m.burned_directly);
        assert_eq!(env.ram_supply(), held + ram_vault);
    }

    fn check_config(&self) {
        let (config, m) = (self.env.config(), &self.model);
        assert_eq!(config.authority, self.wallet(m.authority).pubkey());
        let pending = m.pending_authority.map(|i| self.wallet(i).pubkey());
        assert_eq!(config.pending_authority, pending);
        assert_eq!(config.tiny_mint, self.env.mint);
        assert_eq!(
            (config.target, config.target_set_at),
            (m.target, m.target_set_at)
        );
        assert_eq!(
            (config.cooldown_secs, config.paused),
            (m.cooldown, m.paused)
        );
        assert_eq!(config.total_staked, m.total_staked);

        // Of the RAM mint only the supply and the link ever change.
        let (base, metadata) = self.mint_and_metadata(&ram_key());
        let authority = Some(config_key()).into();
        assert_eq!((base.mint_authority, base.decimals), (authority, DECIMALS));
        assert!(base.is_initialized && base.freeze_authority.is_none());
        assert_eq!(metadata.name, staking::RAM_NAME);
        assert_eq!(metadata.symbol, staking::RAM_SYMBOL);
        assert_eq!(metadata.uri, m.ram_uri);
        self.check_collection();
    }

    /// Nothing about it changes but the count, and that can't ever stop a mint.
    fn check_collection(&self) {
        let data = self.env.svm.get_account(&collection_key()).unwrap().data;
        let mint = StateWithExtensions::<MintState>::unpack(&data).unwrap();
        assert_eq!((mint.base.supply, mint.base.decimals), (0, 0));
        assert!(mint.base.mint_authority.is_none() && mint.base.freeze_authority.is_none());
        let group = mint.get_extension::<TokenGroup>().unwrap();
        assert_eq!(u64::from(group.size), self.model.opened);
        assert_eq!(u64::from(group.max_size), u64::MAX);
        assert_eq!(group.update_authority.get(), Some(config_key()));
        assert_eq!(group.mint, collection_key());
    }

    /// A mint of the program's, with metadata of its own that only the config can change.
    fn mint_and_metadata(&self, key: &Pubkey) -> (MintState, TokenMetadata) {
        let data = self.env.svm.get_account(key).unwrap().data;
        let mint = StateWithExtensions::<MintState>::unpack(&data).unwrap();
        let metadata = mint.get_variable_len_extension::<TokenMetadata>().unwrap();
        assert_eq!(metadata.mint, *key);
        assert_eq!(metadata.update_authority.0, config_key());
        assert!(metadata.additional_metadata.is_empty());
        let pointer = mint.get_extension::<MetadataPointer>().unwrap();
        assert_eq!(pointer.metadata_address.0, *key);
        // No instruction moves either. For an NFT nobody could.
        let mover = if *key == ram_key() {
            config_key()
        } else {
            Pubkey::default()
        };
        assert_eq!(pointer.authority.0, mover);
        (mint.base, metadata)
    }

    /// An account that isn't there may still have SOL that somebody sent.
    fn is_there(&self, place: Place) -> bool {
        let account = self.env.svm.get_account(&self.address(place));
        let there = account
            .as_ref()
            .is_some_and(|a| !a.data.is_empty() || a.owner != SYSTEM);
        let junk = !there && account.is_some_and(|a| a.lamports > 0);
        assert_eq!(junk, self.model.junk.contains(&place), "{place:?}");
        assert_eq!(there, self.model.exists(place), "{place:?}");
        there
    }

    fn check_position(&self, u: usize, a: usize) -> Stake {
        if !self.is_there(Place::Position(u, a)) {
            return Stake::default();
        }
        let p = self.env.position(&self.users[u].pk(), &self.agents[a]);
        let stake = Stake {
            staked: p.staked,
            pending: p.pending,
            unlock_at: p.unlock_at,
        };
        assert_eq!(Some(stake), self.model.stakes[u][a]);
        stake
    }

    /// Rule 7, and what the lock has and owes, if there is one.
    fn check_lock(&self, n: usize) -> Option<(u64, u64)> {
        let slots = &self.model.slots[n];
        for s in 0..SLOTS {
            self.check_slot(n, s);
        }
        let there = self.is_there(Place::Lock(n));
        assert_eq!(there, self.is_there(Place::Nft(n)));
        if !there {
            assert_eq!(slots.supply(), 0);
            return None;
        }
        self.check_nft(n, slots);
        let lock = self
            .env
            .lock(&self.users[n / IDS.len()].pk(), self.model.ids[n]);
        let want = self.model.locks[n].unwrap();
        assert_eq!(
            (lock.locked, lock.minted, lock.pending, lock.unlock_at),
            (want.locked, want.minted, want.pending, want.unlock_at)
        );
        let Locked { paid, returned, .. } = want;
        assert_eq!(lock.locked + lock.pending + returned, paid);
        // Never less than a million per unit, so none of it can be freed for nothing.
        assert!(u128::from(lock.locked) >= 1_000_000 * u128::from(lock.minted));
        Some((lock.locked + lock.pending, lock.minted))
    }

    fn check_nft(&self, n: usize, slots: &Slots) {
        let data = self.env.svm.get_account(&self.nfts[n]).unwrap().data;
        let mint = StateWithExtensions::<MintState>::unpack(&data).unwrap();
        assert!(mint.base.supply <= 1);
        assert_eq!(mint.base.supply, slots.supply());
        assert!(mint.base.mint_authority.is_none() && mint.base.freeze_authority.is_none());
        assert_eq!(mint.base.decimals, 0);
        let closer = mint.get_extension::<MintCloseAuthority>().unwrap();
        let closer = Option::<Pubkey>::from(closer.close_authority);
        assert_eq!(closer, Some(config_key()));
        let (_, metadata) = self.mint_and_metadata(&self.nfts[n]);
        // docs/ram.md: the start and the end of the address, so that locks can be told apart.
        let address = self.nfts[n].to_string();
        let ends = (&address[..4], &address[address.len() - 4..]);
        let name = format!("{} {}…{}", staking::LOCK_NFT_NAME, ends.0, ends.1);
        assert_eq!(metadata.name, name);
        let member = mint.get_extension::<TokenGroupMember>().unwrap();
        assert_eq!(
            (member.mint, member.group),
            (self.nfts[n], collection_key())
        );
        assert_eq!(metadata.symbol, staking::LOCK_NFT_SYMBOL);
        let uri = format!("{}{}.json", staking::LOCK_NFT_URI, self.nfts[n]);
        assert_eq!(metadata.uri, uri);
    }

    fn check_slot(&self, n: usize, s: usize) {
        if !self.is_there(Place::Slot(n, s)) {
            return;
        }
        let data = self.env.svm.get_account(&self.nft_slot(n, s)).unwrap().data;
        let account = StateWithExtensions::<TokenState>::unpack(&data)
            .unwrap()
            .base;
        assert_eq!(account.mint, self.nfts[n]);
        let who = |key: Pubkey| {
            (0..=USERS)
                .find(|&i| self.wallet(i).pubkey() == key)
                .unwrap()
        };
        let delegate = Option::<Pubkey>::from(account.delegate);
        let got = Slot {
            owner: who(account.owner),
            amount: account.amount,
            delegate: delegate.map(|key| (who(key), account.delegated_amount)),
            closer: Option::<Pubkey>::from(account.close_authority).map(who),
        };
        assert_eq!(Some(got), self.model.slots[n].0[s]);
    }
}
