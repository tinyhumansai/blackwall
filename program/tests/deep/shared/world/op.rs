//! What transactions are made of.

use staking::instruction as ix;

use super::*;

/// An address that an account can be created at, and that anyone can send SOL to before.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    Position(usize, usize),
    Arrival(usize, usize),
    Lock(usize),
    Nft(usize),
    Slot(usize, usize),
}

impl Place {
    /// Whether it is at an address that comes from this lock's id.
    pub fn is_of(&self, n: usize) -> bool {
        match *self {
            Place::Position(..) | Place::Arrival(..) => false,
            Place::Lock(m) | Place::Nft(m) | Place::Slot(m, _) => m == n,
        }
    }
}

/// `u` and `by` are who signs, `n` is a lock and `slot` a token account of its NFT.
#[derive(Clone, Copy, Debug)]
pub enum Op {
    /// `k` is which of their two locks, and `id` all of its id.
    Mint {
        u: usize,
        k: usize,
        id: u64,
        ram: u64,
        max_tiny: u64,
    },
    Burn {
        by: usize,
        n: usize,
        slot: usize,
        ram: u64,
        min_tiny: u64,
    },
    Unlock {
        by: usize,
        n: usize,
        slot: usize,
    },
    Stake {
        u: usize,
        a: usize,
        amount: u64,
    },
    Unstake {
        u: usize,
        a: usize,
        amount: u64,
    },
    Withdraw {
        u: usize,
        a: usize,
    },
    /// From agent `a` to agent `b`. It can leave out what came to the first one before.
    Move {
        u: usize,
        a: usize,
        b: usize,
        amount: u64,
        told: bool,
    },
    // Through the token programs, unseen by this one.
    SendRam {
        u: usize,
        to: usize,
        amount: u64,
    },
    BurnDirectly {
        u: usize,
        amount: u64,
    },
    DonateRam {
        u: usize,
        amount: u64,
    },
    DonateTiny {
        u: usize,
        amount: u64,
    },
    BurnTiny {
        u: usize,
        amount: u64,
    },
    SendSol {
        u: usize,
        place: Place,
    },
    // The same, with the NFT.
    OpenSlot {
        u: usize,
        n: usize,
        slot: usize,
        /// Only for a loose one. An associated one is its user's.
        owner: usize,
    },
    SendNft {
        by: usize,
        n: usize,
        from: usize,
        to: usize,
    },
    BurnNft {
        by: usize,
        n: usize,
        slot: usize,
    },
    Approve {
        by: usize,
        n: usize,
        slot: usize,
        to: usize,
        most: u64,
    },
    Revoke {
        by: usize,
        n: usize,
        slot: usize,
    },
    CloseSlot {
        by: usize,
        n: usize,
        slot: usize,
    },
    HandOver {
        by: usize,
        n: usize,
        slot: usize,
        to: usize,
    },
    SetCloser {
        by: usize,
        n: usize,
        slot: usize,
        to: Option<usize>,
    },
    // By any user or the deployer, whoever has the role.
    SetTarget {
        by: usize,
        target: u64,
    },
    SetPaused {
        by: usize,
        paused: bool,
    },
    SetCooldown {
        by: usize,
        secs: i64,
    },
    /// To a link of `len` bytes, on our own site or not.
    SetRamUri {
        by: usize,
        ours: bool,
        len: usize,
    },
    Propose {
        by: usize,
        to: usize,
    },
    Accept {
        by: usize,
    },
    /// Once more, which nobody can.
    Initialize {
        by: usize,
    },
}

/// A link of `len` bytes, or more if it can't be that short.
pub fn link(ours: bool, len: usize) -> String {
    let start = if ours {
        staking::RAM_URI_START
    } else {
        "https://blackwall.fund.example.com/"
    };
    format!("{start:x<len$}")
}

impl Op {
    pub fn name(&self) -> String {
        let text = format!("{self:?}");
        text.split(' ').next().unwrap().into()
    }
}

impl World {
    pub fn address(&self, place: Place) -> Pubkey {
        match place {
            Place::Position(u, a) => position_key(&self.users[u].pk(), &self.agents[a]),
            Place::Arrival(u, a) => arrival_key(&self.users[u].pk(), &self.agents[a]),
            Place::Lock(n) => lock_of(&self.nfts[n]),
            Place::Nft(n) => self.nfts[n],
            Place::Slot(n, slot) => self.nft_slot(n, slot),
        }
    }

    /// The instructions, and the keys that sign them. The first pays the fee.
    pub fn instructions(&self, op: Op) -> (Vec<Instruction>, Vec<&Keypair>) {
        let (env, program) = (&self.env, spl_token_2022::ID);
        let user = |u: usize| &self.users[u];
        let pk = |i: usize| self.wallet(i).pubkey();
        let admin = |by| staking::accounts::AuthorityOnly {
            authority: pk(by),
            config: config_key(),
        };
        let send = |program, mint, u: usize, from: &Pubkey, to: &Pubkey, amount| {
            token_ix::transfer_checked(&program, from, &mint, to, &pk(u), &[], amount, DECIMALS)
                .unwrap()
        };
        let ram =
            |u: usize, to: &Pubkey, amount| send(program, ram_key(), u, &user(u).ram, to, amount);
        let (ix, by) = match op {
            Op::Mint {
                u,
                id,
                ram,
                max_tiny,
                ..
            } => {
                let accounts = env.mint_ram_accounts(user(u), id);
                (instruction(accounts, ix::MintRam { id, ram, max_tiny }), u)
            }
            Op::Burn {
                by,
                n,
                slot,
                ram,
                min_tiny,
            } => {
                let mut accounts = env.burn_accounts_of(user(by), &self.nfts[n]);
                accounts.holder_nft = self.nft_slot(n, slot);
                (instruction(accounts, ix::BurnRam { ram, min_tiny }), by)
            }
            Op::Unlock { by, n, slot } => {
                let mut accounts = env.unlock_accounts_of(user(by), &self.nfts[n]);
                accounts.holder_nft = self.nft_slot(n, slot);
                (instruction(accounts, ix::Unlock {}), by)
            }
            Op::Stake { u, a, amount } => {
                let accounts = env.stake_accounts(user(u), &self.agents[a]);
                (instruction(accounts, ix::Stake { amount }), u)
            }
            Op::Unstake { u, a, amount } => {
                let accounts = staking::accounts::Unstake {
                    owner: pk(u),
                    config: config_key(),
                    position: position_key(&pk(u), &self.agents[a]),
                };
                (instruction(accounts, ix::Unstake { amount }), u)
            }
            Op::Withdraw { u, a } => {
                let accounts = env.withdraw_accounts(user(u), &self.agents[a]);
                (instruction(accounts, ix::Withdraw {}), u)
            }
            Op::Move {
                u,
                a,
                b,
                amount,
                told,
            } => {
                let (from, to) = (&self.agents[a], &self.agents[b]);
                let mut accounts = env.move_accounts(user(u), from, to);
                // Not what is there now: an earlier step of this transaction may change that.
                accounts.from_arrival = told.then(|| arrival_key(&pk(u), from));
                (instruction(accounts, ix::MoveStake { amount }), u)
            }
            Op::SendRam { u, to, amount } => (ram(u, &user(to).ram, amount), u),
            Op::DonateRam { u, amount } => (ram(u, &ram_vault_key(), amount), u),
            Op::BurnDirectly { u, amount } => {
                let from = &user(u).ram;
                let ix = token_ix::burn(&program, from, &ram_key(), &pk(u), &[], amount);
                (ix.unwrap(), u)
            }
            Op::DonateTiny { u, amount } => {
                let (kind, from) = (env.kind.program(), &user(u).tiny);
                (send(kind, env.mint, u, from, &vault_key(), amount), u)
            }
            Op::BurnTiny { u, amount } => {
                let (kind, from) = (env.kind.program(), &user(u).tiny);
                let ix = token_ix::burn(&kind, from, &env.mint, &pk(u), &[], amount);
                (ix.unwrap(), u)
            }
            Op::SendSol { u, place } => {
                let to = self.address(place);
                (system_instruction::transfer(&pk(u), &to, 1_000_000), u)
            }
            Op::OpenSlot { u, n, slot, owner } if slot == LOOSE => {
                let (key, space) = (&self.loose[n], TokenState::LEN);
                let new = key.pubkey();
                let rent = 2_039_280;
                let ixs = vec![
                    system_instruction::create_account(&pk(u), &new, rent, space as u64, &program),
                    token_ix::initialize_account3(&program, &new, &self.nfts[n], &pk(owner))
                        .unwrap(),
                ];
                return (ixs, vec![self.wallet(u), key]);
            }
            Op::OpenSlot { u, n, slot, .. } => (open_nft_ix(&pk(u), &pk(slot), &self.nfts[n]), u),
            Op::SendNft { by, n, from, to } => {
                let (from, to) = (self.nft_slot(n, from), self.nft_slot(n, to));
                let mint = &self.nfts[n];
                let ix = token_ix::transfer_checked(&program, &from, mint, &to, &pk(by), &[], 1, 0);
                (ix.unwrap(), by)
            }
            Op::BurnNft { by, n, slot } => {
                let (from, mint) = (self.nft_slot(n, slot), &self.nfts[n]);
                let ix = token_ix::burn(&program, &from, mint, &pk(by), &[], 1);
                (ix.unwrap(), by)
            }
            Op::Approve {
                by,
                n,
                slot,
                to,
                most,
            } => {
                let from = self.nft_slot(n, slot);
                let ix = token_ix::approve(&program, &from, &pk(to), &pk(by), &[], most);
                (ix.unwrap(), by)
            }
            Op::Revoke { by, n, slot } => {
                let from = self.nft_slot(n, slot);
                let ix = token_ix::revoke(&program, &from, &pk(by), &[]);
                (ix.unwrap(), by)
            }
            Op::CloseSlot { by, n, slot } => {
                let from = self.nft_slot(n, slot);
                let ix = token_ix::close_account(&program, &from, &pk(by), &pk(by), &[]);
                (ix.unwrap(), by)
            }
            Op::HandOver { by, n, slot, to } => {
                let kind = token_ix::AuthorityType::AccountOwner;
                (self.set_authority(n, slot, by, Some(to), kind), by)
            }
            Op::SetCloser { by, n, slot, to } => {
                let kind = token_ix::AuthorityType::CloseAccount;
                (self.set_authority(n, slot, by, to, kind), by)
            }
            Op::SetTarget { by, target } => {
                let accounts = staking::accounts::SetTarget {
                    authority: pk(by),
                    config: config_key(),
                    tiny_mint: env.mint,
                };
                (instruction(accounts, ix::SetTarget { target }), by)
            }
            Op::SetPaused { by, paused } => (instruction(admin(by), ix::SetPaused { paused }), by),
            Op::SetCooldown { by, secs } => {
                let args = ix::SetCooldown {
                    cooldown_secs: secs,
                };
                (instruction(admin(by), args), by)
            }
            Op::SetRamUri { by, ours, len } => {
                let accounts = env.set_ram_uri_accounts(pk(by));
                let uri = link(ours, len);
                (instruction(accounts, ix::SetRamUri { uri }), by)
            }
            Op::Propose { by, to } => {
                let new_authority = pk(to);
                let args = ix::ProposeAuthority { new_authority };
                (instruction(admin(by), args), by)
            }
            Op::Initialize { by } => {
                let args = ix::Initialize {
                    cooldown_secs: COOLDOWN,
                    target: TARGET,
                };
                (instruction(env.initialize_accounts(pk(by)), args), by)
            }
            Op::Accept { by } => {
                let accounts = staking::accounts::AcceptAuthority {
                    new_authority: pk(by),
                    config: config_key(),
                };
                (instruction(accounts, ix::AcceptAuthority {}), by)
            }
        };
        (vec![ix], vec![self.wallet(by)])
    }

    fn set_authority(
        &self,
        n: usize,
        slot: usize,
        by: usize,
        to: Option<usize>,
        kind: token_ix::AuthorityType,
    ) -> Instruction {
        let account = self.nft_slot(n, slot);
        let to = to.map(|to| self.wallet(to).pubkey());
        let by = self.wallet(by).pubkey();
        token_ix::set_authority(&spl_token_2022::ID, &account, to.as_ref(), kind, &by, &[]).unwrap()
    }
}
