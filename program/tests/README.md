# The tests

They run the built program, `target/deploy/staking.so`, on a chain inside the test process
([litesvm](https://github.com/LiteSVM/litesvm)). Build it first, and again after every change
to the program. From the root of the repository:

```sh
anchor build --ignore-keys
cargo test                                   # everything, with the curve's own tests
cargo test --test staking nft::              # one folder
cargo test --test staking a_listed_lock      # one test, by part of its name
cargo test --test staking compute -- --nocapture   # shows what the calls cost
```

| Path in `staking/` | What it covers |
| --- | --- |
| `admin/initialize.rs` | Who can initialize, with what, and the RAM mint that comes out |
| `admin/tiny_mint.rs` | Which mints are refused as TINY |
| `admin/settings.rs` | Cooldown, pause, and handing over the authority |
| `admin/target.rs`, `admin/target_limits.rs` | How often and how far the target moves, and its floor and cap |
| `admin/ram_uri.rs` | Changing the link of the RAM mint, and nothing else of it |
| `locks/round_trips.rs` | Minting and burning again, and getting back exactly what was paid |
| `locks/prices.rs` | Every price in `curve_vectors.json`, and the end of the curve |
| `locks/amounts.rs` | Refused amounts, and what `min_tiny` is for |
| `locks/waiting.rs` | The wait after a burn |
| `locks/closing.rs` | An id that is in use, and doing it all in one transaction |
| `locks/ids.rs` | The time in an id, and that no id opens a second lock |
| `locks/mishaps.rs` | Destroyed RAM, donations, and accounts that refuse tokens |
| `locks/compute.rs` | That the dearest mint fits the default compute budget |
| `nft/minting.rs` | What a lock's NFT is, and that nobody can change it |
| `nft/selling.rs` | The NFT changes hands: what the seller loses and the buyer gets |
| `nft/listing.rs` | An NFT that a marketplace may move |
| `nft/fakes.rs` | Another lock's NFT, copies, empty accounts, forged accounts |
| `nft/closing.rs` | The last `unlock`, rent, old accounts, and a destroyed NFT |
| `nft/collection.rs` | The collection: what it is, its limit, and that nobody can change it |
| `nft/joining.rs` | Who gets into the collection, and that it stops no exit |
| `nft/blocking.rs` | Trying to stop somebody's mint |
| `nft/exits.rs` | What can delay the last `unlock`, and how the holder gets out |
| `stake/waiting.rs` | Staking, unstaking, and the wait |
| `stake/amounts.rs` | The smallest stake, and refused amounts |
| `stake/closing.rs` | Closing an empty position, and reopening it |
| `security_txt.rs` | The contact in the built file, for whoever finds a problem |
| `attacks/lock_accounts.rs`, `attacks/stake_accounts.rs` | Every instruction with one wrong account at a time |
| `attacks/signers.rs` | Acting for someone else |
| `attacks/ram_mint.rs` | Going straight to the RAM mint |
| `invariants/` | Thousands of random steps, checked against a model after each one |
| `harness/` | The chain, and one method per instruction. Start in its `mod.rs` |

The curve has its own tests, which need no build, in `src/curve/tests.rs`.
