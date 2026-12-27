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
| `upgrade` | Replaces the program that is live. See below |
| `refund` | Closes the buffers of uploads that nobody finishes, and gets their SOL back |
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

## An upgrade

The same key that deployed the program can replace its code. The address, the settings, locks,
positions and vaults stay as they are.

```sh
go run . build
go run . upgrade $D          # says what it costs, and sends nothing
go run . upgrade $D -send
go run . publish $D -send    # replaces the interface and the record, and has it verified
```

**The order matters** for the version that can move stakes. Once someone has moved RAM, a server that
doesn't know about that fails for the agent it went to:

1. The new server runs on every replica, with moves off. `upgrade` asks the site's `/api/ram` ten
   times first, and stops if an answer lacks `moves` or says that they are on.
2. `upgrade`, then `publish`.
3. Turn moves on in the server. From step 2 on, never put back a server older than that of step 1.
   Turning moves off is always safe.

`upgrade` compares the program with the build and does nothing if they are the same. Otherwise it
checks the addresses, the commit, who may upgrade, the server and the balance, and says which hash
replaces which. Then it uploads, upgrades, compares every byte, and waits until the program can be
called. Give `-app` too, and it also checks the addresses in the application.

**It can be stopped at any point.** Until the last transaction the old program runs, and the next run
goes on where this one stopped. To give up instead, `go run . refund $D -send` closes the buffer and
pays its SOL back. It finds the buffer of every build in `target/verified`, and `-buffer` names
another one.

**What it costs.** Nearly all of it comes back. On mainnet, with its rent of December 2026 (2,575
lamports a byte), a build of 586,448 bytes in the place of one of 554,128:

| | SOL |
| --- | --- |
| The wallet must hold at least, or `upgrade` stops | 1.613940331, of which 0.1 is a reserve for `publish` |
| The buffer, until the upgrade | 1.510528475 |
| Comes back with the upgrade | 1.427304475 |
| Stays as rent for 32,320 bytes more code | 0.083224000 |
| Fees of the upload, if every part lands once | about 0.0034 |

A stopped upload that is given up costs only its fees.

**The size of the program's account.** Since SIMD-0433, which is active on mainnet, the upgrade gives
the account the size of the new file and pays for it from the buffer. A chain without it needs the
account extended first, by 10,240 bytes or more (SIMD-0431). Anyone may do that. `upgrade` reads which
rule holds, because SIMD-0685 will remove the instruction. The loader changes a program once in a slot,
and nobody can call the program for the rest of that slot. So people can see a failed transaction for
less than a second, and a second time after an extension.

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
[otter-verify](https://github.com/otter-sec/otter-verify) with `cargo build-sbf`. Better still, take
what runs on mainnet, with `solana program dump`. Everything it makes
is in `target/rehearsal`. Delete that folder after a change to the program, or it tests the old one.

A second rehearsal upgrades the live program. It puts mainnet's exact bytes at their real address, on
a chain with throwaway keys, and makes locks, stakes and RAM that is cooling down. Then it stops the
upgrade at every kind of transaction, gives it up once, and finishes it. All accounts must be the
same afterwards, byte for byte, and everything must still work on them. To unlock and withdraw it
copies the old accounts to a new chain with earlier times, as above.

```sh
LIVE_PROGRAM=<file> NEW_PROGRAM=<file> NEW_COMMIT=<commit> PUBLIC_PROGRAMS=<folder> \
  go test -tags rehearsal -run TestUpgradeRehearsal -v -timeout 30m .
```

`TEST_VALIDATOR` names another `solana-test-validator`. It needs one of 4.4 or later for mainnet's
rule about the account's size. `EXTEND=1` turns that off, and so rehearses the extension.
