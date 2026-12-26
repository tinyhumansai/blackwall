#!/usr/bin/env python3
"""Turns a copy of the program's src into what the prover reads. All it changes:

- `curve` becomes the model in spec/curve.rs;
- the share that a burn frees is any number up to `locked`, which is what the prover needs
  of what `contracts/verify/curve/lock.rs` proves;
- a failed `require!` ends the run there, and errors have no text. A failed instruction
  changes nothing, so rules only look at runs that succeed;
- the rules are added.

Every handler, check, account and state struct stays as it is.
"""
import pathlib
import re
import shutil
import sys

spec = pathlib.Path(__file__).parent / "spec"
src = pathlib.Path(sys.argv[1])


def once(files, pattern, new, flags=0):
    """Replaces the one match in all of `files`, wherever it is."""
    hits = [p for p in files if re.search(pattern, p.read_text(), flags)]
    if len(hits) != 1:
        sys.exit(f"{pattern}: in {len(hits)} files, want 1. The code has changed: fix generate.py")
    text, n = re.subn(pattern, new, hits[0].read_text(), flags=flags)
    assert n == 1, pattern
    hits[0].write_text(text)
    return hits[0]


shutil.rmtree(src / "curve", ignore_errors=True)
shutil.copy(spec / "curve.rs", src / "curve.rs")
files = sorted(src.rglob("*.rs"))
once(files, r"let share = u128::from\(self\.locked\) \* u128::from\(ram\) / u128::from\(self\.minted\);",
     "let part: u64 = cvlr::nondet::nondet();\n        cvlr::cvlr_assume!(part <= self.locked);\n"
     "        let share = u128::from(part);")
errors = once(files, r"#\[error_code\]", "#[derive(Clone, Copy, Debug)]")
errors.write_text(re.sub(r"^\s*#\[msg\(.*?\)\]\n", "", errors.read_text(), flags=re.M | re.S))

for path in files:
    # The macros of the same shape in spec/rules/mod.rs.
    text = re.sub(r"\brequire!\(", "go_on_if!(", path.read_text())
    text = re.sub(r"\berror!\(", "stop!(", text)
    # The same for a failed sum or conversion: the error it makes only leaves the program.
    text = re.sub(r"\.ok_or\(StakingError::\w+\)\?", ".unwrap_or_else(|| crate::rules::failed())", text)
    text = re.sub(r"\.map_err\(\|_\| StakingError::\w+\)\?", ".unwrap_or_else(|_| crate::rules::failed())", text)
    path.write_text(text)

shutil.copytree(spec / "rules", src / "rules")
lib = src / "lib.rs"
text = lib.read_text()
first = re.search(r"^(use|pub mod|mod|pub use) ", text, re.M).start()
lib.write_text(text[:first] + "#[macro_use]\nmod rules;\n\n" + text[first:])
