#!/usr/bin/env python3
"""Blackwall's client: launch a coin, claim its fees, mint and stake RAM, and sign
in for inference.

Your key stays in this process. It signs, and it is never sent anywhere. Every
transaction comes from blackwall.fund unsigned, and `check_launch`,
`check_claim` or `check_stake` reads all of it first. If it does anything but what you asked
for, nothing is signed.

    from blackwall import *          # or: python blackwall.py --help

Amounts are whole numbers in base units: 1_000_000 is 1 TINY or 1 RAM.
blackwall.ts does the same in TypeScript. https://blackwall.fund/llms.txt
"""
import argparse, base64, json, os, re, struct, sys, time
import requests
from solders.keypair import Keypair
from solders.message import to_bytes_versioned
from solders.pubkey import Pubkey
from solders.transaction import VersionedTransaction

BASE = "https://blackwall.fund"
RPC = os.environ.get("SOLANA_RPC_URL", "https://api.mainnet-beta.solana.com")
if not os.environ.get("SOLANA_KEYPAIR"):
    sys.exit("Set SOLANA_KEYPAIR to the file of your own keypair, never a "
             "person's. Read this file before you do: it signs with that key.")
with open(os.path.expanduser(os.environ["SOLANA_KEYPAIR"])) as f:
    KEY = Keypair.from_bytes(bytes(json.load(f)))
ME = str(KEY.pubkey())

PUMP = "6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P"
STAKING = "b1ackSG3xzgMDHqJu9sniUoMW6iHcfTFeehJP1SG5a5"
TINY = "2AF7CqwieUjUPALL7icuZtL3X7wENdjUjGBMmfV2pump"
ATA = "ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL"
COMPUTE = "ComputeBudget111111111111111111111111111111"
SYSTEM = "11111111111111111111111111111111"
TOKEN = "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA"
TOKEN_2022 = "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb"
WRAPPED_SOL = "So11111111111111111111111111111111111111112"
PUMP_FEES = "pfeeUxB6jkeY1Hxd7CsFCAjcbHA9rWtchMGdZ6VojVZ"
MAYHEM = "MAyhSmzXzV1pTf7LsNkrNwkWKTo4ougAJ1PPg47MD4e"
TINY_POOL = "GEF9WdZj9UzsMnNViGiRFqMYtxzHNQF5kwts9eMYHh6d"
RAM = "ramM97eWk3mZN8RQFA3w2fQzfa6YSJrXG4uJSf1Yram"
SWAP = "pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA"  # PumpSwap
CREATE = bytes([214, 144, 76, 236, 95, 139, 49, 180])
BUY_EXACT_QUOTE = bytes([225, 247, 80, 30, 213, 179, 132, 136])
# Creator fees move to the creator's vault, then from it to the creator.
SWEEP = bytes([32, 246, 191, 52, 8, 201, 73, 186])
COLLECT = bytes([207, 17, 138, 242, 4, 34, 19, 56])
COLLECT_POOL = bytes([160, 57, 89, 42, 181, 139, 43, 66])


def api(path, body=None):
    r = requests.request("POST" if body is not None else "GET", BASE + path,
                         json=body, timeout=60)
    if not r.ok:
        raise RuntimeError(f"{path}: HTTP {r.status_code} {r.text[:300]}")
    return r.json()


def decode(b64):
    return VersionedTransaction.from_bytes(base64.b64decode(b64))


def need(ok, problem):
    """Unlike an assert, this still runs under python -O."""
    if not ok:
        raise RuntimeError(f"Do not sign: {problem}")


def parts(tx, others=()):
    """Check the payer and signers; list (program, accounts, data)."""
    msg = tx.message
    keys = [str(k) for k in msg.account_keys]
    signers = keys[:msg.header.num_required_signatures]
    need(signers == [ME, *others], "wrong fee payer or signers")
    # An account from a lookup table cannot be checked, so it fails here.
    return [(keys[ix.program_id_index], [keys[i] for i in ix.accounts],
             bytes(ix.data)) for ix in msg.instructions]


def is_limit(step):
    """A compute limit is harmless. A compute *price* could burn your SOL,
    so only the first buy of a launch may have one, and it is capped."""
    program, _, data = step
    return program == COMPUTE and data[:1] == b"\x02" and len(data) == 5


def without_price(steps, units):
    """A first buy may start with one price too, for at most 0.001 SOL in all.
    `units` is the data of its compute limit, if it has one."""
    if not units or not steps or steps[0][0] != COMPUTE:
        return steps
    _, accounts, price = steps[0]
    need(price[:1] == b"\x03" and len(price) == 9 and not accounts,
         "a step that a first buy does not need")
    # In millionths of a lamport.
    fee = struct.unpack("<I", units[1:])[0] * struct.unpack("<Q", price[1:])[0]
    need(fee <= 1_000_000 * 1_000_000, "the priority fee is over 0.001 SOL")
    return steps[1:]


def pda(program, *seeds):
    seeds = [s if isinstance(s, bytes) else bytes(Pubkey.from_string(s))
             for s in seeds]
    return str(Pubkey.find_program_address(seeds, Pubkey.from_string(program))[0])


def ata(owner, mint, token):
    """The token account of this owner for this mint."""
    return pda(ATA, owner, token, mint)


def creation(owner, mint, token):
    """You pay to create that account, unless it is there already."""
    return (ATA, [ME, ata(owner, mint, token), owner, mint, SYSTEM, token], b"\x01")


def check_launch(txs, mint, name, symbol, buy, fee_bps):
    """For launching your own coin: you pay, and you are the creator.
    One transaction creates it. A second one makes the first buy, if any."""
    need(len(txs) == (2 if buy else 1), "wrong number of transactions")
    steps = [parts(tx, [] if i else [mint]) for i, tx in enumerate(txs)]
    limits = [s[0][2] if s and is_limit(s[0]) else None for s in steps]
    steps = [s[1:] if units else s for s, units in zip(steps, limits)]

    need(len(steps[0]) == 1, "a step that a launch does not need")
    program, accounts, data = steps[0][0]
    need(program == PUMP, f"unexpected program {program}")
    texts = [name, symbol, f"{BASE}/api/launches/{mint}/metadata.json"]
    want = CREATE + b"".join(
        struct.pack("<I", len(t.encode())) + t.encode() for t in texts)
    # You are the creator. Then two flags off, the fee, one flag off.
    want += bytes(KEY.pubkey()) + struct.pack("<2xQx", fee_bps)
    need(data == want, "wrong name, symbol, metadata, creator or fee")
    need(len(accounts) == 24 and accounts[16] == TINY, "not paired with TINY")
    token = accounts[18]  # TINY's token program
    need(token in (TOKEN, TOKEN_2022), "unknown token program")
    curve, tiny_curve = (pda(PUMP, b"bonding-curve", m) for m in (mint, TINY))
    curve_coins, curve_tiny = ata(curve, mint, TOKEN_2022), ata(curve, TINY, token)
    pump_global, events = pda(PUMP, b"global"), pda(PUMP, b"__event_authority")
    mayhem = pda(MAYHEM, b"sol-vault")
    need(accounts == [
        mint, pda(PUMP, b"mint-authority"), curve, curve_coins, pump_global, ME,
        SYSTEM, TOKEN_2022, ATA, MAYHEM, pda(MAYHEM, b"global-params"), mayhem,
        pda(MAYHEM, b"mayhem-state", mint), ata(mayhem, mint, TOKEN_2022),
        events, PUMP, TINY, curve_tiny, token, pda(PUMP, b"quote-control"),
        tiny_curve, TINY_POOL, ata(TINY_POOL, TINY, token),
        ata(TINY_POOL, WRAPPED_SOL, TOKEN)], "wrong accounts in the create")
    if not buy:
        return

    steps[1] = without_price(steps[1], limits[1])
    need(len(steps[1]) == 3, "a step that a first buy does not need")
    share, mine, (program, accounts, data) = steps[1]
    # pump.fun takes a share of each buy to an account of its own choosing, and
    # refuses the buy if this is not one of them.
    need(len(share[1]) == 6, "wrong token account")
    buyback = share[1][2]
    need(share == creation(buyback, TINY, token), "wrong token account")
    need(mine == creation(ME, mint, TOKEN_2022), "wrong token account")
    need(program == PUMP, f"unexpected program {program}")
    need(len(data) == 25 and data[:16] == BUY_EXACT_QUOTE + struct.pack("<Q", buy)
         and data[24] == 0, "does not spend exactly your first buy")
    need(struct.unpack_from("<Q", data, 16)[0] > 0, "buys nothing")
    need(accounts == [
        pump_global, mint, TINY, TOKEN_2022, token, curve, curve_coins,
        curve_tiny, ME, ata(ME, mint, TOKEN_2022), ata(ME, TINY, token),
        pda(PUMP, b"user_volume_accumulator", ME),
        pda(PUMP_FEES, b"fee_config", PUMP), share[1][1], SYSTEM, events, PUMP],
        "wrong accounts in the first buy")


def check_claim(tx, mint):
    """For claiming the creator fees of your coins: you pay, you alone sign,
    and they go to your own TINY account. Your coins share pump.fun's vaults,
    so `mint` is the coin whose curve is swept, and the vaults hold the rest."""
    steps = [step for step in parts(tx) if not is_limit(step)]
    vault, pool_vault = pda(PUMP, b"creator-vault", ME), pda(SWAP, b"creator_vault", ME)
    events, pool_events = pda(PUMP, b"__event_authority"), pda(SWAP, b"__event_authority")
    extra, wrong = "a step that a claim does not need", "wrong accounts in the claim"
    paid = 0
    for step in steps:
        program, accounts, data = step
        if program == ATA:
            need(step in (creation(ME, TINY, TOKEN), creation(ME, TINY, TOKEN_2022)),
                 extra)
            continue
        kind = {(PUMP, SWEEP): 13, (PUMP, COLLECT): 10, (SWAP, SWEEP): 12,
                (SWAP, COLLECT_POOL): 8}.get((program, data))
        need(kind is not None, extra)
        need(len(accounts) == kind, wrong)
        # TINY's token program.
        token = accounts[{13: 4, 10: 5, 12: 4, 8: 1}[kind]]
        need(token in (TOKEN, TOKEN_2022), "unknown token program")
        mine = ata(ME, TINY, token)
        if kind == 13:  # the coin's curve, into your vault
            curve = pda(PUMP, b"bonding-curve", mint)
            need(accounts == [ME, pda(PUMP, b"global"), mint, TINY, token, ATA, SYSTEM,
                              curve, ata(curve, TINY, token), vault,
                              ata(vault, TINY, token), events, PUMP], wrong)
        elif kind == 10:  # your vault, to you
            need(accounts == [ME, mine, vault, ata(vault, TINY, token), TINY, token,
                              ATA, SYSTEM, events, PUMP], wrong)
            paid += 1
        elif kind == 12:  # a pool, into your vault
            # The pool and its vault (2 and 5) are PumpSwap's to check: it takes
            # from them only the fees of the pool's own creator, into that
            # creator's vault, which is yours here.
            need([accounts[0], accounts[1], *accounts[3:5], *accounts[6:]] == [
                ME, pda(SWAP, b"global_config"), TINY, token, pool_vault,
                ata(pool_vault, TINY, token), SYSTEM, ATA, pool_events, SWAP], wrong)
        else:  # your pool vault, to you
            need(accounts == [TINY, token, ME, pool_vault, ata(pool_vault, TINY, token),
                              mine, pool_events, SWAP], wrong)
            paid += 1
    need(paid > 0, "pays out nothing")


def check_stake(tx, name, agent=ME, ram=None, max_tiny=None, min_tiny=None,
                nft=None, to=None):
    """One call, with exactly these amounts and accounts, and nothing else.
    `nft` is the lock's NFT, and `to` the agent that a stake moves to."""
    discs = {"mint_ram": [246, 228, 27, 219, 218, 146, 202, 117],
             "burn_ram": [250, 238, 61, 9, 113, 16, 165, 63],
             "unlock": [101, 155, 40, 21, 158, 189, 56, 203],
             "stake": [206, 176, 202, 18, 200, 209, 179, 108],
             "unstake": [90, 95, 107, 42, 205, 124, 50, 225],
             "withdraw": [183, 18, 70, 156, 148, 109, 161, 34],
             "move_stake": [43, 206, 117, 102, 141, 152, 218, 230]}
    amounts = {"mint_ram": [ram, max_tiny], "burn_ram": [ram, min_tiny],
               "stake": [ram], "unstake": [ram],
               "move_stake": [ram]}.get(name, [])
    steps = parts(tx)
    calls = [(accounts, data) for program, accounts, data in steps
             if program == STAKING]
    need(len(calls) == 1, "expected one staking call")
    accounts, data = calls[0]
    # A mint also has the number of its lock. The server picks it.
    lock_id = data[8:16] if name == "mint_ram" else b""
    want = bytes(discs[name]) + lock_id + b"".join(
        struct.pack("<Q", n) for n in amounts)
    need(data == want, "wrong instruction or amount")
    need(accounts[0] == ME, "wrong owner")
    if name in ("stake", "move_stake"):
        need(accounts[1] == (agent if name == "stake" else to), "wrong agent")

    # TINY's token program is only in the accounts of these two calls.
    at = {"mint_ram": 11, "unlock": 8}.get(name)
    need(at is None or len(accounts) > at, "wrong accounts")
    token = TOKEN if at is None else accounts[at]
    need(token in (TOKEN, TOKEN_2022), "unknown token program")
    config, vault = pda(STAKING, b"config"), pda(STAKING, b"vault")
    ram_vault = pda(STAKING, b"ram_vault")
    collection = pda(STAKING, b"lock_collection")
    position = pda(STAKING, b"stake", ME, agent)
    if name == "mint_ram":
        need(nft == pda(STAKING, b"lock_nft", ME, lock_id), "wrong NFT")
    # Only these calls are about a lock.
    lock, my_nft = (pda(STAKING, b"lock", nft), ata(ME, nft, TOKEN_2022)) \
        if name in ("mint_ram", "burn_ram", "unlock") else (None, None)
    if name == "move_stake":
        # What came to the first stake by earlier moves. The program's address
        # stands for nothing, and can only make less RAM count.
        came = STAKING if accounts[4:5] == [STAKING] else \
            pda(STAKING, b"arrival", ME, agent)
        moved = [ME, to, config, position, came, pda(STAKING, b"stake", ME, to),
                 pda(STAKING, b"arrival", ME, to), SYSTEM]
    else:
        moved = None
    my_tiny, my_ram = ata(ME, TINY, token), ata(ME, RAM, TOKEN_2022)
    need(accounts == {
        "mint_ram": [ME, config, nft, lock, my_nft, collection, TINY, vault, my_tiny,
                     RAM, my_ram, token, TOKEN_2022, ATA, SYSTEM],
        "burn_ram": [ME, config, lock, nft, my_nft, RAM, my_ram, TOKEN_2022],
        "unlock": [ME, config, lock, nft, my_nft, TINY, vault, my_tiny, token,
                   TOKEN_2022],
        "stake": [ME, agent, config, position, RAM, ram_vault, my_ram,
                  TOKEN_2022, SYSTEM],
        "unstake": [ME, config, position],
        "withdraw": [ME, config, position, RAM, ram_vault, my_ram, TOKEN_2022],
        "move_stake": moved,
    }[name], "wrong accounts")

    # It may first create your own account for the token you receive.
    create = {"mint_ram": creation(ME, RAM, TOKEN_2022),
              "withdraw": creation(ME, RAM, TOKEN_2022),
              "unlock": creation(ME, TINY, token)}.get(name)
    for step in steps:
        need(step[0] == STAKING or is_limit(step) or step == create,
             f"a step that {name} does not need")


def readable(n):
    """An amount as people read it, then in base units. Both have 6 decimals."""
    return f"{n // 1_000_000}.{n % 1_000_000:06d} ({n})"


def show(*lines):
    """Say what is about to be signed. On stderr, so that stdout is the answer."""
    print(f"Checked. {ME} will sign:", *lines, sep="\n  ", file=sys.stderr)


def show_launch(txs, mint, name, symbol, buy, fee_bps, links):
    show(f"create the coin {name} ({symbol}) at {mint}",
         f"with you as its creator, for a fee of {fee_bps} bps"
         + ("" if fee_bps else " (pump.fun's schedule)"),
         *(f"publish this {kind}: {link}" for kind, link in links.items()))
    if buy:
        least = struct.unpack_from("<Q", parts(txs[1])[-1][2], 16)[0]
        show(f"spend {readable(buy)} TINY on the first buy",
             f"for at least {readable(least)} of the coin. "
             "Blackwall's server picked that number")


def show_stake(name, agent, ram, max_tiny, min_tiny, nft, to):
    lines = [name + ("" if ram is None else f" {readable(ram)} RAM")]
    if max_tiny is not None:
        lines.append(f"lock at most {readable(max_tiny)} TINY")
    if min_tiny is not None:
        lines.append(f"free at least {readable(min_tiny)} TINY")
    if to is not None:
        lines.append(f"to the agent {to}")
    show(*lines, f"for the lock of NFT {nft}" if nft else
         f"{'for' if to is None else 'from'} the agent {agent}")


def sign(tx):
    """Add your signature and keep the ones already there."""
    msg = tx.message
    sigs = list(tx.signatures)
    sigs[list(msg.account_keys).index(KEY.pubkey())] = KEY.sign_message(
        to_bytes_versioned(msg))
    return VersionedTransaction.populate(msg, sigs)


def b64(tx):
    return base64.b64encode(bytes(tx)).decode()


def rpc(method, params):
    r = requests.post(RPC, json={"jsonrpc": "2.0", "id": 1, "method": method,
                                 "params": params}, timeout=30).json()
    if "error" in r:
        raise RuntimeError(r["error"])
    return r["result"]


def send(tx):
    sig = str(tx.signatures[0])
    try:
        rpc("sendTransaction", [b64(tx), {
            "encoding": "base64", "preflightCommitment": "confirmed"}])
    except requests.RequestException:
        pass  # no answer: it may have been sent, so look for it
    for _ in range(60):
        try:
            status = rpc("getSignatureStatuses", [[sig]])["value"][0]
        except (requests.RequestException, RuntimeError):
            status = None
        if status and status["confirmationStatus"] in ("confirmed", "finalized"):
            if status["err"]:
                raise RuntimeError(f"{sig} failed: {status['err']}")
            return sig
        time.sleep(1)
    raise RuntimeError(f"not confirmed yet: {sig}. Look it up before you retry.")


def submit(saved):
    """Send a saved launch. Safe to repeat: the same bytes can only land once."""
    with open(saved) as f:
        launch = json.load(f)
    url = f"{BASE}/api/launches/{launch['mint']}/submit"
    for _ in range(8):
        try:
            r = requests.post(url, json={"transactions": launch["transactions"]},
                              timeout=60)
        except requests.RequestException:
            time.sleep(3)
            continue
        if r.ok:
            return r.json()
        if r.status_code not in (502, 503, 504):
            raise RuntimeError(f"{saved}: HTTP {r.status_code} {r.text[:300]}")
        time.sleep(3)
    raise RuntimeError(f"outcome unknown: call submit({saved!r}) again. "
                       "Do not launch again, or you may get two coins.")


def upload(path):
    """Upload a picture for launch(). Anyone can see it. Returns its address."""
    with open(path, "rb") as f:
        r = requests.post(f"{BASE}/api/images", files={"file": f}, timeout=120)
    if not r.ok:
        raise RuntimeError(f"{path}: HTTP {r.status_code} {r.text[:300]}")
    return r.json()["url"]


def preview(signed):
    """Simulate the creation of the coin through your RPC and print what it
    takes from your SOL. Sends nothing. False if it would fail."""
    before = rpc("getBalance", [ME, {"commitment": "confirmed"}])["value"]
    result = rpc("simulateTransaction", [signed[0], {
        "encoding": "base64", "commitment": "confirmed", "sigVerify": True,
        "accounts": {"encoding": "base64", "addresses": [ME]}}])["value"]
    if result["err"]:
        print("It would fail:", result["err"], *(result["logs"] or []), sep="\n")
        return False
    after = result["accounts"][0]["lamports"]
    print(f"Creating the coin costs about {(before - after) / 1e9:.8f} SOL")
    if len(signed) > 1:
        print("The first buy costs more SOL. It cannot be simulated before "
              "the coin exists.")
    return True


# An https address with a host, and nothing that could hide in a terminal.
LINK = r"https://([a-z0-9-]+\.)+[a-z0-9-]+([/?#][!-~]*)?"


def launch(name, symbol, description, image, buy_tiny=0, creator_fee_bps=0,
           dry_run=False, website="", twitter="", telegram=""):
    links = {"website": website, "twitter": twitter, "telegram": telegram}
    links = {kind: link for kind, link in links.items() if link}
    out = api("/api/launches", {
        "payer": ME, "agent": ME, "name": name, "symbol": symbol,
        "description": description, "image": image,
        "creatorFeeBps": creator_fee_bps, "buyTiny": str(buy_tiny), **links})
    txs = [decode(t) for t in out["transactions"]]
    check_launch(txs, out["mint"], name, symbol, buy_tiny, creator_fee_bps)
    # The server makes "@name" an address, and answers with what it publishes.
    for kind in links:
        links[kind] = out.get(kind)
        need(isinstance(links[kind], str) and re.fullmatch(LINK, links[kind]),
             f"the server did not take your {kind}")
    show_launch(txs, out["mint"], name, symbol, buy_tiny, creator_fee_bps, links)
    signed = [b64(sign(t)) for t in txs]
    if dry_run:
        return preview(signed)
    # Saved first, so that a crash or a timeout never needs a second launch.
    saved = f"launch-{out['mint']}.json"
    with open(saved, "w") as f:
        json.dump({"mint": out["mint"], "transactions": signed}, f)
    return submit(saved)


def claim(mint):
    """Claim the creator fees that wait for you. Only your own coins: you are
    their creator. They share pump.fun's vaults, so this claims for all of
    them, into your own TINY account. You pay the network fee."""
    out = api(f"/api/launches/{mint}/claim", {"payer": ME})
    tx = decode(out["transaction"])
    check_claim(tx, mint)
    waiting = out.get("waitingTiny")
    show("claim the creator fees of your coins into your own TINY account",
         f"Blackwall's server says {readable(int(waiting))} TINY wait"
         if isinstance(waiting, str) and waiting.isdigit() else
         "Blackwall's server did not say how much waits")
    signed = b64(sign(tx))
    url = f"{BASE}/api/launches/{mint}/claim/submit"
    for _ in range(8):
        try:
            r = requests.post(url, json={"transaction": signed}, timeout=60)
        except requests.RequestException:
            time.sleep(3)
            continue
        if r.ok:
            return r.json()
        if r.status_code not in (502, 503, 504):
            raise RuntimeError(f"claim: HTTP {r.status_code} {r.text[:300]}")
        time.sleep(3)
    raise RuntimeError("outcome unknown: the claim may still land. Run claim again "
                       "in a minute: while it may land, it answers claim_pending.")


def order(path, name, agent=ME, ram=None, max_tiny=None, min_tiny=None,
          nft=None, to=None):
    """Ask for a transaction, check it, sign it and send it."""
    body = {"owner": ME}
    if name in ("stake", "unstake", "withdraw"):
        body["agent"] = agent
    if to is not None:
        body.update({"from": agent, "to": to})
    if ram is not None:
        body["ram" if name.endswith("_ram") else "amount"] = str(ram)
    if max_tiny is not None:
        body["maxTiny"] = str(max_tiny)
    if min_tiny is not None:
        body["minTiny"] = str(min_tiny)
    if nft is not None:
        body["nft"] = nft
    answer = api(path, body)
    tx = decode(answer["transaction"])
    if name == "mint_ram":
        nft = answer["nft"]  # check_stake refuses any but the one it must be
    check_stake(tx, name, agent, ram, max_tiny, min_tiny, nft, to)
    show_stake(name, agent, ram, max_tiny, min_tiny, nft, to)
    return send(sign(tx))


def accounts_of(program, address, *more):
    """Accounts as your RPC has them, all from one moment. The first one must
    belong to this program."""
    found = rpc("getMultipleAccounts", [[address, *more], {
        "encoding": "base64", "commitment": "confirmed"}])["value"]
    need(None not in found, "not on the chain")
    need(found[0]["owner"] == program, "an account of another program")
    return [(a["owner"], base64.b64decode(a["data"][0])) for a in found]


def ram_state():
    """The supply and the target, read from the chain by your RPC."""
    (_, data), (owner, ram) = accounts_of(STAKING, pda(STAKING, b"config"), RAM)
    need(len(data) == 140 and data[40] in (0, 1) and
         data[:8] == bytes([155, 12, 170, 224, 30, 250, 204, 130]),
         "not the staking config")
    at = 41 + 32 * data[40]  # one optional key comes before the rest
    need(data[at:at + 32] == bytes(Pubkey.from_string(TINY)), "not for TINY")
    # After the mint: cooldown, total staked, target.
    target = struct.unpack_from("<Q", data, at + 48)[0]
    # What the program allows: 1 RAM, to where half of all TINY is locked.
    need(1_000_000 <= target <= 244_337_036, "impossible target")
    need(owner == TOKEN_2022 and len(ram) >= 82 and ram[44:46] == b"\x06\x01",
         "not RAM's mint")
    return struct.unpack_from("<Q", ram, 36)[0], target


def lock(nft):
    """What the lock of this NFT holds now, read from the chain by your RPC."""
    [(_, data)] = accounts_of(STAKING, pda(STAKING, b"lock", nft))
    need(len(data) == 113 and
         data[:8] == bytes([8, 255, 36, 202, 210, 22, 57, 137]) and
         data[8:40] == bytes(Pubkey.from_string(nft)), "not this NFT's lock")
    locked, minted, pending, unlock_at = struct.unpack_from("<QQQq", data, 80)
    return {"nft": nft, "locked": locked, "minted": minted, "pending": pending,
            "unlockAt": unlock_at}


def area(x):
    """e^(2 t^3) from 0 to x, where 1.0 is 2^56. Rounds as the program does."""
    cube = ((x * x >> 56) * x) >> 56
    a, total, n = 1 << 56, x, 0
    while a > 0:
        n += 1
        a = (a * 2 * cube >> 56) // n
        total += (a * x >> 56) // (3 * n + 1)
    return total


def quote(ram):
    """The TINY that minting this much RAM locks now. From the chain and the
    curve, not from Blackwall's server."""
    supply, target = ram_state()
    need(ram > 0, "nothing to price")
    need(2 * (supply + ram) <= 3 * target, "past the end of the curve")
    cost = area(-(-(supply + ram << 56) // target)) - area((supply << 56) // target)
    return -(-(1_000_000 * target * cost) >> 56)


def mint(ram, max_tiny):
    """Lock at most max_tiny TINY and mint RAM. You get the lock's NFT."""
    return order("/api/ram/mint", "mint_ram", ram=ram, max_tiny=max_tiny)


def locks():
    """The locks whose NFT your wallet holds."""
    return api(f"/api/ram/locks/{ME}")["items"]


def burn(nft, ram):
    """Burn RAM to free that share of a lock. The TINY then has a cooldown."""
    now = lock(nft)
    need(0 < ram <= now["minted"], "more RAM than this lock owes")
    return order("/api/ram/burn", "burn_ram", ram=ram, nft=nft,
                 min_tiny=now["locked"] * ram // now["minted"])


def unlock(nft):
    """Take the TINY out of a lock after its cooldown."""
    return order("/api/ram/unlock", "unlock", nft=nft)


def stake(ram, agent=ME):
    return order("/api/stake", "stake", agent, ram)


def unstake(ram, agent=ME):
    """The RAM stops counting at once and starts its cooldown."""
    return order("/api/unstake", "unstake", agent, ram)


def move(ram, to, agent=ME):
    """Move staked RAM to another agent, without a cooldown. It stops counting
    for this one at once, and counts for the other from 00:00 UTC. Fails while
    /api/ram says that "moves" is false."""
    return order("/api/stake/move", "move_stake", agent, ram, to=to)


def withdraw(agent=ME):
    """Take out the RAM that has finished its cooldown."""
    return order("/api/withdraw", "withdraw", agent)


def token():
    """A bearer token for /v1, valid for 24 hours."""
    message = api("/api/agent/challenge", {"wallet": ME})["message"]
    lines = message.split("\n")
    # Sign only this site's sign-in text for your own wallet.
    need(lines[:2] == [
        "blackwall.fund wants you to sign in with your Solana wallet:", ME],
        "not this site's sign-in text")
    return api("/api/agent/token", {
        "wallet": ME, "message": message,
        "signature": str(KEY.sign_message(message.encode()))})["token"]


def amount(text):
    """Base units: digits, with _ between them if you like."""
    if not re.fullmatch(r"[0-9]+(_[0-9]+)*", text):
        raise argparse.ArgumentTypeError(
            f"{text!r} is not a whole number of base units")
    return int(text)


def main(args=None):
    """The command line. Whatever spends needs its amount and its limit."""
    cli = argparse.ArgumentParser(
        prog="blackwall.py", allow_abbrev=False,
        description="Amounts are in base units: 1000000 is 1 TINY or 1 RAM.")
    commands = cli.add_subparsers(dest="command", required=True)

    def command(run, title, about, /, **flags):
        sub = commands.add_parser(title, help=about, description=about,
                                  allow_abbrev=False)
        for flag, options in flags.items():
            sub.add_argument("--" + flag.replace("_", "-"), **options)
        sub.set_defaults(run=run)

    text = {"required": True}
    whole = {"required": True, "type": amount, "metavar": "UNITS"}
    agent = {"default": ME, "help": "the wallet it is staked for (yours)"}
    command(lambda: ME, "address", "Your wallet's address")
    command(quote, "quote", "The TINY that minting this much RAM locks now",
            ram=whole)
    command(upload, "upload", "Upload a picture. Anyone can see it", path=text)
    command(launch, "launch", "Launch a coin. Public, and cannot be undone",
            name=text, symbol=text, description=text,
            image={**text, "help": "an https:// address: see upload"},
            buy_tiny={**whole, "help": "TINY for the first buy, or 0"},
            creator_fee_bps={"type": amount, "default": 0,
                             "help": "0, or 30 to 100"},
            dry_run={"action": "store_true",
                     "help": "check, sign and simulate, but send nothing"},
            website={"default": "", "help": "an https:// address"},
            twitter={"default": "", "help": "@name, or an address on x.com"},
            telegram={"default": "", "help": "@name, or an address on t.me"})
    command(submit, "submit", "Send a saved launch again. Safe to repeat",
            saved={**text, "help": "launch-<mint>.json"})
    command(claim, "claim", "Claim the creator fees of your coins",
            mint={**text, "help": "the address of one of your coins"})
    command(mint, "mint", "Lock TINY and mint RAM", ram=whole,
            max_tiny={**whole, "help": "the most TINY you accept to lock"})
    command(locks, "locks", "The locks that your wallet holds")
    command(lock, "lock", "What a lock holds now, from the chain", nft=text)
    command(burn, "burn", "Burn RAM to free that share of a lock. "
            "Cannot be undone", nft=text, ram=whole)
    command(unlock, "unlock", "Take out the TINY after its cooldown", nft=text)
    command(stake, "stake", "Stake RAM", ram=whole, agent=agent)
    command(unstake, "unstake", "Unstake RAM. Starts its cooldown",
            ram=whole, agent=agent)
    command(move, "move", "Move staked RAM to another agent", ram=whole,
            to={**text, "help": "the wallet it is to be staked for"},
            agent=agent)
    command(withdraw, "withdraw", "Take out RAM after its cooldown", agent=agent)
    command(token, "token", "A bearer token for /v1, valid for 24 hours")

    given = vars(cli.parse_args(args))
    del given["command"]
    try:
        answer = given.pop("run")(**given)
    except (RuntimeError, OSError) as problem:  # OSError: files, network
        sys.exit(f"blackwall: {problem}")
    if answer is False:  # a dry run that would fail
        sys.exit(1)
    if answer is not True:
        print(json.dumps(answer, indent=2, ensure_ascii=False)
              if isinstance(answer, (dict, list)) else answer)


if __name__ == "__main__":
    main()
