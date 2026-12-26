//! A chain with the built program on it, and one method per instruction.
//!
//! Everything runs in litesvm, in this process: no validator, no network. `Env` is that
//! chain. `Env::ready` gives one that is initialized, `minter` a wallet that has RAM on
//! it, and then every instruction is a method: `env.stake(&user, &agent, amount)`. They
//! return an `Outcome`, for `unwrap` or `fails`.
//!
//! - `env`: the chain, sending transactions, and time.
//! - `calls`: the instructions, and the accounts each takes.
//! - `users`, `tokens`, `mints`: wallets, token accounts and mints.
//! - `nfts`: what holders and marketplaces do with a lock's NFT.
//! - `state`: reading accounts back.
//! - `keys`: the program's addresses.
//! - `outcome`: what a transaction must have given.
//! - `constants`: amounts, times and Anchor's error numbers.
//! - `rng`: random numbers that are the same on every run.

mod calls;
mod constants;
mod env;
mod keys;
mod mints;
#[cfg(coverage)]
mod native;
mod nfts;
mod outcome;
mod rng;
mod state;
mod tokens;
mod users;

pub use constants::*;
pub use env::*;
pub use keys::*;
pub use mints::*;
pub use nfts::*;
pub use outcome::*;
pub use rng::*;
pub use tokens::*;
pub use users::*;

pub use anchor_lang::{
    solana_program::{instruction::Instruction, program_pack::Pack, system_instruction},
    AccountDeserialize, Event, InstructionData, ToAccountMetas,
};
pub use anchor_spl::{
    associated_token::{
        get_associated_token_address_with_program_id, spl_associated_token_account as ata,
    },
    compat::spl_token_metadata_interface::{self, state::TokenMetadata},
    token_2022::spl_token_2022::{
        self,
        extension::{
            cpi_guard, default_account_state,
            group_member_pointer::{self, GroupMemberPointer},
            group_pointer::{self, GroupPointer},
            memo_transfer,
            metadata_pointer::{self, MetadataPointer},
            mint_close_authority::MintCloseAuthority,
            transfer_fee, transfer_hook, BaseStateWithExtensions, ExtensionType,
            StateWithExtensions,
        },
        instruction as token_ix,
        state::{Account as TokenState, AccountState, Mint as MintState},
    },
};
use litesvm::LiteSVM;
use solana_clock::Clock;
use solana_message::Message;
use solana_transaction::Transaction;

pub use litesvm::types::TransactionMetadata;
pub use solana_account::Account;
pub use solana_keypair::Keypair;
pub use solana_signer::Signer;
pub use spl_token_group_interface::{
    self,
    state::{TokenGroup, TokenGroupMember},
};
pub use staking::{curve, Config, Lock, Position, StakingError};

/// Anchor's address type, which the prelude of the other crates would hide.
pub type Pubkey = anchor_lang::prelude::Pubkey;
