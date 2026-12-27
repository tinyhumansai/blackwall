//! The models that the proofs use, next to the real programs: Token-2022 as it is on mainnet,
//! and litesvm's token, associated token and system programs.
//!
//! Each call runs on the same random accounts in both. Where the real program succeeds, the model
//! must succeed too, and leave the same accounts. That is what makes a proof about the model hold
//! for the chain. The other way round matters for what "can't be blocked": where the model
//! succeeds and the real program doesn't, the test must know why.

use std::panic::{catch_unwind, AssertUnwindSafe};

use anchor_lang::{
    prelude::*,
    solana_program::{instruction::Instruction, system_instruction},
    system_program::{CreateAccount, CreateAccountAllowPrefund, Transfer},
};
use anchor_spl::{
    associated_token::{
        get_associated_token_address_with_program_id, spl_associated_token_account, Create,
    },
    token_2022::spl_token_2022::{
        extension::{group_member_pointer, metadata_pointer, ExtensionType},
        instruction::{self as token, AuthorityType},
    },
    token_interface::*,
};
use litesvm::LiteSVM;
use solana_account::Account;
use solana_keypair::Keypair;
use solana_message::Message;
use solana_signer::Signer;
use solana_transaction::Transaction;
use staking_proofs::{
    accounts::{TOKEN, TOKEN_2022},
    layout::NFT_LEN,
    stubs, tokens as model,
};

const MAINNET_TOKEN_2022: &[u8] =
    include_bytes!("../../../program/tests/fork/mainnet/token_2022.so");
const CASES: usize = 20_000;

/// The same numbers in every run.
struct Dice(u64);
impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 20) as usize % sides
    }
    fn one<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.roll(of.len())]
    }
    /// True once in `n` times.
    fn rarely(&mut self, n: usize) -> bool {
        self.roll(n) == 0
    }
}

/// An account as a call gets it.
#[derive(Clone, Debug)]
struct Given {
    key: Pubkey,
    signs: bool,
    writable: bool,
    account: Account,
}

fn given(key: Pubkey, owner: Pubkey, lamports: u64, data: Vec<u8>) -> Given {
    let account = Account {
        lamports,
        data,
        owner,
        executable: false,
        rent_epoch: u64::MAX,
    };
    Given {
        key,
        signs: false,
        writable: true,
        account,
    }
}

fn chain() -> (LiteSVM, Keypair) {
    let mut svm = LiteSVM::new()
        .with_sigverify(false)
        .with_blockhash_check(false)
        .with_transaction_history(0);
    svm.add_program(TOKEN_2022, MAINNET_TOKEN_2022).unwrap();
    let payer = Keypair::new();
    svm.airdrop(&payer.pubkey(), 100_000_000_000).unwrap();
    // The program asks the chain for it, so the price is whatever this chain has.
    let rent = svm.minimum_balance_for_rent_exemption(0) / 128;
    stubs::RENT_FOR_A_BYTE.store(rent, std::sync::atomic::Ordering::Relaxed);
    (svm, payer)
}

/// What the accounts are after the real program ran, or its error.
fn real(
    chain: &mut (LiteSVM, Keypair),
    accounts: &[Given],
    mut call: Instruction,
) -> std::result::Result<Vec<Account>, String> {
    let (svm, payer) = chain;
    for one in accounts {
        svm.set_account(one.key, one.account.clone()).unwrap();
    }
    // Who signs and what may change is as given, not as the builder of the instruction says.
    for meta in &mut call.accounts {
        if let Some(one) = accounts.iter().find(|one| one.key == meta.pubkey) {
            (meta.is_signer, meta.is_writable) = (one.signs, one.writable);
        }
    }
    let transaction = Transaction::new_unsigned(Message::new(&[call], Some(&payer.pubkey())));
    let done = svm
        .send_transaction(transaction)
        .map_err(|error| format!("{:?}", error.err));
    let after = accounts
        .iter()
        .map(|one| svm.get_account(&one.key).unwrap_or_default())
        .collect();
    done.map(|_| after)
}

/// The same for the model. Room is left for what gets longer.
fn modelled(
    accounts: &[Given],
    call: impl for<'a> FnOnce(&[AccountInfo<'a>]),
) -> Option<Vec<Account>> {
    let mut after: Vec<Given> = accounts.to_vec();
    let lengths: Vec<usize> = after.iter().map(|one| one.account.data.len()).collect();
    let mut owners: Vec<Pubkey> = after.iter().map(|one| one.account.owner).collect();
    let mut kept = vec![];
    let ended = {
        let infos: Vec<AccountInfo> = after
            .iter_mut()
            .zip(&mut owners)
            .zip(&lengths)
            .map(|((one, owner), length)| {
                one.account.data.resize(1000, 0);
                // `assign` writes to the owner through a reference that can't change.
                let owner: &Pubkey = unsafe { &*(owner as *mut Pubkey) };
                AccountInfo::new(
                    &one.key,
                    one.signs,
                    one.writable,
                    &mut one.account.lamports,
                    &mut one.account.data[..*length],
                    owner,
                    false,
                )
            })
            .collect();
        let ended = catch_unwind(AssertUnwindSafe(|| call(&infos))).is_err();
        for info in &infos {
            kept.push(Account {
                lamports: info.lamports(),
                data: info.data.borrow().to_vec(),
                owner: *info.owner,
                executable: false,
                rent_epoch: u64::MAX,
            });
        }
        ended
    };
    (!ended).then_some(kept)
}

/// What is in the accounts, to read.
fn told(accounts: &[Given]) -> String {
    let number = |data: &[u8], at: usize| u64::from_le_bytes(data[at..at + 8].try_into().unwrap());
    let mut text = String::new();
    for one in accounts {
        let data = &one.account.data;
        text += &format!(
            "\n{} signs {} writable {} owner {} SOL {} length {}",
            one.key,
            one.signs,
            one.writable,
            one.account.owner,
            one.account.lamports,
            data.len()
        );
        if data.len() == 82 {
            text += &format!(
                " minter {} supply {} decimals {} ready {}",
                data[0],
                number(data, 36),
                data[44],
                data[45]
            );
        } else if data.len() >= 165 {
            let key = |at: usize| Pubkey::try_from(&data[at..at + 32]).unwrap();
            text += &format!(
                " mint {} of {} amount {} delegate {} {} for {} state {} closer {} {}",
                key(0),
                key(32),
                number(data, 64),
                data[72],
                key(76),
                number(data, 121),
                data[108],
                data[129],
                key(133)
            );
        }
    }
    text
}

/// Compares the first `base` bytes, which are all that the program reads, the SOL and the owner.
fn same(real: &Account, model: &Account, base: usize) -> bool {
    if real.lamports == 0 && model.lamports == 0 {
        // Gone at the end of the transaction, whatever is in it.
        return true;
    }
    let part = |account: &Account| account.data[..base.min(account.data.len())].to_vec();
    real.lamports == model.lamports && real.owner == model.owner && part(real) == part(model)
}

#[derive(Default, Debug)]
struct Seen {
    both: usize,
    neither: usize,
    /// Errors of the real program where the model succeeds.
    only_model: std::collections::BTreeMap<String, usize>,
}

fn compare(
    seen: &mut Seen,
    chain: &mut (LiteSVM, Keypair),
    accounts: &[Given],
    instruction: Instruction,
    base: &[usize],
    call: impl for<'a> FnOnce(&[AccountInfo<'a>]),
) {
    let model = modelled(accounts, call);
    match (real(chain, accounts, instruction), model) {
        (Ok(real), Some(model)) => {
            for i in 0..accounts.len() {
                assert!(
                    same(&real[i], &model[i], base[i]),
                    "{i}: real {:?}\nmodel {:?}\nbefore {}",
                    real[i],
                    model[i],
                    told(accounts)
                );
            }
            seen.both += 1;
        }
        (Ok(_), None) => panic!("only the real program succeeds: {}", told(accounts)),
        (Err(_), None) => seen.neither += 1,
        (Err(error), Some(_)) => *seen.only_model.entry(error).or_default() += 1,
    }
}

// Accounts of the token programs. Most are fine, and each part is sometimes not.

const SOL: u64 = 1_000_000_000;
const AMOUNTS: [u64; 7] = [0, 1, 2, 1000, u64::MAX - 1, u64::MAX, 1 << 63];

fn put(data: &mut [u8], at: usize, bytes: &[u8]) {
    data[at..at + bytes.len()].copy_from_slice(bytes);
}

fn token_account(
    dice: &mut Dice,
    mint: &Pubkey,
    owner: &Pubkey,
    amount: u64,
    program: Pubkey,
) -> Given {
    let long = program == TOKEN_2022 && dice.rarely(2);
    let mut data = vec![0; if long { 170 } else { 165 }];
    if long {
        // An account, which can't change its owner, as associated ones are.
        put(&mut data, 165, &[2, 7]);
    }
    let other = Pubkey::new_unique();
    put(
        &mut data,
        0,
        if dice.rarely(12) { &other } else { mint }.as_ref(),
    );
    put(
        &mut data,
        32,
        if dice.rarely(6) { &other } else { owner }.as_ref(),
    );
    put(&mut data, 64, &amount.to_le_bytes());
    if dice.rarely(3) {
        put(&mut data, 72, &[1]);
        put(
            &mut data,
            76,
            if dice.rarely(3) { &other } else { owner }.as_ref(),
        );
        put(&mut data, 121, &dice.one(&AMOUNTS).to_le_bytes());
    }
    data[108] = dice.one(&[1, 1, 1, 1, 1, 1, 1, 1, 0, 2]);
    if dice.rarely(4) {
        put(&mut data, 129, &[1]);
        put(
            &mut data,
            133,
            if dice.rarely(2) { &other } else { owner }.as_ref(),
        );
    }
    let program = if dice.rarely(20) { other } else { program };
    let mut account = given(Pubkey::new_unique(), program, SOL, data);
    account.writable = !dice.rarely(25);
    account
}

fn mint_account(dice: &mut Dice, authority: &Pubkey, supply: u64, program: Pubkey) -> Given {
    let mut data = vec![0; 82];
    if !dice.rarely(8) {
        put(&mut data, 0, &[1]);
        put(
            &mut data,
            4,
            if dice.rarely(8) {
                Pubkey::new_unique()
            } else {
                *authority
            }
            .as_ref(),
        );
    }
    put(&mut data, 36, &supply.to_le_bytes());
    data[44] = 6;
    data[45] = u8::from(!dice.rarely(25));
    let program = if dice.rarely(25) {
        Pubkey::new_unique()
    } else {
        program
    };
    let mut account = given(Pubkey::new_unique(), program, SOL, data);
    account.writable = !dice.rarely(25);
    account
}

fn signer(dice: &mut Dice) -> Given {
    let mut account = given(Pubkey::new_unique(), System::id(), SOL, vec![]);
    account.signs = !dice.rarely(15);
    account
}

fn report(name: &str, seen: &Seen) {
    println!("{name}: {seen:?}");
    assert!(
        seen.both > 100 && seen.neither > 100,
        "{name} hardly tests anything: {seen:?}"
    );
}

#[test]
fn transfers() {
    for program in [TOKEN, TOKEN_2022] {
        let (mut dice, mut chain, mut seen) = (Dice(1), chain(), Seen::default());
        for _ in 0..CASES {
            let by = signer(&mut dice);
            // All accounts of a mint together never hold more than its supply.
            let (has, amount) = (dice.one(&AMOUNTS), dice.one(&AMOUNTS));
            let had = dice.one(&AMOUNTS).min(u64::MAX - has);
            let mint = mint_account(&mut dice, &by.key, has + had, program);
            let from = token_account(&mut dice, &mint.key, &by.key, has, program);
            let to = token_account(&mut dice, &mint.key, &by.key, had, program);
            let decimals = if dice.rarely(20) { 5 } else { 6 };
            let call = token::transfer_checked(
                &program,
                &from.key,
                &mint.key,
                &to.key,
                &by.key,
                &[],
                amount,
                decimals,
            )
            .unwrap();
            compare(
                &mut seen,
                &mut chain,
                &[from, mint, to, by],
                call,
                &[165, 82, 165, 0],
                |a| {
                    let accounts = TransferChecked {
                        from: a[0].clone(),
                        mint: a[1].clone(),
                        to: a[2].clone(),
                        authority: a[3].clone(),
                    };
                    model::transfer_checked(CpiContext::new(program, accounts), amount, decimals)
                        .unwrap();
                },
            );
        }
        report("transfer", &seen);
        assert!(seen.only_model.is_empty(), "{seen:?}");
    }
}

#[test]
fn burns() {
    for program in [TOKEN, TOKEN_2022] {
        let (mut dice, mut chain, mut seen) = (Dice(2), chain(), Seen::default());
        for _ in 0..CASES {
            let by = signer(&mut dice);
            let (has, supply, amount) =
                (dice.one(&AMOUNTS), dice.one(&AMOUNTS), dice.one(&AMOUNTS));
            let mint = mint_account(&mut dice, &by.key, supply.max(has), program);
            let from = token_account(&mut dice, &mint.key, &by.key, has, program);
            let call = token::burn(&program, &from.key, &mint.key, &by.key, &[], amount).unwrap();
            compare(
                &mut seen,
                &mut chain,
                &[mint, from, by],
                call,
                &[82, 165, 0],
                |a| {
                    let accounts = Burn {
                        mint: a[0].clone(),
                        from: a[1].clone(),
                        authority: a[2].clone(),
                    };
                    model::burn(CpiContext::new(program, accounts), amount).unwrap();
                },
            );
        }
        report("burn", &seen);
        assert!(seen.only_model.is_empty(), "{seen:?}");
    }
}

#[test]
fn mints() {
    let (mut dice, mut chain, mut seen) = (Dice(3), chain(), Seen::default());
    for _ in 0..CASES {
        let by = signer(&mut dice);
        let (has, supply, amount) = (dice.one(&AMOUNTS), dice.one(&AMOUNTS), dice.one(&AMOUNTS));
        let mint = mint_account(&mut dice, &by.key, supply.max(has), TOKEN_2022);
        let to = token_account(&mut dice, &mint.key, &by.key, has, TOKEN_2022);
        let call = token::mint_to(&TOKEN_2022, &mint.key, &to.key, &by.key, &[], amount).unwrap();
        compare(
            &mut seen,
            &mut chain,
            &[mint, to, by],
            call,
            &[82, 165, 0],
            |a| {
                let accounts = MintTo {
                    mint: a[0].clone(),
                    to: a[1].clone(),
                    authority: a[2].clone(),
                };
                model::mint_to(CpiContext::new(TOKEN_2022, accounts), amount).unwrap();
            },
        );
    }
    report("mint", &seen);
    assert!(seen.only_model.is_empty(), "{seen:?}");
}

#[test]
fn closing_token_accounts() {
    let (mut dice, mut chain, mut seen) = (Dice(4), chain(), Seen::default());
    for _ in 0..CASES {
        let by = signer(&mut dice);
        let has = dice.one(&[0, 0, 0, 1]);
        let what = token_account(&mut dice, &Pubkey::new_unique(), &by.key, has, TOKEN_2022);
        let mut to = given(Pubkey::new_unique(), System::id(), 5 * SOL, vec![]);
        to.writable = !dice.rarely(20);
        let call = token::close_account(&TOKEN_2022, &what.key, &to.key, &by.key, &[]).unwrap();
        compare(
            &mut seen,
            &mut chain,
            &[what, to, by],
            call,
            &[165, 0, 0],
            |a| {
                let accounts = CloseAccount {
                    account: a[0].clone(),
                    destination: a[1].clone(),
                    authority: a[2].clone(),
                };
                model::close_account(CpiContext::new(TOKEN_2022, accounts)).unwrap();
                assert!(*a[0].owner == System::id());
            },
        );
    }
    report("close", &seen);
    assert!(seen.only_model.is_empty(), "{seen:?}");
}

#[test]
fn new_accounts_and_sol() {
    let mut chain = chain();
    let rent = |space: usize| stubs::minimum_balance(&Rent::default(), space);
    for way in 0..3 {
        let (mut dice, mut seen) = (Dice(5 + way), Seen::default());
        for _ in 0..CASES {
            let mut from = signer(&mut dice);
            from.writable = !dice.rarely(20);
            let holds = dice.one(&[0, 0, 0, 1, rent(0), rent(170), SOL]);
            // Without SOL there is no account.
            let owner = if holds > 0 && dice.rarely(10) {
                TOKEN
            } else {
                System::id()
            };
            let data = if holds > 0 && dice.rarely(10) {
                vec![0; 9]
            } else {
                vec![]
            };
            let mut to = given(Pubkey::new_unique(), owner, holds, data);
            (to.signs, to.writable) = (!dice.rarely(10), !dice.rarely(20));
            let space = dice.one(&[113u64, 121, 170, NFT_LEN as u64]);
            let lamports = dice.one(&[0, rent(space as usize), rent(NFT_LEN), SOL, SOL + 1]);
            let (a, b) = (from.key, to.key);
            let call = match way {
                0 => system_instruction::create_account(&a, &b, lamports, space, &TOKEN_2022),
                1 => system_instruction::create_account_allow_prefund(
                    &b,
                    (lamports > 0).then_some((&a, lamports)),
                    space,
                    &TOKEN_2022,
                ),
                _ => system_instruction::transfer(&a, &b, lamports),
            };
            compare(&mut seen, &mut chain, &[from, to], call, &[0, 400], |a| {
                let (from, to) = (a[0].clone(), a[1].clone());
                match way {
                    0 => model::create_account(
                        CpiContext::new(System::id(), CreateAccount { from, to }),
                        lamports,
                        space,
                        &TOKEN_2022,
                    ),
                    1 => model::create_account_allow_prefund(
                        CpiContext::new(System::id(), CreateAccountAllowPrefund { from, to }),
                        lamports,
                        space,
                        &TOKEN_2022,
                    ),
                    _ => model::send_sol(
                        CpiContext::new(System::id(), Transfer { from, to }),
                        lamports,
                    ),
                }
                .unwrap();
            });
        }
        report(
            ["create", "create with SOL there", "send"][way as usize],
            &seen,
        );
        // An account may not be left with less than its rent. The program always pays that.
        for error in seen.only_model.keys() {
            assert!(error.contains("InsufficientFundsForRent"), "{seen:?}");
        }
    }
}

/// The whole life of a lock's NFT, one call after the other, with the same accounts in both.
#[test]
fn an_nft_from_its_first_byte_to_its_last() {
    let mut chain = chain();
    let mut dice = Dice(9);
    let new = |key| given(key, System::id(), 0, vec![]);
    let mut config = signer(&mut dice);
    config.signs = true;
    let mut holder = given(Pubkey::new_unique(), System::id(), 10 * SOL, vec![]);
    holder.signs = true;
    let mut mint = new(Pubkey::new_unique());
    mint.signs = true;
    let (c, h, m) = (config.key, holder.key, mint.key);
    let mut group = given(Pubkey::new_unique(), TOKEN_2022, SOL, vec![]);
    let g = group.key;
    let nft = new(get_associated_token_address_with_program_id(
        &h,
        &m,
        &TOKEN_2022,
    ));
    let t = nft.key;

    // The collection, made by the real program only: `initialize` isn't part of these models.
    {
        use anchor_spl::token_2022::spl_token_2022::extension::group_pointer;
        let length = ExtensionType::try_calculate_account_len::<token_state::Mint>(&[
            ExtensionType::GroupPointer,
        ])
        .unwrap();
        group.account.data = vec![0; length];
        group.signs = false;
        for call in [
            group_pointer::instruction::initialize(&TOKEN_2022, &g, None, Some(g)).unwrap(),
            token::initialize_mint2(&TOKEN_2022, &g, &c, None, 0).unwrap(),
            spl_token_group_interface::instruction::initialize_group(
                &TOKEN_2022,
                &g,
                &g,
                &c,
                Some(c),
                u64::MAX,
            ),
        ] {
            group.account =
                real(&mut chain, &[group.clone(), config.clone()], call).unwrap()[0].clone();
        }
    }

    let mut accounts = vec![config, holder, mint, group, nft];
    let mut step = |name: &str, call: Instruction, run: &dyn Fn(&[AccountInfo])| {
        let real =
            real(&mut chain, &accounts, call).unwrap_or_else(|error| panic!("{name}: {error}"));
        let model = modelled(&accounts, |infos| run(infos))
            .unwrap_or_else(|| panic!("{name}: the model refuses"));
        for i in 0..accounts.len() {
            // The program reads an account up to the byte that says what it is.
            assert!(
                same(&real[i], &model[i], 166),
                "{name} {i}: {:?} {:?}",
                real[i],
                model[i]
            );
        }
        for (one, after) in accounts.iter_mut().zip(real) {
            one.account = after;
        }
    };

    let rent = stubs::minimum_balance(&Rent::default(), NFT_LEN + 400);
    step(
        "create",
        system_instruction::create_account(&h, &m, rent, NFT_LEN as u64, &TOKEN_2022),
        &|a| {
            let accounts = CreateAccount {
                from: a[1].clone(),
                to: a[2].clone(),
            };
            model::create_account(
                CpiContext::new(System::id(), accounts),
                rent,
                NFT_LEN as u64,
                &TOKEN_2022,
            )
            .unwrap();
        },
    );
    step(
        "member pointer",
        group_member_pointer::instruction::initialize(&TOKEN_2022, &m, None, Some(m)).unwrap(),
        &|a| {
            let accounts = GroupMemberPointerInitialize {
                token_program_id: a[0].clone(),
                mint: a[2].clone(),
            };
            model::member_pointer(CpiContext::new(TOKEN_2022, accounts), None, Some(m)).unwrap();
            assert!(model::written().member_pointer == Some((None, Some(m))));
        },
    );
    step(
        "metadata pointer",
        metadata_pointer::instruction::initialize(&TOKEN_2022, &m, None, Some(m)).unwrap(),
        &|a| {
            let accounts = MetadataPointerInitialize {
                token_program_id: a[0].clone(),
                mint: a[2].clone(),
            };
            model::metadata_pointer(CpiContext::new(TOKEN_2022, accounts), None, Some(m)).unwrap();
        },
    );
    step(
        "close authority",
        token::initialize_mint_close_authority(&TOKEN_2022, &m, Some(&c)).unwrap(),
        &|a| {
            let accounts = MintCloseAuthorityInitialize {
                token_program_id: a[0].clone(),
                mint: a[2].clone(),
            };
            model::close_authority(CpiContext::new(TOKEN_2022, accounts), Some(&c)).unwrap();
            assert!(model::written().closer == Some(c));
        },
    );
    step(
        "mint",
        token::initialize_mint2(&TOKEN_2022, &m, &c, None, 0).unwrap(),
        &|a| {
            model::initialize_mint2(
                CpiContext::new(TOKEN_2022, InitializeMint2 { mint: a[2].clone() }),
                0,
                &c,
                None,
            )
            .unwrap();
        },
    );
    step(
        "associated account",
        spl_associated_token_account::instruction::create_associated_token_account(
            &h,
            &h,
            &m,
            &TOKEN_2022,
        ),
        &|a| {
            let accounts = Create {
                payer: a[1].clone(),
                associated_token: a[4].clone(),
                authority: a[1].clone(),
                mint: a[2].clone(),
                system_program: a[0].clone(),
                token_program: program(&TOKEN_2022, a),
            };
            model::create_associated(CpiContext::new(anchor_spl::associated_token::ID, accounts))
                .unwrap();
        },
    );
    step(
        "name",
        anchor_spl::compat::spl_token_metadata_interface::instruction::initialize(
            &TOKEN_2022,
            &m,
            &c,
            &m,
            &c,
            "name".into(),
            "symbol".into(),
            "uri".into(),
        ),
        &|a| {
            let accounts = TokenMetadataInitialize {
                program_id: a[0].clone(),
                metadata: a[2].clone(),
                update_authority: a[0].clone(),
                mint_authority: a[0].clone(),
                mint: a[2].clone(),
            };
            model::write_name(
                CpiContext::new(TOKEN_2022, accounts),
                "name".into(),
                "symbol".into(),
                "uri".into(),
            )
            .unwrap();
        },
    );
    step(
        "group",
        spl_token_group_interface::instruction::initialize_member(&TOKEN_2022, &m, &m, &c, &g, &c),
        &|a| {
            let accounts = TokenMemberInitialize {
                program_id: a[0].clone(),
                member: a[2].clone(),
                member_mint: a[2].clone(),
                member_mint_authority: a[0].clone(),
                group: a[3].clone(),
                group_update_authority: a[0].clone(),
            };
            model::join_group(CpiContext::new(TOKEN_2022, accounts)).unwrap();
            assert!(model::written().group == Some(g));
        },
    );
    step(
        "mint one",
        token::mint_to(&TOKEN_2022, &m, &t, &c, &[], 1).unwrap(),
        &|a| {
            let accounts = MintTo {
                mint: a[2].clone(),
                to: a[4].clone(),
                authority: a[0].clone(),
            };
            model::mint_to(CpiContext::new(TOKEN_2022, accounts), 1).unwrap();
        },
    );
    step(
        "no more",
        token::set_authority(&TOKEN_2022, &m, None, AuthorityType::MintTokens, &c, &[]).unwrap(),
        &|a| {
            let accounts = SetAuthority {
                current_authority: a[0].clone(),
                account_or_mint: a[2].clone(),
            };
            model::set_authority(
                CpiContext::new(TOKEN_2022, accounts),
                AuthorityType::MintTokens,
                None,
            )
            .unwrap();
        },
    );
    step(
        "burn",
        token::burn(&TOKEN_2022, &t, &m, &h, &[], 1).unwrap(),
        &|a| {
            let accounts = Burn {
                mint: a[2].clone(),
                from: a[4].clone(),
                authority: a[1].clone(),
            };
            model::burn(CpiContext::new(TOKEN_2022, accounts), 1).unwrap();
        },
    );
    step(
        "close the account",
        token::close_account(&TOKEN_2022, &t, &h, &h, &[]).unwrap(),
        &|a| {
            let accounts = CloseAccount {
                account: a[4].clone(),
                destination: a[1].clone(),
                authority: a[1].clone(),
            };
            model::close_account(CpiContext::new(TOKEN_2022, accounts)).unwrap();
        },
    );
    step(
        "close the mint",
        token::close_account(&TOKEN_2022, &m, &h, &c, &[]).unwrap(),
        &|a| {
            let accounts = CloseAccount {
                account: a[2].clone(),
                destination: a[1].clone(),
                authority: a[0].clone(),
            };
            model::close_account(CpiContext::new(TOKEN_2022, accounts)).unwrap();
        },
    );
}

/// An account that is only there for its address.
fn program<'a>(key: &'a Pubkey, like: &[AccountInfo<'a>]) -> AccountInfo<'a> {
    let mut info = like[0].clone();
    info.key = key;
    info
}

use anchor_spl::token_2022::spl_token_2022::state as token_state;

#[test]
fn the_mint_of_a_lock_is_as_long_as_the_model_says() {
    let extensions = vec![
        ExtensionType::GroupMemberPointer,
        ExtensionType::MetadataPointer,
        ExtensionType::MintCloseAuthority,
    ];
    assert_eq!(find_mint_account_size(Some(&extensions)).unwrap(), NFT_LEN);
}

/// Reading an account: the model and the real code say the same about every one, and accept the
/// same ones.
#[test]
fn reading_accounts() {
    use staking::{Config, Lock, Position};
    let mut dice = Dice(11);
    let mut read = [0; 5];
    for _ in 0..200_000 {
        let which = dice.roll(5);
        let name: &[u8] = [
            Config::DISCRIMINATOR,
            Lock::DISCRIMINATOR,
            Position::DISCRIMINATOR,
            &[],
            &[],
        ][which];
        let length = [
            8 + Config::INIT_SPACE,
            8 + Lock::INIT_SPACE,
            8 + Position::INIT_SPACE,
            165,
            82,
        ][which];
        // The program makes a config with room for all of it, and nothing changes its length.
        let length = if which != 0 && dice.rarely(10) {
            dice.roll(length)
        } else {
            length + dice.one(&[0, 0, 0, 90])
        };
        let mut data: Vec<u8> = (0..length).map(|_| dice.roll(256) as u8).collect();
        // Flags are mostly 0 or 1, or hardly any account would be read.
        let flags: &[usize] = [
            &[40, 105, 137][..],
            &[],
            &[],
            &[72, 108, 109, 129],
            &[0, 45, 46],
        ][which];
        for &at in flags {
            if at + 4 <= length && !dice.rarely(30) {
                put(&mut data, at, &[dice.one(&[0, 1, 1, 2, 1, 0]), 0, 0, 0]);
            }
        }
        if which == 0 && length >= 41 && data[40] == 1 && length > 138 && !dice.rarely(30) {
            data[137] &= 1;
        }
        if which > 2 {
            // With extensions: all lengths, the byte that says what it is, and the part before it.
            if dice.rarely(2) {
                data.resize(dice.one(&[83, 164, 165, 166, 170, 338, 355, 511]), 0);
            }
            if data.len() > 165 && which == 4 && !dice.rarely(5) {
                data[82..165].fill(0);
                data[165] = 1;
            }
            if data.len() > 165 {
                let kind = if dice.rarely(5) {
                    dice.one(&[0, 1, 2, 3])
                } else {
                    data[165].max(2 * u8::from(which == 3))
                };
                data[165] = if which == 3 && !dice.rarely(5) {
                    2
                } else {
                    kind
                };
            }
        }
        if !dice.rarely(20) && name.len() <= length {
            put(&mut data, 0, name);
        }
        fn both<T: AccountDeserialize>(
            data: &[u8],
            model: fn(&mut &[u8]) -> Result<T>,
            bytes: fn(&T) -> Vec<u8>,
        ) -> bool {
            let real = T::try_deserialize(&mut &data[..])
                .ok()
                .map(|value| bytes(&value));
            let model = catch_unwind(AssertUnwindSafe(|| model(&mut &data[..]).unwrap()))
                .ok()
                .map(|value| bytes(&value));
            assert!(real == model, "{real:?}\n{model:?}\n{data:?}");
            real.is_some()
        }
        fn borsh<T: AccountSerialize>(value: &T) -> Vec<u8> {
            let mut bytes = vec![];
            value.try_serialize(&mut bytes).unwrap();
            bytes
        }
        use anchor_lang::solana_program::program_pack::Pack;
        let ok = match which {
            0 => both::<Config>(&data, stubs::read_config, borsh),
            1 => both::<Lock>(&data, stubs::read_lock, borsh),
            2 => both::<Position>(&data, stubs::read_position, borsh),
            3 => both::<TokenAccount>(&data, model::read_account, |value| {
                let mut bytes = vec![0; 165];
                token_state::Account::pack(**value, &mut bytes).unwrap();
                bytes
            }),
            _ => both::<Mint>(&data, model::read_mint, |value| {
                let mut bytes = vec![0; 82];
                token_state::Mint::pack(**value, &mut bytes).unwrap();
                bytes
            }),
        };
        read[which] += usize::from(ok);
    }
    println!("read: {read:?}");
    assert!(read.iter().all(|&read| read > 1000), "{read:?}");
}

/// The arguments that the model reads by itself: the same value as borsh, from the same bytes, and
/// none from too few or wrong ones.
#[test]
fn reading_arguments() {
    let mut dice = Dice(12);
    for length in 0..40 {
        for first in 0..=255 {
            let mut data: Vec<u8> = (0..length).map(|_| dice.roll(256) as u8).collect();
            if let Some(byte) = data.first_mut() {
                *byte = first;
            }
            let model = catch_unwind(|| stubs::read_bool(&mut &data[..]).unwrap()).ok();
            assert_eq!(model, bool::deserialize(&mut &data[..]).ok(), "{data:?}");
            let model = catch_unwind(|| stubs::read_key(&mut &data[..]).unwrap()).ok();
            assert_eq!(model, Pubkey::deserialize(&mut &data[..]).ok(), "{data:?}");
        }
    }
}

/// The same for an `Arrival`, which is as long as a position. Neither can pass for the other.
#[test]
fn reading_arrivals() {
    use staking::{Arrival, Position};
    let mut dice = Dice(13);
    let mut read = 0;
    for _ in 0..50_000 {
        let length = if dice.rarely(10) { dice.roll(100) } else { 97 };
        let mut data: Vec<u8> = (0..length).map(|_| dice.roll(256) as u8).collect();
        if length >= 8 && !dice.rarely(20) {
            let name = if dice.rarely(5) {
                Position::DISCRIMINATOR
            } else {
                Arrival::DISCRIMINATOR
            };
            data[..8].copy_from_slice(name);
        }
        let real = Arrival::try_deserialize(&mut &data[..]).ok();
        let model = catch_unwind(|| stubs::read_arrival(&mut &data[..]).unwrap()).ok();
        let bytes = |value: &Arrival| {
            let mut bytes = vec![];
            value.try_serialize(&mut bytes).unwrap();
            bytes
        };
        assert_eq!(
            real.as_ref().map(bytes),
            model.as_ref().map(bytes),
            "{data:?}"
        );
        assert!(real.is_none() || Position::try_deserialize(&mut &data[..]).is_err());
        read += usize::from(real.is_some());
    }
    assert!(read > 10_000);
}
