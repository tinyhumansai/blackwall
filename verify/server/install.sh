#!/bin/bash
set -euxo pipefail
. "$(dirname "$(realpath "$0")")/env.sh"
mkdir -p "$BW/tools/bin" "$BW/tools/dl" "$CERTORA"
cd "$BW/tools/dl"
latest() { python3 - "$1" "$2" <<'P'
import json,re,sys,urllib.request
r=json.load(urllib.request.urlopen(urllib.request.Request(f"https://api.github.com/repos/{sys.argv[1]}/releases/latest",headers={"User-Agent":"curl"})))
m=[a["browser_download_url"] for a in r["assets"] if re.search(sys.argv[2],a["name"])]
print(m[0])
P
}
[ -x "$JAVA_HOME/bin/java" ] || { curl -fsSL -o jdk.tgz "https://api.adoptium.net/v3/binary/latest/21/ga/linux/x64/jdk/hotspot/normal/eclipse"; mkdir -p "$JAVA_HOME"; tar xzf jdk.tgz -C "$JAVA_HOME" --strip-components=1; }
u=$(latest Z3Prover/z3 'x64-glibc.*\.zip$'); echo "$u"; curl -fsSL -o z3.zip "$u"; rm -rf z3x; mkdir z3x; unzip -q z3.zip -d z3x; install -m755 "$(find z3x -type f -name z3)" "$BW/tools/bin/z3"
u=$(latest cvc5/cvc5 'Linux-x86_64-static\.zip$'); echo "$u"; curl -fsSL -o cvc5.zip "$u"; rm -rf cvc5x; mkdir cvc5x; unzip -q cvc5.zip -d cvc5x; install -m755 "$(find cvc5x -type f -name cvc5)" "$BW/tools/bin/cvc5"
u=$(latest bitwuzla/bitwuzla 'Linux-x86_64-static.*\.zip$') && { curl -fsSL -o bw.zip "$u"; rm -rf bwx; mkdir bwx; unzip -q bw.zip -d bwx; install -m755 "$(find bwx -type f -name bitwuzla)" "$BW/tools/bin/bitwuzla"; } || echo no-bitwuzla
u=$(latest SRI-CSL/yices2 'x86_64-pc-linux-gnu.*\.tar\.gz$') && { curl -fsSL -o y.tgz "$u"; rm -rf yx; mkdir yx; tar xzf y.tgz -C yx; install -m755 "$(find yx -type f -name yices-smt2)" "$BW/tools/bin/yices-smt2"; install -m755 "$(find yx -type f -name yices)" "$BW/tools/bin/yices"; } || echo no-yices
[ -x "$CARGO_HOME/bin/cargo" ] || { curl -fsSL -o rustup.sh https://sh.rustup.rs; sh rustup.sh -y --no-modify-path --profile minimal --default-toolchain stable; }
for t in llvm-symbolizer llvm-dwarfdump; do ln -sf "$(ls -d /usr/lib/llvm-*/bin/$t | tail -1)" "$BW/tools/bin/$t"; done
cargo install --locked rustfilt
python3 -m venv "$BW/tools/venv" || { curl -fsSL -o uv.tgz https://github.com/astral-sh/uv/releases/latest/download/uv-x86_64-unknown-linux-gnu.tar.gz; tar xzf uv.tgz; install -m755 uv-*/uv "$BW/tools/bin/uv"; uv venv --clear --seed "$BW/tools/venv"; }
cd "$BW/src"
[ -d CertoraProver ] || git clone --depth 1 --branch 8.22.0 --recurse-submodules --shallow-submodules https://github.com/Certora/CertoraProver.git
cd CertoraProver
pip install -q -r scripts/certora_cli_requirements.txt
./gradlew --no-daemon assemble
ls -la "$CERTORA"
cargo install --locked cargo-certora-sbf@0.3.5
mkdir -p "$BW/tools/solana" "$BW/w"; cd "$BW/w"; [ -d t ] || cargo init --lib t; cd t
cargo certora-sbf --platform-tools-root "$BW/tools/solana" --tools-version v1.53 --no-build
# The fuzzers.
rustup toolchain install nightly --profile minimal
cargo install --locked cargo-fuzz
# Verus, for curve/*.rs, with the Rust it wants.
verus=0.2026.12.20.7c69201
mkdir -p "$BW/tools/verus"; cd "$BW/tools/verus"
curl -fsSL -o v.zip "https://github.com/verus-lang/verus/releases/download/release/$verus/verus-$verus-x86-linux.zip"
unzip -qo v.zip
rustup toolchain install "$(grep -oE '[0-9]+\.[0-9]+\.[0-9]+-x86[a-z0-9_-]*' verus-x86-linux/version.txt | head -1)" --profile minimal
# Lean with Mathlib, for curve/Error.lean.
cd "$BW/tools/dl"
curl -fsSL -o elan.sh https://raw.githubusercontent.com/leanprover/elan/master/elan-init.sh
[ -x "$ELAN_HOME/bin/elan" ] || sh elan.sh -y --no-modify-path --default-toolchain none
mkdir -p "$BW/w/lean"; cd "$BW/w/lean"
echo leanprover/lean4:v4.37.1 > lean-toolchain
cat > lakefile.toml << 'L'
name = "curve"
defaultTargets = ["Curve"]
[[require]]
name = "mathlib"
scope = "leanprover-community"
rev = "v4.37.1"
[[lean_lib]]
name = "Curve"
L
echo "import Mathlib" > Curve.lean
lake update
lake exe cache get
lake build Curve
echo INSTALL-DONE
