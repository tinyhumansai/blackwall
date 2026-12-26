//! Locking TINY for RAM, and getting it back. A lock is named by the mint of its NFT, or for
//! whoever minted it and still holds the NFT, by its id.

use crate::harness::*;

impl Env {
    /// The accounts of `mint_ram` for the lock `id` of `user`, all of them right.
    pub fn mint_ram_accounts(&self, user: &User, id: u64) -> staking::accounts::MintRam {
        let nft = nft_key(&user.pk(), id);
        staking::accounts::MintRam {
            owner: user.pk(),
            config: config_key(),
            nft_mint: nft,
            lock: lock_of(&nft),
            owner_nft: nft_account(&user.pk(), &nft),
            lock_collection: collection_key(),
            tiny_mint: self.mint,
            vault: vault_key(),
            owner_tiny: user.tiny,
            ram_mint: ram_key(),
            owner_ram: user.ram,
            tiny_token_program: self.kind.program(),
            ram_token_program: spl_token_2022::ID,
            associated_token_program: ATA,
            system_program: SYSTEM,
        }
    }

    /// `mint_ram`: `user` mints `ram` for at most `max_tiny`, in a new lock `id`. Once time has
    /// passed, `id` has to come from `id_at`.
    pub fn mint_ram(&mut self, user: &User, id: u64, ram: u64, max_tiny: u64) -> Outcome {
        let args = staking::instruction::MintRam {
            id: full_id(id),
            ram,
            max_tiny,
        };
        self.call(self.mint_ram_accounts(user, id), args, &user.key)
    }

    /// The accounts of `burn_ram` for `holder`, with `nft` in their associated account.
    pub fn burn_accounts_of(&self, holder: &User, nft: &Pubkey) -> staking::accounts::BurnRam {
        staking::accounts::BurnRam {
            holder: holder.pk(),
            config: config_key(),
            lock: lock_of(nft),
            nft_mint: *nft,
            holder_nft: nft_account(&holder.pk(), nft),
            ram_mint: ram_key(),
            holder_ram: holder.ram,
            ram_token_program: spl_token_2022::ID,
        }
    }

    /// `burn_ram`: `holder` burns `ram` against the lock of `nft`, to free at least
    /// `min_tiny`.
    pub fn burn_against(
        &mut self,
        holder: &User,
        nft: &Pubkey,
        ram: u64,
        min_tiny: u64,
    ) -> Outcome {
        let args = staking::instruction::BurnRam { ram, min_tiny };
        self.call(self.burn_accounts_of(holder, nft), args, &holder.key)
    }

    /// The accounts of `burn_ram` for the lock `id` that `user` minted and still holds.
    pub fn burn_ram_accounts(&self, user: &User, id: u64) -> staking::accounts::BurnRam {
        self.burn_accounts_of(user, &nft_key(&user.pk(), id))
    }

    /// `burn_ram` against the lock `id` that `user` minted and still holds.
    pub fn burn_ram(&mut self, user: &User, id: u64, ram: u64, min_tiny: u64) -> Outcome {
        self.burn_against(user, &nft_key(&user.pk(), id), ram, min_tiny)
    }

    /// The accounts of `unlock` for `holder`, with `nft` in their associated account.
    pub fn unlock_accounts_of(&self, holder: &User, nft: &Pubkey) -> staking::accounts::Unlock {
        staking::accounts::Unlock {
            holder: holder.pk(),
            config: config_key(),
            lock: lock_of(nft),
            nft_mint: *nft,
            holder_nft: nft_account(&holder.pk(), nft),
            tiny_mint: self.mint,
            vault: vault_key(),
            holder_tiny: holder.tiny,
            tiny_token_program: self.kind.program(),
            ram_token_program: spl_token_2022::ID,
        }
    }

    /// `unlock`: `holder` takes out the TINY that cooled down in the lock of `nft`.
    pub fn unlock_with(&mut self, holder: &User, nft: &Pubkey) -> Outcome {
        let accounts = self.unlock_accounts_of(holder, nft);
        self.call(accounts, staking::instruction::Unlock {}, &holder.key)
    }

    /// The accounts of `unlock` for the lock `id` that `user` minted and still holds.
    pub fn unlock_accounts(&self, user: &User, id: u64) -> staking::accounts::Unlock {
        self.unlock_accounts_of(user, &nft_key(&user.pk(), id))
    }

    /// `unlock` for the lock `id` that `user` minted and still holds.
    pub fn unlock(&mut self, user: &User, id: u64) -> Outcome {
        self.unlock_with(user, &nft_key(&user.pk(), id))
    }
}
