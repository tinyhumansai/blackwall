//! For measuring coverage only: runs the program's own Rust code in place of the built one, so
//! that llvm-cov can count its lines. `verify/coverage.py` turns this on.
//!
//! litesvm calls the program as a builtin, and what the program asks of the chain goes back to
//! litesvm: calls to other programs, the clock and rent, logs and events. The token programs
//! are still the built ones. What isn't here is the cost in compute units, and the limits on
//! stack and heap.

use std::{cell::Cell, collections::HashMap, panic, sync::Once};

use anchor_lang::{
    prelude::{AccountInfo, ProgramError, Rent},
    solana_program::{bpf_loader_upgradeable::UpgradeableLoaderState, sysvar::SysvarId},
};
use solana_instruction_error::InstructionError;
use solana_program_runtime::{
    declare_process_instruction, invoke_context::InvokeContext,
    serialization::serialize_parameters, solana_sbpf::program::BuiltinFunctionDefinition,
    stable_log,
};
use solana_sysvar::program_stubs::{set_syscall_stubs, SyscallStubs};

use super::*;

/// Replaces the built program. Its accounts stay as if it were still there.
pub fn install(svm: &mut LiteSVM) {
    static STUBS: Once = Once::new();
    STUBS.call_once(|| {
        set_syscall_stubs(Box::new(Chain));
        // A call that failed isn't a panic worth printing.
        let print = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            if !info.payload().is::<InstructionError>() {
                print(info)
            }
        }));
    });
    svm.add_builtin(staking::ID, Program::register);
}

thread_local! {
    /// The context of the program that runs on this thread.
    static CONTEXT: Cell<usize> = const { Cell::new(0) };
}

fn context<'a>() -> &'a mut InvokeContext<'a, 'a> {
    let address = CONTEXT.get();
    assert_ne!(address, 0, "the program isn't running");
    // `run` holds it, and waits while the program runs.
    unsafe { &mut *(address as *mut InvokeContext) }
}

declare_process_instruction!(Program, 1, |invoke_context| { run(invoke_context) });

fn run(context: &mut InvokeContext) -> Result<(), InstructionError> {
    let logs = context.get_log_collector();
    let instruction = context
        .transaction_context
        .get_current_instruction_context()?;
    stable_log::program_invoke(&logs, &staking::ID, context.get_stack_height());
    let (mut input, ..) = serialize_parameters(&instruction, false, false, false)?;
    let (id, mut accounts, data) = unsafe {
        anchor_lang::solana_program::entrypoint::deserialize(&mut input.as_slice_mut()[0])
    };

    // A builtin has another owner and no link to its code. The program looks for both.
    let mut state = bincode::serialize(&UpgradeableLoaderState::Program {
        programdata_address: program_data_key(),
    })
    .unwrap();
    for account in accounts.iter_mut().filter(|a| *a.key == staking::ID) {
        account.owner = &anchor_lang::solana_program::bpf_loader_upgradeable::ID;
        // They live as long as `input` does, which is longer than the program runs.
        let state: &mut [u8] = unsafe { std::mem::transmute(state.as_mut_slice()) };
        account.data = std::rc::Rc::new(std::cell::RefCell::new(state));
    }

    CONTEXT.set(context as *mut InvokeContext as usize);
    let accounts: &[AccountInfo] = unsafe { std::mem::transmute(accounts.as_slice()) };
    let result = panic::catch_unwind(panic::AssertUnwindSafe(|| {
        staking::entry(id, accounts, data)
    }));
    CONTEXT.set(0);
    let failed = match result {
        Ok(Ok(())) => None,
        Ok(Err(error)) => Some(InstructionError::from(u64::from(error))),
        Err(payload) => Some(match payload.downcast::<InstructionError>() {
            Ok(error) => *error,
            Err(_) => InstructionError::ProgramFailedToComplete,
        }),
    };
    if let Some(error) = failed {
        stable_log::program_failure(&logs, &staking::ID, &error);
        return Err(error);
    }

    write_back(context, accounts)?;
    stable_log::program_success(&logs, &staking::ID);
    Ok(())
}

/// Gives the chain what the program changed in its accounts. The chain says whether it may.
fn write_back(
    context: &mut InvokeContext,
    accounts: &[AccountInfo],
) -> Result<(), InstructionError> {
    let by_key: HashMap<_, _> = accounts.iter().map(|a| (*a.key, a)).collect();
    let instruction = context
        .transaction_context
        .get_current_instruction_context()?;
    for i in 0..instruction.get_number_of_instruction_accounts() {
        let mut account = instruction.try_borrow_instruction_account(i)?;
        let Some(new) = by_key.get(account.get_key()) else {
            continue;
        };
        if !account.is_writable() || *new.key == staking::ID {
            continue;
        }
        if account.get_lamports() != new.lamports() {
            account.set_lamports(new.lamports())?;
        }
        let data = new.try_borrow_data().unwrap();
        if account.get_data() != *data {
            account.set_data_from_slice(&data)?;
        }
        if account.get_owner() != new.owner {
            account.set_owner(new.owner.as_ref())?;
        }
    }
    Ok(())
}

/// Ends the program at once, as the chain does when a call from it fails. An `Err` instead
/// would run code that never runs on the chain.
fn abort(error: InstructionError) -> ! {
    panic::panic_any(error)
}

/// The clock or the rent, as the chain has it.
fn sysvar<T: SysvarId + serde::de::DeserializeOwned>() -> T {
    let sysvars = context().environment_config.sysvar_cache();
    bincode::deserialize(sysvars.sysvar_id_to_buffer(&T::id()).as_ref().unwrap()).unwrap()
}

/// What the program can ask of the chain.
struct Chain;

impl SyscallStubs for Chain {
    fn sol_log(&self, message: &str) {
        if CONTEXT.get() != 0 {
            stable_log::program_log(&context().get_log_collector(), message);
        }
    }

    fn sol_log_data(&self, fields: &[&[u8]]) {
        stable_log::program_data(&context().get_log_collector(), fields);
    }

    fn sol_get_stack_height(&self) -> u64 {
        context().get_stack_height() as u64
    }

    fn sol_get_clock_sysvar(&self, to: *mut u8) -> u64 {
        unsafe { *(to as *mut Clock) = sysvar() };
        0
    }

    fn sol_get_rent_sysvar(&self, to: *mut u8) -> u64 {
        unsafe { *(to as *mut Rent) = sysvar() };
        0
    }

    fn sol_get_sysvar(&self, id: *const u8, to: *mut u8, offset: u64, length: u64) -> u64 {
        let id = unsafe { &*(id as *const Pubkey) };
        let sysvars = context().environment_config.sysvar_cache();
        let data = sysvars.sysvar_id_to_buffer(id).as_ref().unwrap();
        let part = &data[offset as usize..][..length as usize];
        unsafe { std::ptr::copy_nonoverlapping(part.as_ptr(), to, part.len()) };
        0
    }

    fn sol_invoke_signed(
        &self,
        instruction: &Instruction,
        infos: &[AccountInfo],
        seeds: &[&[&[u8]]],
    ) -> Result<(), ProgramError> {
        let context = context();
        let info = |key: &Pubkey| {
            let found = infos.iter().find(|info| info.key == key);
            found.unwrap_or_else(|| abort(InstructionError::MissingAccount))
        };
        let named: Vec<_> = instruction
            .accounts
            .iter()
            .map(|m| info(&m.pubkey))
            .collect();
        let named: Vec<_> = named.into_iter().cloned().collect();
        write_back(context, &named).unwrap_or_else(|error| abort(error));
        context
            .native_invoke_signed(instruction.clone(), seeds)
            .unwrap_or_else(|error| abort(error));

        // What the other program changed.
        let caller = context
            .transaction_context
            .get_current_instruction_context()
            .unwrap();
        for i in 0..caller.get_number_of_instruction_accounts() {
            let account = caller.try_borrow_instruction_account(i).unwrap();
            let Some(old) = named.iter().find(|info| info.key == account.get_key()) else {
                continue;
            };
            if *old.key == staking::ID || !account.is_writable() {
                continue;
            }
            **old.try_borrow_mut_lamports()? = account.get_lamports();
            if old.owner != account.get_owner() {
                old.assign(account.get_owner());
            }
            if old.data_len() != account.get_data().len() {
                old.resize(account.get_data().len())?;
            }
            old.try_borrow_mut_data()?
                .copy_from_slice(account.get_data());
        }
        Ok(())
    }
}
