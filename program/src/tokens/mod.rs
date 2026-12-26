//! Calls to the token programs that more than one instruction needs, or that are long.
//!
//! - `transfers`: into and out of the two vaults.
//! - `metadata`: the name and symbol inside a mint, for RAM and for the NFTs.
//! - `lock_nft`: issuing and destroying a lock's NFT.
//!
//! `mint_ram` and `burn_ram` mint and burn RAM in their own files, since no other
//! instruction does.

mod lock_nft;
mod metadata;
mod transfers;

pub(crate) use lock_nft::*;
pub(crate) use metadata::*;
pub(crate) use transfers::*;
