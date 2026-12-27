# Deep tests and proofs for the staking program

This is not an audit. The word "proven" below means proven by a machine for all inputs, with the
assumptions listed under the table, and nothing more. All rules about whole instructions hold
against models of the token programs and of some library code. Those models were tested against the
real ones, not proven.

`program` is a link to the program's directory. The fuzzers, `mutants.py` and
`certora/build.sh` all find it there, so if it moves, change the link.

| Part | Run it | State |
| --- | --- | --- |
| Proofs of whole instructions | `verify/kani/prove.py [--jobs N] [<rule>...]` | See the table below |
| The models in those proofs, next to the real programs | `cargo test` in `verify/kani` | Works. Uses mainnet's Token-2022 from `program/tests/fork/mainnet` |
| The price and the lock's arithmetic | `verify/curve/check.py` | Proven with Verus |
| Certora | `verify/certora/build.sh`, then `prove.sh <file.so> <rule>...` | Seven rules proven, on a generated copy of the source |
| Coverage | [`verify/coverage.py`](../program/tests/README.md#coverage) | Works, and CI runs it |
| Fuzzers | [`verify/fuzz.py`](../program/tests/README.md#fuzzing) | Work, and CI runs them for a minute. `cargo test --test deep` runs the same rules on a few fixed inputs |
| Planted bugs | `verify/mutants.py [--jobs N] [--tests "--test staking"] [--fuzz SECONDS] [--checks] [<bug>...]` | Works. `bugs.py` has those written by hand, and `checks.py` makes one for every account check |

## What is proven

Each rule calls `staking::entry`, which is what the chain calls, with accounts of any contents
at any addresses. So Anchor's account checks and the handler are proven together.

| Instruction | Who may act | What moves, and nothing else | When it must fail | Can't be blocked |
| --- | --- | --- | --- | --- |
| `mint_ram` | Proven against models | Proven against models: TINY, RAM, the lock and its NFT. The text of the NFT's name is only tested | Proven against models: paused, 0 RAM, a bad id, over `max_tiny`, an account that is there already, a wrong mint, vault or program. Past the curve: `verify/curve` | Not claimed |
| `unlock` | Proven against models: who holds the unlisted NFT | Proven against models: TINY, SOL, the lock and the NFT | Proven against models: nothing pending, before the wait is over, a wrong account | Proven against models, for the holder described below |
| `burn_ram` | Proven against models: who holds the unlisted NFT and the RAM | Proven against models: RAM, supply and the lock. That the share is `locked * ram / minted` is proven in `verify/curve` | Proven against models: 0 RAM, more than the lock minted, less than `min_tiny`, while something is ready | Proven against models, for the holder described below |
| `stake` | Proven against models: the owner of the RAM | Proven against models: RAM from the owner to the vault, `staked` and the total | Proven against models: paused, 0 RAM, less than 0.01 RAM staked in the end, a wrong account | Not claimed |
| `unstake` | Proven against models: the position's owner | Proven against models: from `staked` to `pending`, the total, and a new wait for all that is pending. | Proven against models: 0 RAM, more than is staked, less than 0.01 RAM left, while something is ready | Proven against models |
| `withdraw` | Proven against models: the position's owner | Proven against models: all that is pending, from the vault to the owner's account. The position closes if nothing is staked in it | Proven against models: nothing pending, before the wait is over, a wrong account | Proven against models |
| `set_target`, `set_paused`, `set_cooldown`, `propose_authority` | Proven against models: the authority | Proven against models: that setting only. Unpausing also restarts the time that the target has to wait | Proven against models: a value out of its range, and for the target too soon or too big a step | Not claimed |
| `accept_authority` | Proven against models: the one who was proposed | Proven against models: the authority only | Proven against models: nobody was proposed | Not claimed |
| `move_stake` | Proven against models: the owner | Proven against models: which position the stake is in and from when it counts. Both `staked` together, `pending`, `unlock_at` and the total stay the same, and no token program is called. A position closes only when nothing is staked or pending in it | Proven against models: paused, 0 RAM, more than is staked, less than 0.01 RAM left at either side, the same agent twice, a wrong account | Not claimed |
| `initialize`, `set_ram_uri` | Only tested | Only tested | Only tested | |

### From when a moved stake counts

Four rules of `move_stake` are about how much each position counts for on a day, worked out as
`docs/ram.md` tells readers to do it. They are proven against models:

- `counts_from` is the start of a UTC day, more than 3,600 seconds and at most 90,000 seconds after
  the move. This is for clocks from 1970 on and up to 2^40 seconds.
- The position that the stake leaves never counts for more than before, on any day. If its arrival is
  given, what waits there goes down by exactly what left, and not below nothing.
- The position that gets it doesn't count for more before `counts_from`, and what waits there goes up
  by exactly what came. This is for days from two days before `counts_from` on. What waited for a day
  before those is forgotten. Such a day ended at least 23 hours before the move, so only a reader
  whose clock is that far behind could still ask for it.
- From `counts_from` on nothing waits, and both positions together count for as much as before.

They assume this of what is there before the move:

- The position is at the address that the program finds for its owner and agent. The program makes
  positions only there.
- The `counts_from` of an older arrival is the start of a day, not negative, and at most 90,000
  seconds after now. The program sets no other, as long as the chain's clock doesn't go back.
- If the first position's arrival isn't given, there may still be one, with anything in it.

The last three use what the first proves in place of the sum in `start_after`, as the solver didn't
finish with both at once.

**Argued by hand, not proven:** over all stakes, moves and unstakes of one day, the RAM that counts on
that day is never more than what the owners had put in. A move raises no count that day, by the rules
above. An unstake raises none, and a stake raises it by at most the new RAM. RAM that was taken out
needs the cooldown, which is at least 25 hours, before it can be staked again. With 25 hours, this needs
all readers' clocks within one hour of each other. `program/tests/staking/stake/budget.rs` tests it with
random steps.

### What is not proven

- **That the vault holds what all locks owe**, as one statement about all locks. By hand it follows
  from three rules. A mint adds the same amount to the vault and to what its lock owes. A burn moves
  TINY from `locked` to `pending` within one lock, and doesn't touch the vault. An unlock takes the
  same amount from both. The fuzzers check the sum after each step.
- **`initialize`** and **`set_ram_uri`**. They have tests, and no rule.
- **Sequences.** Each rule is about one instruction. What several do together is argued by hand or
  tested by the fuzzers.
- **Events.** The rules leave them out, so what they say is only tested.
- **The models themselves**, see below.

### What the proofs rely on

- **Models of other programs.** Calls to the token, associated token and system programs go to
  models in `kani/src/tokens.rs`. `kani/tests/models.rs` runs the same models next to the real
  programs, on 20,000 random calls of each kind and on the whole life of an NFT. Where the real
  program succeeds, the model must succeed with the same accounts. That is a test and not a proof.
  It doesn't cover TINY's own extensions beyond metadata, or an account given as both sender and
  receiver, which the program refuses.
- **Models of library code**, in `kani/src/stubs.rs`: borsh for the accounts (compared with the
  real one on 200,000 accounts), errors, logs and events, the set in which Anchor looks for accounts
  given twice, the clock (any time) and the rent (any amount).
- **Addresses from seeds.** Different seeds give different addresses, as if SHA-256 had no collisions.
- **The price** is any number or an error. The rule says that the program asked for the price of the
  right supply, amount and target, and took exactly the answer. `verify/curve` proves what it is.
- **An error ends the run.** The chain then takes back everything, which is a property of the chain.
- **Bounds.** Loops are followed for 34 rounds, comparisons of bytes for 85, and a run may work
  out 24 addresses. A run that needs more makes the rule fail, so none is left out.
- **Raw pointers** in library code aren't checked, unless `prove.py --memory` is asked to.
- **The real mint is longer.** The NFT's mint is given without its name. Nothing after the byte that
  says it is a mint is read by `unlock`. Every account is given at one length, that of the real one.
- **SOL.** The rules say whose SOL may change and in which direction. That the sum stays the same
  for `mint_ram` is a property of the chain, which refuses any instruction that changes it.
- **Can't be blocked** is about someone who signs and does what the program asks for, with accounts
  that aren't frozen. For `unlock` the wait is over, and the NFT is in an account that isn't listed and
  that nobody else may close. For `burn_ram` nothing is ready yet, and the holder isn't the delegate of
  their own RAM account: Token-2022 would let them burn only what they approved, until they revoke it.
  The vault holds what is owed, and has no delegate, which only the program could give it and never
  does. Extensions with which an account refuses a transfer or a burn are left out. The holder can use
  another account then.

### How far the tools can be trusted

`prove.py` accepts a rule only if no check in it can fail and each `kani::cover!` in it is reached,
so that no rule holds because its situation is impossible.

It corrects a mistake in CBMC 6.11, which writes signed sums, differences and products for SMT
solvers with their overflow at the wrong end. The rules in `kani/src/arithmetic.rs` come first in
each run: known sums must be proven, and wrong ones must fail. If not, nothing else is tried.

Planted bugs show that the rules notice something. Each rule was run against copies of the program
with one bug from `bugs.py` each, and all of these were noticed:

| Instruction | Bugs run against its rules |
| --- | --- |
| `mint_ram` | 20 |
| `unlock` | 14 |
| `burn_ram` | 9, and one more that the rules rightly don't notice, see below |
| `stake` | 8 |
| `unstake` | 8 |
| `withdraw` | 9 |
| `move_stake` | 32, of which 6 are from `checks.py` |
| The authority's instructions | 15 |

Those of `mint_ram`, `unlock`, `burn_ram` and the authority's instructions ran on the program before
`move_stake` was added, which didn't change their source. Not every bug in `bugs.py` was run.

Three bugs of `move_stake` got past its rules at first. Two left RAM waiting at the first position after
it had moved on, and one accepted any arrival for the first position. The rules now say both, and
notice all three.

`burn-unsigned` takes the check of the holder's signature out of `burn_ram`, and the rule still holds:
the call to the token program needs that signature too, and without it the chain refuses the whole
transaction. This was also run with the real token program. The tests notice that bug by its error.

## Fuzzing

`curve` compares prices with the exact integral, computed with 200 bits after the point
in `tests/deep/shared/oracle.rs`. `sequences` sends transactions to the built program and
to a model, and compares them after each. Between those it forges: it takes a transaction that
would work, puts wrong accounts or somebody else's into it, and expects an account check to
refuse it. One input in four is about `initialize` instead.

In a minute on one core it caught 114 of the 122 bugs that `bugs.py` had before `move_stake`. That
count was not made again with the bugs of `move_stake`. The other eight need what no
transaction can make: sums past 64 bits, a RAM mint without metadata, or a TINY mint that
Token-2022 can't read. `attacks/broken_state.rs` and `direct/` catch those.

## The series F

`F(x)` in `curve.rs`, the integral of `e^(2 t^3)` in steps of 2^-56, measured on 400
points for each range (not proven):

| x up to | steps | widest product | furthest below the exact value |
| --- | --- | --- | --- |
| 1.0 | 25 | 115 bits | 16.4 steps of 2^-56 |
| 1.5 | 43 | 122 bits | 254.6 steps of 2^-56 |

`F(1.5)` is 72.7. The price then multiplies by `10^6 * end`, which fits `u128` for an end
up to about 64.9 million RAM.

F only rounds down, so it is monotonic but slightly below the true integral. By hand, not
machine-checked: every operation in it is monotonic in `x`, so F is too. With `U(s)` and
`V(s)` the values at `up(s)` and `down(s)`, `U >= V`, a mint pays at least
`U(s + r) - V(s)` and a burn at most `V(s) - U(s - r)`. So a pool with at least `U(s)`
still has it after either.

## Certora's prover

Certora's prover is open source, and `server/install.sh` builds release 8.22.0 with its
solvers in a directory of its own. `server/run.sh <memory> <time> <command>` runs a
job at the lowest priority, with a hard memory limit, on at most 32 cores and 48 GB for all
jobs together. `prove.sh` gives the prover no network, so nothing can be uploaded.

`certora/generate.py` makes a copy of the program's source for the prover. The program
itself has no hooks. In the copy, the curve is a model with only the properties above, an
error ends the run, and the rules are added. `certora/spl` replaces the calls to the
token program with models that move exact amounts.
