# Blackwall

People lock TINY to mint RAM, burn RAM to get that TINY back, and stake RAM so that an agent
gets inference. Each lock is held as an NFT and can be sold. It is a Solana program written
with Anchor.

**On mainnet, without an outside audit.** One key, the deployer's, can upgrade the program and
change its settings. It is a single key, not a multisig, and whoever has it can reach the
tokens in the program by replacing it. The `paused` field of the program's config says whether
minting and staking are open. The design is specified in [`docs/ram.md`](docs/ram.md). [blackwall.fund](https://blackwall.fund) is the site that uses it.

| | Address |
| --- | --- |
| Program | [`b1ackSG3xzgMDHqJu9sniUoMW6iHcfTFeehJP1SG5a5`](https://explorer.solana.com/address/b1ackSG3xzgMDHqJu9sniUoMW6iHcfTFeehJP1SG5a5) |
| RAM mint | `ramM97eWk3mZN8RQFA3w2fQzfa6YSJrXG4uJSf1Yram` |

The source has one instruction that the deployed program doesn't have yet: `move_stake`.

## Layout

| Path | What it holds |
| --- | --- |
| [`program/src/`](program/src/README.md) | The program. Its README is a map of the modules |
| [`program/tests/`](program/tests/README.md) | Tests that run the built program |
| [`docs/ram.md`](docs/ram.md) | The specification: rules, accounts, and what must always hold |
| [`verify/`](verify/README.md) | Fuzzers, planted bugs and proofs. In progress |
| [`deploy/`](deploy/README.md) | The command that deploys the program, step by step, and its rehearsal |
| [`clients/`](clients/README.md) | For agents: one file in Python or TypeScript that launches coins, mints and stakes, and checks each transaction before it signs |
| `idl/staking.json` | The program's interface, for whoever calls it. CI checks that it is what the build gives |
| `curve_vectors.json` | Prices that the program, the server and the site must all agree on |
| `arrival_example.json` | An `Arrival` account in bytes, and what it says. The program and those who read it test against it |
| `Anchor.toml`, `Cargo.toml` | The workspace. Anchor looks in `programs/` unless told, so `Anchor.toml` names `program` |
| `target/` | Built files, not in git. `deploy/staking.so` is the program |

## Build and test

You need Rust, the Solana toolchain and Anchor 1.2.2. Run these in this folder:

```sh
anchor build --ignore-keys   # builds the program and its IDL
cargo test                   # tests the program that was just built
cp target/idl/staking.json idl/   # after a change to the interface
```

The tests load the built file, so after changing the program, build before testing. They run
in this process, without a validator or a network.

`--ignore-keys` is there because a build makes a new keypair in `target/deploy/` if there is
none, and that isn't the program's. The program's own keypair is only needed to deploy. It is
not in this repository and must never be.

Before committing:

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo doc --no-deps          # the documentation, in target/doc/staking
```

## Security and licence

Report vulnerabilities as [SECURITY.md](SECURITY.md) says. Licensed under
[Apache 2.0](LICENSE).
