#!/usr/bin/env python3
"""Runs all tests on the program's own code and says which lines of it they reach.

    coverage.py [<option of cargo llvm-cov report>...]

Needs `target/deploy/staking.so` (`anchor build --ignore-keys`), cargo-llvm-cov and a nightly
Rust with llvm-tools. For the lines that are missed add `--show-missing-lines`, for a page
to read `--html`.

What it can't see: Anchor makes the checks in `#[account(...)]` with a macro, and llvm-cov
counts no line or branch for those. `mutants.py` covers them, one planted bug for each.
"""
import subprocess
import sys

import native

COV = ["cargo", "+nightly", "llvm-cov"]
OTHERS = r"(tests|verify|registry|anchor-lang|rustc|library)/|curve/tests\.rs"

copy = native.copy("native")
subprocess.run([*COV, "clean", "--workspace"], cwd=copy, check=True)
subprocess.run([*COV, "--branch", "--no-report"], cwd=copy, check=True)
subprocess.run([*COV, "report", "--branch", "--ignore-filename-regex", OTHERS, *sys.argv[1:]],
               cwd=copy, check=True)
