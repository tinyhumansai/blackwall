//! `burn_ram`: only with the NFT in hand and unlisted, it moves TINY from `locked` to
//! `pending` of one lock and restarts the wait. The share it frees is any number up to
//! `locked` here: `contracts/verify/curve/lock.rs` proves which one it is.

use anchor_lang::{context::Context, prelude::*};
use cvlr::prelude::*;
use cvlr_solana::token::{spl_mint_get_supply, spl_token_account_get_amount as amount};

use super::accounts::*;
use crate::{staking, BurnRam, BurnRamBumps};

#[rule]
pub fn burn_moves_tiny_only_within_the_lock() {
    let accounts = keep(BurnRam {
        holder: Signer::try_from(info()).unwrap(),
        config: any(),
        lock: any(),
        nft_mint: any_token(),
        holder_nft: any_token(),
        ram_mint: any_token(),
        holder_ram: any_token(),
        ram_token_program: Program::try_from(info()).unwrap(),
    });
    let old = now(accounts);
    let (mint, from) = (
        old.ram_mint.to_account_info(),
        old.holder_ram.to_account_info(),
    );
    let (locked, minted) = (old.lock.locked, old.lock.minted);
    let (pending, unlock_at) = (old.lock.pending, old.lock.unlock_at);
    let cooldown = old.config.cooldown_secs;
    let holds = amount(&old.holder_nft.to_account_info()) == 1 && old.holder_nft.delegate.is_none();
    let before = (spl_mint_get_supply(&mint), amount(&from));
    let (ram, min_tiny): (u64, u64) = (nondet(), nondet());

    let context = Context::new(&crate::ID, lend(accounts), &[], BurnRamBumps::default());
    staking::burn_ram(context, ram, min_tiny).unwrap();

    let lock = &now(accounts).lock;
    let time = Clock::get().unwrap().unix_timestamp;
    cvlr_assert!(holds);
    cvlr_assert!(ram > 0 && ram <= minted);
    cvlr_assert!(lock.minted == minted - ram);
    cvlr_assert!(lock.locked <= locked);
    cvlr_assert!(locked - lock.locked >= min_tiny);
    cvlr_assert!(lock.pending - pending == locked - lock.locked);
    // `ClaimFirst`: nothing that was ready is locked again.
    if pending > 0 {
        cvlr_assert!(time < unlock_at);
    }
    cvlr_assert!(lock.unlock_at == time + cooldown);
    cvlr_assert!(before.0 - spl_mint_get_supply(&mint) == ram);
    cvlr_assert!(before.1 - amount(&from) == ram);
}
