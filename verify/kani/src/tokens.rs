//! What stands in for the two token programs: reading their accounts, and calls to them.
//!
//! The model gets what the program gives to Anchor's functions, and changes the accounts' own
//! bytes. It refuses only what the real ones always refuse, so what is proven
//! about a successful run holds for every successful run on the chain. A call that fails (`need`)
//! ends the run, as on the chain. `program/tests/staking` runs the real token programs.

use anchor_lang::{
    prelude::*,
    solana_program::program_option::COption,
    system_program::{CreateAccount, CreateAccountAllowPrefund},
};
use anchor_spl::{
    associated_token::Create,
    token_2022::spl_token_2022::{
        extension::{BaseState, Extension, ExtensionType},
        instruction::AuthorityType,
        state::{Account as State, AccountState, Mint as MintState},
    },
    token_interface::{
        Burn, CloseAccount, GroupMemberPointerInitialize, InitializeMint2,
        MetadataPointerInitialize, Mint, MintCloseAuthorityInitialize, MintTo, SetAuthority,
        TokenAccount, TokenMemberInitialize, TokenMetadataInitialize, TransferChecked,
    },
};

#[cfg(not(kani))]
use crate::kani;
pub use crate::layout::ATA_LEN;
use crate::{accounts::*, layout::NFT_LEN, stubs::*};

// Where things are in a token account and in a mint.
pub const MINT: usize = 0;
pub const OWNER: usize = 32;
pub const AMOUNT: usize = 64;
pub const DELEGATE: usize = 72;
pub const STATE: usize = 108;
pub const DELEGATED: usize = 121;
pub const CLOSER: usize = 129;
pub const MINTER: usize = 0;
pub const SUPPLY: usize = 36;
pub const DECIMALS: usize = 44;
pub const MINT_READY: usize = 45;

pub const ACCOUNT_LEN: usize = 165;
pub const MINT_LEN: usize = 82;

fn number_in(data: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes_at(data, at))
}
fn key_in(data: &[u8], at: usize) -> Pubkey {
    Pubkey::new_from_array(bytes_at(data, at))
}
fn option_in(data: &[u8], at: usize) -> Option<COption<Pubkey>> {
    match bytes_at(data, at) {
        [0, 0, 0, 0] => Some(COption::None),
        [1, 0, 0, 0] => Some(COption::Some(key_in(data, at + 4))),
        _ => None,
    }
}

/// Whether an account has the length of what it should be. With extensions, a byte after the
/// length of a token account says what it is, and the rest of a mint before that is 0. An
/// account as long as a multisig would be taken for one.
fn has_form(data: &[u8], base: usize, kind: u8) -> bool {
    if data.len() == base {
        return true;
    }
    if data.len() <= ACCOUNT_LEN || data.len() == 355 || data[ACCOUNT_LEN] != kind {
        return false;
    }
    base == ACCOUNT_LEN
        || bytes_at::<{ ACCOUNT_LEN - MINT_LEN }>(data, MINT_LEN) == [0; ACCOUNT_LEN - MINT_LEN]
}

pub fn read_account(data: &mut &[u8]) -> Result<TokenAccount> {
    let data = *data;
    if !has_form(data, ACCOUNT_LEN, 2) {
        return unreadable();
    }
    let (Some(delegate), Some(close_authority)) =
        (option_in(data, DELEGATE), option_in(data, CLOSER))
    else {
        return unreadable();
    };
    let is_native = match bytes_at(data, 109) {
        [0, 0, 0, 0] => COption::None,
        [1, 0, 0, 0] => COption::Some(number_in(data, 113)),
        _ => return unreadable(),
    };
    let state = match data[STATE] {
        1 => AccountState::Initialized,
        2 => AccountState::Frozen,
        _ => return unreadable(),
    };
    let state = State {
        mint: key_in(data, MINT),
        owner: key_in(data, OWNER),
        amount: number_in(data, AMOUNT),
        delegate,
        state,
        is_native,
        delegated_amount: number_in(data, DELEGATED),
        close_authority,
    };
    Ok(unsafe { std::mem::transmute::<State, TokenAccount>(state) })
}

pub fn read_mint(data: &mut &[u8]) -> Result<Mint> {
    let data = *data;
    if !has_form(data, MINT_LEN, 1) {
        return unreadable();
    }
    let (Some(mint_authority), Some(freeze_authority)) =
        (option_in(data, MINTER), option_in(data, 46))
    else {
        return unreadable();
    };
    if data[MINT_READY] != 1 {
        return unreadable();
    }
    let state = MintState {
        mint_authority,
        supply: number_in(data, SUPPLY),
        decimals: data[DECIMALS],
        is_initialized: true,
        freeze_authority,
    };
    Ok(unsafe { std::mem::transmute::<MintState, Mint>(state) })
}

/// The other program sees a signature: the user's own, or the program's for its address.
fn signed(by: &AccountInfo, seeds: &[&[&[u8]]]) {
    assert!(seeds.len() <= 1);
    let ours = match seeds.first() {
        Some(seeds) => same_key(&create_address(seeds, &staking::ID).unwrap(), by.key),
        None => false,
    };
    need(by.is_signer || ours);
}

/// It may change, and belongs to this token program.
fn changes(info: &AccountInfo, program: &Pubkey) {
    need(info.is_writable && same_key(info.owner, program));
}

/// The same for an account whose balance or supply changes by this much. For 0, only
/// Token-2022 writes.
fn changes_by(info: &AccountInfo, program: &Pubkey, amount: u64) {
    need(
        (info.is_writable || (amount == 0 && same_key(program, &TOKEN)))
            && same_key(info.owner, program),
    );
}

fn is_ready(mint: &AccountInfo) {
    need(byte(mint, MINT_READY) == 1);
}

/// Whether a token program was called. Only the rules ask: the tests run at the same time.
#[cfg(kani)]
pub static mut TOKENS_CALLED: bool = false;

fn is_token(program: &Pubkey) {
    #[cfg(kani)]
    unsafe {
        TOKENS_CALLED = true
    };
    assert!(same_key(program, &TOKEN) || same_key(program, &TOKEN_2022));
}

/// The delegate of a token account, for as much as it may move, or else the owner. An owner who
/// is the delegate too counts as the delegate.
fn may_spend(from: &AccountInfo, by: &AccountInfo, amount: u64, program: &Pubkey) {
    if byte(from, DELEGATE) == 1 && same_key(&key_at(from, DELEGATE + 4), by.key) {
        need(from.is_writable);
        let left = number(from, DELEGATED);
        need(left >= amount);
        set_number(from, DELEGATED, left - amount);
        if left == amount {
            put(from, DELEGATE, [0]);
            // Token-2022 also forgets who it was.
            if same_key(program, &TOKEN_2022) {
                put(from, DELEGATE + 4, [0; 32]);
            }
        }
    } else {
        need(same_key(&key_at(from, OWNER), by.key));
    }
}

type Call<'a, 'b, 'c, 'info, T> = CpiContext<'a, 'b, 'c, 'info, T>;

pub fn transfer_checked<'info>(
    call: Call<'_, '_, '_, 'info, TransferChecked<'info>>,
    amount: u64,
    decimals: u8,
) -> Result<()> {
    let (program, accounts) = (call.program_id, &call.accounts);
    let (from, mint, to, by) = (
        &accounts.from,
        &accounts.mint,
        &accounts.to,
        &accounts.authority,
    );
    is_token(&program);
    signed(by, call.signer_seeds);
    changes_by(from, &program, amount);
    changes_by(to, &program, amount);
    is_ready(mint);
    // The original program doesn't look whose the mint is: `from` names it already.
    need(same_key(mint.owner, &program) || same_key(&program, &TOKEN));
    need(decimals == byte(mint, DECIMALS));
    need(byte(from, STATE) == 1 && byte(to, STATE) == 1);
    need(same_key(&key_at(from, MINT), mint.key) && same_key(&key_at(to, MINT), mint.key));
    may_spend(from, by, amount, &program);
    let had = number(from, AMOUNT);
    need(had >= amount);
    if !same_key(from.key, to.key) {
        let sum = number(to, AMOUNT).checked_add(amount);
        need(sum.is_some());
        set_number(from, AMOUNT, had - amount);
        set_number(to, AMOUNT, sum.unwrap());
    }
    std::mem::forget(call);
    Ok(())
}

pub fn burn<'info>(call: Call<'_, '_, '_, 'info, Burn<'info>>, amount: u64) -> Result<()> {
    let (program, accounts) = (call.program_id, &call.accounts);
    let (mint, from, by) = (&accounts.mint, &accounts.from, &accounts.authority);
    is_token(&program);
    signed(by, call.signer_seeds);
    changes_by(from, &program, amount);
    changes_by(mint, &program, amount);
    is_ready(mint);
    need(byte(from, STATE) == 1 && same_key(&key_at(from, MINT), mint.key));
    may_spend(from, by, amount, &program);
    let (had, supply) = (number(from, AMOUNT), number(mint, SUPPLY));
    need(had >= amount && supply >= amount);
    set_number(from, AMOUNT, had - amount);
    set_number(mint, SUPPLY, supply - amount);
    std::mem::forget(call);
    Ok(())
}

pub fn mint_to<'info>(call: Call<'_, '_, '_, 'info, MintTo<'info>>, amount: u64) -> Result<()> {
    let (program, accounts) = (call.program_id, &call.accounts);
    let (mint, to, by) = (&accounts.mint, &accounts.to, &accounts.authority);
    is_token(&program);
    signed(by, call.signer_seeds);
    changes_by(to, &program, amount);
    changes_by(mint, &program, amount);
    is_ready(mint);
    need(byte(to, STATE) == 1 && same_key(&key_at(to, MINT), mint.key));
    need(byte(mint, MINTER) == 1 && same_key(&key_at(mint, MINTER + 4), by.key));
    let supply = number(mint, SUPPLY).checked_add(amount);
    let sum = number(to, AMOUNT).checked_add(amount);
    need(supply.is_some() && sum.is_some());
    set_number(mint, SUPPLY, supply.unwrap());
    set_number(to, AMOUNT, sum.unwrap());
    std::mem::forget(call);
    Ok(())
}

/// Token accounts and mints with extensions say which of them they are.
fn is_mint(what: &AccountInfo) -> bool {
    what.data_len() < ACCOUNT_LEN || (what.data_len() > ACCOUNT_LEN && byte(what, ACCOUNT_LEN) == 1)
}

/// For a token account or a mint. Whoever may close it is in the account, or, for a mint, in
/// an extension that isn't modelled.
pub fn close_account<'info>(call: Call<'_, '_, '_, 'info, CloseAccount<'info>>) -> Result<()> {
    let (program, accounts) = (call.program_id, &call.accounts);
    let (what, to, by) = (
        &accounts.account,
        &accounts.destination,
        &accounts.authority,
    );
    is_token(&program);
    signed(by, call.signer_seeds);
    changes(what, &program);
    need(to.is_writable && !same_key(what.key, to.key));
    if is_mint(what) {
        is_ready(what);
        need(number(what, SUPPLY) == 0);
    } else {
        need(byte(what, STATE) != 0 && number(what, AMOUNT) == 0);
        let closer = match byte(what, CLOSER) {
            1 => key_at(what, CLOSER + 4),
            _ => key_at(what, OWNER),
        };
        need(same_key(&closer, by.key));
    }
    let sum = to.lamports().checked_add(what.lamports());
    need(sum.is_some());
    **to.lamports.borrow_mut() = sum.unwrap();
    **what.lamports.borrow_mut() = 0;
    what.assign(&anchor_lang::system_program::ID);
    std::mem::forget(call);
    Ok(())
}

// Accounts as the token programs leave them.

/// The four bytes that say whether something follows say 0 or 1.
fn good_option(info: &AccountInfo, at: usize) {
    let option: [u8; 4] = bytes_at(&info.data.borrow(), at);
    kani::assume(matches!(option, [0, 0, 0, 0] | [1, 0, 0, 0]));
}

pub fn good_mint(mint: &AccountInfo, program: &Pubkey) {
    kani::assume(same_key(mint.owner, program) && byte(mint, MINT_READY) == 1);
    good_option(mint, MINTER);
    good_option(mint, 46);
    kani::assume(has_form(&mint.data.borrow(), MINT_LEN, 1));
}

/// A token account that isn't frozen.
pub fn good_account(info: &AccountInfo, mint: &AccountInfo, owner: &Pubkey, program: &Pubkey) {
    kani::assume(same_key(info.owner, program) && byte(info, STATE) == 1);
    for at in [DELEGATE, 109, CLOSER] {
        good_option(info, at);
    }
    kani::assume(has_form(&info.data.borrow(), ACCOUNT_LEN, 2));
    kani::assume(same_key(&key_at(info, MINT), mint.key));
    kani::assume(same_key(&key_at(info, OWNER), owner));
}

// Creating accounts, and what Token-2022 writes into the mint of a new NFT.

/// What the program had written into the new mint, beside the mint's own fields.
#[derive(Default)]
pub struct Written {
    pub closer: Option<Pubkey>,
    pub member_pointer: Option<(Option<Pubkey>, Option<Pubkey>)>,
    pub metadata_pointer: Option<(Option<Pubkey>, Option<Pubkey>)>,
    pub metadata_authority: Option<Pubkey>,
    pub group: Option<Pubkey>,
}
pub static mut WRITTEN: Written = Written {
    closer: None,
    member_pointer: None,
    metadata_pointer: None,
    metadata_authority: None,
    group: None,
};

pub fn written() -> &'static mut Written {
    unsafe { &mut *std::ptr::addr_of_mut!(WRITTEN) }
}

fn move_sol(from: &AccountInfo, to: &AccountInfo, amount: u64) {
    need(from.is_writable && to.is_writable && !same_key(from.key, to.key));
    need(from.lamports() >= amount);
    **from.lamports.borrow_mut() -= amount;
    **to.lamports.borrow_mut() += amount;
}

fn open(to: &AccountInfo, space: u64, owner: &Pubkey) {
    need(to.is_writable && to.data_is_empty() && same_key(to.owner, &System::id()));
    let space = space as usize;
    set_len(to, space);
    to.data.borrow_mut().fill(0);
    to.assign(owner);
}

pub fn create_account<'info>(
    call: Call<'_, '_, '_, 'info, CreateAccount<'info>>,
    lamports: u64,
    space: u64,
    owner: &Pubkey,
) -> Result<()> {
    let (from, to) = (&call.accounts.from, &call.accounts.to);
    assert!(same_key(&call.program_id, &System::id()));
    need(from.is_signer && to.lamports() == 0);
    signed(to, call.signer_seeds);
    move_sol(from, to, lamports);
    open(to, space, owner);
    std::mem::forget(call);
    Ok(())
}

pub fn create_account_allow_prefund<'info>(
    call: Call<'_, '_, '_, 'info, CreateAccountAllowPrefund<'info>>,
    lamports: u64,
    space: u64,
    owner: &Pubkey,
) -> Result<()> {
    let (from, to) = (&call.accounts.from, &call.accounts.to);
    assert!(same_key(&call.program_id, &System::id()));
    signed(to, call.signer_seeds);
    if lamports > 0 {
        need(from.is_signer);
        move_sol(from, to, lamports);
    }
    open(to, space, owner);
    std::mem::forget(call);
    Ok(())
}

pub fn send_sol<'info>(
    call: Call<'_, '_, '_, 'info, anchor_lang::system_program::Transfer<'info>>,
    lamports: u64,
) -> Result<()> {
    let (from, to) = (&call.accounts.from, &call.accounts.to);
    assert!(same_key(&call.program_id, &System::id()));
    signed(from, call.signer_seeds);
    move_sol(from, to, lamports);
    std::mem::forget(call);
    Ok(())
}

/// How long a mint with these extensions is. The program only asks for those of a lock's NFT.
pub fn mint_size(extensions: Option<&Vec<ExtensionType>>) -> Result<usize> {
    use ExtensionType::{GroupMemberPointer, MetadataPointer, MintCloseAuthority};
    let asked = extensions.unwrap();
    assert!(asked.len() == 3);
    assert!(matches!(asked[0], GroupMemberPointer));
    assert!(matches!(asked[1], MetadataPointer));
    assert!(matches!(asked[2], MintCloseAuthority));
    Ok(NFT_LEN)
}

/// How long the mint gets when its metadata goes in: any length at all, or an error. The real
/// one is one of these.
pub fn any_length<S: BaseState, V: Extension>(
    _: &[u8],
    _: usize,
) -> std::result::Result<usize, ProgramError> {
    if kani::any() {
        return Err(ProgramError::InvalidAccountData);
    }
    let length = kani::any();
    // No account is longer: the runtime refuses.
    kani::assume(length <= 10 * 1024 * 1024);
    Ok(length)
}

pub fn create_associated<'info>(call: Call<'_, '_, '_, 'info, Create<'info>>) -> Result<()> {
    let accounts = &call.accounts;
    let (payer, to, owner, mint) = (
        &accounts.payer,
        &accounts.associated_token,
        &accounts.authority,
        &accounts.mint,
    );
    let program = accounts.token_program.key;
    assert!(same_key(
        &call.program_id,
        &anchor_spl::associated_token::ID
    ));
    assert!(same_key(program, &TOKEN_2022));
    need(payer.is_signer && same_key(mint.owner, program) && byte(mint, MINT_READY) == 1);
    let seeds: &[&[u8]] = &[owner.key.as_ref(), program.as_ref(), mint.key.as_ref()];
    let (address, _) = find_address(seeds, &anchor_spl::associated_token::ID);
    need(same_key(&address, to.key));
    let missing = minimum_balance(&Rent::default(), ATA_LEN).saturating_sub(to.lamports());
    move_sol(payer, to, missing);
    open(to, ATA_LEN as u64, program);
    put(to, MINT, mint.key.to_bytes());
    put(to, OWNER, owner.key.to_bytes());
    put(to, STATE, [1]);
    put(to, ACCOUNT_LEN, [2]);
    std::mem::forget(call);
    Ok(())
}

pub fn initialize_mint2<'info>(
    call: Call<'_, '_, '_, 'info, InitializeMint2<'info>>,
    decimals: u8,
    authority: &Pubkey,
    freeze: Option<&Pubkey>,
) -> Result<()> {
    let mint = &call.accounts.mint;
    is_token(&call.program_id);
    changes(mint, &call.program_id);
    need(byte(mint, MINT_READY) == 0);
    assert!(freeze.is_none());
    put(mint, MINTER, [1]);
    put(mint, MINTER + 4, authority.to_bytes());
    put(mint, DECIMALS, [decimals]);
    put(mint, MINT_READY, [1]);
    // A mint with extensions also says that it is a mint, just after where a token account ends.
    if mint.data_len() > ACCOUNT_LEN {
        put(mint, ACCOUNT_LEN, [1]);
    }
    std::mem::forget(call);
    Ok(())
}

/// Extensions of a mint go in before it is ready, and only Token-2022 has them.
fn extends(mint: &AccountInfo, program: &Pubkey) {
    assert!(same_key(program, &TOKEN_2022));
    changes(mint, program);
    need(byte(mint, MINT_READY) == 0);
}

pub fn close_authority<'info>(
    call: Call<'_, '_, '_, 'info, MintCloseAuthorityInitialize<'info>>,
    authority: Option<&Pubkey>,
) -> Result<()> {
    extends(&call.accounts.mint, &call.program_id);
    written().closer = authority.copied();
    std::mem::forget(call);
    Ok(())
}

pub fn member_pointer<'info>(
    call: Call<'_, '_, '_, 'info, GroupMemberPointerInitialize<'info>>,
    authority: Option<Pubkey>,
    address: Option<Pubkey>,
) -> Result<()> {
    extends(&call.accounts.mint, &call.program_id);
    written().member_pointer = Some((authority, address));
    std::mem::forget(call);
    Ok(())
}

pub fn metadata_pointer<'info>(
    call: Call<'_, '_, '_, 'info, MetadataPointerInitialize<'info>>,
    authority: Option<Pubkey>,
    address: Option<Pubkey>,
) -> Result<()> {
    extends(&call.accounts.mint, &call.program_id);
    written().metadata_pointer = Some((authority, address));
    std::mem::forget(call);
    Ok(())
}

/// The mint's authority signs.
fn minter_signs(mint: &AccountInfo, by: &AccountInfo, seeds: &[&[&[u8]]]) {
    signed(by, seeds);
    need(byte(mint, MINT_READY) == 1 && byte(mint, MINTER) == 1);
    need(same_key(&key_at(mint, MINTER + 4), by.key));
}

pub fn write_name<'info>(
    call: Call<'_, '_, '_, 'info, TokenMetadataInitialize<'info>>,
    name: String,
    symbol: String,
    uri: String,
) -> Result<()> {
    let accounts = &call.accounts;
    assert!(same_key(&call.program_id, &TOKEN_2022));
    assert!(same_key(accounts.metadata.key, accounts.mint.key));
    changes(&accounts.mint, &TOKEN_2022);
    minter_signs(&accounts.mint, &accounts.mint_authority, call.signer_seeds);
    written().metadata_authority = Some(*accounts.update_authority.key);
    std::mem::forget((call, name, symbol, uri));
    Ok(())
}

/// Joining needs the group's authority, which its mint names. `initialize` made it the config,
/// and only it could name another, for which the program has no instruction.
pub fn join_group<'info>(
    call: Call<'_, '_, '_, 'info, TokenMemberInitialize<'info>>,
) -> Result<()> {
    let accounts = &call.accounts;
    assert!(same_key(&call.program_id, &TOKEN_2022));
    assert!(same_key(accounts.member.key, accounts.member_mint.key));
    changes(&accounts.member, &TOKEN_2022);
    changes(&accounts.group, &TOKEN_2022);
    minter_signs(
        &accounts.member_mint,
        &accounts.member_mint_authority,
        call.signer_seeds,
    );
    signed(&accounts.group_update_authority, call.signer_seeds);
    written().group = Some(*accounts.group.key);
    std::mem::forget(call);
    Ok(())
}

pub fn set_authority<'info>(
    call: Call<'_, '_, '_, 'info, SetAuthority<'info>>,
    kind: AuthorityType,
    to: Option<Pubkey>,
) -> Result<()> {
    let mint = &call.accounts.account_or_mint;
    assert!(matches!(kind, AuthorityType::MintTokens) && to.is_none());
    is_token(&call.program_id);
    changes(mint, &call.program_id);
    minter_signs(mint, &call.accounts.current_authority, call.signer_seeds);
    put(mint, MINTER, [0; 36]);
    std::mem::forget(call);
    Ok(())
}
