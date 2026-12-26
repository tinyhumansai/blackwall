"""A copy of the repository in which the tests can run the program's own Rust code.

The tests load the built program, whose lines nothing can count. `program/tests/staking/
harness/native.rs` runs the source instead, under `--cfg coverage`. It needs crates that
nothing else does, and a line of Anchor that hands events on: outside a chain Anchor drops
them. Both are changed in the copy only, never in the program.
"""
import pathlib
import re
import shutil
import subprocess

ROOT = pathlib.Path(__file__).resolve().parent.parent
CRATES = """bincode = "1.3"
serde = "1"
solana-program-runtime = "4.3"
solana-sysvar = "3.1"
solana-instruction-error = "2.5"
"""


def locked(crate, lock):
    return re.search(rf'name = "{crate}"\nversion = "([^"]+)"', lock)[1]


def copy(name):
    """Makes target/<name>, keeps what was built there before, and gives its path."""
    to = ROOT / "target" / name
    skip = shutil.ignore_patterns("target", ".git", "gen", "out", "corpus", "artifacts", "__pycache__")
    for part in ("program", "verify"):
        shutil.rmtree(to / part / "src", ignore_errors=True)
        shutil.rmtree(to / part / "tests", ignore_errors=True)
    (to / "verify/program").unlink(missing_ok=True)
    shutil.copytree(ROOT, to, dirs_exist_ok=True, symlinks=True, ignore=skip)
    (to / "target/deploy").mkdir(parents=True, exist_ok=True)
    shutil.copy2(ROOT / "target/deploy/staking.so", to / "target/deploy")

    lock = (ROOT / "Cargo.lock").read_text()
    subprocess.run(["cargo", "fetch", "--locked", "--quiet"], cwd=ROOT, check=True)
    home = subprocess.run(["cargo", "metadata", "--locked", "--format-version", "1"],
                          cwd=ROOT, check=True, capture_output=True, text=True).stdout
    source = re.search(r'"manifest_path":"([^"]*/anchor-lang-' + re.escape(locked("anchor-lang", lock))
                       + r')/Cargo.toml"', home)[1]
    anchor = to / "anchor-lang"
    shutil.rmtree(anchor, ignore_errors=True)
    shutil.copytree(source, anchor)
    lib = anchor / "src/lib.rs"
    old = "core::hint::black_box(data);"
    text = lib.read_text()
    assert text.count(old) == 1, "Anchor changed: see how sol_log_data works outside a chain now"
    lib.write_text(text.replace(old, "crate::compat::solana_sysvar::program_stubs::sol_log_data(data);"))

    for manifest, section in (("Cargo.toml", None), ("verify/Cargo.toml", "[dependencies]\n"),
                              ("program/Cargo.toml", "[dev-dependencies]\n")):
        path = to / manifest
        text = path.read_text()
        if section:
            assert text.count(section) == 1
            text = text.replace(section, section + CRATES)
        if manifest != "program/Cargo.toml":
            text += f'\n[patch.crates-io]\nanchor-lang = {{ path = "{anchor}" }}\n'
        path.write_text(text)
    return to
