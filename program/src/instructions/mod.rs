//! One file for each instruction, with the accounts it takes and what it does with them.
//!
//! - `initialize`: sets everything up, once.
//! - `admin/`: what the authority can do later.
//! - `mint_ram`, `burn_ram`, `unlock`: TINY into a lock and back. The last two are for whoever
//!   holds the lock's NFT.
//! - `stake`, `unstake`, `withdraw`: RAM into a position and back.
//! - `move_stake`: staked RAM from one agent to another.
//!
//! In an accounts struct, `Signer` and `mut` say who must sign and what may change. Anchor
//! checks all of it before the handler runs, and these checks return in several structs:
//!
//! - `seeds` and `bump`: the account is the program's own one at that address, and not a
//!   lookalike. A vault or mint can be recognised by nothing else.
//! - `Account<Config>` and the like: this program owns it, and it is of that type.
//! - `InterfaceAccount<TokenAccount>` and `InterfaceAccount<Mint>`: a token program owns it.
//! - `token::authority = owner`, or `holder`: the token account belongs to the signer. One
//!   that they may only spend from for someone else is refused.
//! - `Program<Token2022>`: it is the real token program, and not one that only says yes.
//!
//! Anchor also refuses the same account in two places that may both change it, such as a
//! vault as the owner's own token account.
//!
//! The three largest structs box their accounts, to stay within the 4 KB of stack a Solana
//! program has for each call.

mod admin;
mod burn_ram;
mod initialize;
mod mint_ram;
mod move_stake;
mod stake;
mod unlock;
mod unstake;
mod withdraw;

pub use admin::*;
pub use burn_ram::*;
pub use initialize::*;
pub use mint_ram::*;
pub use move_stake::*;
pub use stake::*;
pub use unlock::*;
pub use unstake::*;
pub use withdraw::*;
