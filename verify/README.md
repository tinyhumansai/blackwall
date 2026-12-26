# Deep tests and proofs for the staking program

In progress, and this page is behind the code: parts of it still describe an earlier design
with one pool. Until it is rewritten, take nothing here as proven.

`program` is a link to the program's directory. The fuzzers, `mutants.py` and
`certora/build.sh` all find it there, so if it moves, change the link.

| Part | Run it | State |
| --- | --- | --- |
| Replay, in the normal tests | `cargo test --test deep`, after `anchor build --ignore-keys` | Passes in about 5 s. The model in `world.rs` is of the pool |
| Fuzzers | see below | Work. Only short runs, and no planted bug tried on them yet |
| Planted bugs | `verify/mutants.py [--jobs N] [--tests "--test staking"] [<bug>...]` | Works. The patterns in `bugs.py` are for the pool's code |
| Mainnet state | `verify/mainnet/refresh.sh` | Only the TINY mint is saved. No test uses it yet |
| Certora | `verify/certora/build.sh`, then `prove.sh <file.so> <rule>...` | An earlier version of the one rule built, and the prover stopped on it with an error. The version here, with the changes meant to fix that, has not been compiled. No rule has been proven |

## Fuzzing

From `verify/`. The flag lets the program's `cdylib` link on a Mac:

```sh
RUSTFLAGS="-Clink-arg=-Wl,-undefined,dynamic_lookup" cargo +nightly fuzz build --fuzz-dir fuzz -s none
mkdir -p fuzz/corpus/curve
fuzz/target/aarch64-apple-darwin/release/curve fuzz/corpus/curve -max_len=32 -max_total_time=60
```

`curve` compares prices with the exact integral, computed with 200 bits after the point
in `tests/deep/shared/oracle.rs`. `sequences` sends transactions to the built program and
to a model, and compares them after each.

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

## The prover, on our own server

Certora's prover is open source, and `server/install.sh` builds release 8.22.0 with its
solvers under `~/work/blackwall-verify`. `server/run.sh <memory> <time> <command>` runs a
job at the lowest priority, with a hard memory limit, on at most 32 cores and 48 GB for all
jobs together. `prove.sh` gives the prover no network, so nothing can be uploaded.

`certora/generate.py` makes a copy of the program's source for the prover. The program
itself has no hooks. In the copy, the curve is a model with only the properties above, an
error ends the run, and the rules are added. `certora/spl` replaces the calls to the
token program with models that move exact amounts.
