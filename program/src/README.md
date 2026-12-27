# The program, file by file

| Path | What it holds |
| --- | --- |
| `lib.rs` | The program id and the list of instructions |
| `instructions/` | One file for each instruction: its accounts and what it does |
| `instructions/admin/` | What the authority can do: cooldown, pause, target, the RAM mint's link, handing over |
| `state/` | The accounts `Config`, `Position`, `Arrival` and `Lock`, and their accounting |
| `curve.rs` | What a mint costs. Its tests are in `curve/tests.rs` |
| `checks/` | Who holds a lock, which ids are new, limits on settings, which mint can be TINY, and the wait |
| `tokens/` | Moving tokens into and out of the vaults, a lock's NFT, the collection those are in, and the metadata of mints |
| `constants.rs` | Account seeds and limits |
| `errors.rs` | What is refused, and when |
| `events.rs` | What is written to the log |
| `security.rs` | Where to report a problem, readable in the built program |

An instruction reads the same way each time. Anchor checks the accounts, as listed in the
struct at the top of the file. The handler checks what was asked, changes the numbers in
`state/`, moves the tokens and writes an event. If any step fails, all of it is undone.

## The life of a RAM

1. **`mint_ram`** moves TINY into the TINY vault, at the price of the curve for the RAM there
   is now. A new `Lock` records how much, and how much RAM it owes. The RAM and the lock's
   NFT go to the minter's wallet.
2. **`stake`** moves the RAM into the RAM vault. The owner's `Position` for an agent holds it
   as `staked`, and the server gives that agent inference for it.
3. **`unstake`** makes it `pending`. It stops counting at once and waits for the cooldown.
   No tokens move.
4. **`withdraw`** returns it to the wallet after the wait. An empty position closes.
5. **`burn_ram`** destroys it, against a lock whose NFT the signer holds. Its share of the
   lock's TINY becomes `pending`, stays in the vault and waits for the cooldown.
6. **`unlock`** pays that TINY to the NFT's holder after the wait. When nothing is left in the
   lock, it burns the NFT and closes everything the mint created.

Between steps 2 and 3, **`move_stake`** can make it count for another agent. The RAM goes from
one `Position` to another, and an `Arrival` says from which day it counts there. No tokens move.

Steps 2 to 4 are optional. RAM and NFTs change hands separately and without this program:
RAM alone can be staked but frees nothing, and an NFT alone needs RAM to open its lock. Only
steps 1 and 2, and moving a stake, stop while the program is paused.

What must always hold is listed in [`docs/ram.md`](../../docs/ram.md#what-must-always-hold).
