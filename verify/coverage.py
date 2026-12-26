#!/usr/bin/env python3
"""Runs the tests on the program's own code and says which lines and branches they reach.

    coverage.py [--tests ARGS] [--inputs FOLDER] [--html]

Fails if anything is missed that program/tests/UNREACHED.md doesn't explain, or if that file
explains something that is reached. ARGS go to `cargo test`, to see what one suite reaches,
for example --tests "--test deep". --inputs only runs what a fuzzer kept in this folder. With
either of them it lists what is missed, and nothing fails. --html also writes a page.

Needs `target/deploy/staking.so` (`anchor build --ignore-keys`), cargo-llvm-cov and a nightly
Rust with llvm-tools. RUST_NIGHTLY names another one than `nightly`.

How it counts:

- A line, a branch, and an "exit": a `?` or another part of a line that can be skipped. LLVM
  calls those regions.
- The program runs as native code, unoptimized, so nothing is inlined or removed. `native.py`
  says what stands in for the chain. The same tests also run the built program in CI.
- Anchor makes the checks in `#[account(...)]` with a macro, and a `require!` is one too. LLVM
  sees no branches inside macros. `checks.py` lists those of the accounts, and `mutants.py`
  proves that a test notices when one is missing.
"""
import argparse
import collections
import json
import os
import pathlib
import re
import shlex
import subprocess

import native

COV = ["cargo", "+" + os.environ.get("RUST_NIGHTLY", "nightly"), "llvm-cov"]
OTHERS = r"(tests|verify|registry|anchor-lang|rustc|library)/|curve/tests\.rs"
UNREACHED = native.ROOT / "program/tests/UNREACHED.md"
# So that `tests/direct` counts for the file it includes.
FLAGS = {**os.environ, "RUSTFLAGS": "--remap-path-prefix=program/tests/direct/../../src=program/src"}
ITEM = re.compile(r"^- `(\S+)` `(\w+)`: `` (.+) ``(?: ×(\d+))?$", re.M)


def report(copy):
    out = subprocess.run([*COV, "report", "--branch", "--json", "--ignore-filename-regex", OTHERS],
                         cwd=copy, check=True, capture_output=True, text=True).stdout
    return json.loads(out)["data"][0]


def reached(data):
    """How often each exit and each side of each branch ran, by file and place. The same line can
    be compiled into several test programs, so this adds up what each of them reached."""
    exits, sides = collections.Counter(), collections.Counter()
    for function in data["functions"]:
        for *place, count, file, _, kind in function["regions"]:
            if kind == 0:
                exits[(function["filenames"][file], *place)] += count
        for *place, yes, no, file, _, _ in function["branches"]:
            sides[(function["filenames"][file], *place, "never true")] += yes
            sides[(function["filenames"][file], *place, "never false")] += no
    ours = lambda counts: {place: n for place, n in counts.items() if not re.search(OTHERS, place[0])}
    return ours(exits), ours(sides)


def lines(segments):
    """How often each line with code ran, as LLVM counts it: the most that a part that starts there
    did, or the one that goes on from the line above."""
    starts = collections.defaultdict(list)
    for line, _, count, counted, entry, gap in segments:
        starts[line].append((count, counted, entry and not gap))
    counts, above = {}, (0, False)
    for line in range(min(starts), max(starts) + 1):
        here = starts.get(line, [])
        entries = [count for count, counted, entry in here if counted and entry]
        skipped = here and here[0][2] and not here[0][1]
        if not skipped and (above[1] or entries):
            counts[line] = max([above[0], *entries])
        if here:
            above = here[-1][:2]
    return counts


def missed(counts):
    """What no test reaches, as (file, function, line) with where on it."""
    items = collections.defaultdict(list)
    for file, line, column, *rest in sorted(place for place, count in counts.items() if not count):
        text = pathlib.Path(file).read_text().split("\n")
        name = next(found[1] for at in range(line - 1, -1, -1)
                    if (found := re.match(r"\s*(?:pub(?:\(\w+\))? )?fn (\w+)", text[at])))
        shown = text[line - 1].strip() + (f" is {rest[-1]}" if len(rest) == 3 else "")
        items[(file.split("/src/")[1], name, shown)].append(f"{line}:{column}")
    return items


def main():
    args = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    args.add_argument("--tests", default="")
    args.add_argument("--inputs", type=pathlib.Path)
    args.add_argument("--html", action="store_true")
    args = args.parse_args()
    if args.inputs:
        args.tests = "--test deep -- every_saved_input"
        FLAGS["FUZZ_INPUTS"] = str(args.inputs.resolve())

    copy = native.copy("native")
    subprocess.run([*COV, "clean", "--workspace"], cwd=copy, check=True)
    subprocess.run([*COV, "--branch", "--no-report", *shlex.split(args.tests)],
                   cwd=copy, check=True, env=FLAGS)
    if args.html:
        subprocess.run([*COV, "report", "--branch", "--html", "--ignore-filename-regex", OTHERS],
                       cwd=copy, check=True)

    data = report(copy)
    exits, sides = reached(data)
    table = {}
    for file in data["files"]:
        name = file["filename"]
        inside = lambda counts: [n for place, n in counts.items() if place[0] == name]
        table[name.split("/src/")[1]] = [[*lines(file["segments"]).values()], inside(sides), inside(exits)]
    table["all"] = [sum((row[i] for row in table.values()), []) for i in range(3)]
    print(f"\n{'':34}{'lines':>16}{'branches':>16}{'exits':>16}")
    for name, row in table.items():
        if name == "all" or not all(n for counts in row for n in counts):
            cells = (f"{sum(map(bool, counts))}/{len(counts)} "
                     f"{100 * sum(map(bool, counts)) / len(counts):.1f}%" if counts else "-" for counts in row)
            print(f"{name:34}" + "".join(f"{cell:>16}" for cell in cells))

    items = missed({**exits, **sides})
    if args.tests:
        for (file, name, text), places in items.items():
            print(f"{file}:{places[0]} {name}: {text}")
        return
    known = collections.Counter()
    for file, name, text, times in ITEM.findall(UNREACHED.read_text()):
        known[(file, name, text)] += int(times or 1)
    bad = False
    for (file, name, text) in sorted({*items, *known}):
        places, want = items.get((file, name, text), []), known[(file, name, text)]
        if len(places) != want:
            bad = True
            what = "not reached, and not explained" if len(places) > want else "explained, but reached"
            print(f"{what}: - `{file}` `{name}`: `` {text} ``  {len(places)} times, {want} explained,"
                  f" at {', '.join(places) or '-'}")
    if bad:
        raise SystemExit(f"Add a test, or change {UNREACHED.relative_to(native.ROOT)}.")
    print(f"\nAll that is missed is explained in {UNREACHED.relative_to(native.ROOT)}: "
          f"{known.total()} exits.")


if __name__ == "__main__":
    main()
