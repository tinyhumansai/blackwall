#!/usr/bin/env python3
"""Plants every bug of bugs.py, one at a time, and says which tests notice it.

    mutants.py [--jobs N] [--tests ARGS] [--fuzz SECONDS] [<bug>...]

Works on copies in target/mutants, never on the source. ARGS go to `cargo test`,
to look at one suite only, for example --tests "--test staking". With --fuzz the two
fuzzers run instead, each for that long at most, starting from the same random inputs.
"""
import argparse
import concurrent.futures
import os
import pathlib
import queue
import random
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
args.add_argument("names", nargs="*")
args = args.parse_args()

copies = queue.Queue()
for i in range(args.jobs):
    copy = ROOT / f"target/mutants/verify{i}"
    (copy / "verify/program").unlink(missing_ok=True)
    shutil.copytree(ROOT, copy, dirs_exist_ok=True, symlinks=True,
                    ignore=shutil.ignore_patterns("target", "gen", "corpus", "artifacts", "out"))
    copies.put(copy)


def sh(command, cwd):
    return subprocess.run(command, shell=True, cwd=cwd, capture_output=True, text=True)


def fuzz(copy):
    """The verdict of the fuzzers, and what they say when they notice."""
    here = copy / "verify"
    flags = "-Clink-arg=-Wl,-undefined,dynamic_lookup" if os.uname().sysname == "Darwin" else ""
    built = sh(f"RUSTFLAGS='{flags}' cargo +nightly fuzz build --fuzz-dir . -s none", here)
    if built.returncode:
        return "DOESN'T BUILD", re.findall(r"^error.*", built.stderr, re.M)
    for fuzzer, size in (("sequences", 500), ("curve", 32)):
        program = next(here.glob(f"target/*/release/{fuzzer}"))
        seeds = here / f"target/seeds/{fuzzer}"
        shutil.rmtree(seeds, ignore_errors=True)
        seeds.mkdir(parents=True)
        numbers = random.Random(1)
        for i in range(300):
            (seeds / str(i)).write_bytes(numbers.randbytes(size))
        out = sh(f"{program} -seed=1 -len_control=0 -max_len={size} -max_total_time={args.fuzz}"
                 f" -print_final_stats=1 -artifact_prefix=target/ {seeds}", here)
        if out.returncode:
            runs = re.search(r"number_of_executed_units: (\d+)", out.stderr)
            says = re.search(r"panicked at .*/(\S+):\n(.*)", out.stderr)
            return "caught", [f"{fuzzer} after {runs and runs[1]} inputs",
                              says and f"{says[1]} {says[2][:90]}"]
    return "MISSED", []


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


with concurrent.futures.ThreadPoolExecutor(args.jobs) as pool:
    missed = 0
    for name, verdict, by in pool.map(judge, args.names or bugs.BUGS):
        missed += verdict != "caught"
        print(f"{verdict:8} {name:32} {len(by):3} {', '.join(map(str, by[:3]))}", flush=True)
raise SystemExit(missed)
