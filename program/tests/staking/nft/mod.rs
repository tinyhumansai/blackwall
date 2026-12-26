//! The NFT that holds each lock: what it is, who it lets in, and what goes wrong around it.

mod blocking;
mod closing;
mod collection;
mod exits;
mod fakes;
mod joining;
mod listing;
mod minting;
mod selling;

use crate::harness::*;
use staking::instruction as args;

/// A minter with 10 RAM in lock 0, somebody else, and the mint of that lock's NFT.
fn sale(kind: Kind) -> (Env, User, User, Pubkey) {
    let mut env = Env::ready(kind);
    let (seller, buyer) = (env.minter(10 * RAM), env.user());
    let nft = nft_key(&seller.pk(), 0);
    (env, seller, buyer, nft)
}

/// The signer has no NFT in the account they passed.
fn not_holder() -> u32 {
    code(StakingError::NotHolder)
}
