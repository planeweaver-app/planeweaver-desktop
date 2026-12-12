#!/usr/bin/env bash
# Build the Linux desktop release and package it as an AppImage.
#
#   CARGO_TARGET_DIR=/path/to/target tools/dev/appimage-release.sh
#   tools/dev/appimage-release.sh --help
#
# The executable and the AppImage are build artifacts under target/dist/;
# they are ignored, never committed. appimagetool is cached under
# target/appimage-tools/ and is verified against a pinned SHA-256.
set -euo pipefail

usage() {
    cat <<'EOF'
Usage: CARGO_TARGET_DIR=/path/to/target tools/dev/appimage-release.sh

Builds the desktop application with tools/dev/cargo.sh and writes:

  $CARGO_TARGET_DIR/dist/planeweaver-x86_64.AppImage

The AppImage contains planeweaver, planeweaver-cast, its desktop entry and
icons, an AppRun, and the non-universal shared libraries it links. Both
binaries inherit this machine's glibc floor; the cast sender is built from
tools/planeweaver-cast with its own lockfile.
EOF
}

case "${1:-}" in
    -h | --help)
        usage
        exit 0
        ;;
    "")
        ;;
    *)
        printf 'appimage-release: unknown argument: %s\n' "$1" >&2
        usage >&2
        exit 2
        ;;
esac

root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)
cd "$root"

# When the environment names the shared build directory, build and look for
# the artifact there; a plain clone still uses target/.
if [[ -z "${CARGO_TARGET_DIR:-}" && -n "${PLANEWEAVER_BUILD_DIR:-}" ]]; then
    export CARGO_TARGET_DIR="$PLANEWEAVER_BUILD_DIR/target-agents"
fi
if [[ -n "${CARGO_TARGET_DIR:-}" ]]; then
    target=$CARGO_TARGET_DIR
else
    target=target
fi
[[ "$target" = /* ]] || target="$root/$target"

exe="$target/release/planeweaver"
dist="$target/dist"
appdir="$target/appimage/Planeweaver.AppDir"
image="$dist/planeweaver-x86_64.AppImage"
tool_cache="$target/appimage-tools"
appimagetool="$tool_cache/appimagetool-x86_64.AppImage"
appimagetool_url=https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage
appimagetool_sha256=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
runtime="$tool_cache/runtime-x86_64"
runtime_url=https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64
runtime_sha256=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d

command -v cargo >/dev/null 2>&1 || {
    printf 'appimage-release: cargo was not found on PATH.\n' >&2
    printf 'Install Rust from https://rustup.rs first.\n' >&2
    exit 1
}
for tool in strip ldd sha256sum; do
    command -v "$tool" >/dev/null 2>&1 || {
        printf 'appimage-release: %s is required.\n' "$tool" >&2
        printf 'Install it with your distribution package manager.\n' >&2
        exit 1
    }
done

# One build per machine. Fail before starting a second cargo or a second
# release script; do not queue silently.
if command -v pgrep >/dev/null 2>&1 && pgrep -x cargo >/dev/null 2>&1; then
    printf 'appimage-release: another cargo build is already running.\n' >&2
    printf 'Wait until `pgrep -x cargo` prints nothing, then run this again.\n' >&2
    exit 1
fi

build_dir="${PLANEWEAVER_BUILD_DIR:-$root/build}"
mkdir -p "$build_dir"
lock="${PLANEWEAVER_BUILD_LOCK:-$build_dir/build.lock}"
if command -v flock >/dev/null 2>&1; then
    exec 9>"$lock"
    flock -n 9 || {
        printf 'appimage-release: another Planeweaver build script holds %s.\n' "$lock" >&2
        printf 'Wait for it to finish, then run this again.\n' >&2
        exit 1
    }
    export PLANEWEAVER_LOCK_HELD=1
fi

mkdir -p "$tool_cache" "$dist"
if [[ ! -x "$appimagetool" ]]; then
    tmp="$appimagetool.tmp"
    printf 'appimage-release: fetching appimagetool 1.9.1 into %s\n' "$tool_cache" >&2
    if command -v curl >/dev/null 2>&1; then
        curl -fL --retry 2 --max-time 300 -o "$tmp" "$appimagetool_url"
    elif command -v wget >/dev/null 2>&1; then
        wget -O "$tmp" "$appimagetool_url"
    else
        printf 'appimage-release: curl or wget is required to fetch appimagetool.\n' >&2
        exit 1
    fi
    printf '%s  %s\n' "$appimagetool_sha256" "$tmp" | sha256sum -c -
    mv "$tmp" "$appimagetool"
fi
printf '%s  %s\n' "$appimagetool_sha256" "$appimagetool" | sha256sum -c -
chmod +x "$appimagetool"

if [[ ! -f "$runtime" ]]; then
    tmp="$runtime.tmp"
    printf 'appimage-release: fetching AppImage runtime into %s\n' "$tool_cache" >&2
    if command -v curl >/dev/null 2>&1; then
        curl -fL --retry 2 --max-time 300 -o "$tmp" "$runtime_url"
    elif command -v wget >/dev/null 2>&1; then
        wget -O "$tmp" "$runtime_url"
    else
        printf 'appimage-release: curl or wget is required to fetch the AppImage runtime.\n' >&2
        exit 1
    fi
    printf '%s  %s\n' "$runtime_sha256" "$tmp" | sha256sum -c -
    mv "$tmp" "$runtime"
fi
printf '%s  %s\n' "$runtime_sha256" "$runtime" | sha256sum -c -

"$root/tools/dev/cargo.sh" build --release -p pw-desktop

[[ -f "$exe" ]] || {
    printf 'appimage-release: expected %s after the build\n' "$exe" >&2
    exit 1
}

# The Chromecast tab runs a second binary. Build it from its own workspace and
# lockfile (tvpipe must not enter the app's workspace), into that workspace's
# target so the dev `cargo run` lookup and the packaged copy are the same
# build. `--locked` keeps the tvpipe pin exact.
cast_root="$root/tools/planeweaver-cast"
cast="$cast_root/target/release/planeweaver-cast"
CARGO_TARGET_DIR="$cast_root/target" \
    "$root/tools/dev/cargo.sh" build --release --locked \
    --manifest-path "$cast_root/Cargo.toml"

[[ -f "$cast" ]] || {
    printf 'appimage-release: expected %s after the cast build\n' "$cast" >&2
    exit 1
}

rm -rf "$appdir"
mkdir -p "$appdir/usr/bin" "$appdir/usr/lib" \
    "$appdir/usr/share/applications" "$appdir/usr/share/icons/hicolor"

install -Dm755 "$exe" "$appdir/usr/bin/planeweaver"
strip --strip-unneeded "$appdir/usr/bin/planeweaver"

# Beside the app, which is where `locate_cast_tool` looks before PATH, so a
# system copy can never take the bundled sender's place.
install -Dm755 "$cast" "$appdir/usr/bin/planeweaver-cast"
strip --strip-unneeded "$appdir/usr/bin/planeweaver-cast"

install -Dm644 packaging/planeweaver.desktop \
    "$appdir/usr/share/applications/planeweaver.desktop"
install -Dm644 packaging/planeweaver.desktop "$appdir/planeweaver.desktop"

install -Dm644 assets/branding/pw_logo-padded.svg \
    "$appdir/usr/share/icons/hicolor/scalable/apps/planeweaver.svg"
for size in 16 24 32; do
    install -Dm644 "assets/icons/small/$size.png" \
        "$appdir/usr/share/icons/hicolor/${size}x${size}/apps/planeweaver.png"
done
for size in 48 64 128 256 512 1024; do
    install -Dm644 "assets/icons/png/$size.png" \
        "$appdir/usr/share/icons/hicolor/${size}x${size}/apps/planeweaver.png"
done
install -Dm644 assets/icons/png/256.png "$appdir/planeweaver.png"
install -Dm644 assets/icons/png/256.png "$appdir/.DirIcon"

install -Dm755 packaging/AppRun "$appdir/AppRun"

# The trimmed decoder, its licence and the source offer travel with the
# AppDir. The AppRun names it absolutely; nothing about video depends on a
# system FFmpeg being on PATH.
"$root/tools/dev/build-ffmpeg.sh"
# `build_dir` above already resolves the environment's value or `$root/build`
# (`set -u` made reading the variable unguarded a hard error on a CI runner).
decoder_dir="$build_dir/vendor/ffmpeg"
install -Dm755 "$decoder_dir/planeweaver-ffmpeg" \
    "$appdir/usr/lib/planeweaver/planeweaver-ffmpeg"
# Beside the decoder as well as in the documentation directory: the licence
# and the source offer travel with the file they describe.
install -Dm644 "$decoder_dir/COPYING.LGPLv2.1" \
    "$appdir/usr/share/doc/planeweaver/COPYING.LGPLv2.1"
install -Dm644 "$decoder_dir/SOURCE.txt" \
    "$appdir/usr/share/doc/planeweaver/FFMPEG-SOURCE.txt"
install -Dm644 "$decoder_dir/COPYING.LGPLv2.1" \
    "$appdir/usr/lib/planeweaver/COPYING.LGPLv2.1"
install -Dm644 "$decoder_dir/SOURCE.txt" \
    "$appdir/usr/lib/planeweaver/FFMPEG-SOURCE.txt"

# Bundle the libraries that are not part of glibc or the always-present base
# system. libvulkan, Mesa drivers, X11/Wayland servers and fontconfig are left
# to the host; the AppImage does not ship glibc or a GPU driver.
is_system_library() {
    case "$1" in
        libc.so.* | libm.so.* | libdl.so.* | libpthread.so.* | librt.so.* | \
            libgcc_s.so.* | ld-linux*) return 0 ;;
        *) return 1 ;;
    esac
}

bundle_library() {
    local path=$1 name
    [ -n "$path" ] || return 0
    name=$(basename -- "$path")
    is_system_library "$name" && return 0
    [ -e "$appdir/usr/lib/$name" ] && return 0
    install -Dm755 "$path" "$appdir/usr/lib/$name"
    strip --strip-unneeded "$appdir/usr/lib/$name" 2>/dev/null || true
    while IFS= read -r dependency; do
        bundle_library "$dependency"
    done < <(ldd "$path" 2>/dev/null | awk '/=> \// { print $3 }')
}

while IFS= read -r library; do
    bundle_library "$library"
done < <(ldd "$exe" | awk '/=> \// { print $3 }')

rm -f "$image"
ARCH=x86_64 "$appimagetool" --appimage-extract-and-run -n --comp zstd \
    --runtime-file "$runtime" "$appdir" "$image"

printf 'appimage-release: %s (%s bytes)\n' "$image" "$(stat -c %s "$image")"
