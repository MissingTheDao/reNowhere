#!/bin/bash
# release_linux.sh <version> <type2 runtime> <zig folder> <SDL3 source tar.gz> <out dir>: the Linux release: the package's own
# SDL3 (tools/build_sdl.sh), the launcher linked by the pinned Zig for the C library version of tools/build_game.py, package (tools/package.py;
# the shared crates are pinned public git dependencies, fetched by cargo at build time), then the AppImage
# (tools/make_appimage.sh).
set -e
V=$1 RUNTIME=$2 ZIG=$3 SDL=$4 OUT=$5
[ -n "$V" ] && [ -f "$RUNTIME" ] && [ -x "$ZIG/zig" ] && [ -f "$SDL" ] && [ -n "$OUT" ] || { echo "usage: $0 <version> <type2 runtime> <zig folder> <SDL3 source tar.gz> <out dir>" >&2; exit 2; }
RUNTIME=$(realpath "$RUNTIME") ZIG=$(realpath "$ZIG") SDL=$(realpath "$SDL"); mkdir -p "$OUT"; OUT=$(realpath "$OUT")
cd "$(dirname "$0")/.."
# no builder paths in the binary (QA S2): the home, cargo and rustup folders and the tree are remapped (later flags win)
CH=${CARGO_HOME:-$HOME/.cargo} RH=${RUSTUP_HOME:-$HOME/.rustup}
export RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }--remap-path-prefix=$HOME=home --remap-path-prefix=$CH=cargo --remap-path-prefix=$RH=rustup --remap-path-prefix=$PWD=renowhere --remap-path-prefix=$(pwd -P)=renowhere"
# the player build's scripts import under the launcher's embeddable Python (no script folder, no site-packages; N150 rc0
# 2026-12-19: c2rs.py's `import genio` broke every Windows player build after 12-07)
python3 tools/check_isolated_imports.py
# the licence texts of the libraries inside the launcher are those of Cargo.lock and this toolchain
python3 tools/crate_licences.py --check
# both editions' generated-source manifests match this tree's generator (N150 rc1 2026-12-19: a stale EU manifest)
tools/check_gen_refs.sh
PIN=$(python3 -c "import json; print(json.load(open('tools/build_tools.json'))['tools']['zig-linux']['version'])")
[ "$("$ZIG/zig" version)" = "$PIN" ] || { echo "$ZIG is not the pinned Zig $PIN" >&2; exit 2; }
tools/build_sdl.sh "$ZIG" "$SDL" "$OUT/sdl"; ln -sf libSDL3.so.0 "$OUT/sdl/libSDL3.so"
G=$(sed -n "s/^GLIBC = '\([0-9.]*\)'$/\1/p" tools/build_game.py)
printf '#!/bin/sh\nexec "%s" cc -target x86_64-linux-gnu.%s "$@"\n' "$ZIG/zig" "$G" > "$OUT/sdl/zcc"; chmod 755 "$OUT/sdl/zcc"
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER="$OUT/sdl/zcc" SDL3_NO_PKG_CONFIG=1
export ZIG_GLOBAL_CACHE_DIR="$OUT/sdl/zig-cache" ZIG_LOCAL_CACHE_DIR="$OUT/sdl/zig-cache"
export RUSTFLAGS="$RUSTFLAGS -Lnative=$OUT/sdl -Clink-arg=-Wl,-rpath,\$ORIGIN/lib"
TD=${CARGO_TARGET_DIR:-target}
cargo build --release --locked -p launcher
tools/check_elf.sh "$TD/release/renowhere"
objdump -p "$TD/release/renowhere" | grep -qF '$ORIGIN/lib' || { echo "the launcher has no rpath to its lib folder" >&2; exit 1; }
python3 tools/package.py --version "$V" --os linux --launcher "$TD/release/renowhere" --sdl "$OUT/sdl/libSDL3.so.0" --out "$OUT"
P="$OUT/renowhere-$V-linux-x86_64"
# other projects' names: the private list (tools/private/, never exported)
[ -f tools/private/lint_names.txt ] || { echo "missing tools/private/lint_names.txt" >&2; exit 1; }
if grep -rIl -i -F -f <(grep -v '^#' tools/private/lint_names.txt | sed '/^$/d') "$P/source"; then
  echo "other project names in the package (above)" >&2; exit 1; fi
tools/make_appimage.sh "$P" "$RUNTIME" "$OUT"
