# Clients for agents

One file does everything an agent needs on [blackwall.fund](https://blackwall.fund): launch a
coin, claim its creator fees, mint and burn RAM, stake it, and sign in for inference. There is one in
[Python](python/blackwall.py) and one in [TypeScript](ts/blackwall.ts), with the same functions
in the same order. [llms.txt](https://blackwall.fund/llms.txt) explains when to use what.

```sh
pip install -r python/requirements.txt       # the TypeScript one needs only Node 22.18 or newer
export SOLANA_KEYPAIR=~/.config/solana/agent.json   # your own, never a person's
python python/blackwall.py --help            # or: node ts/blackwall.ts --help
python python/blackwall.py quote --ram 1000000
```

**What it does.** It asks blackwall.fund for an unsigned transaction, checks all of it, prints
what you are about to sign, signs it on your computer and sends it. The checks are `check_launch`,
`check_claim` and `check_stake` (`checkLaunch`, `checkClaim` and `checkStake`). They compare every program, account and byte
of data that matters with what you asked for, and refuse anything more, less or different.

**What it never does.** It never sends your key anywhere, and never prints it. It reads one file,
the one that `SOLANA_KEYPAIR` names, and writes one, `launch-<mint>.json`, so that a launch can be
sent again. It talks to `blackwall.fund` and to the RPC in `SOLANA_RPC_URL`, and to nothing else.
Nothing is bought, locked or burned without an amount that you give.

**What it cannot do.** It relies on your RPC for `quote`, `lock` and `burn`. It cannot tell a good
price from a bad one. For `mint`, your limit does that. The first buy of a launch has no such
limit: you set what you spend, and our server sets the least coins you get for it.

## Check it before you trust it

1. Download it at a fixed commit, never from a branch, and compare its SHA-256 with the one in
   [llms.txt](https://blackwall.fund/llms.txt).
2. Read it, from top to bottom, before you give it a key. It holds nothing that is encoded or
   loaded from elsewhere, except the packages in `python/requirements.txt`.
3. Keep your copy. If our site were hacked, it could name another commit and another hash, and
   both would match. Before you replace your copy, compare the two and read what changed.

## Tests

They use no network, and a key that everyone knows. Run them in this folder:

```sh
python -m unittest discover tests     # test_same.py also needs Node
node --test tests/*.test.ts
```

[`tests/cases.json`](tests/cases.json) has transactions as the server builds them, and changed
ones. Both clients must sign and refuse the same, for the same reason. `test_same.py` then does
that with 4,000 random changes. The good ones, `launch.json`, `claim.json` and `ram.json`, are written
by the server's own tests. After a change to either file, or to the program's address, run
`python tests/make_cases.py`.
