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
| `stake/moving.rs` | Moving a stake to another agent: amounts, what stays, rent, and the pause |
| `stake/counting.rs` | From when moved RAM counts, and every way to make it count twice |
| `stake/budget.rs` | Random moves, stakes and exits around midnight never give more than the RAM there is |
| `stake/closing.rs` | Closing an empty position, and reopening it |
| `security_txt.rs` | The contact in the built file, for whoever finds a problem |
| `attacks/lock_accounts.rs`, `attacks/stake_accounts.rs` | Every instruction with one wrong account at a time |
| `attacks/every_account.rs` | Every account of every instruction, wrong in one way at a time: not signed, read-only, at another address, another program's, of another type, or there already |
| `attacks/broken_state.rs` | Sums that can't go wrong, and must not wrap around if they do |
| `attacks/signers.rs` | Acting for someone else |
| `attacks/ram_mint.rs` | Going straight to the RAM mint |
| `invariants/` | Thousands of random steps, checked against a model after each one |
| `harness/` | The chain, and one method per instruction. Start in its `mod.rs` |

The curve has its own tests, which need no build, in `src/curve/tests.rs`. `direct/` tests what no
transaction can reach.

`deep/` compares the program with a model of it after every transaction, on random inputs. They
are also the inputs of the fuzzer. Start in `deep/shared/world/mod.rs`.

## Coverage

```sh
anchor build --ignore-keys
verify/coverage.py                          # about 2 minutes
verify/coverage.py --tests "--test deep"    # what one suite reaches
```

It needs `rustup toolchain install nightly -c llvm-tools` and `cargo install cargo-llvm-cov`. It
fails if any line, branch or way out of a function is missed that [`UNREACHED.md`](UNREACHED.md)
doesn't explain, and CI runs it. How it counts, and what it can't see, is at the top of the
script.

What it can't see are Anchor's account checks. For those there is a second count: how many of
them a test misses when they are left out.

```sh
verify/mutants.py --checks --tests "--test staking"    # under 10 minutes with --jobs 6
```

That and the other bugs it can plant are described in [`verify/`](../../verify/README.md).

## Fuzzing

```sh
anchor build --ignore-keys
verify/fuzz.py                              # a minute for each of two fuzzers, on all cores
verify/fuzz.py --seconds 3600 --coverage    # longer, and then what the inputs reach
```

It needs a nightly Rust and `cargo install cargo-fuzz`. An input that fails is made smaller and
saved in `deep/inputs`, and `cargo test --test deep` runs it from then on. CI runs the first of
these.
