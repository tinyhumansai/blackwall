#!/usr/bin/env python3
"""Mistakes to plant in the program, to see that the tests, fuzzers and rules notice.

    bugs.py list                  the names
    bugs.py apply <name> <src>    change a copy of the program's src in place
    bugs.py check                 each of them still fits the program

Never apply one to the real source: `mutants.py` and `certora/build.sh <name>` make a
copy first.

A bug is a file, a text that must be in it exactly once, and what replaces that text. On top of
those written here there is one for every account check, which `checks.py` finds by itself.
"""
import pathlib
import sys

import checks

MINT, BURN, UNLOCK = (f"instructions/{name}.rs" for name in ("mint_ram", "burn_ram", "unlock"))
STAKE, UNSTAKE, WITHDRAW = (f"instructions/{name}.rs" for name in ("stake", "unstake", "withdraw"))
INIT, ADMIN = "instructions/initialize.rs", "instructions/admin/"
MOVE, ARRIVAL = "instructions/move_stake.rs", "state/arrival.rs"
LOCK, POSITION, CONFIG = "state/lock.rs", "state/position.rs", "state/config.rs"
NFT, TRANSFERS, CURVE = "tokens/lock_nft.rs", "tokens/transfers.rs", "curve.rs"
WAITING, SETTINGS, TINY_MINT = "checks/waiting.rs", "checks/settings.rs", "checks/tiny_mint.rs"
HOLDER = "checks/holder.rs"
ID = "checks/lock_id.rs"
URI = "instructions/admin/set_ram_uri.rs"
RAM_MINT = "seeds = [RAM_SEED], bump = config.ram_bump"
TINY_VAULT, RAM_VAULT = "seeds = [VAULT_SEED], bump", "seeds = [RAM_VAULT_SEED], bump"
UNSIGNED = "/// CHECK: a planted bug\n    pub {}: UncheckedAccount<'info>"
THE_LOCK = "        seeds = [LOCK_SEED, nft_mint.key().as_ref()],\n        bump = lock.bump,\n"
THE_POSITION = "        seeds = [STAKE_SEED, owner.key().as_ref(), position.agent.as_ref()],\n        bump = position.bump,\n"

BUGS = {
    # Minting.
    "mint-ignores-pause": (MINT, "require!(!accounts.config.paused, StakingError::Paused);", ""),
    "mint-ignores-max": (MINT, "require!(tiny <= max_tiny, StakingError::PriceMoved);", "let _ = max_tiny;"),
    "mint-zero": (MINT, "require!(ram > 0, StakingError::ZeroAmount);", ""),
    "mint-locks-more": (MINT, "locked: tiny,", "locked: tiny + 1,"),
    "mint-owes-less": (MINT, "minted: ram,", "minted: ram - ram / 1000,"),
    "mint-charges-less": (MINT, "        &accounts.owner,\n        tiny,", "        &accounts.owner,\n        tiny - 1,"),
    "mint-too-much-ram": (MINT, "        ),\n        ram,\n", "        ),\n        ram + 1,\n"),
    "mint-old-price": (MINT, "curve::cost(accounts.ram_mint.supply, ram,", "curve::cost(accounts.config.total_staked, ram,"),
    "mint-takes-the-settings-sol": (MINT, "    issue_ram(accounts, ram)?;\n", "    accounts.config.sub_lamports(1)?;\n    accounts.lock.add_lamports(1)?;\n    issue_ram(accounts, ram)?;\n"),
    "mint-any-tiny": (MINT, ", has_one = tiny_mint", ""),
    "mint-any-vault": (MINT, TINY_VAULT, ""),
    "mint-any-ram-mint": (MINT, RAM_MINT, ""),
    # The NFT.
    "nft-can-be-minted-again": (NFT, """    set_authority(
        CpiContext::new_with_signer(
            token_program.key(),
            SetAuthority {
                current_authority: config.to_account_info(),
                account_or_mint: mint.to_account_info(),
            },
            signer,
        ),
        AuthorityType::MintTokens,
        None,
    )""", """    let _ = |set: SetAuthority<'static>| {
        set_authority(CpiContext::new(token_program.key(), set), AuthorityType::MintTokens, None)
    };
    Ok(())"""),
    "nft-two-of-them": (NFT, "        1,\n    )?;\n    set_authority", "        2,\n    )?;\n    set_authority"),
    "nft-minter-can-freeze": (MINT, "        mint::authority = config,\n", "        mint::authority = config,\n        mint::freeze_authority = owner,\n"),
    "nft-minter-can-close": (MINT, "extensions::close_authority::authority = config", "extensions::close_authority::authority = owner"),
    "holder-without-the-nft": (HOLDER, "require!(holder_nft.amount == 1, StakingError::NotHolder);", ""),
    "holder-has-listed-it": (HOLDER, "require!(holder_nft.delegate.is_none(), StakingError::Listed);", ""),
    # Burning.
    "burn-against-any-lock": (BURN, THE_LOCK, ""),
    "burn-with-anyones-nft": (BURN, "        token::authority = holder,\n        token::token_program", "        token::token_program"),
    "burn-with-any-nft": (BURN, "        token::mint = nft_mint,\n", ""),
    "burn-any-ram-mint": (BURN, RAM_MINT, ""),
    "burn-unsigned": (BURN, "pub holder: Signer<'info>", UNSIGNED.format("holder")),
    "burn-no-holder-check": (BURN, "check_holder(&accounts.holder_nft)?;", ""),
    "burn-destroys-less": (BURN, "        ),\n        ram,\n", "        ),\n        ram - 1,\n"),
    "burn-no-claim-first": (BURN, "check_none_ready(accounts.lock.pending, accounts.lock.unlock_at)?;", ""),
    "burn-more-than-minted": (LOCK, "require!(ram <= self.minted, StakingError::MoreThanMinted);", "let ram = ram.min(self.minted);"),
    "burn-frees-more": (LOCK, "let tiny = u64::try_from(share)", "let tiny = u64::try_from((share + 1).min(self.locked.into()))"),
    "burn-ignores-min": (LOCK, "require!(tiny >= min_tiny, StakingError::FreesLess);", "let _ = min_tiny;"),
    "burn-keeps-debt": (LOCK, "self.minted -= ram;", ""),
    "burn-keeps-locked": (LOCK, "self.locked -= tiny;", ""),
    "burn-forgets-earlier": (LOCK, "self.pending = self\n            .pending\n            .checked_add(tiny)\n            .ok_or(StakingError::Overflow)?;", "self.pending = tiny;"),
    "burn-keeps-clock": (LOCK, "self.unlock_at = unlock_at;", "if self.unlock_at == 0 { self.unlock_at = unlock_at; }"),
    # Unlocking.
    "unlock-any-lock": (UNLOCK, THE_LOCK, ""),
    "unlock-with-anyones-nft": (UNLOCK, "        token::authority = holder,\n        token::token_program", "        token::token_program"),
    "unlock-with-any-nft": (UNLOCK, "        token::mint = nft_mint,\n", ""),
    "unlock-to-anyone": (UNLOCK, "token::mint = tiny_mint, token::authority = holder", "token::mint = tiny_mint"),
    "unlock-any-vault": (UNLOCK, TINY_VAULT, ""),
    "unlock-unsigned": (UNLOCK, "pub holder: Signer<'info>", UNSIGNED.format("holder")),
    "unlock-no-holder-check": (UNLOCK, "check_holder(&accounts.holder_nft)?;", ""),
    "unlock-pays-more": (UNLOCK, "        tiny,\n    )?;", "        tiny + 1,\n    )?;"),
    "unlock-no-wait": (LOCK, "check_pending(self.pending, self.unlock_at)?;", ""),
    "unlock-keeps-pending": (LOCK, "Ok(std::mem::take(&mut self.pending))", "Ok(self.pending)"),
    "unlock-closes-early": (LOCK, "self.locked == 0 && self.minted == 0 && self.pending == 0", "self.pending == 0"),
    "unlock-never-closes": (LOCK, "self.locked == 0 && self.minted == 0 && self.pending == 0", "false"),
    "unlock-leaves-the-lock": (UNLOCK, "accounts.lock.close(accounts.holder.to_account_info())?;", ""),
    # Staking.
    "stake-ignores-pause": (STAKE, "require!(!accounts.config.paused, StakingError::Paused);", ""),
    "stake-skips-total": (STAKE, "accounts.config.record_stake(amount)?;", ""),
    "stake-any-size": (POSITION, "require!(self.staked >= MIN_STAKE, StakingError::StakeTooSmall);", ""),
    "stake-moves-less": (STAKE, "        &accounts.owner,\n        amount,", "        &accounts.owner,\n        amount - 1,"),
    "stake-any-vault": (STAKE, RAM_VAULT, ""),
    "stake-any-ram-mint": (STAKE, "#[account(" + RAM_MINT + ")]", ""),
    "unstake-skips-total": (UNSTAKE, "config.record_unstake(amount)?;", ""),
    "unstake-no-claim-first": (UNSTAKE, "check_none_ready(position.pending, position.unlock_at)?;", ""),
    "unstake-by-anyone": (UNSTAKE, "owner.key().as_ref(), position.agent", "position.owner.as_ref(), position.agent"),
    "unstake-any-position": (UNSTAKE, THE_POSITION, ""),
    "unstake-keeps-clock": (POSITION, "self.unlock_at = unlock_at;", "if self.unlock_at == 0 { self.unlock_at = unlock_at; }"),
    "unstake-leaves-dust": (POSITION, "self.staked == 0 || self.staked >= MIN_STAKE", "true"),
    "unstake-forgets-earlier": (POSITION, "self.pending = self\n            .pending\n            .checked_add(amount)\n            .ok_or(StakingError::Overflow)?;", "self.pending = amount;"),
    "withdraw-no-wait": (POSITION, "check_pending(self.pending, self.unlock_at)?;", ""),
    "withdraw-keeps-pending": (POSITION, "Ok(std::mem::take(&mut self.pending))", "Ok(self.pending)"),
    "withdraw-pays-more": (WITHDRAW, "        amount,\n    )?;", "        amount + 1,\n    )?;"),
    "withdraw-always-closes": (WITHDRAW, "if position.staked == 0 {", "{"),
    "withdraw-never-closes": (WITHDRAW, "if position.staked == 0 {", "if false {"),
    "withdraw-by-anyone": (WITHDRAW, "owner.key().as_ref(), position.agent", "position.owner.as_ref(), position.agent"),
    "withdraw-any-position": (WITHDRAW, THE_POSITION, ""),
    "withdraw-any-vault": (WITHDRAW, RAM_VAULT, ""),
    "withdraw-to-anyone": (WITHDRAW, "token::mint = ram_mint, token::authority = owner", "token::mint = ram_mint"),
    # Moving a stake.
    "move-ignores-pause": (MOVE, "require!(!accounts.config.paused, StakingError::Paused);", ""),
    "move-zero": (MOVE, "require!(amount > 0, StakingError::ZeroAmount);", ""),
    "move-leaves-it-there": (MOVE, "accounts.from.take_staked(amount)?;", ""),
    "move-adds-nothing": (MOVE, "accounts.to.record_stake(amount)?;", ""),
    "move-adds-more": (MOVE, "accounts.to.record_stake(amount)?;", "accounts.to.record_stake(amount + 1)?;"),
    "move-counts-at-once": (MOVE, "accounts.to_arrival.add(amount, counts_from)?;", "let _ = counts_from;"),
    "move-notes-less": (MOVE, "accounts.to_arrival.add(amount, counts_from)?;", "accounts.to_arrival.add(amount - 1, counts_from)?;"),
    "move-keeps-what-came": (MOVE, "arrival.take(amount);", "let _ = arrival;"),
    "move-by-anyone": (MOVE, "seeds = [STAKE_SEED, owner.key().as_ref(), from.agent.as_ref()]", "seeds = [STAKE_SEED, from.owner.as_ref(), from.agent.as_ref()]"),
    "move-anyones-arrival": (MOVE, "seeds = [ARRIVAL_SEED, owner.key().as_ref(), from.agent.as_ref()]", "seeds = [ARRIVAL_SEED, from_arrival.owner.as_ref(), from.agent.as_ref()]"),
    "move-from-any-position": (MOVE, "        seeds = [STAKE_SEED, owner.key().as_ref(), from.agent.as_ref()],\n        bump = from.bump,\n", ""),
    "move-any-from-arrival": (MOVE, "        seeds = [ARRIVAL_SEED, owner.key().as_ref(), from.agent.as_ref()],\n        bump = from_arrival.bump,\n", ""),
    "move-to-the-same": (MOVE, "    #[account(\n        mut,\n        seeds = [STAKE_SEED, owner.key().as_ref(), from.agent.as_ref()],", "    #[account(\n        mut,\n        dup,\n        seeds = [STAKE_SEED, owner.key().as_ref(), from.agent.as_ref()],"),
    "move-unsigned": (MOVE, "pub owner: Signer<'info>", UNSIGNED.format("owner")),
    "move-never-closes": (MOVE, "if from.pending == 0 {", "if false {"),
    "move-closes-what-cools-down": (MOVE, "if from.pending == 0 {", "{"),
    "move-closes-what-is-staked": (MOVE, "if from.staked == 0 {", "{"),
    "move-leaves-the-arrival": (MOVE, "            arrival.close(accounts.owner.to_account_info())?;", "            let _ = arrival;"),
    "arrival-no-margin": (ARRIVAL, "        .checked_add(MOVE_MARGIN_SECS)\n", "        .checked_add(0)\n"),
    "arrival-a-second-less": (ARRIVAL, "        .checked_add(MOVE_MARGIN_SECS)\n", "        .checked_add(MOVE_MARGIN_SECS - 1)\n"),
    "arrival-a-day-late": (ARRIVAL, "        .checked_add(DAY_SECS - soonest", "        .checked_add(2 * DAY_SECS - soonest"),
    "arrival-forgets-yesterday": (ARRIVAL, "self.earlier = if next { self.amount } else { 0 };", "let _ = next;\n            self.earlier = 0;"),
    "arrival-never-forgets": (ARRIVAL, "self.earlier = if next { self.amount } else { 0 };", "let _ = next;\n            self.earlier = self.amount;"),
    "arrival-forgets-the-last": (ARRIVAL, "        self.amount = self\n            .amount\n            .checked_add(amount)\n            .ok_or(StakingError::Overflow)?;", "        self.amount = amount;"),
    "arrival-wraps": (ARRIVAL, "            .amount\n            .checked_add(amount)\n            .ok_or(StakingError::Overflow)?;", "            .amount\n            .wrapping_add(amount);"),
    "arrival-keeps-earlier": (ARRIVAL, "self.earlier = self.earlier.saturating_sub(amount - last);", ""),
    "arrival-takes-twice": (ARRIVAL, "self.earlier.saturating_sub(amount - last)", "self.earlier.saturating_sub(amount)"),
    "arrival-earlier-first": (ARRIVAL, "        let last = amount.min(self.amount);\n        self.amount -= last;\n        self.earlier = self.earlier.saturating_sub(amount - last);", "        let first = amount.min(self.earlier);\n        self.earlier -= first;\n        self.amount = self.amount.saturating_sub(amount - first);"),
    # Sums that can't go wrong, and still must not wrap around if they do.
    "total-wraps-up": (CONFIG, "            .checked_add(amount)\n            .ok_or(StakingError::Overflow)?;", "            .wrapping_add(amount);"),
    "total-stops-at-zero": (CONFIG, "            .checked_sub(amount)\n            .ok_or(StakingError::Overflow)?;", "            .saturating_sub(amount);"),
    "clock-wraps": (CONFIG, "        Clock::get()?\n            .unix_timestamp\n            .checked_add(self.cooldown_secs)\n            .ok_or(StakingError::Overflow.into())", "        Ok(Clock::get()?\n            .unix_timestamp\n            .wrapping_add(self.cooldown_secs))"),
    "staked-wraps": (POSITION, "            .staked\n            .checked_add(amount)\n            .ok_or(StakingError::Overflow)?;", "            .staked\n            .wrapping_add(amount);"),
    "pending-ram-wraps": (POSITION, "            .pending\n            .checked_add(amount)\n            .ok_or(StakingError::Overflow)?;", "            .pending\n            .wrapping_add(amount);"),
    "pending-tiny-wraps": (LOCK, "            .checked_add(tiny)\n            .ok_or(StakingError::Overflow)?;", "            .wrapping_add(tiny);"),
    "lock-closes-with-a-debt": (LOCK, "self.minted == 0 && ", ""),
    "link-without-metadata": ("tokens/metadata.rs", "let mut metadata = read_metadata(mint)?;", "let mut metadata = read_metadata(mint).unwrap_or_default();"),
    # Time, to the second.
    "ready-a-second-late": (WAITING, "Clock::get()?.unix_timestamp >= unlock_at", "Clock::get()?.unix_timestamp > unlock_at"),
    "claim-first-a-second-late": (WAITING, "Clock::get()?.unix_timestamp < unlock_at", "Clock::get()?.unix_timestamp <= unlock_at"),
    "claim-first-a-second-early": (WAITING, "Clock::get()?.unix_timestamp < unlock_at", "Clock::get()?.unix_timestamp < unlock_at - 1"),
    # The authority and its limits.
    "cooldown-any": (ADMIN + "set_cooldown.rs", "check_cooldown(cooldown_secs)?;", ""),
    "cooldown-any-at-first": (INIT, "check_cooldown(cooldown_secs)?;", ""),
    "cooldown-no-minimum": (SETTINGS, "(MIN_COOLDOWN_SECS..=MAX_COOLDOWN_SECS)", "(0..=MAX_COOLDOWN_SECS)"),
    "cooldown-no-maximum": (SETTINGS, "(MIN_COOLDOWN_SECS..=MAX_COOLDOWN_SECS)", "(MIN_COOLDOWN_SECS..=i64::MAX)"),
    "target-no-floor": (SETTINGS, "require!(target >= MIN_TARGET, StakingError::TargetTooLow);", "let _ = target;"),
    "target-all-of-tiny": (SETTINGS, "tiny_supply / 2", "tiny_supply"),
    "target-any-step": (ADMIN + "set_target.rs", "* 10 <= u128::from(old_target)", "* 5 <= u128::from(old_target)"),
    "target-any-time": (ADMIN + "set_target.rs", ">= TARGET_INTERVAL_SECS", ">= TARGET_INTERVAL_SECS - 1"),
    "target-raised-while-paused": (ADMIN + "set_target.rs", "require!(!config.paused, StakingError::Paused);", ""),
    "target-no-cap": (ADMIN + "set_target.rs", "check_target_cap(target, ctx.accounts.tiny_mint.supply)?;", ""),
    "target-no-interval-after-pause": (ADMIN + "set_paused.rs", "config.paused && !paused", "false"),
    "target-by-anyone": (ADMIN + "set_target.rs", "        has_one = authority,\n", ""),
    "target-any-tiny-mint": (ADMIN + "set_target.rs", "        has_one = tiny_mint,\n", ""),
    "settings-by-anyone": (ADMIN + "mod.rs", "has_one = authority", ""),
    "propose-gives-it-away": (ADMIN + "authority.rs", "config.pending_authority = Some(new_authority);", "config.authority = new_authority;"),
    "accept-by-anyone": (ADMIN + "authority.rs", "config.pending_authority == Some(new_authority)", "config.pending_authority.is_some() || new_authority != config.authority"),
    "accept-stays-open": (ADMIN + "authority.rs", "config.pending_authority = None;", ""),
    # initialize.
    "anyone-initializes": (INIT, "program_data.upgrade_authority_address == Some(authority.key())", "program_data.upgrade_authority_address.is_some()"),
    "other-program-data": (INIT, "program.programdata_address()? == Some(program_data.key())", "program.programdata_address()?.is_some()"),
    "any-first-target": (INIT, "check_target_cap(target, ctx.accounts.tiny_mint.supply)?;", ""),
    "any-mint": (INIT, "check_mint(&ctx.accounts.tiny_mint.to_account_info())?;", ""),
    "freezable-mint": (TINY_MINT, "            && state.base.freeze_authority.is_none()\n", ""),
    "mintable-mint": (TINY_MINT, "state.base.mint_authority.is_none()\n            && ", ""),
    "any-decimals": (TINY_MINT, "\n            && state.base.decimals == TINY_DECIMALS", ""),
    "fee-mints-allowed": (TINY_MINT, "ExtensionType::MetadataPointer\n", "ExtensionType::MetadataPointer | ExtensionType::TransferFeeConfig\n"),
    "unreadable-mints-allowed": (TINY_MINT, "    let state = StateWithExtensions::<MintState>::unpack(&data)\n        .map_err(|_| error!(StakingError::UnsupportedMint))?;", "    let Ok(state) = StateWithExtensions::<MintState>::unpack(&data) else { return Ok(()) };"),
    "unknown-extensions-allowed": (TINY_MINT, "        .get_extension_types()\n        .map_err(|_| error!(StakingError::UnsupportedMint))?;", "        .get_extension_types()\n        .unwrap_or_default();"),
    "closable-mints-allowed": (TINY_MINT, "ExtensionType::MetadataPointer\n", "ExtensionType::MetadataPointer | ExtensionType::MintCloseAuthority\n"),
    # The curve.
    "curve-rounds-down": (CURVE, ".div_ceil(ONE);", " / ONE;"),
    "curve-starts-high": (CURVE, "integral(from * ONE / target)", "integral((from * ONE).div_ceil(target))"),
    "curve-ends-low": (CURVE, "integral((to * ONE).div_ceil(target))", "integral(to * ONE / target)"),
    "curve-stops-early": (CURVE, "while term > 0 {", "while term > 1 << 20 {"),
    "curve-too-flat": (CURVE, "(3 * n + 1)", "(3 * n + 2)"),
    "curve-past-the-end": (CURVE, "require!(2 * to <= 3 * target, StakingError::PastCurve);", "require!(to <= 2 * target, StakingError::PastCurve);"),
    # Events.
    "event-mint-wrong-tiny": (MINT, "        ram,\n        tiny,\n    });", "        ram,\n        tiny: ram,\n    });"),
    "event-stake-wrong-after": (STAKE, "staked_after: accounts.position.staked,", "staked_after: amount,"),
    "event-move-wrong-after": (MOVE, "staked_after: accounts.to.staked,", "staked_after: from.staked,"),
    # The link.
    "uri-by-anyone": (URI, ", has_one = authority", ""),
    "uri-of-any-mint": (URI, RAM_MINT, ""),
    "uri-to-any-site": (URI, "require!(uri.starts_with(RAM_URI_START), StakingError::BadUriStart);", ""),
    "uri-of-any-length": (URI, "require!(uri.len() <= MAX_RAM_URI_LEN, StakingError::UriTooLong);", ""),
    "uri-changes-the-link": (URI, "    let accounts = ctx.accounts;\n", "    let accounts = ctx.accounts;\n    let mut uri = uri;\n    if uri.ends_with('x') {\n        uri.pop();\n        uri.push('y');\n    }\n"),
    "uri-changes-the-name": ("tokens/metadata.rs", "Field::Uri", "Field::Name"),
    # Ids and the collection.
    "id-any-time": (MINT, "check_lock_id(id, Clock::get()?.unix_timestamp)?;", ""),
    "id-from-the-future": (ID, "now.abs_diff(time) <= LOCK_ID_WINDOW_SECS as u64", "now - time <= LOCK_ID_WINDOW_SECS"),
    "id-from-the-past": (ID, "now.abs_diff(time) <= LOCK_ID_WINDOW_SECS as u64", "time - now <= LOCK_ID_WINDOW_SECS"),
    "id-a-second-more": (ID, "<= LOCK_ID_WINDOW_SECS as u64", "<= LOCK_ID_WINDOW_SECS as u64 + 1"),
    "id-a-second-less": (ID, "<= LOCK_ID_WINDOW_SECS as u64", "< LOCK_ID_WINDOW_SECS as u64"),
    "nft-joins-nothing": ("tokens/lock_nft.rs", "    join_collection(accounts)?;\n", ""),
    "collection-fills-up": ("tokens/collection.rs", "        LOCK_COLLECTION_MAX_SIZE,\n    )?;", "        40,\n    )?;"),
    "collection-of-any-mint": (MINT, "#[account(mut, seeds = [LOCK_COLLECTION_SEED], bump)]", "#[account(mut)]"),
}


NAMES = [*BUGS, *checks.all_checks()]


def planted(name, src):
    """The files that change, with what is in them then."""
    if name not in BUGS:
        return checks.all_checks(src)[name]
    file, old, new = BUGS[name]
    path = pathlib.Path(src) / file
    text = path.read_text()
    if text.count(old) != 1:
        sys.exit(f"{name}: {file} has its text {text.count(old)} times, want 1. Fix bugs.py")
    return {path: text.replace(old, new)}


def apply(name, src):
    for path, text in planted(name, src).items():
        path.write_text(text)


if __name__ == "__main__":
    if sys.argv[1:2] == ["list"]:
        print("\n".join(NAMES))
    elif sys.argv[1:2] == ["check"]:
        for name in NAMES:
            changes = planted(name, checks.SRC)
            assert any(path.read_text() != text for path, text in changes.items()), name
        print(f"All {len(NAMES)} fit.")
    elif len(sys.argv) == 4 and sys.argv[1] == "apply":
        apply(*sys.argv[2:])
    else:
        sys.exit(__doc__)
