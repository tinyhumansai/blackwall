//! Staking RAM.

use crate::harness::*;

impl Env {
    /// The accounts of `stake`, all of them right.
    pub fn stake_accounts(&self, user: &User, agent: &Pubkey) -> staking::accounts::Stake {
        staking::accounts::Stake {
            owner: user.pk(),
            agent: *agent,
            config: config_key(),
            position: position_key(&user.pk(), agent),
            ram_mint: ram_key(),
            ram_vault: ram_vault_key(),
            owner_ram: user.ram,
            ram_token_program: spl_token_2022::ID,
            system_program: SYSTEM,
        }
    }

    /// `stake`: `user` stakes `amount` RAM for `agent`.
    pub fn stake(&mut self, user: &User, agent: &Pubkey, amount: u64) -> Outcome {
        let args = staking::instruction::Stake { amount };
        self.call(self.stake_accounts(user, agent), args, &user.key)
    }

    /// `unstake`: `signer` unstakes `amount` from `position`, which may not be theirs.
    pub fn unstake_from(&mut self, signer: &Keypair, position: Pubkey, amount: u64) -> Outcome {
        let accounts = staking::accounts::Unstake {
            owner: signer.pubkey(),
            config: config_key(),
            position,
        };
        self.call(accounts, staking::instruction::Unstake { amount }, signer)
    }

    /// `unstake`: `user` unstakes `amount` of what they staked for `agent`.
    pub fn unstake(&mut self, user: &User, agent: &Pubkey, amount: u64) -> Outcome {
        self.unstake_from(&user.key, position_key(&user.pk(), agent), amount)
    }

    /// The accounts of `move_stake`, all of them right for the chain as it is now.
    pub fn move_accounts(
        &self,
        user: &User,
        from: &Pubkey,
        to: &Pubkey,
    ) -> staking::accounts::MoveStake {
        let arrival = arrival_key(&user.pk(), from);
        staking::accounts::MoveStake {
            owner: user.pk(),
            agent: *to,
            config: config_key(),
            from: position_key(&user.pk(), from),
            from_arrival: (!self.is_gone(&arrival)).then_some(arrival),
            to: position_key(&user.pk(), to),
            to_arrival: arrival_key(&user.pk(), to),
            system_program: SYSTEM,
        }
    }

    /// `move_stake`: `user` moves `amount` of what they staked for `from` to `to`.
    pub fn move_stake(&mut self, user: &User, from: &Pubkey, to: &Pubkey, amount: u64) -> Outcome {
        let accounts = self.move_accounts(user, from, to);
        self.call(
            accounts,
            staking::instruction::MoveStake { amount },
            &user.key,
        )
    }

    /// The accounts of `withdraw`, all of them right.
    pub fn withdraw_accounts(&self, user: &User, agent: &Pubkey) -> staking::accounts::Withdraw {
        staking::accounts::Withdraw {
            owner: user.pk(),
            config: config_key(),
            position: position_key(&user.pk(), agent),
            ram_mint: ram_key(),
            ram_vault: ram_vault_key(),
            owner_ram: user.ram,
            ram_token_program: spl_token_2022::ID,
        }
    }

    /// `withdraw`: `user` takes out what cooled down of what they staked for `agent`.
    pub fn withdraw(&mut self, user: &User, agent: &Pubkey) -> Outcome {
        let accounts = self.withdraw_accounts(user, agent);
        self.call(accounts, staking::instruction::Withdraw {}, &user.key)
    }
}
