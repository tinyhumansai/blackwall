#!/usr/bin/env python3
"""Sees to it that Verus proves the program's own arithmetic, and that it can fail.

    check.py                 compares the proofs' code with ../program/src
    check.py --bugs <verus>  also plants bugs in the proofs' code, which <verus> must refuse

What Verus reads is a copy, because it can't read Anchor's errors or iterators. This takes
the proofs out of the copy and applies the rewrites below to the program. Then both must be
the same text, so any other change to either is noticed.
"""
import pathlib
import re
import subprocess
import sys
import tempfile

HERE = pathlib.Path(__file__).resolve().parent
SRC = HERE.parent / "program/src"

# (file here, file of the program, function, what is written differently: program -> here)
PAIRS = [
    ("curve.rs", "curve.rs", "integral", [
        ("let (mut term, mut sum, mut n) = (ONE, x, 0);",
         "let mut term = ONE; let mut sum = x; let mut n: u128 = 0;"),
    ]),
    ("curve.rs", "curve.rs", "cost", [
        ("(u128::from(supply), u128::from(target))", "(supply as u128, target as u128)"),
        ("u128::from(ram)", "ram as u128"),
        ("require!(2 * to <= 3 * target, StakingError::PastCurve);",
         "if !(2 * to <= 3 * target) { return Err(Refused::PastCurve); }"),
        ("let area = integral((to * ONE).div_ceil(target)) - integral(from * ONE / target);",
         "let b = integral((to * ONE).div_ceil(target)); let a = integral(from * ONE / target);"
         " let area = b - a;"),
        ("let tiny = (BASE * target) .checked_mul(area) .ok_or(StakingError::Overflow)? .div_ceil(ONE);",
         "let product = match (BASE * target).checked_mul(area) { Some(product) => product,"
         " None => { return Err(Refused::Overflow); }, }; let tiny = product.div_ceil(ONE);"),
        ("u64::try_from(tiny).map_err(|_| StakingError::Overflow.into())",
         "if tiny > 0xffff_ffff_ffff_ffff { return Err(Refused::Overflow); } Ok(tiny as u64)"),
    ]),
    ("lock.rs", "state/lock.rs", "free", [
        ("require!(ram <= self.minted, StakingError::MoreThanMinted);",
         "if !(ram <= self.minted) { return Err(Refused::MoreThanMinted); }"),
        ("u128::from(self.locked) * u128::from(ram) / u128::from(self.minted)",
         "self.locked as u128 * ram as u128 / self.minted as u128"),
        # Never cut off: proven, as `tiny` is the whole share.
        ("u64::try_from(share).map_err(|_| StakingError::Overflow)?", "share as u64"),
        ("require!(tiny >= min_tiny, StakingError::FreesLess);",
         "if !(tiny >= min_tiny) { return Err(Refused::FreesLess); }"),
        ("self.pending = self .pending .checked_add(tiny) .ok_or(StakingError::Overflow)?;",
         "self.pending = match self.pending.checked_add(tiny) { Some(pending) => pending,"
         " None => return Err(Refused::Overflow), };"),
    ]),
]
CONSTANTS = [
    ("BASE: u128 = 1_000_000;", "BASE: u128 = 1_000_000;"),
    ("ONE: u128 = 1 << 56;", f"ONE: u128 = {1 << 56:_};"),
]

BUGS = [
    ("curve.rs", "(to * ONE).div_ceil(target)", "(to * ONE / target)"),
    ("curve.rs", "integral(from * ONE / target)", "integral((from * ONE).div_ceil(target))"),
    ("curve.rs", "product.div_ceil(ONE)", "product / ONE"),
    ("curve.rs", "if !(2 * to <= 3 * target)", "if !(to <= 2 * target)"),
    ("curve.rs", "while term > 0", "while term > 1"),
    ("curve.rs", "term = ((term * (2 * cube)) >> 56) / n;", "term = ((term * cube) >> 56) / n;"),
    ("curve.rs", "sum += ((term * x) >> 56) / (3 * n + 1);", "sum += ((term * x) >> 56) / (3 * n);"),
    ("curve.rs", "let mut sum = x;", "let mut sum = 0;"),
    ("lock.rs", "let tiny = share as u64;", "let tiny = (share + 1) as u64;"),
    ("lock.rs", "self.minted -= ram;", ""),
    ("lock.rs", "self.locked -= tiny;", ""),
    ("lock.rs", "if !(ram <= self.minted)", "if false"),
    ("lock.rs", "self.unlock_at = unlock_at;", ""),
]


def block(text, start):
    """From the `{` at or after `start` to its `}`, both included."""
    first = text.index("{", start)
    depth = 0
    for i in range(first, len(text)):
        depth += {"{": 1, "}": -1}.get(text[i], 0)
        if depth == 0:
            return first, i + 1
    raise ValueError


def body(text, name):
    """What the function runs: no comments, no proofs, one space between words."""
    text = re.sub(r"//.*", "", text)
    at = re.search(rf"\bfn {name}\(", text)
    if "verus!" in text:
        # Its contract has braces too. The body's opens a line, at the depth of `fn`.
        indent = re.search(rf"^( *)(pub )?fn {name}\(", text, re.M)[1]
        at = re.compile(rf"^{indent}\{{", re.M).search(text, at.end())
    first, last = block(text, at.start())
    code = text[first:last]
    while found := re.search(r"\bproof \{", code):
        first, last = block(code, found.start())
        code = code[: found.start()] + code[last:]
    code = re.sub(r"\n *(invariant|decreases)\b.*?\n( *)\{", r"\n{", code, flags=re.S)
    code = re.sub(r"\blet ghost .*?;", "", code)
    code = re.sub(r"\bassert\(.*?\);", "", code)
    return " ".join(code.split())


def compare():
    for here, there, name, rewrites in PAIRS:
        program = body((SRC / there).read_text(), name)
        for old, new in rewrites:
            assert program.count(old) == 1, f"{there}: {name} no longer has: {old}"
            program = program.replace(old, new)
        proven = body((HERE / here).read_text(), name)
        assert program == proven, f"{name} differs:\n{program}\n{proven}"
        print(f"same      {name}")
    program, proven = (SRC / "curve.rs").read_text(), (HERE / "curve.rs").read_text()
    for there, here in CONSTANTS:
        assert there in program and here in proven, there
    print("same      constants")


def plant(verus):
    missed = 0
    with tempfile.TemporaryDirectory() as place:
        for name, old, new in BUGS:
            text = (HERE / name).read_text()
            assert text.count(old) == 1, old
            copy = pathlib.Path(place) / name
            copy.write_text(text.replace(old, new))
            said = subprocess.run([verus, copy], capture_output=True, text=True)
            errors = re.search(r"verified, (\d+) errors", said.stdout + said.stderr)
            refused = bool(errors) and int(errors[1]) > 0
            missed += not refused
            verdict = "refused" if refused else "MISSED" if errors else "NO ANSWER"
            print(f"{verdict:9} {name}: {old} -> {new or 'nothing'}")
    return missed


compare()
if "--bugs" in sys.argv:
    sys.exit(plant(sys.argv[-1]))
