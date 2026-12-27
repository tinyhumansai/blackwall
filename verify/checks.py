#!/usr/bin/env python3
"""Every check that the program asks Anchor for, and the program without it.

    checks.py    lists them, and those that can't be planted with the reason

LLVM can't see these, since a macro makes their code. So this reads the accounts of every
instruction, and makes one planted bug for each clause of `#[account(...)]` and for each type
that is a check by itself. `bugs.py` adds them to its own. A new check in the program gets its
bug without anybody thinking of it, and `mutants.py` then asks for a test that notices.

A name is `<accounts>.<account>:<check>`, such as `Unlock.lock:seeds`. Most bugs leave the check
out. Where that can't compile, they ask for something else: an account that is created gets
another address, authority or program. The bumps count with their seeds, and who pays for a new
account and how long it is aren't checks.

That an account belongs to the right program and has the right type is a check too, but of the
type that also reads it, so it can't be left out. `attacks/every_account.rs` breaks both in every
account of every instruction instead.
"""
import pathlib
import re

SRC = pathlib.Path(__file__).resolve().parent.parent / "program/src"
FIELD = re.compile(r"(?P<attribute>#\[account\((?P<clauses>(?:[^()]|\((?:[^()]|\((?:[^()]|\([^()]*\))*\))*\))*)\)\]\s*)?"
                   r"pub (?P<name>\w+): (?P<type>[^\n]+),\n")
COSTS = ("payer", "space", "bump")
OTHER_PROGRAM = {"tiny_token_program": "ram_token_program", "ram_token_program": "tiny_token_program"}
# Helpers take these types. Without the check they have to take any account.
ANY = "&AccountInfo<'info>"
HELPERS = {"Signer": ("&Signer<'info>", ANY), "Program": ("&Program<'info, Token2022>", ANY)}
# Only a `Program` can say where its data is. For any other account, this is where the loader puts it.
DATA_OF = ("program.programdata_address()?", "Some(Pubkey::find_program_address(&[program.key().as_ref()], "
           "&anchor_lang::solana_program::bpf_loader_upgradeable::ID).0)")
# The checks that no planted bug can stand for, and why. None of these is a gap: each says what
# refuses a wrong account in its place.
NOT_PLANTED = {
    "Initialize.vault:token::mint": "there is no other mint yet that the vault could get",
    "Initialize.tiny_mint:mint::token_program": "without it, creating the vault fails: a token program makes no account for a mint of the other",
    **dict.fromkeys(["Initialize.authority:mut", "MintRam.owner:mut", "Stake.owner:mut",
                     "MoveStake.owner:mut"],
                    "Anchor doesn't compile a payer that isn't writable"),
}


def split(clauses):
    """At the commas that aren't inside brackets."""
    parts, depth = [""], 0
    for letter in clauses:
        depth += letter in "([{"
        depth -= letter in ")]}"
        if letter == "," and not depth:
            parts.append("")
        else:
            parts[-1] += letter
    return [part.strip() for part in parts if part.strip()]


def without(clauses, i, payer):
    """The clauses with a mistake in clause `i`."""
    clause, value = clauses[i], clauses[i].partition(" = ")[2]
    rest = clauses[:i] + clauses[i + 1:]
    if not any(c == "init" or c == "init_if_needed" for c in clauses):
        return [c for c in rest if clause.partition(" ")[0] != "seeds" or not c.startswith("bump")]
    key = clause.partition(" ")[0]
    if key.startswith("extensions::"):
        return rest
    wrong = {
        "init": "init_if_needed",
        "seeds": clause.replace("[", '[b"wrong", ', 1),
        "mint::decimals": "mint::decimals = 3",
        "authority": f"{key} = {'config' if value == payer else payer}",
        "token_program": f"{key} = {OTHER_PROGRAM.get(value)}",
        "mint": f"{key} = {'tiny_mint' if value == 'ram_mint' else 'ram_mint'}",
    }
    changed = wrong[key] if key in wrong else wrong[key.rpartition("::")[2]]
    return clauses[:i] + [changed] + clauses[i + 1:]


def all_checks(src=SRC):
    """Each check by its name, with the files that change when it is left out."""
    src, found = pathlib.Path(src), {}
    helpers = {path: path.read_text() for path in sorted((src / "tokens").glob("*.rs"))}
    for path in sorted((src / "instructions").rglob("*.rs")):
        text = path.read_text()
        for struct in re.finditer(r"#\[derive\(Accounts\)\].*?pub struct (\w+)<'info> \{\n(.*?)\n\}\n", text, re.S):
            begin, body = struct.start(2), struct[2] + "\n"
            # Without its comments, but with every letter where it was.
            body = re.sub(r"//[^\n]*", lambda comment: " " * len(comment[0]), body)
            fields = list(FIELD.finditer(body))
            assert len(fields) == len(re.findall(r"^    pub \w+: ", body, re.M)), f"{struct[1]}: a field I can't read"
            payer = fields[0]["name"]

            def add(field, check, start, end, new, others=None):
                name = f"{struct[1]}.{field['name']}:{check}"
                assert name not in found, name
                if name not in NOT_PLANTED:
                    found[name] = {path: text[:begin + start] + new + text[begin + end:], **(others or {})}

            for field in fields:
                clauses = split(field["clauses"] or "")
                for i, clause in enumerate(clauses):
                    key, _, value = clause.partition(" = ")
                    if key in COSTS or key == "init_if_needed":
                        continue
                    changed = ", ".join(without(clauses, i, payer))
                    new = f"#[account({changed})]\n    " if changed else ""
                    check = f"has_one {value}" if key == "has_one" else key
                    add(field, check, *field.span("attribute"), new)

                kind = re.match(r"\w+", field["type"])[0]
                if kind not in ("Signer", "Program", "Interface"):
                    continue
                old, loose = HELPERS.get(kind, ("", ""))
                others = {p: t.replace(old, loose) for p, t in helpers.items() if old and old in t}
                whole = (field.start("attribute") if field["attribute"] else field.start(), field.end("type"))
                before = body[whole[0]:field.start("type")].replace(*DATA_OF)
                add(field, kind, *whole, f"/// CHECK: a planted bug\n    {before}UncheckedAccount<'info>", others)
    return found


if __name__ == "__main__":
    print("\n".join(all_checks()))
    for name, why in NOT_PLANTED.items():
        print(f"{name}: not planted, {why}")
