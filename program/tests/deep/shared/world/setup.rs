//! The chains that inputs start from.

use std::cell::RefCell;

use super::*;

const SETUPS: usize = 4;

thread_local! {
    /// Set up once, then copied for every input.
    static WORLDS: RefCell<[Option<World>; SETUPS]> = const { RefCell::new([None, None, None, None]) };
}

/// 0 and 1: about the largest target for today's TINY, under both token programs. 2: the
/// smallest target. 3: about the largest there can ever be.
pub fn world(setup: usize) -> World {
    WORLDS.with_borrow_mut(|worlds| {
        worlds[setup % SETUPS]
            .get_or_insert_with(|| World::new(setup % SETUPS))
            .copy()
    })
}

impl World {
    fn new(setup: usize) -> World {
        let kind = BOTH[usize::from(setup != 0)];
        let exts: &[Ext] = if setup == 0 { &[] } else { &[Ext::Metadata] };
        let mut env = Env::new(kind, exts, false);
        let svm = std::mem::take(&mut env.svm);
        // Signatures are not what this looks at, and they are slow.
        env.svm = svm.with_sigverify(false).with_transaction_history(0);
        // With the treasury's 974M, what users have makes up all the TINY there is.
        let (target, funds) = match setup {
            0 | 1 => (244_337_000, 1_000_000_000_000_000),
            2 => (staking::MIN_TARGET, 100_000_000_000_000),
            _ => (4_600_000_000_000, (u64::MAX - TINY_SUPPLY) / USERS as u64),
        };
        let mut users: Vec<User> = (0..USERS)
            .map(|_| {
                let key = env.wallet();
                env.svm.airdrop(&key.pubkey(), 1 << 46).unwrap();
                let tiny = env.tiny_account(&key.pubkey());
                env.issue_tiny(tiny, funds);
                let ram = tiny;
                User { key, tiny, ram }
            })
            .collect();
        env.initialize(COOLDOWN, target).unwrap();
        for user in &mut users {
            user.ram = env.ram_account(&user.key.pubkey());
        }
        let agents = [users[0].pk(), Pubkey::new_unique()];

        let first = env.now();
        let (strange, sets) = strange_accounts(&mut env, &users, &agents, exts);
        // The first one was used for those, and is closed.
        let ids = std::array::from_fn(|n| {
            let time = if n == 0 { first } else { env.now() };
            id_at(time, IDS[n % IDS.len()])
        });
        let nfts = std::array::from_fn(|n| nft_key(&users[n / IDS.len()].pk(), ids[n]));
        let model = Model {
            now: env.now(),
            target,
            target_set_at: START,
            cooldown: COOLDOWN,
            paused: false,
            authority: USERS,
            pending_authority: None,
            ram_uri: staking::RAM_URI.into(),
            tiny_supply: TINY_SUPPLY + USERS as u64 * funds,
            ram_supply: 0,
            total_staked: 0,
            tiny: [funds; USERS],
            ram: [0; USERS],
            stakes: Default::default(),
            locks: Default::default(),
            ids,
            used: [(0, ids[0])].into(),
            opened: 1,
            slots: Default::default(),
            junk: Vec::new(),
            donated_tiny: 0,
            donated_ram: 0,
            burned_directly: 0,
        };
        let world = World {
            env,
            users,
            agents,
            nfts,
            loose: nfts.iter().map(loose_key).collect(),
            model,
            strange,
            sets,
            seen: Seen::new(),
        };
        world.check();
        world
    }

    fn copy(&self) -> World {
        World {
            env: Env {
                svm: self.env.svm.clone(),
                kind: self.env.kind,
                deployer: self.env.deployer.insecure_clone(),
                mint: self.env.mint,
                mint_authority: self.env.mint_authority.insecure_clone(),
                treasury: self.env.treasury,
            },
            users: self
                .users
                .iter()
                .map(|user| User {
                    key: user.key.insecure_clone(),
                    ..*user
                })
                .collect(),
            agents: self.agents,
            nfts: self.nfts,
            loose: self.loose.iter().map(Keypair::insecure_clone).collect(),
            model: self.model.clone(),
            strange: self.strange.clone(),
            sets: self.sets.clone(),
            seen: Seen::new(),
        }
    }
}

impl Env {
    /// A mint of 6 decimals that `authority` can mint, like RAM.
    fn blank_mint(&mut self, authority: &Pubkey) -> Pubkey {
        let (payer, key) = (self.deployer.insecure_clone(), Keypair::new());
        let (program, mint, space) = (spl_token_2022::ID, key.pubkey(), MintState::LEN);
        let from = payer.pubkey();
        let ixs = [
            system_instruction::create_account(&from, &mint, 1 << 24, space as u64, &program),
            token_ix::initialize_mint2(&program, &mint, authority, None, DECIMALS).unwrap(),
        ];
        self.send(&ixs, &[&payer, &key]).unwrap();
        mint
    }
}

/// What somebody could pass instead of the right account: everything the program has, and
/// things made to look like it.
fn strange_accounts(
    env: &mut Env,
    users: &[User],
    agents: &[Pubkey],
    exts: &[Ext],
) -> (Vec<Pubkey>, Vec<Fakes>) {
    let mut strange = vec![env.treasury, Pubkey::new_unique(), SYSTEM, staking::ID, ATA];
    // Another mint like TINY, with accounts for everyone.
    let mint = env.mint;
    env.mint = env.create_mint(exts, false);
    let mut tiny = vec![(mint, env.mint)];
    tiny.push((vault_key(), env.tiny_account(&config_key())));
    for user in users {
        let account = env.tiny_account(&user.pk());
        env.issue_tiny(account, 1 << 50);
        tiny.push((user.tiny, account));
    }
    env.mint = mint;
    // Another one like RAM, which the config can mint too. Anyone can make that.
    let program = spl_token_2022::ID;
    let maker = env.deployer.insecure_clone();
    let fake = env.blank_mint(&maker.pubkey());
    let mut ram = vec![(ram_key(), fake)];
    ram.push((
        ram_vault_key(),
        env.token_account(program, fake, &config_key()),
    ));
    for user in users {
        let account = env.token_account(program, fake, &user.pk());
        let by = maker.pubkey();
        let ix = token_ix::mint_to(&program, &fake, &account, &by, &[], 1 << 50).unwrap();
        env.send(&[ix], &[&maker]).unwrap();
        ram.push((user.ram, account));
    }
    let kind = token_ix::AuthorityType::MintTokens;
    let (by, to) = (maker.pubkey(), config_key());
    let ix = token_ix::set_authority(&program, &fake, Some(&to), kind, &by, &[]).unwrap();
    env.send(&[ix], &[&maker]).unwrap();
    // The vaults' owner has other accounts too.
    strange.push(env.tiny_account(&config_key()));
    strange.push(env.ram_account(&config_key()));
    // NFTs that look like a lock's. For that there has to be a lock, which then closes.
    let id = id_at(env.now(), IDS[0]);
    let nft = nft_key(&users[0].pk(), id);
    env.mint_ram(&users[0], id, RAM, u64::MAX).unwrap();
    for user in users {
        let (copy, account) = env.copy_nft(user, &nft);
        strange.extend([copy, account]);
    }
    // The right bytes under another program.
    for real in [config_key(), lock_of(&nft), nft] {
        let mut forged = env.svm.get_account(&real).unwrap();
        forged.owner = Pubkey::new_unique();
        let key = Pubkey::new_unique();
        env.svm.set_account(key, forged).unwrap();
        strange.push(key);
    }
    env.burn_ram(&users[0], id, RAM, 0).unwrap();
    env.wait(COOLDOWN);
    env.unlock(&users[0], id).unwrap();

    strange.extend([config_key(), vault_key(), ram_key(), ram_vault_key(), mint]);
    strange.extend(BOTH.map(Kind::program));
    for user in users {
        strange.extend([user.pk(), user.tiny, user.ram]);
        strange.extend(agents.iter().map(|agent| position_key(&user.pk(), agent)));
    }
    strange.push(collection_key());

    // Somebody else's things instead of one's own, all or some.
    let mut sets = vec![tiny, ram];
    for (a, b) in [(0, 1), (1, 2), (2, 0)] {
        let (from, to): (&User, &User) = (&users[a], &users[b]);
        sets.push(vec![(from.tiny, to.tiny), (from.ram, to.ram)]);
    }
    strange.extend(sets.iter().take(2).flatten().map(|(_, fake)| *fake));
    (strange, sets)
}
