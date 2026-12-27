#!/usr/bin/env python3
"""Proves rules about the program, with Kani, CBMC and Bitwuzla.

    prove.py [--jobs N] [<rule>...]    all rules, or those whose name has this in it. A name that
                                       fits none is an error

Kani compiles the program and the rules, and CBMC turns each rule into formulas. Bitwuzla then
solves them. Kani could call it itself, but CBMC 6.11 can't read back its examples.

- One formula says that some check fails: an assertion of ours or of Rust, or a loop that runs
  longer than it was followed. It must have no solution. Then no check can fail.
- One for each `kani::cover!` says that the place is reached. It must have a solution, or the rule
  would hold only because nothing gets there.

Before that, prove.py changes the compiled rule in two places where an error would go on as a value
and make every account that is read after it uncertain:

- `?` on an error ends the run there, as the program is about to return that error. In a rule that
  something can't be blocked (`..._can_not_be_blocked`), it is a failed check instead.
- `Result::map(Box::new)` puts an account into typed memory (`boxes::boxed`).

The first formula leaves out the checks of raw pointers, which only library code and the stand-ins use:
they make a formula many times bigger. `--memory` proves those instead.
"""
import argparse
import concurrent.futures
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import time

HERE = pathlib.Path(__file__).parent.resolve()
FLAGS = """--no-malloc-may-fail --no-undefined-shift-check --no-signed-overflow-check --no-bounds-check
    --no-pointer-check --no-div-by-zero-check --no-pointer-primitive-check --unwinding-assertions
    --object-bits 16 --slice-formula --max-field-sensitivity-array-size 16 --verbosity 6""".split()


# Longest comparison, and one round to see that it is over: Token-2022 checks that the 83 bytes
# between a mint and its extensions are 0.
COMPARED = 85


def run(command, **options):
    return subprocess.run(command, text=True, capture_output=True, **options)


def compile_rules(target, wanted):
    """Each rule's compiled file, and how far its loops are followed."""
    start, target = time.time(), str(pathlib.Path(target).resolve())
    kani = ["cargo", "kani", "--target-dir", target, "-Z", "stubbing", "-Z", "unstable-options"]

    def built():
        # The newest: an older build may lie next to it.
        files = pathlib.Path(target).glob("kani/**/staking_proofs*.kani-metadata.json")
        newest = max(files, key=lambda file: file.stat().st_mtime)
        return json.loads(newest.read_text())["proof_harnesses"]

    # An older build of only some rules would hide the others.
    for old in pathlib.Path(target).glob("kani/*/debug/build/staking-proofs"):
        shutil.rmtree(old)
    done = run([*kani, "--only-codegen"], cwd=HERE)
    if done.returncode:
        errors = re.findall(r"^error.*(?:\n(?! *Compiling).+)*", done.stderr, re.M)
        sys.exit("\n".join(errors)[:6000] or done.stderr[-3000:])
    names = [rule["pretty_name"] for rule in built()]
    nothing = [part for part in wanted if not any(part in name for name in names)]
    if nothing:
        sys.exit(f"no rule has this in its name: {', '.join(nothing)}")
    names = [name for name in names if not wanted or any(part in name for part in wanted)]
    # Kani finishes the files only when it is about to prove them. CBMC then just lists the
    # checks, so that Kani takes the proof as failed, which means nothing.
    chosen = [part for name in names for part in ("--harness", name)]
    quick = ["-j", "8", "--output-format", "terse"]
    run([*kani, "--exact", *chosen, *quick, "--cbmc-args", "--show-properties"], cwd=HERE)
    rules = {
        rule["pretty_name"]: (
            pathlib.Path(rule["goto_file"].replace(".symtab.out", ".out")),
            rule["attributes"]["unwind_value"],
        )
        for rule in built()
        if rule["pretty_name"] in names
    }
    if not names or set(rules) != set(names):
        sys.exit(f"not built: {sorted(set(names) - set(rules)) or wanted}")
    for name, (goto, _) in rules.items():
        if not goto.exists() or goto.stat().st_mtime < start:
            sys.exit(f"{name}: {goto} wasn't built by this run")
    return rules


def tool(name):
    return next(pathlib.Path(os.environ["KANI_HOME"]).glob(f"kani-*/bin/{name}"))


def cbmc():
    return tool("cbmc")


# The mangled names of `<Result<_, anchor_lang::Error> as FromResidual<_>>::from_residual`.
QUESTION = (
    r"_RNvXs[a-z0-9]*_NtCs[A-Za-z0-9]*_4core6resultINtB[0-9]*_6Result.*"
    r"17anchor_lang_error5Error.*13from_residual.*"
)


def cut_errors(name, goto, work):
    """The rule with the two changes that are described at the top."""
    listed = run([tool("goto-instrument"), "--list-goto-functions", goto])
    names = sorted(set(re.findall(r"_R[A-Za-z0-9_]+", listed.stdout)))
    questions = [one for one in names if re.fullmatch(QUESTION, one)]
    if not questions:
        raise RuntimeError("no `?` found: did the compiler's names change?")
    changes = [part for one in questions for part in ("--remove-function-body", one)]
    boxing = [
        one for one in names if "4core6result" in one and re.search(r"E3map.*5boxed3Box", one)
        # Only `initialize` reads this one. It keeps the real function.
        and "11ProgramData" not in one
    ]
    for old in boxing:
        kind = re.search(r"6Config|4Lock|12TokenAccount|4Mint", old)
        new = [one for one in names if "5boxes5boxed" in one and kind and kind[0] in one]
        if len(new) != 1:
            raise RuntimeError(f"no box for {old}")
        changes += ["--replace-calls", f"{old}:{new[0]}"]
    does = "assert-false-assume-false" if "can_not_be_blocked" in name else "assume-false"
    changes += ["--generate-function-body", QUESTION, "--generate-function-body-options", does]
    cut = pathlib.Path(f"{work}.goto")
    cut.unlink(missing_ok=True)
    done = run([tool("goto-instrument"), *changes, goto, cut])
    if done.returncode or not cut.exists():
        raise RuntimeError(f"goto-instrument: {done.returncode} {done.stderr[-600:]}")
    # CBMC can't write the constant id of the system program as an argument of a call, only in an
    # assignment. Inlining the calls that this function makes turns one into the other.
    payers = [one for one in names if "8metadata12pay_rent_for" in one]
    for payer in payers:
        inlined = pathlib.Path(f"{work}.inlined.goto")
        inlined.unlink(missing_ok=True)
        done = run([tool("goto-instrument"), "--function-inline", payer, cut, inlined])
        if done.returncode or not inlined.exists():
            raise RuntimeError(f"goto-instrument: {done.returncode} {done.stderr[-600:]}")
        inlined.replace(cut)
    return cut


def check_names():
    """`MUST_SUCCEED` only means something in a rule whose `?` is checked too."""
    for file in (HERE / "src").glob("*.rs"):
        for rule in re.findall(r"^    fn (\w+)\(\) \{(.*?)^    \}", file.read_text(), re.M | re.S):
            if ("MUST_SUCCEED = true" in rule[1]) != ("can_not_be_blocked" in rule[0]):
                sys.exit(f"{file.name}: {rule[0]} must set MUST_SUCCEED if and only if it is named so")


# Checks of raw pointers, and of Kani itself.
MEMORY = ("safety_check", "sanity_check")


def properties(goto, memory):
    """A rule's covers, and its checks, each as (name, text, place)."""
    done = run([cbmc(), goto, "--show-properties", "--json-ui", *FLAGS])
    found = [part["properties"] for part in json.loads(done.stdout) if "properties" in part][0]
    covers, checks = [], []
    for one in found:
        place = one["sourceLocation"]
        entry = (one["name"], one["description"], f"{place.get('file', '?')}:{place.get('line', '?')}")
        if one["class"] == "cover":
            covers.append(entry)
        elif one["class"] != "reachability_check" and (one["class"] in MEMORY) == memory:
            checks.append(entry)
    return covers, checks


# How CBMC 6.11 writes a sum, difference or product together with its overflow, when it gets the
# order wrong: the overflow comes last, although CBMC reads it from the highest bit.
SWAPPED = re.compile(r"\(concat (\(\(_ extract \d+ 0\) (?:\?sum|prod)\)) (?=\(ite )")


def correct(line):
    """The line with each overflow in its place."""
    while found := SWAPPED.search(line):
        # The overflow, `(ite ... #b1 #b0)`, goes to its closing bracket.
        end, depth = found.end(), 0
        while True:
            depth += {"(": 1, ")": -1}.get(line[end], 0)
            end += 1
            if depth == 0:
                break
        overflow = line[found.end() : end]
        if not overflow.endswith("#b1 #b0)"):
            raise RuntimeError(f"an overflow in a form that isn't known: {overflow[:300]}")
        line = f"{line[: found.start()]}(concat {overflow} {found[1]}{line[end:]}"
    return line


def solve(goto, unwind, names, work):
    """sat, unsat, or what went wrong."""
    formula = pathlib.Path(f"{work}.smt2")
    unwind = [str(unwind), "--unwindset", f"memcmp.0:{COMPARED}"]
    only = [part for name in names for part in ("--property", name)]
    done = run([cbmc(), goto, *FLAGS, "--unwind", *unwind, *only, "--bitwuzla", "--outfile", formula])
    missing = sorted(set(re.findall(r"no body for (?:function|callee) (.*)", done.stdout + done.stderr)))
    if missing:
        return f"functions without a body: {missing[:5]}"
    if done.returncode not in (0, 10) or not formula.exists():
        return f"cbmc: {done.returncode} {done.stdout[-600:]} {done.stderr[-600:]}"
    kept = pathlib.Path(f"{work}.short.smt2")
    with open(formula) as read, open(kept, "w") as write:
        for line in read:
            # CBMC declares the constants of empty structs with 0 bits, which SMT-LIB doesn't
            # have. If one were used, the solver would say that it isn't declared.
            empty = re.fullmatch(r"\(declare-fun .* \(_ BitVec 0\)\)\n", line)
            if not empty and not line.startswith("(get-value"):
                write.write(correct(line))
    formula.unlink()
    done = run(["bitwuzla", kept])
    kept.unlink()
    answer = done.stdout.strip()
    return answer if answer in ("sat", "unsat") else f"solver: {answer[-300:]} {done.stderr[-300:]}"


def failing(name, goto, unwind, checks, work):
    """One check that fails, found by halves. Those of the rule come first, then those of this crate."""
    # CBMC adds the loops' limits and functions without a body to whatever it is asked. If they
    # are what fails, then so does a check that can't.
    harmless = next((check for check in checks if "Reader" in check[0] and "overflow" in check[1]), None)
    if harmless and solve(goto, unwind, [harmless[0]], work) == "sat":
        return ("", "a loop runs longer than it is followed, or a function has no body", "?")
    rule = [check for check in checks if check[0].startswith(name)]
    ours = [check for check in checks if check[2].startswith(("src/", "?"))]
    for group in (rule, ours):
        if group and solve(goto, unwind, [check[0] for check in group], work) == "sat":
            checks = group
            break
    while len(checks) > 1:
        half = checks[: len(checks) // 2]
        failed = solve(goto, unwind, [check[0] for check in half], work) == "sat"
        checks = half if failed else checks[len(half) :]
    answer = solve(goto, unwind, [checks[0][0]], work)
    return checks[0] if answer == "sat" else (*checks[0][:2], f"{checks[0][2]}, but alone: {answer}")


def notice(name, goto, unwind, work):
    """Whether a check of this rule fails, and which. For planted bugs only: none is asked whether
    it can be reached, so an answer of no proves nothing. The assertions of the rule and of the
    models are the quickest to ask. A bug can also end in a panic before them, so if none of them
    fails, all checks are asked, as `prove` does."""
    goto = cut_errors(name, goto, work)
    every = properties(goto, False)[1]
    # A rule that an exit can't be blocked asks it where the models refuse something.
    blocked = "src/stubs.rs" if name.endswith("_can_not_be_blocked") else None
    first = [
        check
        for check in every
        if check[0].startswith(name)
        or (check[2].startswith("src/tokens.rs") and "assertion failed" in check[1])
        or (blocked and check[2].startswith(blocked))
    ]
    for checks in (first, every):
        answer = solve(goto, unwind, [check[0] for check in checks], work)
        if answer == "sat":
            check = failing(name, goto, unwind, checks, work)
            return True, f"noticed  {name}\n    {check[1]} at {check[2]}"
    return False, f"NOT NOTICED  {name}  ({answer})"


def prove(name, goto, unwind, work, memory):
    try:
        return prove_rule(name, goto, unwind or 34, work / name.replace("::", "."), memory)
    except RuntimeError as error:
        return False, f"NOT PROVEN  {name}\n    {error}"


def prove_rule(name, goto, unwind, work, memory):
    start = time.time()
    if name.startswith("arithmetic::wrong_"):
        checks = [check for check in properties(goto, False)[1]]
        answer = solve(goto, unwind, [check[0] for check in checks], work)
        return answer == "sat", f"{'fails, as it must' if answer == 'sat' else 'WRONG'}  {name}  {answer}"
    if not name.startswith("arithmetic::"):
        goto = cut_errors(name, goto, work)
    covers, checks = properties(goto, memory)
    answer = solve(goto, unwind, [check[0] for check in checks], work)
    problems = []
    if answer == "sat":
        print(f"{name}: a check failed, looking for it", flush=True)
        check = failing(name, goto, unwind, checks, work)
        problems.append(f"fails: {check[1]} at {check[2]} ({check[0]})")
    elif answer != "unsat":
        problems.append(answer)
    else:
        for cover in [] if memory else covers:
            answer = solve(goto, unwind, [cover[0]], work)
            if answer != "sat":
                problems.append(f"never reached: {cover[1]} at {cover[2]} ({answer})")
        if not covers:
            problems.append("has no cover")
    seconds = int(time.time() - start)
    verdict = "NOT PROVEN" if problems else "proven"
    text = f"{verdict}  {name}  ({len(checks)} checks, {len(covers)} covers, {seconds} s)"
    return not problems, "\n".join([text, *(f"    {problem}" for problem in problems)])


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    parser.add_argument("--jobs", type=int, default=1)
    parser.add_argument("--target", default=str(HERE / "target"))
    parser.add_argument("--memory", action="store_true", help="the checks of raw pointers instead")
    parser.add_argument("--bug", action="store_true", help="only whether the rules notice a planted bug")
    parser.add_argument("rules", nargs="*")
    options = parser.parse_args()
    check_names()
    rules = compile_rules(options.target, options.rules and ["arithmetic::", *options.rules])
    work = pathlib.Path(options.target).resolve() / "formulas"
    work.mkdir(exist_ok=True)

    def all_good(chosen):
        good = True
        with concurrent.futures.ThreadPoolExecutor(options.jobs) as pool:
            jobs = [
                pool.submit(prove, name, *rules[name], work, options.memory and name in others)
                for name in chosen
            ]
            for job in concurrent.futures.as_completed(jobs):
                fine, text = job.result()
                good = good and fine
                print(text, flush=True)
        return good

    others = [name for name in rules if not name.startswith("arithmetic::")]
    if not all_good([name for name in rules if name not in others]):
        sys.exit("The tools don't calculate right. Nothing else was tried.")
    if options.bug:
        found = [notice(name, rules[name][0], rules[name][1], work / name.replace("::", ".")) for name in others]
        print("\n".join(text for _, text in found))
        sys.exit(0 if all(fine for fine, _ in found) else 1)
    sys.exit(0 if all_good(others) else 1)


if __name__ == "__main__":
    main()
