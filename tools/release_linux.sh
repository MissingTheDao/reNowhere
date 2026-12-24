#!/bin/bash
# release_linux.sh <version> <type2 runtime> <out dir>: the Linux release: launcher build, package (tools/package.py;
# the shared crates are pinned public git dependencies, fetched by cargo at build time), then the AppImage
# (tools/make_appimage.sh).
set -e
V=$1 RUNTIME=$2 OUT=$3
[ -n "$V" ] && [ -f "$RUNTIME" ] && [ -n "$OUT" ] || { echo "usage: $0 <version> <type2 runtime> <out dir>" >&2; exit 2; }
cd "$(dirname "$0")/.."
# no builder paths in the binary (QA S2): the home, cargo and rustup folders and the tree are remapped (later flags win)
CH=${CARGO_HOME:-$HOME/.cargo} RH=${RUSTUP_HOME:-$HOME/.rustup}
export RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }--remap-path-prefix=$HOME=home --remap-path-prefix=$CH=cargo --remap-path-prefix=$RH=rustup --remap-path-prefix=$PWD=renowhere"
# the player build's scripts import under the launcher's embeddable Python (no script folder, no site-packages; N150 rc0
# 2026-12-19: c2rs.py's `import genio` broke every Windows player build after 12-07)
python3 tools/check_isolated_imports.py
# both editions' generated-source manifests match this tree's generator (N150 rc1 2026-12-19: a stale EU manifest)
tools/check_gen_refs.sh
cargo build --release -p launcher
mkdir -p "$OUT"
python3 tools/package.py --version "$V" --os linux --launcher target/release/renowhere --out "$OUT"
P="$OUT/renowhere-$V-linux-x86_64"
# other projects' names: the private list (tools/private/, never exported)
[ -f tools/private/lint_names.txt ] || { echo "missing tools/private/lint_names.txt" >&2; exit 1; }
if grep -rIl -i -F -f <(grep -v '^#' tools/private/lint_names.txt | sed '/^$/d') "$P/source"; then
  echo "other project names in the package (above)" >&2; exit 1; fi
tools/make_appimage.sh "$P" "$RUNTIME" "$OUT"
