#!/bin/bash
# build_sdl.sh <zig folder> <SDL3-3.4.22.tar.gz> <out dir>: the AppImage's own libSDL3.so.0, built with the pinned Zig for
# the C library version in tools/build_game.py (GLIBC), stripped. Every video, sound and controller system is loaded at run
# time, so a missing one does not stop the start. The build stops when one of the systems below was not found: SDL leaves a
# system out without an error when its headers are missing here.
set -e
ZIG=$1 SRC=$2 OUT=$3
[ -x "$ZIG/zig" ] && [ -f "$SRC" ] && [ -n "$OUT" ] || { echo "usage: $0 <zig folder> <SDL3-3.4.22.tar.gz> <out dir>" >&2; exit 2; }
echo "60311d7eb782ba4db8dcf29c01c25e04071973a464a31dd96016dcdbe3ec9427  $SRC" | sha256sum -c --quiet - || { echo "not the pinned SDL 3.4.22 source" >&2; exit 2; }
G=$(sed -n "s/^GLIBC = '\\([0-9.]*\\)'$/\\1/p" "$(dirname "$0")/build_game.py"); [ -n "$G" ] || { echo "GLIBC not found in build_game.py" >&2; exit 2; }
mkdir -p "$OUT"; OUT=$(cd "$OUT" && pwd -P); ZIG=$(cd "$ZIG" && pwd -P); W=$(mktemp -d "$OUT/.sdl.XXXXXX"); trap 'rm -rf "$W"' EXIT
export ZIG_GLOBAL_CACHE_DIR="$W/zig-cache" ZIG_LOCAL_CACHE_DIR="$W/zig-cache"
printf '#!/bin/sh\nexec "%s" cc -target x86_64-linux-gnu.%s "$@"\n' "$ZIG/zig" "$G" > "$W/cc"; chmod 755 "$W/cc"
# only the headers of the systems SDL talks to: /usr/include itself would bring this PC's C library headers along
mkdir "$W/inc"
for h in X11 xcb wayland-client.h wayland-client-core.h wayland-client-protocol.h wayland-util.h wayland-version.h wayland-egl.h \
         wayland-egl-core.h wayland-egl-backend.h wayland-cursor.h xkbcommon libudev.h alsa pulse jack sndio.h gbm.h xf86drm.h \
         xf86drmMode.h libdrm liburing.h liburing; do
  [ -e "/usr/include/$h" ] && ln -s "/usr/include/$h" "$W/inc/$h"; done
tar -xzf "$SRC" -C "$W"
cmake -S "$W/SDL3-3.4.22" -B "$W/b" -DCMAKE_BUILD_TYPE=Release -DCMAKE_C_COMPILER="$W/cc" \
  -DCMAKE_C_FLAGS="-idirafter $W/inc -ffile-prefix-map=$W=sdl" \
  -DSDL_SHARED=ON -DSDL_STATIC=OFF -DSDL_TESTS=OFF -DSDL_EXAMPLES=OFF -DSDL_INSTALL=OFF > "$OUT/sdl-cmake.log" 2>&1 || { tail -20 "$OUT/sdl-cmake.log" >&2; exit 1; }
sed -n '/Enabled backends/,/^-- $/p' "$OUT/sdl-cmake.log"
bad=0
need() { grep -E "^-- +$1:" "$OUT/sdl-cmake.log" | grep -qF -- " $2" || { echo "SDL3 was built without $2 ($1)" >&2; bad=1; }; }
for x in "wayland(dynamic)" "x11(dynamic)"; do need "Video drivers" "$x"; done
for x in "pipewire(dynamic)" "pulseaudio(dynamic)" "alsa(dynamic)"; do need "Audio drivers" "$x"; done
for x in hidapi linux; do need "Joystick drivers" "$x"; done
for x in SDL_LIBUDEV SDL_DBUS SDL_WAYLAND_LIBDECOR SDL_VULKAN SDL_HIDAPI_LIBUSB; do
  grep -qE "^-- +$x +.*: ON$" "$OUT/sdl-cmake.log" || { echo "SDL3 was built without $x" >&2; bad=1; }; done
[ $bad = 0 ] || exit 1
cmake --build "$W/b" -j "${CMAKE_BUILD_PARALLEL_LEVEL:-$(nproc)}" > "$OUT/sdl-build.log" 2>&1 || { tail -20 "$OUT/sdl-build.log" >&2; exit 1; }
cp -L "$W/b/libSDL3.so.0" "$OUT/libSDL3.so.0"; strip --strip-unneeded "$OUT/libSDL3.so.0"; chmod 755 "$OUT/libSDL3.so.0"
"$(dirname "$0")/check_elf.sh" "$OUT/libSDL3.so.0"
