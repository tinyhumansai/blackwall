#!/usr/bin/env python3
"""Writes cases.json: transactions as the server builds them, and changed ones.

launch.json, claim.json and ram.json come from the server's own builders. Each case here
says what was asked for, and why the clients must refuse it: "" when they must
sign, "*" when any refusal will do. Both clients are tested against the file.

    python make_cases.py          # write cases.json again
    python make_cases.py --check  # fail if it is out of date
"""
import base64, json, struct, sys
from pathlib import Path

from solders.instruction import CompiledInstruction
from solders.keypair import Keypair
from solders.message import MessageV0
from solders.pubkey import Pubkey
from solders.transaction import VersionedTransaction

HERE = Path(__file__).parent
ME = str(Keypair.from_seed(bytes([7] * 32)).pubkey())
AGENT, OTHER, NEXT = (str(Pubkey.from_bytes(bytes([n] * 32))) for n in (9, 5, 6))
SYSTEM = "11111111111111111111111111111111"
COMPUTE = "ComputeBudget111111111111111111111111111111"
TOKEN = "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA"
STAKING = json.loads((HERE.parents[1] / "idl/staking.json").read_text())["address"]
MEMO = "MemoSq4gqABAXKb96qnH8TysNcWxMyWCqXgDLGmfcHr"


def change(b64, edit, header=None):
    """The same transaction after `edit` changed its list of [program,
    accounts, data]."""
    tx = VersionedTransaction.from_bytes(base64.b64decode(b64))
    msg = tx.message
    keys = [str(k) for k in msg.account_keys]
    steps = [[keys[ix.program_id_index], [keys[i] for i in ix.accounts],
              bytes(ix.data)] for ix in msg.instructions]
    edit(steps)
    for program, accounts, _ in steps:
        keys += [k for k in dict.fromkeys([program, *accounts]) if k not in keys]
    compiled = [CompiledInstruction(keys.index(p), d, bytes(map(keys.index, a)))
                for p, a, d in steps]
    message = MessageV0(msg.header, [Pubkey.from_string(k) for k in keys],
                        msg.recent_blockhash, compiled, [])
    return base64.b64encode(
        bytes(VersionedTransaction.populate(message, tx.signatures))).decode()


# Edits. `at` is which step.
def put(at, *step):
    return lambda steps: steps.insert(at, list(step))


def drop(at):
    return lambda steps: steps.pop(at)


def account(at, i, address):
    return lambda steps: steps[at][1].__setitem__(i, address)


def swap(at, i, j):
    def edit(steps):
        a = steps[at][1]
        a[i], a[j] = a[j], a[i]
    return edit


def data(at, offset, new):
    def edit(steps):
        old = steps[at][2]
        steps[at][2] = old[:offset] + new + old[offset + len(new):]
    return edit


def program(at, address):
    return lambda steps: steps[at].__setitem__(0, address)


def more(at, *accounts):
    return lambda steps: steps[at][1].extend(accounts)


def u64(n):
    return struct.pack("<Q", n)


PAY = [SYSTEM, [ME, OTHER], struct.pack("<IQ", 2, 1_000_000_000)]
LIMIT = [COMPUTE, [], b"\x02" + struct.pack("<I", 200_000)]
PRICE = [COMPUTE, [], b"\x03" + u64(1)]


def launches():
    good = json.loads((HERE / "launch.json").read_text())
    asked = {k: good[k] for k in ("mint", "name", "symbol", "fee", "buy")}
    create, buy = good["buys"]
    text = 8 + 4 + 3 + 4 + 3 + 4  # where the metadata's address starts
    creator = text + len("https://blackwall.fund/api/launches/"
                         f"{good['mint']}/metadata.json")
    out = []

    def case(title, refuse, transactions, /, **other):
        out.append({"case": title, "refuse": refuse, **asked, **other,
                    "transactions": transactions})

    case("without a first buy", "", good["plain"], buy=0, fee=0)
    case("with a first buy", "", good["buys"])
    case("without its compute limits", "",
         [change(create, drop(0)),
          change(buy, lambda s: (s.pop(0), s.pop(0)))])
    case("a priority fee of just 0.001 SOL", "",
         [create, change(buy, data(1, 1, u64(5_000_000)))])

    # What was asked for is not what came.
    creates = "wrong name, symbol, metadata, creator or fee"
    case("another name", creates, good["buys"], name="Cat")
    case("another symbol", creates, good["buys"], symbol="CAT")
    case("another fee", creates, good["buys"], fee=51)
    case("another first buy", "does not spend exactly your first buy",
         good["buys"], buy=good["buy"] - 1)
    case("a mint that is not the signer", "wrong fee payer or signers",
         good["buys"], mint=OTHER)
    count = "wrong number of transactions"
    case("a first buy that was not asked for", count, good["buys"], buy=0)
    case("a first buy that is missing", count, [create])
    case("a third transaction", count, [create, buy, buy])
    case("nothing", count, [])
    case("the two in the other order", "wrong fee payer or signers", [buy, create])

    # The transaction that creates the coin.
    def first(name, refuse, edit):
        case("create: " + name, refuse, [change(create, edit), buy])

    extra = "a step that a launch does not need"
    first("creator is someone else", creates,
          data(1, creator, bytes(Pubkey.from_string(OTHER))))
    first("metadata elsewhere", creates, data(1, text, b"https://blackwall.fake"))
    first("mayhem on", creates, data(1, creator + 32, b"\1"))
    first("cashback on", creates, data(1, creator + 33, b"\1"))
    first("holder rewards on", creates, data(1, creator + 42, b"\1"))
    first("a byte more", creates, lambda s: data(1, len(s[1][2]), b"\0")(s))
    first("another instruction of pump.fun", creates, data(1, 0, b"\0"))
    first("a payment after it", extra, put(2, *PAY))
    first("a payment before it", extra, put(0, *PAY))
    first("a compute price", extra, put(1, *PRICE))
    first("two compute limits", extra, put(1, *LIMIT))
    first("no steps", extra, lambda s: s.clear())
    first("another program", f"unexpected program {OTHER}", program(1, OTHER))
    first("paired with another token", "not paired with TINY", account(1, 16, OTHER))
    first("an account more", "not paired with TINY", more(1, OTHER))
    first("an unknown token program", "unknown token program", account(1, 18, OTHER))
    first("TINY's program is another", "wrong accounts in the create",
          account(1, 18, TOKEN))
    for i in range(24):
        if i not in (16, 18):
            first(f"account {i} is another", "wrong accounts in the create",
                  account(1, i, OTHER))
    first("two accounts swapped", "wrong accounts in the create", swap(1, 2, 3))

    # The transaction that makes the first buy.
    def second(name, refuse, edit):
        case("buy: " + name, refuse, [create, change(buy, edit)])

    extra = "a step that a first buy does not need"
    second("a payment after it", extra, put(5, *PAY))
    second("a payment before it", extra, put(2, *PAY))
    second("a payment instead of an account", "wrong token account",
           lambda s: s.__setitem__(3, PAY))
    second("a memo", extra, put(5, MEMO, [], b"hello"))
    second("only a price", extra, drop(0))
    second("two prices", extra, put(1, *PRICE))
    second("the price before the limit", extra,
           lambda s: s.insert(0, s.pop(1)))
    second("a price with an account", extra, more(1, OTHER))
    second("another budget step", extra, data(1, 0, b"\1"))
    second("a priority fee over 0.001 SOL", "the priority fee is over 0.001 SOL",
           data(1, 1, u64(5_000_001)))
    second("the largest price", "the priority fee is over 0.001 SOL",
           data(1, 1, b"\xff" * 8))
    second("no steps", extra, lambda s: s.clear())
    second("a buy that is missing", extra, drop(4))
    account_ = "wrong token account"
    second("a share with an account less", account_, lambda s: s[2][1].pop())
    second("a share in another token", account_, account(2, 3, OTHER))
    second("a share to an account that is not derived", account_, account(2, 1, OTHER))
    second("a share by another program", account_, program(2, OTHER))
    second("a share with other data", account_, data(2, 0, b"\0"))
    second("your account is for someone else", account_, account(3, 2, OTHER))
    second("another program", f"unexpected program {OTHER}", program(4, OTHER))
    spends = "does not spend exactly your first buy"
    second("spends more", spends, data(4, 8, u64(good["buy"] + 1)))
    second("spends less", spends, data(4, 8, u64(good["buy"] - 1)))
    second("another instruction", spends, data(4, 0, b"\0"))
    second("may fill in part", spends, data(4, 24, b"\1"))
    second("a byte more", spends, data(4, 25, b"\0"))
    second("buys nothing", "buys nothing", data(4, 16, u64(0)))
    for i in range(17):
        second(f"account {i} is another", "wrong accounts in the first buy",
               account(4, i, OTHER))
    second("two accounts swapped", "wrong accounts in the first buy", swap(4, 6, 7))
    second("an account more", "wrong accounts in the first buy", more(4, OTHER))
    return out


def claims():
    good = json.loads((HERE / "claim.json").read_text())
    mint, tx = good["mint"], good["claim"]
    out = []

    def case(name, refuse, edit=None, **other):
        out.append({"case": f"claim: {name}", "refuse": refuse, "claim": True,
                    "mint": mint, **other,
                    "transaction": change(tx, edit) if edit else tx})

    extra, wrong = "a step that a claim does not need", "wrong accounts in the claim"
    case("as asked", "")
    case("a compute limit before it", "", put(0, *LIMIT))
    case("without your token account, which you have", "", drop(0))
    case("only the curve", "", lambda s: s.__delitem__(slice(3, None)))
    case("only the pool", "", lambda s: s.__delitem__(slice(1, 3)))
    # PumpSwap checks the pool and its vault, and pays only the pool's creator.
    case("another pool", "", account(3, 2, OTHER))
    case("another vault of the pool", "", account(3, 5, OTHER))
    case("for another coin", wrong, mint=OTHER)
    case("a compute price", extra, put(0, *PRICE))
    case("a payment after it", extra, put(5, *PAY))
    case("a payment before it", extra, put(0, *PAY))
    case("a memo", extra, put(5, MEMO, [], b"hello"))
    case("nothing paid out", "pays out nothing",
         lambda s: (s.pop(4), s.pop(2)))
    case("no steps", "pays out nothing", lambda s: s.clear())
    case("a token account for someone else", extra, account(0, 2, OTHER))
    case("its token account: other data", extra, data(0, 0, b"\0"))
    for at, size in ((1, 13), (2, 10), (3, 12), (4, 8)):
        token = {1: 4, 2: 5, 3: 4, 4: 1}[at]
        case(f"step {at}: another program", extra, program(at, OTHER))
        case(f"step {at}: other data", extra, data(at, 0, b"\0"))
        case(f"step {at}: a byte more", extra,
             lambda s, at=at: data(at, len(s[at][2]), b"\0")(s))
        case(f"step {at}: an account more", wrong, more(at, OTHER))
        case(f"step {at}: an account less", wrong,
             lambda s, at=at: s[at][1].pop())
        case(f"step {at}: an unknown token program", "unknown token program",
             account(at, token, OTHER))
        case(f"step {at}: the other token program", wrong,
             account(at, token, TOKEN))
        for i in range(size):
            if i == token or (at == 3 and i in (2, 5)):
                continue
            case(f"step {at}: account {i} is another", wrong,
                 account(at, i, OTHER))
    case("two accounts swapped", wrong, swap(2, 2, 3))

    # Raw changes, which no list of steps can say.
    raw = base64.b64decode(tx)

    def bad(name, refuse, changed):
        out.append({"case": f"claim: {name}", "refuse": refuse, "claim": True,
                    "mint": mint,
                    "transaction": base64.b64encode(bytes(changed)).decode()})

    bad("two signers", "wrong fee payer or signers", raw[:66] + b"\2" + raw[67:])
    bad("someone else pays", "wrong fee payer or signers",
        raw[:70] + bytes([5] * 32) + raw[102:])
    bad("cut short", "*", raw[:-3])
    return out


def stakes():
    good = json.loads((HERE / "ram.json").read_text())
    ram, most, least = 2_500_000, 3_000_000_000_000, 2_500_000_000_000
    asked = {
        "mint_ram": {"ram": ram, "max_tiny": most, "nft": good["nft"]},
        "burn_ram": {"ram": ram, "min_tiny": least, "nft": good["nft"]},
        "unlock": {"nft": good["nft"]},
        "stake": {"ram": ram, "agent": AGENT},
        "unstake": {"ram": ram, "agent": AGENT},
        "withdraw": {"agent": AGENT},
        "move_stake": {"ram": ram, "agent": AGENT, "to": NEXT},
        # The same call, when RAM moved to the first agent before.
        "move_stake_again": {"ram": ram, "agent": AGENT, "to": NEXT},
    }
    out = []
    for title, order in asked.items():
        found = []  # which step is the call, and what it is
        tx = change(good[title], lambda s: found.extend(s))
        call = title.removesuffix("_again")
        at = next(i for i, s in enumerate(found) if s[0] == STAKING)
        accounts, size = found[at][1], len(found[at][2])

        def case(name, refuse, edit=None, **other):
            out.append({"case": f"{title}: {name}", "refuse": refuse, "call": call,
                        **order, **other,
                        "transaction": change(tx, edit) if edit else tx})

        case("as asked", "")
        case("a compute limit before it", "", put(0, *LIMIT))
        extra = f"a step that {call} does not need"
        case("a payment after it", extra, put(at + 1, *PAY))
        case("a payment before it", extra, put(0, *PAY))
        case("a compute price", extra, put(0, *PRICE))
        case("a token account for someone else", extra, put(0,
             "ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL",
             [ME, OTHER, OTHER, AGENT, SYSTEM, TOKEN], b"\x01"))
        case("twice", "expected one staking call", put(0, *found[at]))
        case("another program", "expected one staking call", program(at, OTHER))
        amount = "wrong instruction or amount"
        case("another instruction", amount, data(at, 0, b"\0"))
        case("a byte more", amount, data(at, size, b"\0"))
        for i in range(8, size, 8):
            what = ["ram", "limit"] if call != "mint_ram" else ["id", "ram", "limit"]
            what = what[i // 8 - 1]
            changed = struct.unpack_from("<Q", found[at][2], i)[0] + 1
            case(f"another {what}", "wrong NFT" if what == "id" else amount,
                 data(at, i, u64(changed)))
        for name, value in order.items():
            if name in ("ram", "max_tiny", "min_tiny"):
                case(f"asked for another {name}", amount, **{name: value - 1})
        for i in range(len(accounts)):
            why = ("wrong owner" if i == 0 else
                   "wrong agent" if (call, i) in (("stake", 1), ("move_stake", 1)) else
                   "unknown token program" if (call, i) in (
                       ("mint_ram", 11), ("unlock", 8)) else "wrong accounts")
            case(f"account {i} is another", why, account(at, i, OTHER))
        case("an account more", "wrong accounts", more(at, OTHER))
        case("an account less", "wrong accounts", lambda s: s[at][1].pop(2))
        case("only its first account", 
             "*" if call in ("stake", "move_stake") else "wrong accounts",
             lambda s: s[at][1].__delitem__(slice(1, None)))
        case("no accounts", "*", lambda s: s[at][1].clear())
        if "nft" in order:
            case("asked for another lock", "wrong NFT" if call == "mint_ram"
                 else "wrong accounts", nft=OTHER)
        if "agent" in order:
            case("asked for another agent", "wrong agent" if call == "stake"
                 else "wrong accounts", agent=OTHER)
        if "to" in order:
            case("asked to move elsewhere", "wrong agent", to=OTHER)
            case("the other way around", "wrong agent", agent=NEXT, to=AGENT)
            case("what came to the other agent", "wrong accounts",
                 lambda s: s[at][1].__setitem__(4, s[at][1][6]))
            case("from the stake it goes to", "wrong accounts",
                 lambda s: s[at][1].__setitem__(3, s[at][1][5]))
        if title == "move_stake_again":
            case("without what came before", "", account(at, 4, STAKING))
        if found[0][0].startswith("AToken"):
            for i in range(6):
                case(f"its token account: account {i} is another", extra,
                     account(0, i, OTHER))
            case("its token account: other data", extra, data(0, 0, b"\0"))

    # Raw changes, which no list of steps can say.
    raw = base64.b64decode(change(good["stake"], lambda s: None))
    base = {"call": "stake", **asked["stake"]}

    def bad(name, refuse, changed):
        out.append({"case": name, "refuse": refuse, **base,
                    "transaction": base64.b64encode(bytes(changed)).decode()})

    bad("two signers", "wrong fee payer or signers",
        raw[:66] + b"\2" + raw[67:])
    bad("someone else pays", "wrong fee payer or signers",
        raw[:70] + bytes([5] * 32) + raw[102:])
    bad("cut short", "*", raw[:-3])
    bad("another version", "*", raw[:65] + b"\x81" + raw[66:])
    bad("empty", "*", b"")
    # The last account of the last step now comes from a lookup table.
    tx = VersionedTransaction.from_bytes(raw)
    size = len(bytes(tx.message.instructions[-1].data)) + 2
    bad("an account from a lookup table", "*",
        raw[:-size - 1] + bytes([len(tx.message.account_keys)]) + raw[-size:-1]
        + b"\1" + bytes([6] * 32) + b"\1\0\0")
    return out


def main():
    cases = {"launches": launches(), "claims": claims(), "stakes": stakes()}
    text = json.dumps(cases, indent=1) + "\n"
    file = HERE / "cases.json"
    if "--check" in sys.argv:
        if file.read_text() != text:
            sys.exit("cases.json is out of date: run make_cases.py")
        return
    file.write_text(text)
    print(f"{len(cases['launches'])} launches, {len(cases['stakes'])} stakes")


if __name__ == "__main__":
    main()
