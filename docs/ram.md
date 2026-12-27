# RAM: the program's design

What `program/` does with RAM, precisely enough to build and audit.
It has had no outside audit.

RAM is what earns inference. It follows DIEM on Base: lock a token on a curve to mint it,
burn it to open the lock, stake it to use it. Each lock is held as an NFT, so it can be
sent or sold. The program is on mainnet and has accounts there, so a change to their layouts
needs a migration.

## Flow

| Instruction | Who | Effect |
| --- | --- | --- |
| `mint_ram(id, ram, max_tiny)` | anyone | Locks TINY at the curve's price in a new lock, mints `ram` and the lock's NFT to them |
| `stake(amount)` | any RAM holder | Moves RAM into the RAM vault; it counts for `agent` |
| `unstake(amount)` | same holder | Stops counting at once, starts the cooldown |
| `move_stake(amount)` | same holder | Makes staked RAM count for another agent, from a later UTC day |
| `withdraw()` | same holder | Returns the pending RAM after the cooldown |
| `burn_ram(ram, min_tiny)` | the NFT's holder | Burns RAM from their wallet and starts the cooldown of that lock's TINY |
| `unlock()` | the NFT's holder | Pays them the pending TINY after the cooldown |
| `set_target(target)` | authority | Moves the curve's target supply |
| `set_ram_uri(uri)` | authority | Changes the link in the RAM mint's metadata |

Also `initialize(cooldown_secs, target)`, `set_cooldown`, `set_paused`,
`propose_authority` and `accept_authority`. TINY must have 6 decimals and no mint
authority, or "half of all TINY" would mean nothing.

**A lock and its debt.** Every mint makes its own `Lock`, which records the TINY locked and
the RAM minted against it (`minted`). Burning needs `ram <= minted`, wherever that RAM came
from, and frees `floor(locked * ram / minted)` TINY; burning all of `minted` frees all of
`locked`. It is refused (`FreesLess`) when that is below `min_tiny`: a burn cannot be
undone, and this way a server that lies about the locks cannot make someone burn against
the wrong one. Locks never mix, so each gives back what its mint paid, whatever anyone else
does. RAM bought on the market can be staked, but frees TINY only together with a lock.

**The lock's NFT.** Whoever holds it controls the lock: they burn RAM against it, and the
TINY goes to them. The minter keeps no power over it. The minter picks the `id` as the next
part says. The NFT moves with everything in the lock, the TINY that is
cooling down included.

- `burn_ram` and `unlock` take the holder's token account and need: its mint is the lock's
  NFT, its owner signs, its amount is 1, and it has no delegate (`Listed`). Marketplaces
  that list by delegation keep the NFT in the seller's wallet; without that rule a seller
  could empty the lock while it is for sale. They can still cancel the listing, empty it,
  and list it again, so a buyer must look at what is in the lock when they buy.
- A lost or destroyed NFT leaves its TINY locked for good. Nobody can replace it.
- When nothing is left in a lock, `unlock` burns the NFT and closes its token account, its
  mint and the lock. All of that rent goes to the holder.

**An id is never used twice.** The first 32 bits of the `id` are the time in Unix seconds,
and the other 32 are the minter's own. `mint_ram` compares that time with the chain's clock and
refuses it more than 30 minutes away on either side (`BadLockId`). A lock closes only in
`unlock`, at least 25 hours after a burn that came after its mint, so by then its id is
refused for good. The addresses of a lock and its NFT come from the id, so an emptied lock's
address never holds another one. Callers should take the time from the chain's `Clock`.

The id is part of what the minter signs, and the clock is read when the transaction runs. So a
mint that runs more than 30 minutes after its id was made is refused, whoever signed it. That
can happen to a multisig whose approvals are slow: it then needs a new id, with it new
addresses for the lock and the NFT, and so new signatures. Nothing is lost but the wait.

The format ends in February 2106: after that nobody can mint, but `stake`, `unstake`, `withdraw`,
`burn_ram` and `unlock` go on working.

**Compared with DIEM.** The same: the price of minting, the debt, what a burn frees, the
cooldown that adds up and restarts, RAM that trades freely. Different on purpose: DIEM
keeps one lock per wallet and averages its mints, where locks here are separate and can be
sold; its curve is a table of 256 steps that its owner can replace at any time, where this
is the formula itself with bounds on the target; and the limits below that DIEM lacks.

**RAM that is gone.** RAM burned directly through the token program, or sent to a lost
wallet, cannot come back, and the debt it was minted against stays. If minters have sold
RAM and some of it is then destroyed, the last of the locks cannot find enough RAM to
open fully. Minting more does not help, because it adds as much debt as RAM. Anyone
who sells or sends RAM takes this risk, and the site and docs must say so.

**Paused** stops `mint_ram`, `stake` and `move_stake`. `unstake`, `withdraw`, `burn_ram` and `unlock`
never check it. A holder without the RAM still needs to get it first.

**Cooldown.** The one existing setting, 25 hours to 14 days and 7 days now, applies to both. The minimum
is a day plus a margin for clocks and caches: allowances are daily, so with less the same
RAM could earn for two agents on one day. A second `unstake` or `burn_ram` on the same
account restarts the clock for everything still cooling down in it. When something in it
has finished cooling down, they are refused (`ClaimFirst`) until it is taken out, so
tokens that are ready are never locked again.

**Moving a stake.** `move_stake` is not in the deployed program yet. It moves RAM from the
position for one agent to the position for another, without a cooldown. Moved RAM counts for the
new agent from 00:00 UTC.

- It stops counting for the first agent at once, and counts for the second from the first
  midnight UTC that is more than an hour away. So no RAM earns twice on one day, whatever its
  owner does with it: every agent it goes to on a day has to wait, and the one it came from has
  lost it. The hour is the margin that the shortest cooldown has over a day. It covers a reader
  whose clock is ahead of the chain's, caches and slow RPC nodes: see 12 under
  [what must always hold](#what-must-always-hold).
- What waits is written on chain, in an `Arrival` next to the second position. The RAM is in the
  position itself, like any other, and leaves it with `unstake` and `withdraw`, which don't look
  at arrivals.
- Any part can move, if both positions then hold the smallest stake or, for the first one,
  nothing. What still waits at the first position moves before what counts there.
- No tokens move, and `total_staked` stays the same. RAM that is cooling down stays where it is,
  with its clock.
- Only the owner can do it, for their own positions, to another agent than the first. It may be
  one that they have a stake for already.

*Who counts stakes must do this*, for a UTC day `d`.

1. List the accounts of 97 bytes with the agent at byte 8. Positions and arrivals have the agent
   there and the owner at byte 40, and the first 8 bytes tell them apart. Skip an account whose
   first 8 bytes are zero: anyone can give the program such an account, and it says nothing. Refuse
   to answer if there is one of any other kind.
2. Read each position **together with its own arrival**, at `[b"arrival", owner, agent]`, in one
   `getMultipleAccounts` request, which answers for one slot. Don't take what is in them from the
   list: `getProgramAccounts` may come from an index that has the new position and not yet its
   arrival, and then moved RAM would count at once. A request takes 100 addresses, so 50 pairs.
   Different pairs may be from different moments.
3. From the `staked` of each position take what its arrival has for later: `amount` if `d` starts
   before `counts_from`, and `earlier` if it starts before the day before that. Stop at 0 for each
   position. A position without an arrival counts in full, and an arrival without a position for
   nothing.

[`arrival_example.json`](../arrival_example.json) has such an account in bytes, and what counts
with it.

*Other ways that were considered.* One move per position and period: RAM would still count twice,
and once more for each new position. Keeping the history on the server: then the chain alone no
longer says what counts. A second vault or bucket for moved RAM: one more way out that has to
work. A new field in `Position`: every open one would need a migration.

**Smallest stake.** `stake` must leave at least 0.01 RAM (10,000 units) in the position, and
`unstake` must leave that or nothing, so that nobody can cheaply bury an agent under tiny
positions. Unstaking all of it always works. `move_stake` has to respect both. After it, RAM that
is still cooling down can be all that a position holds, however little that is.

**Rent.** `withdraw` closes a position with nothing left in it, and the rent goes to the owner.
`move_stake` also closes the position it empties, and its `Arrival` once nothing is staked there.
An `Arrival` stays when its RAM is unstaked instead. The next move to that agent uses it again.
Until then its rent stays there: 579,375 lamports for 97 bytes at mainnet's rent of December 2026.
Its owner gets it back by staking for that agent again and moving all of it on. If the agent it
goes to has no `Arrival` of theirs yet, the move makes one there, which costs as much.

## Curve

All amounts are base units; TINY and RAM both have 6 decimals. With `S` the RAM mint's
supply and `T` the target:

```text
rate(S)       = 1,000,000 x e^(2 (S/T)^3)             TINY for 1 RAM
cost(S, r, T) = the integral of rate from S to S + r
```

The integer version below may differ from the true integral by a few base units (0.000003
TINY at today's sizes). It never charges less than 1,000,000 per unit.

A mint pays the integral, not the rate before it: otherwise one large mint would get
everything at the starting price. Splitting a mint does not make it cheaper.

The supply is the mint's own, so RAM burned directly through the token program lowers the
price for the next minter. It does not reduce the burner's debt.

In integers, exactly (Rust `u128`, and Go must match to the unit):

```text
ONE = 2^56
F(x):                                      // integral of e^(2 t^3) from 0 to x
    x3  = ((x*x >> 56) * x) >> 56
    a, sum, n = ONE, x, 0
    while a > 0:
        n  += 1
        a   = ((a * (2*x3)) >> 56) / n     // floor
        sum += ((a * x) >> 56) / (3n + 1)  // floor
    return sum

a    = floor(S * ONE / T)
b    = ceil((S + r) * ONE / T)
cost = ceil(1,000,000 * T * (F(b) - F(a)) / ONE)
```

`curve_vectors.json` holds the expected results. Both implementations test
against that one file.

**The end of the curve.** A mint that would take supply above 150% of the target is
refused (`PastCurve`). The rate there is already 854 times the base, and it bounds the
arithmetic: `b <= 1.5 * ONE`, so nothing above overflows `u128` for a target the cap
allows. The bound is checked before the arithmetic, not after.

**What a mint costs to run.** Set a compute limit of 300,000 units for `mint_ram`. It grows
along the curve, and with the luck of the addresses: each bump that doesn't work costs 1,500
more. Most mints take less than the default of 200,000, but not all of them do, and one that
runs out fails. If the transaction does other things too, add what those need.

## Target

- **First value** in `initialize`, 100 RAM, then `set_target` by the authority.
- **Floor:** 1 RAM.
- **Cap:** a target may only be set or raised if `cost(0, T, T) <= tiny_mint.supply / 2`,
  that is, half of all TINY is locked when supply reaches it. Lowering never checks the
  cap, so a shrinking TINY supply cannot jam it.
- **Step:** at most 10% up or down from the current value, and at most once in 24 hours.
- **Not while paused:** the target cannot be raised while paused. Otherwise the authority
  could shut everyone out, lower the price over days and mint alone. Opening again starts
  the 24 hours, so everyone has a day at the old target before it can move.

The step bounds the target, not the price, which moves much more. With supply at the
target, the next RAM goes from about 7.4 times the base to 4.5 times after a 10% raise, and
to 15.5 times after a 10% cut. Further along the curve the jump is larger. Raising the
target favours whoever mints first after it. The authority can make sure that is itself: in
one transaction it can raise the target by a step, mint, and pause.

Lowering the target below the supply is allowed. Minting then costs more or is refused,
and the server scales allowances down. Nobody's lock changes.

## RAM mint

Token-2022, 6 decimals, address `[RAM_SEED]`, a seed chosen only for the address it gives. The mint authority is the config PDA. No
freeze authority and no extension except metadata (`MetadataPointer` to itself and
`TokenMetadata`: name `RAM`, symbol `RAM`, uri `https://blackwall.fund/ram.json`), whose
update authority is the config PDA. Only `set_ram_uri` signs for it, and changes only the uri:
trackers keep the picture they found under a link, so a new picture needs a new link. It must
start with `https://blackwall.fund/` (`BadUriStart`) and be at most 100 bytes (`UriTooLong`).
The authority pays the rent if the mint grows. It works while paused. The name and symbol never
change.

## Lock NFT

Token-2022, 0 decimals, address `[b"lock_nft", minter, id as u64 little-endian]`, supply 1
for good: `mint_ram` mints one to the minter's associated token account and then removes the
mint authority. No freeze authority, no permanent delegate, no transfer rules. Extensions:
`MetadataPointer` to itself, `TokenMetadata` (name `RAM Lock 75jJ…cVLx`, with the first and
last 4 characters of the mint's address and U+2026 between them, symbol `RAMLOCK`, uri
`https://blackwall.fund/locks/<mint>.json`; update authority the config PDA, which has no
instruction for it), `GroupMemberPointer` to itself, `TokenGroupMember` of the collection, and
`MintCloseAuthority`, the config PDA, used only by `unlock`. Neither pointer has an authority.

Our server answers the uri with what the lock holds right now, and an image. It is for
display: only the `Lock` account counts.

## Lock collection

One mint, made by `initialize`, that every lock's NFT is a member of, so that wallets show them
together. Token-2022, 0 decimals, address `[b"lock_collection"]`, supply 0 for good: no mint
authority, no freeze authority, and nobody can close it. Extensions: `MetadataPointer` and
`GroupPointer` to itself, without an authority, `TokenMetadata` (name `RAM Locks`, symbol
`RAMLOCK`, uri `https://blackwall.fund/locks.json`) and `TokenGroup`, both with the config PDA
as the update authority.

- The largest size is `u64::MAX`. Token-2022 counts everyone who joins and never counts down,
  so with a limit that can be reached, someone could mint and unlock tiny locks until nobody
  can mint.
- Only the config PDA can add members, and it signs for that in `mint_ram` alone. A group
  without an update authority takes no members at all, so it has to have one.
- No instruction changes the limit, the authority or the metadata. Only a new version of the
  program could.
- Only `mint_ram` needs this account. `burn_ram`, `unlock` and a sale don't.

## Accounts

Anchor accounts, fields in this order.

```text
Config    seeds [b"config"]
    authority: Pubkey, pending_authority: Option<Pubkey>, tiny_mint: Pubkey,
    cooldown_secs: i64, total_staked: u64 (RAM), target: u64, target_set_at: i64,
    paused: bool, bump: u8, ram_bump: u8
Position  seeds [b"stake", owner, agent]     unchanged, but in RAM
    agent: Pubkey, owner: Pubkey, staked: u64, pending: u64, unlock_at: i64, bump: u8
Arrival   seeds [b"arrival", owner, agent]     in RAM, with the length of a Position
    agent: Pubkey, owner: Pubkey, amount: u64, earlier: u64, counts_from: i64, bump: u8
Lock      seeds [b"lock", nft mint]
    nft: Pubkey, minter: Pubkey, id: u64, locked: u64 (TINY), minted: u64 (RAM),
    pending: u64 (TINY), unlock_at: i64, bump: u8
TINY vault  seeds [b"vault"]       token account of the config PDA
RAM vault   seeds [b"ram_vault"]   token account of the config PDA
RAM mint    seeds [RAM_SEED]
Lock NFT    seeds [b"lock_nft", minter, id as u64 little-endian]
Collection  seeds [b"lock_collection"]
```

## Instruction accounts

In this order. `s` signer, `w` writable. Token accounts of the owner may be any token
account they own with the right mint.

```text
initialize  authority (s,w), config (w, init), tiny_mint, vault (w, init),
            ram_mint (w, init), ram_vault (w, init), lock_collection (w, init), program,
            program_data, tiny_token_program, ram_token_program, system_program
mint_ram    owner (s,w), config, nft_mint (w, init), lock (w, init),
            owner_nft (w, init, associated), lock_collection (w), tiny_mint, vault (w),
            owner_tiny (w), ram_mint (w), owner_ram (w), tiny_token_program,
            ram_token_program, associated_token_program, system_program
stake       owner (s,w), agent, config (w), position (w, init if needed), ram_mint,
            ram_vault (w), owner_ram (w), ram_token_program, system_program
unstake     owner (s), config (w), position (w)
move_stake  owner (s,w), agent, config, from (w), from_arrival (w, optional),
            to (w, init if needed), to_arrival (w, init if needed), system_program
withdraw    owner (s,w), config, position (w), ram_mint, ram_vault (w), owner_ram (w),
            ram_token_program
burn_ram    holder (s), config, lock (w), nft_mint, holder_nft, ram_mint (w),
            holder_ram (w), ram_token_program
unlock      holder (s,w), config, lock (w), nft_mint (w), holder_nft (w), tiny_mint,
            vault (w), holder_tiny (w), tiny_token_program, ram_token_program
set_target  authority (s), config (w), tiny_mint
set_ram_uri authority (s,w), config, ram_mint (w), ram_token_program, system_program
```

In `move_stake`, `agent` is the one the RAM goes to. An optional account that isn't there is the
program's own address. Leaving out a `from_arrival` that is there only makes less RAM count.

Arguments are `u64`, little-endian, in the order given above (`initialize` starts with the
cooldown, an `i64` that is never negative). The uri is different: its length in bytes
as a little-endian `u32`, then the bytes.

## What must always hold

1. TINY vault balance >= the sum of `locked + pending` over all locks.
2. RAM vault balance >= the sum of `staked + pending` over all positions.
3. `config.total_staked` = the sum of `staked`.
4. RAM supply <= the sum of `minted` over all locks.
5. No instruction takes TINY from the vault except `unlock`, to the holder of that lock's
   NFT, who signs.
6. Nobody can mint RAM for less than the curve's price, in one mint or many.
7. Every open lock has exactly one NFT mint, whose supply never exceeds 1, and no lock's
   numbers change through anyone but its holder.
8. No way out (`unstake`, `withdraw`, `burn_ram`, `unlock`) depends on the pause, the
   target or the authority.
9. Burning all RAM owed on a lock always frees exactly the TINY its mint paid.
10. No address is ever used for two locks: the id of a lock that has closed is refused from
    then on, for everyone.
11. Every lock's NFT is in the collection, nothing else is, and nothing about the collection can
    stop a burn, an unlock or a sale.
12. On any UTC day, what all agents together were ever given for RAM is no more than one day's
    worth of the RAM there is, if all who count stakes keep to this, the age of what they have
    cached included:
    - For RAM that moves: no clock is more than an hour ahead of the chain's. Two readers may be
      further apart than that, since the day it counts from is on chain.
    - For RAM that is unstaked, withdrawn and staked again: with a cooldown of 25 hours, the
      minimum, no two clocks are more than an hour apart. Each less than an hour off is not
      enough, if one is ahead and the other behind. A longer cooldown allows as much more, so
      with the present 7 days this doesn't matter.

## What the authority can do

Today the deployer's key is both the authority and the upgrade authority: one key, not a
multisig.

It can pause, set the cooldown within its bounds for later exits, move the target as
above, point the RAM mint's metadata at another page of our site, and hand the role over. A stolen authority could hand itself over for good; only
the upgrade authority could undo that. It cannot take tokens from a vault or change a
lock, its NFT or a position. The upgrade authority can replace the program, so it can reach both
vaults.
