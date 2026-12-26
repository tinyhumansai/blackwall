//! What the authority can do after `initialize`: set the wait and the pause, move the target
//! in small steps, change the link of the RAM mint, and hand the role over in two steps. It
//! can't take tokens out of a vault, or touch a position or a lock.

mod authority;
mod set_cooldown;
mod set_paused;
mod set_ram_uri;
mod set_target;

pub use authority::*;
pub(crate) use set_cooldown::*;
pub(crate) use set_paused::*;
pub use set_ram_uri::*;
pub use set_target::*;

use anchor_lang::prelude::*;

use crate::{Config, CONFIG_SEED};

/// The accounts of `set_cooldown`, `set_paused` and `propose_authority`.
#[derive(Accounts)]
pub struct AuthorityOnly<'info> {
    /// The authority in `config`. Signs, and that is all.
    pub authority: Signer<'info>,
    /// The program's settings. Writable, because they change. `has_one` is what keeps
    /// everyone else out: the signer must be the authority stored here.
    #[account(mut, seeds = [CONFIG_SEED], bump = config.bump, has_one = authority)]
    pub config: Account<'info, Config>,
}
