#!/bin/bash
# check_elf.sh <file>...: a Linux release file runs on the C library of tools/build_game.py (GLIBC) and loads only what every
# system or the package has
set -e
G=$(sed -n "s/^GLIBC = '\\([0-9.]*\\)'$/\\1/p" "$(dirname "$0")/build_game.py"); [ -n "$G" ] && [ $# -gt 0 ] || { echo "usage: $0 <file>..." >&2; exit 2; }
bad=0
for f in "$@"; do
  v=$(objdump -T "$f" | grep -oE 'GLIBC_[0-9.]+' | sed 's/GLIBC_//' | sort -Vu | tail -1)
  [ -n "$v" ] || { echo "CHECK FAILED: no C library versions read from $f" >&2; bad=1; continue; }
  [ "$(printf '%s\n%s\n' "$v" "$G" | sort -V | tail -1)" = "$G" ] || { echo "CHECK FAILED: $f needs glibc $v, the limit is $G" >&2; bad=1; }
  for l in $(objdump -p "$f" | sed -n 's/^ *NEEDED *//p'); do
    case "$l" in libc.so.6|libm.so.6|libdl.so.2|libpthread.so.0|librt.so.1|libutil.so.1|ld-linux-x86-64.so.2|libSDL3.so.0) ;;
      *) echo "CHECK FAILED: $f needs $l" >&2; bad=1;; esac; done
  echo "$(basename "$f"): glibc $v or newer"
done
exit $bad
