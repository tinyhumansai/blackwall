//! `move_stake`.

use std::mem::ManuallyDrop;

use anchor_lang::{prelude::*, Discriminator};
use staking::{instruction, Arrival, Config, Position, DAY_SECS, MOVE_MARGIN_SECS};

use crate::{accounts::*, proof, stubs::*, tokens::*};

const CONFIG_LEN: usize = 8 + Config::INIT_SPACE;
const POSITION_LEN: usize = 8 + Position::INIT_SPACE;
const ARRIVAL_LEN: usize = 8 + Arrival::INIT_SPACE;
type Accounts = [AccountInfo<'static>; 8];

fn any_accounts() -> Held<8> {
    ManuallyDrop::new([
        no_data(),
        no_data(),
        any_account::<CONFIG_LEN>(),
        any_account::<POSITION_LEN>(),
        any_account::<ARRIVAL_LEN>(),
        maybe_account::<POSITION_LEN>(),
        maybe_account::<ARRIVAL_LEN>(),
        no_data(),
    ])
}

fn move_stake(accounts: &'static Accounts, now: i64, amount: u64) -> bool {
    unsafe { NOW = now };
    let result = staking::entry(
        &staking::ID,
        accounts,
        one_number(instruction::MoveStake::DISCRIMINATOR, amount),
    );
    let done = result.is_ok();
    std::mem::forget(result);
    done
}

fn is_there(info: &AccountInfo) -> bool {
    info.data_len() > 0
}

/// `staked`, `pending` and `unlock_at`: nothing for a position that isn't there.
fn stake_in(info: &AccountInfo) -> (u64, u64, i64) {
    if !is_there(info) {
        return (0, 0, 0);
    }
    let position = read_new_position(&mut &info.data.borrow()[..]).unwrap();
    (position.staked, position.pending, position.unlock_at)
}

/// What doesn't count yet: how much, how much of it a day earlier, and from when the first does.
#[derive(Clone, Copy)]
struct Waits {
    amount: u64,
    earlier: u64,
    from: i64,
}

impl Waits {
    const NONE: Waits = Waits {
        amount: 0,
        earlier: 0,
        from: 0,
    };

    fn of(arrival: &Arrival) -> Waits {
        Waits {
            amount: arrival.amount,
            earlier: arrival.earlier,
            from: arrival.counts_from,
        }
    }

    fn at(info: &AccountInfo) -> Waits {
        if !is_there(info) {
            return Waits::NONE;
        }
        Waits::of(&read_new_arrival(&mut &info.data.borrow()[..]).unwrap())
    }

    /// How much doesn't count on the day that starts at `day`, as `docs/ram.md` tells readers.
    fn on(self, day: i128) -> i128 {
        let from = i128::from(self.from);
        let last = if day < from { self.amount } else { 0 };
        let first = if day < from - DAY { self.earlier } else { 0 };
        i128::from(last) + i128::from(first)
    }

    /// As the program left it earlier: the start of a day since 1970, and none that a move before
    /// now couldn't have set. The clock never goes back.
    fn assume_old(self, now: i64) {
        kani::assume(self.from >= 0);
        // A product is easier on the solver than a remainder.
        kani::assume(self.from == i64::from(kani::any::<i32>()) * DAY_SECS);
        kani::assume(i128::from(self.from) <= i128::from(now) + LATEST);
    }
}

const DAY: i128 = DAY_SECS as i128;
const LATEST: i128 = DAY + MOVE_MARGIN_SECS as i128;

/// What a position counts for.
fn counts(staked: u64, waits: i128) -> i128 {
    (i128::from(staked) - waits).max(0)
}

/// What `from_arrival` says before the move. If it is left out, there may still be one, which is
/// then any and stays as it is.
fn waits_at_first(from_arrival: &AccountInfo) -> (bool, Waits) {
    if *from_arrival.key == staking::ID {
        let unseen = Waits {
            amount: kani::any(),
            earlier: kani::any(),
            from: kani::any(),
        };
        (false, unseen)
    } else {
        (true, Waits::at(from_arrival))
    }
}

/// The program makes a position only at the address that it finds for its owner and agent, which
/// is what these rules and those of `stake` say of a new one. So an old one is at that address, for
/// the owner and agent that are written in it. Who signs is left open: it may be anybody.
fn assume_at_its_address(from: &AccountInfo) {
    let old = read_new_position(&mut &from.data.borrow()[..]).unwrap();
    let seeds: &[&[u8]] = &[b"stake", old.owner.as_ref(), old.agent.as_ref()];
    let (address, bump) = find_address(seeds, &staking::ID);
    kani::assume(same_key(from.key, &address) & (old.bump == bump));
}

proof! {
    #[kani::stub(anchor_lang::solana_program::program_memory::sol_memset, no_growth)]
    fn move_counts_from_a_midnight_an_hour_away() {
        let held = any_accounts();
        let accounts = forever(&held);
        let to_arrival = &accounts[6];
        let (now, amount): (i64, u64) = (kani::any(), kani::any());
        // One of the next thousands of years.
        kani::assume(0 <= now && now < 1 << 40);
        // Without one from before, what is written is what `start_after` says.
        kani::assume(!is_there(to_arrival));

        if move_stake(accounts, now, amount) {
            let from = new_arrival().counts_from;
            assert!(from % DAY_SECS == 0);
            assert!(MOVE_MARGIN_SECS < from - now && from - now <= DAY_SECS + MOVE_MARGIN_SECS);
            kani::cover!(from - now == MOVE_MARGIN_SECS + 1, "an hour and a second before");
            kani::cover!(from - now == DAY_SECS + MOVE_MARGIN_SECS, "exactly an hour before the next");
        }
    }
}

/// The midnight from which a move counts.
static mut STARTS: i64 = 0;

/// Sets it to one that is more than an hour away and at most 25.
fn choose_midnight(now: i64) {
    let midnight: i64 = kani::any();
    let away = i128::from(midnight) - i128::from(now);
    kani::assume(i128::from(MOVE_MARGIN_SECS) < away && away <= LATEST);
    unsafe { STARTS = midnight };
}

/// `start_after`, as `move_counts_from_a_midnight_an_hour_away` proves it.
fn start_after(_: i64) -> Result<i64> {
    Ok(unsafe { STARTS })
}

/// An arrival's midnight from before is that one, the one before it, or an earlier one. This is
/// `assume_old` without remainders or products, which are hard for the solver: midnights are
/// whole days apart. It allows more than there is, as the earlier ones can be any time here.
fn assume_a_midnight(waits: Waits) {
    let last = unsafe { STARTS };
    let from = waits.from;
    kani::assume(from >= 0);
    kani::assume(from == last || from == last - DAY_SECS || from <= last - 2 * DAY_SECS);
}

/// Everything about one move that says for how much each position counts, on any one day.
struct Counts {
    now: i64,
    amount: i128,
    day: i128,
    from: i128,
    given: bool,
    /// Whether nothing is staked any more at the first position.
    gone: bool,
    /// Of the first position and of the second.
    waited: [i128; 2],
    waits: [i128; 2],
    counted: [i128; 2],
    counts: [i128; 2],
}

/// Runs a move, and works that out if it succeeds.
fn a_move() -> Option<Counts> {
    let held = any_accounts();
    let accounts = forever(&held);
    let [_, _, _, from, from_arrival, to, to_arrival, _] = accounts;
    let (now, amount): (i64, u64) = (kani::any(), kani::any());
    kani::assume(0 <= now && now < 1 << 40);
    assume_at_its_address(from);
    let (first, second) = (stake_in(from).0, stake_in(to).0);
    let (given, waits_first) = waits_at_first(from_arrival);
    let waits_second = Waits::at(to_arrival);
    choose_midnight(now);
    assume_a_midnight(waits_first);
    assume_a_midnight(waits_second);
    // Any time, and so also the start of any day.
    let day = i128::from(kani::any::<i64>());

    if !move_stake(accounts, now, amount) {
        return None;
    }
    let new = new_arrival();
    assert!(new.counts_from == unsafe { STARTS });
    let gone = first == amount;
    let waits_left = if !given {
        waits_first
    } else if gone {
        Waits::NONE
    } else {
        Waits::of(&earlier().1.unwrap())
    };
    let waited = [waits_first.on(day), waits_second.on(day)];
    let waits = [waits_left.on(day), Waits::of(&new).on(day)];
    Some(Counts {
        now,
        amount: i128::from(amount),
        day,
        from: i128::from(new.counts_from),
        given,
        gone,
        waited,
        waits,
        counted: [counts(first, waited[0]), counts(second, waited[1])],
        counts: [
            counts(first - amount, waits[0]),
            counts(new_position().staked, waits[1]),
        ],
    })
}

proof! {
    #[kani::stub(anchor_lang::solana_program::program_memory::sol_memset, no_growth)]
    #[kani::stub(staking::start_after, start_after)]
    fn move_never_counts_too_early_at_the_first() {
        if let Some(it) = a_move() {
            // Never for more than before, on any day.
            assert!(it.counts[0] <= it.counted[0]);
            // What waits there goes down by exactly what left, and not below nothing. So what
            // counts there goes on counting for as long as something waits.
            let less = (it.waited[0] - it.amount).max(0);
            assert!(it.gone || !it.given || it.waits[0] == less);
            assert!(it.given || it.waits[0] == it.waited[0]);
            let today = it.from - DAY;
            kani::cover!(it.given && !it.gone && it.day == today && it.waits[0] < it.waited[0], "waiting RAM moves on");
            kani::cover!(!it.given && it.waited[0] > 0, "its arrival was left out");
        }
    }
}

proof! {
    #[kani::stub(anchor_lang::solana_program::program_memory::sol_memset, no_growth)]
    #[kani::stub(staking::start_after, start_after)]
    fn move_never_counts_too_early_at_the_second() {
        if let Some(it) = a_move() {
            // Before `counts_from` all that came waits. Days before these had ended 23 hours before
            // the move, or earlier.
            if it.from - 2 * DAY <= it.day && it.day < it.from {
                assert!(it.waits[1] == it.waited[1] + it.amount);
                assert!(it.counts[1] <= it.counted[1]);
            }
            let today = it.from - DAY;
            kani::cover!(it.day == today && it.counts[1] > 0, "some counts there today");
            kani::cover!(it.day == today - DAY && it.waited[1] > 0, "yesterday");
            kani::cover!(it.from - i128::from(it.now) == LATEST, "exactly an hour before the next midnight");
        }
    }
}

proof! {
    #[kani::stub(anchor_lang::solana_program::program_memory::sol_memset, no_growth)]
    #[kani::stub(staking::start_after, start_after)]
    fn move_loses_nothing_once_it_counts() {
        if let Some(it) = a_move() {
            if it.day >= it.from {
                // Nothing waits any more, so together they count for as much as before.
                assert!(it.waited == [0, 0] && it.waits == [0, 0]);
                assert!(it.counts[0] + it.counts[1] == it.counted[0] + it.counted[1]);
                kani::cover!(it.day == it.from, "the day it counts");
                kani::cover!(!it.gone, "some stays at the first");
            }
        }
    }
}

proof! {
    #[kani::stub(anchor_lang::solana_program::program_memory::sol_memset, no_growth)]
    fn move_changes_only_whom_it_counts_for() {
        what_a_move_changes(None);
    }
}

proof! {
    #[kani::stub(anchor_lang::solana_program::program_memory::sol_memset, no_growth)]
    fn move_to_an_agent_that_is_the_owner() {
        what_a_move_changes(Some(0));
    }
}

proof! {
    #[kani::stub(anchor_lang::solana_program::program_memory::sol_memset, no_growth)]
    fn move_to_an_agent_that_is_the_config() {
        what_a_move_changes(Some(2));
    }
}

proof! {
    #[kani::stub(anchor_lang::solana_program::program_memory::sol_memset, no_growth)]
    fn move_to_an_agent_that_is_the_first_position() {
        what_a_move_changes(Some(3));
    }
}

proof! {
    #[kani::stub(anchor_lang::solana_program::program_memory::sol_memset, no_growth)]
    fn move_to_an_agent_that_is_the_first_arrival() {
        what_a_move_changes(Some(4));
    }
}

proof! {
    #[kani::stub(anchor_lang::solana_program::program_memory::sol_memset, no_growth)]
    fn move_to_an_agent_that_is_the_system_program() {
        what_a_move_changes(Some(7));
    }
}

/// `twice`: the agent is that one of the other accounts, so both are the same memory. If it is none,
/// its address is none of theirs. It can't be the second position or its arrival: the agent is in the
/// seeds of both, so the address would have to be made from itself.
fn what_a_move_changes(twice: Option<usize>) {
    let mut held = any_accounts();
    if let Some(i) = twice {
        held[1] = unsafe { std::ptr::read(&held[i]) };
    } else {
        for i in [0, 2, 3, 4, 5, 6, 7] {
            kani::assume(!same_key(held[1].key, held[i].key));
        }
    }
    let accounts = forever(&held);
    one_account_for_each_address(accounts);
    let [owner, agent, config, from, from_arrival, to, to_arrival, system] = accounts;
    let paused = read_config(&mut &config.data.borrow()[..]).map(|set| (set.paused, set.bump));
    let old = read_new_position(&mut &from.data.borrow()[..]).unwrap();
    let (second, there) = (stake_in(to), [to, to_arrival].map(is_there));
    let other = if there[0] {
        Some(read_new_position(&mut &to.data.borrow()[..]).unwrap())
    } else {
        None
    };
    let given = *from_arrival.key != staking::ID;
    let sol = accounts.each_ref().map(|account| account.lamports());
    let (now, amount): (i64, u64) = (kani::any(), kani::any());
    assume_at_its_address(from);
    waits_at_first(from_arrival).1.assume_old(now);
    Waits::at(to_arrival).assume_old(now);
    let was_ours = *from.owner == staking::ID;
    let arrival_bump = if given {
        Some(
            read_new_arrival(&mut &from_arrival.data.borrow()[..])
                .unwrap()
                .bump,
        )
    } else {
        None
    };
    unsafe { TOKENS_CALLED = false };
    kani::cover!(
        owner.is_signer && old.owner != *owner.key,
        "somebody else signs"
    );

    if move_stake(accounts, now, amount) {
        // Who.
        let (paused, bump) = paused.unwrap();
        assert!(owner.is_signer && !paused);
        assert!(old.owner == *owner.key);
        assert!(old.agent != *agent.key);
        let address = |seeds: &[&[u8]]| create_address(seeds, &staking::ID).unwrap();
        let found = |seeds: &[&[u8]]| find_address(seeds, &staking::ID).0;
        assert!(*config.owner == staking::ID && *config.key == address(&[b"config", &[bump]]));
        assert!(was_ours);
        assert!(
            *from.key
                == address(&[
                    b"stake",
                    owner.key.as_ref(),
                    old.agent.as_ref(),
                    &[old.bump]
                ])
        );
        assert!(*to.key == found(&[b"stake", owner.key.as_ref(), agent.key.as_ref()]));
        assert!(*to_arrival.key == found(&[b"arrival", owner.key.as_ref(), agent.key.as_ref()]));
        if let Some(bump) = arrival_bump {
            let seeds: &[&[u8]] = &[b"arrival", owner.key.as_ref(), old.agent.as_ref(), &[bump]];
            assert!(*from_arrival.key == address(seeds));
        }
        assert!(*to.owner == staking::ID && *to_arrival.owner == staking::ID);
        assert!(*system.key == System::id());

        // How much. What leaves the first is what the second gets, so the sum of both stays,
        // and with it the total in the config, which isn't written.
        assert!(0 < amount && amount <= old.staked);
        let left = old.staked - amount;
        assert!(left == 0 || left >= staking::MIN_STAKE);
        let new = new_position();
        assert!(new.staked >= staking::MIN_STAKE);
        assert!(new.staked == second.0 + amount);
        assert!((new.pending, new.unlock_at) == (second.1, second.2));
        match &other {
            // Not of a position without an owner, which the program never leaves behind.
            Some(other) if other.owner != Pubkey::default() => {
                assert!(
                    new.owner == other.owner && new.agent == other.agent && new.bump == other.bump
                );
            }
            _ => assert!(new.owner == *owner.key && new.agent == *agent.key),
        }
        let arrival = new_arrival();
        assert!(arrival.owner == *owner.key && arrival.agent == *agent.key);
        assert!(!wrote()[0]);
        assert!(unsafe { !TOKENS_CALLED });

        // The first closes only with nothing left in it, and stays as it was if not.
        let (kept, kept_arrival) = earlier();
        if left == 0 && old.pending == 0 {
            assert!(kept.is_none() && from.lamports() == 0 && *from.owner == System::id());
        } else {
            assert!(kept.is_some());
            let kept = kept.unwrap();
            assert!(kept.staked == left && kept.pending == old.pending);
            assert!(kept.unlock_at == old.unlock_at && kept.bump == old.bump);
            assert!(kept.owner == old.owner && kept.agent == old.agent);
            assert!(from.lamports() == sol[3] && *from.owner == staking::ID);
        }
        if given && left == 0 {
            assert!(kept_arrival.is_none() && from_arrival.lamports() == 0);
            assert!(*from_arrival.owner == System::id());
        } else {
            assert!(kept_arrival.is_some() == given && from_arrival.lamports() == sol[4]);
        }
        // Only the owner pays, and only for what is new.
        assert!([2, 7].map(|i| accounts[i].lamports()) == [2, 7].map(|i| sol[i]));
        assert!(twice.is_some() || agent.lamports() == sol[1]);
        assert!(to.lamports() >= sol[5] && to_arrival.lamports() >= sol[6]);
        assert!(!there[0] || to.lamports() == sol[5]);
        assert!(!there[1] || to_arrival.lamports() == sol[6]);
        assert!(!(there[0] && there[1]) || owner.lamports() >= sol[0]);

        kani::cover!(
            left == 0 && old.pending == 0 && given,
            "both of the first close"
        );
        kani::cover!(left == 0 && old.pending > 0, "some still cools down");
        kani::cover!(left == staking::MIN_STAKE, "the smallest stake stays");
        kani::cover!(
            !there[0] && new.staked == staking::MIN_STAKE,
            "the smallest, in a new position"
        );
        kani::cover!(there[0] && there[1] && amount == 1, "one unit more");
        kani::cover!(!given, "without an arrival");
    }
}
