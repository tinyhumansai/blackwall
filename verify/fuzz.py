#!/usr/bin/env python3
"""Runs both fuzzers against the built program, on all cores.

    fuzz.py [--seconds N] [--jobs N] [--fresh] [--as-is] [--coverage]

Each runs for N seconds, 60 by default, and goes on from the inputs that earlier runs kept in
verify/corpus, unless --fresh. An input that fails is made smaller and saved in
program/tests/deep/inputs, where `cargo test --test deep` runs it from then on: fix what it
found and commit it. --as-is only shows it. --coverage then says which lines of the program the
inputs reach.

Needs `target/deploy/staking.so` (`anchor build --ignore-keys`), cargo-fuzz and a nightly Rust.
RUST_NIGHTLY names another one than `nightly`.
"""
import argparse
import os
import pathlib
import random
import re
import shutil
import subprocess
import sys

HERE = pathlib.Path(__file__).resolve().parent
INPUTS = HERE.parent / "program/tests/deep/inputs"
NIGHTLY = "+" + os.environ.get("RUST_NIGHTLY", "nightly")
# The longest input. More of them make no sense: see MAX_STEPS in `world`, and `price_rules`.
FUZZERS = {"sequences": 700, "curve": 32}


def build():
    # The program is also a library for the loader, which a Mac wouldn't link without this.
    flags = "-Clink-arg=-Wl,-undefined,dynamic_lookup" if sys.platform == "darwin" else ""
    # Watching every comparison slows the machine that runs the program down to a third.
    subprocess.run(["cargo", NIGHTLY, "fuzz", "build", "--fuzz-dir", ".", "-s", "none",
                    "--no-trace-compares"], cwd=HERE, check=True, env={**os.environ, "RUSTFLAGS": flags})


def fill(corpus, size):
    """Random inputs to begin with. An empty corpus would only grow byte by byte."""
    numbers = random.Random(1)
    for i in range(300):
        (corpus / f"random-{i}").write_bytes(numbers.randbytes(size))


def run(fuzzer, args):
    """Whether nothing failed."""
    size, failures = FUZZERS[fuzzer], HERE / "artifacts" / fuzzer
    program = next(HERE.glob(f"target/*/release/{fuzzer}"))
    corpus = HERE / "corpus" / fuzzer
    shutil.rmtree(failures, ignore_errors=True)
    if args.fresh:
        shutil.rmtree(corpus, ignore_errors=True)
    for folder in (failures, corpus, INPUTS / fuzzer):
        folder.mkdir(parents=True, exist_ok=True)
    if not any(corpus.iterdir()):
        fill(corpus, size)
    logs = [open(failures / f"job-{i}.log", "w+") for i in range(args.jobs)]
    jobs = [subprocess.Popen([program, f"-seed={i + 1}", "-len_control=0", f"-max_len={size}",
                              f"-max_total_time={args.seconds}", "-print_final_stats=1", "-reload=1",
                              f"-artifact_prefix={failures}/", corpus, INPUTS / fuzzer],
                             stdout=log, stderr=log) for i, log in enumerate(logs)]
    bad = [job.wait() for job in jobs]
    texts = [log.seek(0) or log.read() for log in logs]
    runs = sum(int(n) for text in texts for n in re.findall(r"number_of_executed_units: (\d+)", text))
    print(f"{fuzzer}: {runs} inputs in {args.seconds} s, {len(list(corpus.iterdir()))} kept", flush=True)
    if not any(bad):
        return True
    text = next(text for text, code in zip(texts, bad) if code)
    says = re.search(r"panicked at .*?([\w-]+\.rs:\d+:\d+):\n(.*)", text)
    print(f"FAILED {fuzzer}: {says[1]} {says[2][:2000]}" if says else text[-3000:], flush=True)
    found = [path for path in failures.iterdir() if path.suffix != ".log"]
    if args.as_is or not found:
        return False
    first = min(found, key=lambda path: path.stat().st_size)
    small = INPUTS / fuzzer / first.name
    subprocess.run([program, "-minimize_crash=1", "-max_total_time=30", f"-exact_artifact_path={small}", first],
                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    if not small.exists():
        shutil.copy(first, small)
    print(f"Saved as {small.relative_to(HERE.parent)}, {small.stat().st_size} bytes.")
    return False


def main():
    args = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    args.add_argument("--seconds", type=int, default=60)
    args.add_argument("--jobs", type=int, default=os.cpu_count())
    args.add_argument("--fresh", action="store_true")
    args.add_argument("--as-is", action="store_true")
    args.add_argument("--coverage", action="store_true")
    args = args.parse_args()
    build()
    # Both, even if the first fails.
    fine = all([run(fuzzer, args) for fuzzer in FUZZERS])
    if args.coverage:
        subprocess.run([HERE / "coverage.py", "--inputs", HERE / "corpus"], check=True)
    raise SystemExit(not fine)


if __name__ == "__main__":
    main()
