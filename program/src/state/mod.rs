//! The accounts this program owns, and the accounting that belongs to each.
//!
//! - `Config`: one for the whole program. Settings, and how much RAM is staked.
//! - `Position`: RAM staked by one owner for one agent.
//! - `Arrival`: how much of a position came from another agent and doesn't count yet.
//! - `Lock`: TINY locked by one mint, and the RAM to burn to free it. An NFT says whose it is.
//!
//! The methods only change numbers. The instructions check who may call them and move the
//! tokens. If any step fails, the whole transaction is undone, so numbers and tokens never
//! part.
//!
//! The server decodes these accounts: change a layout and the server has to follow. Each
//! account starts with the 8 bytes Anchor uses to tell account types apart. The program is
//! on mainnet, so an account that is there must stay readable: add a new type instead.

mod arrival;
mod config;
mod lock;
mod position;

pub use arrival::*;
pub use config::*;
pub use lock::*;
pub use position::*;
