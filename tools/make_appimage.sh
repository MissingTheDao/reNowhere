#!/bin/bash
# make_appimage.sh <package dir from tools/package.py --os linux> <type2 runtime> [out dir]
# The Linux launcher package as one AppImage: AppRun starts the launcher next to its source/ (the launcher copies the
# source to its cache before a build, AppImage files are read-only). Needs mksquashfs (squashfs-tools) and the AppImage
# type2 runtime of the pinned release below (https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64).
set -e
PKG=$1 RUNTIME=$2 OUT=${3:-$(dirname "$PKG")}
[ -d "$PKG/source" ] && [ -x "$PKG/renowhere" ] && [ -f "$PKG/lib/libSDL3.so.0" ] || { echo "not a launcher package: $PKG" >&2; exit 2; }
command -v mksquashfs >/dev/null || { echo "mksquashfs not found (squashfs-tools)" >&2; exit 2; }
RUNTIME_SHA256=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d   # type2-runtime 20251108, runtime-x86_64
echo "$RUNTIME_SHA256  $RUNTIME" | sha256sum -c --quiet - || { echo "the runtime is not the pinned 20251108 runtime-x86_64" >&2; exit 2; }
NAME=$(basename "$PKG" | sed 's/-linux-x86_64$//')-x86_64.AppImage
W=$(mktemp -d "$OUT/.appdir.XXXXXX"); trap 'rm -rf "$W"' EXIT
cp -a "$PKG" "$W/AppDir"
cat > "$W/AppDir/AppRun" <<'RUN'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
exec "$HERE/renowhere" "$@"
RUN
chmod 755 "$W/AppDir/AppRun"
printf '[Desktop Entry]\nType=Application\nName=reNowhere\nComment=Native port launcher: builds the game from your own copy\nExec=renowhere\nIcon=renowhere\nCategories=Game;\nTerminal=false\n' > "$W/AppDir/renowhere.desktop"
cp "$(dirname "$0")/../launcher/assets/renowhere.png" "$W/AppDir/renowhere.png"; cp "$W/AppDir/renowhere.png" "$W/AppDir/.DirIcon"
mksquashfs "$W/AppDir" "$W/fs.sqfs" -root-owned -noappend -comp zstd -Xcompression-level 19 -b 1M -no-xattrs -quiet
cat "$RUNTIME" "$W/fs.sqfs" > "$OUT/$NAME"; chmod 755 "$OUT/$NAME"
ls -l "$OUT/$NAME"; sha256sum "$OUT/$NAME"
