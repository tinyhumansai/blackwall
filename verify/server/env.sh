# Everything for the verification work lives under this directory.
export BW=$HOME/work/blackwall-verify
export TMPDIR=$BW/tmp TMP=$BW/tmp TEMP=$BW/tmp
export JAVA_HOME=$BW/tools/jdk
export JAVA_TOOL_OPTIONS="-Djava.io.tmpdir=$BW/tmp"
export GRADLE_USER_HOME=$BW/tools/gradle
export RUSTUP_HOME=$BW/tools/rustup CARGO_HOME=$BW/tools/cargo
export KANI_HOME=$BW/tools/kani
export CERTORA=$BW/tools/certora
export PIP_CACHE_DIR=$BW/tools/pip-cache XDG_CACHE_HOME=$BW/tools/cache
export PATH=$CERTORA:$BW/tools/venv/bin:$BW/tools/bin:$JAVA_HOME/bin:$CARGO_HOME/bin:$PATH
export ELAN_HOME=$BW/tools/elan
export MATHLIB_CACHE_DIR=$BW/tools/mathlib-cache
export PATH=$ELAN_HOME/bin:$PATH
unset CERTORAKEY
