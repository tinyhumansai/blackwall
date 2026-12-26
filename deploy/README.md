# Deploying the program

One command puts the program on chain, step by step. Each step can be stopped and repeated: it
looks at the chain first and does only what is missing. Without `-send` a step simulates and
sends nothing. With it, you type the program's address before the first transaction.

It never shows the RPC address, which holds a key. After a 401 or 403 from the RPC server it
sends nothing more; after a 429 it waits.

## What you need

- Go, Rust, Docker, and solana-verify 0.6.2:
  `CARGO_HTTP_MULTIPLEXING=false cargo install solana-verify --version 0.6.2 --locked`
- Files that only you can read (`chmod 600`): the RPC address, the deployer's keypair, and the
  keypair of the program's address. None of them belongs in a repository.
- A checkout of the application, and the folder its site is served from after its build, with
  `ram.json`, `locks.json` and their pictures.

## A launch

Run these here, in this order. `D` holds the flags that every step takes, and `S` those about the
site:

```sh
D="-rpc-file rpc.txt -key deployer.json"
S="-app ../../app -files ../../app/web/dist -lock none"

# 1. New addresses: write them everywhere, build the interface again, commit, push.
go run . ids -app ../../app -program <address> -seed <RAM seed>
(cd .. && anchor build --ignore-keys && cp target/idl/staking.json idl/)

# 2. Nothing below this line changes a file in git.
go run . build
go run . preflight  $D $S -program-key program.json
go run . deploy     $D $S -program-key program.json -send
go run . initialize $D $S -send
go run . publish    $D -send
go run . open       $D $S -send
go run . summary    $D
```

Leave `-send` out first, and read what a step would do.

| Step | What it does |
| --- | --- |
| `ids` | Compares the addresses in every file of both repositories, or writes new ones |
| `build` | Builds the pushed commit twice from clean copies in Solana's official image, compares the two files, checks that they are SBPF v3, and runs the program's tests against that file |
| `preflight` | Checks the cluster, commit, addresses, keys, site and balance, all at once |
| `deploy` | Does the same checks, uploads, makes the program, and compares its bytes with the file |
| `initialize` | Checks the site, then makes RAM, the collection and the vaults, and pauses, in one transaction. Reads everything back |
| `publish` | Publishes `idl/staking.json`, writes the record of the build on chain, and has verify.osec.io build it |
| `open` | Compares the bytes, the settings, the mints and the vaults, checks that the site's pages and server use these addresses, and ends the pause |
| `summary` | Shows the addresses, transactions, costs and links |
| `retire` | Reports what an old deployment holds |

**What it costs,** measured in the rehearsal, whose rent is 6,960 lamports a byte. `preflight` asks
the real cluster for its rent, and refuses if the wallet has too little for all of it.

| Step | SOL |
| --- | --- |
| `deploy` | 3.863, nearly all of it rent for the 554 KB program. An upload that stops has paid 3.86 of it already, and the next run uses that |
| `initialize` | 0.014 |
| `publish` | 0.059 |
| `open` | 0.00001 |

**The site comes before the token.** Wallets and trackers read `ram.json`, `locks.json` and the
pictures once, as soon as the token exists, and keep what they got. So `initialize` refuses while
any of them is missing, old, of the wrong type, or closed to other sites. `-lock` names a lock's
NFT that the site knows. With `none`, only its answer for an unknown lock is checked.

**A commit after the build** needs a new build, or `-commit` with the one that was built.

## Verification

Solana Explorer and Solscan show what OtterSec's server found. It reads the record that the upgrade
authority signed on chain, builds that commit of this public repository, and compares the hash.
`publish` does this and waits for the answer. If the server is still building, run it again later.

## An old deployment

```sh
go run . retire $D -retired <old address>
```

This only reports. Closing a program is final: its address can never be used again, and whatever is
in its vaults is destroyed. So the step refuses unless they are empty, or `-lose` repeats exactly
the amounts from the report. `-send` and the typed address are needed as well.

## Tests

```sh
go test ./...
```

They use a made-up chain. The rehearsal does the whole launch on a validator on this computer, with
throwaway addresses, TINY's real mint and mainnet's Token-2022. It stops an upload in the middle and
goes on, tries to mint while paused, then mints, burns and unlocks. A validator can't wait 7 days, so
before the unlock it copies the accounts to a new chain with an earlier time in the lock.

```sh
PUBLIC_PROGRAMS=<folder> go test -tags rehearsal -run TestRehearsal -v -timeout 60m .
```

The folder holds `spl_program_metadata.so` and `otter_verify.so`, built from
[program-metadata](https://github.com/solana-program/program-metadata) and
[otter-verify](https://github.com/otter-sec/otter-verify) with `cargo build-sbf`. Everything it makes
is in `target/rehearsal`. Delete that folder after a change to the program, or it tests the old one.
