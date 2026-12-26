#!/usr/bin/env python3
"""Plants every bug of bugs.py, one at a time, and says which tests notice it.

    mutants.py [--jobs N] [--tests ARGS] [--fuzz SECONDS] [--checks] [<bug>...]

Works on copies in target/mutants, never on the source. ARGS go to `cargo test`,
to look at one suite only, for example --tests "--test staking". --checks plants only those
of checks.py: one for each check of an account. With --fuzz the two
fuzzers of fuzz.py run instead, on one core for that long at most, from the same random inputs.
"""
import argparse
import concurrent.futures
import pathlib
import queue
import re
import shutil
import subprocess

import bugs

ROOT = pathlib.Path(__file__).resolve().parent.parent
PROGRAM = (ROOT / "verify/program").resolve().relative_to(ROOT)

args = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
args.add_argument("--jobs", type=int, default=4)
args.add_argument("--tests", default="")
args.add_argument("--fuzz", type=int, default=0)
args.add_argument("--checks", action="store_true")
args.add_argument("names", nargs="*")
args = args.parse_args()

copies = queue.Queue()
for i in range(args.jobs):
    copy = ROOT / f"target/mutants/verify{i}"
    (copy / "verify/program").unlink(missing_ok=True)
    shutil.rmtree(copy / PROGRAM, ignore_errors=True)
    shutil.copytree(ROOT, copy, dirs_exist_ok=True, symlinks=True,
                    ignore=shutil.ignore_patterns("target", ".git", "gen", "corpus", "artifacts", "out"))
    copies.put(copy)


def sh(command, cwd):
    return subprocess.run(command, shell=True, cwd=cwd, capture_output=True, text=True)


def fuzz(copy):
    """Whether the fuzzers notice, and what they say then."""
    out = sh(f"python3 verify/fuzz.py --fresh --as-is --jobs 1 --seconds {args.fuzz}", copy)
    if not out.returncode:
        return "MISSED", []
    says = re.findall(r"^FAILED (.{,150})", out.stdout, re.M)
    return ("caught", says) if says else ("DOESN'T BUILD", re.findall(r"^error.*", out.stderr, re.M))


def judge(name):
    copy = copies.get()
    try:
        src = copy / PROGRAM / "src"
        shutil.rmtree(src)
        shutil.copytree(ROOT / PROGRAM / "src", src)
        if name:
            bugs.apply(name, src)
        built = sh("anchor build --ignore-keys --no-idl", copy)
        if built.returncode:
            return name, "DOESN'T BUILD", re.findall(r"^error.*", built.stderr + built.stdout, re.M)
        if args.fuzz:
            return name, *fuzz(copy)
        out = sh(f"cargo test --no-fail-fast {args.tests}", copy)
        failed = re.findall(r"^test (\S+) .*FAILED$", out.stdout, re.M)
        failed = failed or (["(no test ran)"] if out.returncode else [])
        return name, "caught" if failed else "MISSED", failed
    finally:
        copies.put(copy)


names = args.names or [name for name in bugs.NAMES if not args.checks or name not in bugs.BUGS]
with concurrent.futures.ThreadPoolExecutor(args.jobs) as pool:
    missed = 0
    for name, verdict, by in pool.map(judge, names):
        missed += verdict != "caught"
        print(f"{verdict:8} {name:60} {len(by):3} {', '.join(map(str, by[:3]))}", flush=True)
print(f"{len(names) - missed} of {len(names)} caught")
raise SystemExit(missed > 0)
