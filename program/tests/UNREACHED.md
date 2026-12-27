# What no test reaches

`verify/coverage.py` compares this list with what it measures, and fails if the two differ. Each
item is the file, the function, and the line with something in it that never runs: here always
the way out of a `?`. With ×2 there are two on that line.

Everything else in `program/src` runs in some test: every branch, and every line but the two
under "How long a mint is going to be".

## After a call to another program

When a program that ours called fails, the chain ends the whole transaction there and then.
Ours never gets the error, so it never takes these exits. The library can also give an error
before the call, for a token program with another address or for an account that is borrowed.
Every token program is pinned, and nothing here is borrowed during a call. That such a failure
undoes everything is tested: `locks/amounts.rs`, `nft/exits.rs`, `locks/mishaps.rs`.

- `instructions/burn_ram.rs` `burn_ram`: `` destroy(accounts, ram)?; ``
- `instructions/initialize.rs` `initialize`: `` )?; ``
- `instructions/mint_ram.rs` `mint_ram`: `` )?; ``
- `instructions/mint_ram.rs` `mint_ram`: `` issue_nft(accounts)?; ``
- `instructions/mint_ram.rs` `mint_ram`: `` issue_ram(accounts, ram)?; ``
- `instructions/stake.rs` `stake`: `` )?; ``
- `instructions/unlock.rs` `unlock`: `` )?; ``
- `instructions/unlock.rs` `unlock`: `` destroy_nft(accounts)?; ``
- `instructions/withdraw.rs` `withdraw`: `` )?; ``
- `tokens/collection.rs` `join_collection`: `` pay_rent_for(mint, &accounts.owner, size)?; ``
- `tokens/collection.rs` `start_collection`: `` )?; ``
- `tokens/collection.rs` `start_collection`: `` pay_rent_for(mint, &accounts.authority, size)?; ``
- `tokens/collection.rs` `start_collection`: `` write_metadata(config, mint, &accounts.authority, token_program, metadata)?; ``
- `tokens/lock_nft.rs` `destroy_nft`: `` ))?; ``
- `tokens/lock_nft.rs` `destroy_nft`: `` )?; ``
- `tokens/lock_nft.rs` `issue_nft`: `` )?; ``
- `tokens/lock_nft.rs` `issue_nft`: `` join_collection(accounts)?; ``
- `tokens/lock_nft.rs` `issue_nft`: `` write_metadata(config, mint, &accounts.owner, token_program, metadata)?; ``
- `tokens/metadata.rs` `change_uri`: `` pay_for_metadata(mint, payer, &metadata)?; ``
- `tokens/metadata.rs` `write_metadata`: `` pay_for_metadata(mint, payer, &metadata)?; ``

## The clock and the rent

The runtime always has both. Reading them fails only for an address outside the program's memory,
and the library passes one inside it.

- `checks/waiting.rs` `check_none_ready`: `` pending == 0 || Clock::get()?.unix_timestamp < unlock_at, ``
- `checks/waiting.rs` `check_pending`: `` Clock::get()?.unix_timestamp >= unlock_at, ``
- `instructions/admin/set_paused.rs` `set_paused`: `` config.target_set_at = Clock::get()?.unix_timestamp; ``
- `instructions/admin/set_target.rs` `set_target`: `` let now = Clock::get()?.unix_timestamp; ``
- `instructions/initialize.rs` `initialize`: `` target_set_at: Clock::get()?.unix_timestamp, ``
- `instructions/mint_ram.rs` `mint_ram`: `` check_lock_id(id, Clock::get()?.unix_timestamp)?; ``
- `instructions/move_stake.rs` `move_stake`: `` let counts_from = start_after(Clock::get()?.unix_timestamp)?; ``
- `state/config.rs` `unlock_time`: `` Clock::get()? ``
- `tokens/metadata.rs` `pay_rent_for`: `` let rent = Rent::get()?.minimum_balance(size); ``

## A mint that Anchor has just read

Anchor read the same bytes as a mint with the same function, when it checked the accounts. The
second `?` of each line is for borrowing them, which is below.

- `tokens/collection.rs` `join_collection`: `` let size = StateWithExtensions::<MintState>::unpack(&info.try_borrow_data()?)? `` ×2
- `tokens/collection.rs` `start_collection`: `` let size = StateWithExtensions::<MintState>::unpack(&info.try_borrow_data()?)? `` ×2
- `tokens/metadata.rs` `pay_for_metadata`: `` StateWithExtensions::<MintState>::unpack(&mint.to_account_info().try_borrow_data()?)? `` ×2
- `tokens/metadata.rs` `read_metadata`: `` let state = StateWithExtensions::<MintState>::unpack(&data)?; ``

## Borrowing an account

Fails only while the same account is borrowed for writing. Nothing in the program holds on to
one.

- `checks/tiny_mint.rs` `check_mint`: `` let data = mint.try_borrow_data()?; ``
- `tokens/metadata.rs` `read_metadata`: `` let data = mint.try_borrow_data()?; ``

## How long a mint is going to be

Fails for a mint whose extensions can't be read, or a length past what a `usize` holds. The mint
was made in the same instruction, or its metadata was read a line earlier, and what is added is
a few hundred bytes. LLVM also counts the two in `collection.rs` as missed **lines**: the rest
of the line belongs to a statement that starts on the line above, so the `?` is all that it
sees there. The line itself runs with every `initialize` and `mint_ram`.

- `tokens/collection.rs` `join_collection`: `` .try_get_new_account_len::<TokenGroupMember>()?; ``
- `tokens/collection.rs` `start_collection`: `` .try_get_new_account_len::<TokenGroup>()?; ``
- `tokens/metadata.rs` `pay_for_metadata`: `` .try_get_new_account_len_for_variable_len_extension(metadata)?; ``

## Closing an account

Fails if the account is its own destination, or if the SOL of both doesn't fit a `u64`. The
destination signs, and none of the program's own accounts can. There is far less SOL than that.

- `instructions/move_stake.rs` `move_stake`: `` arrival.close(accounts.owner.to_account_info())?; ``
- `instructions/move_stake.rs` `move_stake`: `` from.close(accounts.owner.to_account_info())?; ``
- `instructions/unlock.rs` `unlock`: `` accounts.lock.close(accounts.holder.to_account_info())?; ``
- `instructions/withdraw.rs` `withdraw`: `` position.close(accounts.owner.to_account_info())?; ``

## A share that is larger than the whole

The line above it makes sure that `ram <= minted`, so the share is at most `locked`, which is a
`u64`.

- `state/lock.rs` `free`: `` let tiny = u64::try_from(share).map_err(|_| StakingError::Overflow)?; ``
