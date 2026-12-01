#!/usr/bin/env bash
# Builds target/bundle/CursorPie-<version>-<arch>.AppImage: one file that runs on most Linux
# distributions with no install step (chmod +x, then double-click or run it).
# Usage:  scripts/package-appimage.sh
# Needs what scripts/package-linux.sh needs (the development files of libx11, libxi, libxtst and
# libxrandr, see CONTRIBUTING.md) and, to pack the image, `appimagetool`. If it is not on PATH
# (or named by $APPIMAGETOOL) the pinned release is downloaded to target/appimagetool/ and checked
# against its SHA-256 first. Set CURSORPIE_APPIMAGETOOL_URL and CURSORPIE_APPIMAGETOOL_SHA256 to use
# another one.
# Only x86_64 is built, like the other Linux packages.
#
# What is inside: the program, its desktop entry and its icons. The X11 libraries and the graphics
# drivers (OpenGL/Vulkan) are the system's, as for the tarball: an AppImage does not bundle them.
# Build on an older distribution if the image must also start on older ones (glibc is not backwards
# compatible): CI builds it on Ubuntu 22.04.
#
# Environment:
#   CURSORPIE_CARGO_ARGS         more arguments for cargo, e.g. "--features debug-log"
#   CURSORPIE_APPIMAGE_NO_BUILD  1: use the existing target/release/cursorpie instead of building
#   APPIMAGETOOL                 path of an appimagetool to use
#   CURSORPIE_APPIMAGE_NAME      file name of the result (default CursorPie-<version>-<arch>.AppImage)
set -euo pipefail
cd "$(dirname "$0")/.."

VERSION=$(grep -m1 '^version' Cargo.toml | sed -E 's/.*"(.*)".*/\1/')
ARCH=$(uname -m)
if [ "$ARCH" != "x86_64" ]; then
    echo "The AppImage is built for x86_64 only (this machine is $ARCH)." >&2
    exit 1
fi

OUT_DIR="target/bundle"
APPDIR="$OUT_DIR/CursorPie.AppDir"
NAME="${CURSORPIE_APPIMAGE_NAME:-CursorPie-$VERSION-$ARCH.AppImage}"
RESULT="$OUT_DIR/$NAME"

# ---------------------------------------------------------------------------- appimagetool

TOOL_VERSION=1.9.1
TOOL_URL_DEFAULT="https://github.com/AppImage/appimagetool/releases/download/$TOOL_VERSION/appimagetool-$ARCH.AppImage"
TOOL_SHA256_DEFAULT="ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0"

sha256_of() {
    if command -v sha256sum >/dev/null 2>&1; then sha256sum "$1" | cut -d' ' -f1
    else shasum -a 256 "$1" | cut -d' ' -f1; fi
}

find_tool() {
    if [ -n "${APPIMAGETOOL:-}" ]; then
        [ -x "$APPIMAGETOOL" ] || { echo "APPIMAGETOOL=$APPIMAGETOOL is not executable" >&2; exit 1; }
        echo "$APPIMAGETOOL"; return
    fi
    if command -v appimagetool >/dev/null 2>&1; then command -v appimagetool; return; fi
    url="${CURSORPIE_APPIMAGETOOL_URL:-$TOOL_URL_DEFAULT}"
    want="${CURSORPIE_APPIMAGETOOL_SHA256:-$TOOL_SHA256_DEFAULT}"
    dir="target/appimagetool"
    file="$dir/appimagetool-$ARCH.AppImage"
    mkdir -p "$dir"
    if [ ! -x "$file" ] || [ "$(sha256_of "$file")" != "$want" ]; then
        echo "Downloading appimagetool $url" >&2
        curl --proto '=https' --tlsv1.2 -fsSL --retry 3 -o "$file.part" "$url"
        got=$(sha256_of "$file.part")
        if [ "$got" != "$want" ]; then
            rm -f "$file.part"
            echo "appimagetool: SHA-256 is $got, expected $want" >&2
            exit 1
        fi
        mv "$file.part" "$file"
        chmod +x "$file"
    fi
    echo "$file"
}

# ---------------------------------------------------------------------------- the program

if [ "${CURSORPIE_APPIMAGE_NO_BUILD:-0}" != "1" ]; then
    # shellcheck disable=SC2086
    cargo build --release ${CURSORPIE_CARGO_ARGS:-}
fi
[ -x target/release/cursorpie ] || { echo "target/release/cursorpie is missing: build first" >&2; exit 1; }

# ---------------------------------------------------------------------------- the AppDir

rm -rf "$APPDIR" "$RESULT"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/share/applications" "$APPDIR/usr/share/cursorpie"
cp target/release/cursorpie "$APPDIR/usr/bin/cursorpie"

# The desktop entry: the one of the tarball, plus the version AppImage tools show. `Exec=cursorpie`
# is what appimaged and AppImageLauncher rewrite to the file; AppRun starts the program.
{
    cat packaging/linux/cursorpie.desktop
    echo "X-AppImage-Name=CursorPie"
    echo "X-AppImage-Version=$VERSION"
} > "$APPDIR/usr/share/applications/cursorpie.desktop"
cp "$APPDIR/usr/share/applications/cursorpie.desktop" "$APPDIR/cursorpie.desktop"

# Icons: the same artwork as every other package (see package-linux.sh).
for f in assets/icons/cursorpie-*.png; do
    [ -f "$f" ] || continue
    size=$(basename "$f" .png); size=${size#cursorpie-}
    mkdir -p "$APPDIR/usr/share/icons/hicolor/${size}x${size}/apps"
    cp "$f" "$APPDIR/usr/share/icons/hicolor/${size}x${size}/apps/cursorpie.png"
done
cp assets/icons/cursorpie-256.png "$APPDIR/cursorpie.png"
cp assets/icons/cursorpie-256.png "$APPDIR/.DirIcon"

# What an AppImage cannot install by itself (it needs root or the user's shell): kept inside for
# reference, see docs/user/install.md.
cp packaging/linux/70-cursorpie.rules "$APPDIR/usr/share/cursorpie/70-cursorpie.rules"
mkdir -p "$APPDIR/usr/share/cursorpie/gnome-extension"
cp -r packaging/linux/gnome-extension/. "$APPDIR/usr/share/cursorpie/gnome-extension/"
cp LICENSE "$APPDIR/usr/share/cursorpie/LICENSE"

cat > "$APPDIR/AppRun" <<'APPRUN'
#!/bin/sh
# Starts CursorPie from inside the AppImage. The runtime sets $APPIMAGE (the file itself) and
# $APPDIR (the mount); the program reads $APPIMAGE for the login entry and the browser bridge.
HERE=$(dirname "$(readlink -f "$0")")
exec "$HERE/usr/bin/cursorpie" "$@"
APPRUN
chmod +x "$APPDIR/AppRun"

# ---------------------------------------------------------------------------- the image

TOOL=$(find_tool)
# ARCH tells appimagetool which runtime to embed. `--appimage-extract-and-run` lets the tool itself
# run where FUSE is missing (a container, a CI runner).
ARCH="$ARCH" "$TOOL" --appimage-extract-and-run --no-appstream "$APPDIR" "$RESULT"
chmod +x "$RESULT"
rm -rf "$APPDIR"
echo "Built $RESULT"
