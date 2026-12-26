//! The addresses of the program's accounts, worked out from the same seeds.

use super::*;

/// An address of the staking program.
///
/// - `seeds`: as in the program.
fn pda(seeds: &[&[u8]]) -> Pubkey {
    Pubkey::find_program_address(seeds, &staking::ID).0
}

/// The config.
pub fn config_key() -> Pubkey {
    pda(&[staking::CONFIG_SEED])
}

/// The TINY vault.
pub fn vault_key() -> Pubkey {
    pda(&[staking::VAULT_SEED])
}

/// The RAM mint.
pub fn ram_key() -> Pubkey {
    pda(&[staking::RAM_SEED])
}

/// The RAM vault.
pub fn ram_vault_key() -> Pubkey {
    pda(&[staking::RAM_VAULT_SEED])
}

/// What `owner` staked for `agent`.
pub fn position_key(owner: &Pubkey, agent: &Pubkey) -> Pubkey {
    pda(&[staking::STAKE_SEED, owner.as_ref(), agent.as_ref()])
}

/// The mint of the NFT for the lock `minter` opened under `id`.
pub fn nft_key(minter: &Pubkey, id: u64) -> Pubkey {
    pda(&[staking::LOCK_NFT_SEED, minter.as_ref(), &id.to_le_bytes()])
}

/// The lock whose NFT has this mint.
pub fn lock_of(nft: &Pubkey) -> Pubkey {
    pda(&[staking::LOCK_SEED, nft.as_ref()])
}

/// The lock `minter` opened under `id`.
pub fn lock_key(minter: &Pubkey, id: u64) -> Pubkey {
    lock_of(&nft_key(minter, id))
}

/// The associated token account of `owner` for an NFT.
pub fn nft_account(owner: &Pubkey, nft: &Pubkey) -> Pubkey {
    get_associated_token_address_with_program_id(owner, nft, &spl_token_2022::ID)
}

/// Where the loader keeps the program's code and upgrade authority.
pub(super) fn program_data_key() -> Pubkey {
    Pubkey::find_program_address(
        &[staking::ID.as_ref()],
        &anchor_lang::solana_program::bpf_loader_upgradeable::ID,
    )
    .0
}
