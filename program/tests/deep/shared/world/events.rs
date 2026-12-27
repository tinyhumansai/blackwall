//! What each instruction writes to the log.

use anchor_lang::Event;

use super::*;

impl World {
    /// The bytes of the event for `op`, if it writes one.
    ///
    /// - `before` and `after`: the model around it.
    pub fn event(&self, before: &Model, after: &Model, op: Op) -> Option<Vec<u8>> {
        let user = |u: usize| self.users[u].pk();
        // Not `self.nfts`: the same transaction may go on to open another lock there.
        let nft = |n: usize| nft_key(&user(n / IDS.len()), before.ids[n]);
        let freed = |n: usize| {
            let pending = |m: &Model| m.locks[n].unwrap().pending;
            (
                pending(after) - pending(before),
                after.locks[n].unwrap().unlock_at,
            )
        };
        Some(match op {
            Op::Mint { u, k, id, ram, .. } => {
                let tiny = after.locks[u * IDS.len() + k].unwrap().paid;
                let (minter, nft) = (user(u), nft_key(&user(u), id));
                let event = staking::RamMinted {
                    minter,
                    nft,
                    id,
                    ram,
                    tiny,
                };
                event.data()
            }
            Op::Burn { by, n, ram, .. } => {
                let (tiny, unlock_at) = freed(n);
                let event = staking::RamBurned {
                    holder: user(by),
                    nft: nft(n),
                    ram,
                    tiny,
                    unlock_at,
                };
                event.data()
            }
            Op::Unlock { by, n, .. } => {
                let event = staking::Unlocked {
                    holder: user(by),
                    nft: nft(n),
                    tiny: after.tiny[by] - before.tiny[by],
                };
                event.data()
            }
            Op::Stake { u, a, amount } => {
                let event = staking::Staked {
                    owner: user(u),
                    agent: self.agents[a],
                    amount,
                    staked_after: after.stakes[u][a].unwrap().staked,
                };
                event.data()
            }
            Op::Unstake { u, a, amount } => {
                let event = staking::Unstaked {
                    owner: user(u),
                    agent: self.agents[a],
                    amount,
                    unlock_at: after.stakes[u][a].unwrap().unlock_at,
                };
                event.data()
            }
            Op::Move {
                u, a, b, amount, ..
            } => {
                let event = staking::StakeMoved {
                    owner: user(u),
                    from: self.agents[a],
                    to: self.agents[b],
                    amount,
                    staked_after: after.stakes[u][b].unwrap().staked,
                    counts_from: after.came[u][b].unwrap().counts_from,
                };
                event.data()
            }
            Op::Withdraw { u, a } => {
                let event = staking::Withdrawn {
                    owner: user(u),
                    agent: self.agents[a],
                    amount: after.ram[u] - before.ram[u],
                };
                event.data()
            }
            Op::SetTarget { target, .. } => {
                let old_target = before.target;
                staking::TargetSet { old_target, target }.data()
            }
            _ => return None,
        })
    }
}
