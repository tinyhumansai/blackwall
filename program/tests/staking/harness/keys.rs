//! The addresses of the program's accounts, worked out from the same seeds.

use std::{cell::RefCell, collections::HashMap};

use super::*;

/// An address of the staking program.
///
/// - `seeds`: as in the program.
fn pda(seeds: &[&[u8]]) -> Pubkey {
    remembered(seeds, &staking::ID)
}

/// Finding an address takes longer than most instructions, and the fuzzer needs the same ones
/// again and again.
fn remembered(seeds: &[&[u8]], program: &Pubkey) -> Pubkey {
    thread_local! {
        static FOUND: RefCell<HashMap<Vec<u8>, Pubkey>> = RefCell::default();
    }
    // All seeds with the same beginning have the same lengths.
    let key = [program.as_ref(), &seeds.concat()].concat();
    FOUND.with_borrow_mut(|found| {
        if found.len() > 100_000 {
            found.clear();
        }
        let find = || Pubkey::find_program_address(seeds, program).0;
        *found.entry(key).or_insert_with(find)
    })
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

/// What came to the position of `owner` for `agent` from other agents.
pub fn arrival_key(owner: &Pubkey, agent: &Pubkey) -> Pubkey {
    pda(&[staking::ARRIVAL_SEED, owner.as_ref(), agent.as_ref()])
}

/// An id as `mint_ram` wants it: the time in Unix seconds, then 32 bits to tell apart what
/// one minter opens in the same second.
pub fn id_at(time: i64, number: u32) -> u64 {
    u64::try_from(time).unwrap() << 32 | u64::from(number)
}

/// Tests call a wallet's locks 0, 1 and 2. A number without a time stands for that one made
/// at `START`, when a new chain begins.
pub fn full_id(id: u64) -> u64 {
    match u32::try_from(id) {
        Ok(number) => id_at(START, number),
        Err(_) => id,
    }
}

/// The mint of the NFT for the lock `minter` opened under `id`.
pub fn nft_key(minter: &Pubkey, id: u64) -> Pubkey {
    let id = full_id(id);
    pda(&[staking::LOCK_NFT_SEED, minter.as_ref(), &id.to_le_bytes()])
}

/// The mint that all locks' NFTs belong to, as a collection.
pub fn collection_key() -> Pubkey {
    pda(&[staking::LOCK_COLLECTION_SEED])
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
    remembered(
        &[owner.as_ref(), spl_token_2022::ID.as_ref(), nft.as_ref()],
        &ATA,
    )
}

/// Where the loader keeps the program's code and upgrade authority.
pub(super) fn program_data_key() -> Pubkey {
    Pubkey::find_program_address(
        &[staking::ID.as_ref()],
        &anchor_lang::solana_program::bpf_loader_upgradeable::ID,
    )
    .0
}

/// The program that a transaction tells what it may cost.
pub const BUDGET: Pubkey = anchor_lang::pubkey!("ComputeBudget111111111111111111111111111111");

/// An instruction of the compute budget program.
pub fn budget(data: &[u8]) -> Instruction {
    Instruction {
        program_id: BUDGET,
        accounts: vec![],
        data: data.to_vec(),
    }
}

/// The one that sets how many compute units a transaction may use.
pub fn limit(units: u32) -> Instruction {
    budget(&[&[2], &units.to_le_bytes()[..]].concat())
}
