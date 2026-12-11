#!/usr/bin/env bash
# Build the static-CRT Windows x64 release and package it.
#
#   CARGO_TARGET_DIR=/path/to/target tools/dev/xwin-release.sh
#   tools/dev/xwin-release.sh --help
#
# The build goes through tools/dev/cargo.sh with cargo-xwin. The ZIP and the
# executable are build artifacts: they are ignored, never committed.
set -euo pipefail

usage() {
    cat <<'EOF'
Usage: CARGO_TARGET_DIR=/path/to/target tools/dev/xwin-release.sh

Builds the static-CRT Windows x64 desktop application with cargo-xwin and
writes:

  $CARGO_TARGET_DIR/dist/planeweaver-windows-x64-static.zip

Requires cargo-xwin, the x86_64-pc-windows-msvc Rust target and zip. The
default CARGO_TARGET_DIR is target/. Run with --help for this text.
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
        printf 'xwin-release: unknown argument: %s\n' "$1" >&2
        usage >&2
        exit 2
        ;;
esac

root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)
cd "$root"

command -v cargo >/dev/null 2>&1 || {
    printf 'xwin-release: cargo was not found on PATH.\n' >&2
    printf 'Install Rust from https://rustup.rs first.\n' >&2
    exit 1
}
command -v cargo-xwin >/dev/null 2>&1 || {
    printf 'xwin-release: cargo-xwin is not installed.\n' >&2
    printf 'Install it with:\n  tools/dev/cargo.sh install cargo-xwin --locked\n' >&2
    exit 1
}
if ! rustup target list --installed 2>/dev/null | grep -qx 'x86_64-pc-windows-msvc'; then
    printf 'xwin-release: the x86_64-pc-windows-msvc Rust target is missing.\n' >&2
    printf 'Add it with:\n  rustup target add x86_64-pc-windows-msvc\n' >&2
    exit 1
fi
command -v zip >/dev/null 2>&1 || {
    printf 'xwin-release: zip is required to make the distributable archive.\n' >&2
    printf 'Install it with your package manager, for example: sudo apt install zip\n' >&2
    exit 1
}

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

exe="$target/x86_64-pc-windows-msvc/release/planeweaver.exe"
dist="$target/dist"
zip="$dist/planeweaver-windows-x64-static.zip"

# One build per machine, like tools/dev/build.sh. Fail before starting a
# second cargo or a second release script; do not queue silently.
if command -v pgrep >/dev/null 2>&1 && pgrep -x cargo >/dev/null 2>&1; then
    printf 'xwin-release: another cargo build is already running.\n' >&2
    printf 'Wait until `pgrep -x cargo` prints nothing, then run this again.\n' >&2
    exit 1
fi

build_dir="${PLANEWEAVER_BUILD_DIR:-$root/build}"
mkdir -p "$build_dir"
lock="${PLANEWEAVER_BUILD_LOCK:-$build_dir/build.lock}"
if command -v flock >/dev/null 2>&1; then
    exec 9>"$lock"
    flock -n 9 || {
        printf 'xwin-release: another Planeweaver build script holds %s.\n' "$lock" >&2
        printf 'Wait for it to finish, then run this again.\n' >&2
        exit 1
    }
    export PLANEWEAVER_LOCK_HELD=1
fi

# The lock has to be the one cargo would write, and its two Direct3D 12 crates
# have to agree on the `windows` crate. A re-resolve here once left
# gpu-allocator on an older `windows` than wgpu-hal's, and the backend failed
# with ten E0308/E0277 errors that name wgpu-hal's source, never the lock.
# Say the two versions before the build instead of after it.
"$root/tools/dev/check-windows-lock.sh" "$root/Cargo.lock"

# debuginfo = 0 is the release default; it is spelled out because the flag
# also has to hold for any dependency that would otherwise carry debug info
# into the 7.6 GiB cross target, which CI never caches.
RUSTFLAGS='-C target-feature=+crt-static -C debuginfo=0' \
    "$root/tools/dev/cargo.sh" xwin build --release --locked -p pw-desktop \
    --target x86_64-pc-windows-msvc

[[ -f "$exe" ]] || {
    printf 'xwin-release: expected %s after the build\n' "$exe" >&2
    exit 1
}

# The ZIP carries the same trimmed video decoder as the AppImage, so a
# Windows player can present video too. The build needs mingw-w64; this
# script refuses to make a ZIP without it rather than shipping silent video.
decoder_root="${PLANEWEAVER_BUILD_DIR:-$root/build}/vendor/ffmpeg"
decoder="$decoder_root/planeweaver-ffmpeg.exe"
if [[ ! -f "$decoder" ]]; then
    "$root/tools/dev/build-ffmpeg.sh" --target windows
fi
for file in "$decoder" "$decoder_root/COPYING.LGPLv2.1" "$decoder_root/SOURCE.txt"; do
    [[ -f "$file" ]] || {
        printf 'xwin-release: the Windows decoder is incomplete: %s is missing\n' "$file" >&2
        exit 1
    }
done

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT

cp "$exe" "$stage/planeweaver.exe"
cp "$decoder" "$stage/planeweaver-ffmpeg.exe"
cp "$decoder_root/COPYING.LGPLv2.1" "$stage/COPYING.LGPLv2.1"
cp "$decoder_root/SOURCE.txt" "$stage/FFMPEG-SOURCE.txt"
cat >"$stage/README.txt" <<'EOF'
Planeweaver - Windows 10/11 x64
================================

Requirements
- Windows 10 version 1703 (Creators Update) or later, x64.
  The app uses ICU, Direct3D 11 and DirectComposition.
- A Direct3D 11 capable GPU and driver.
- No Visual C++ Redistributable is needed: the MSVC runtime is statically
  linked into planeweaver.exe.

Contents
- planeweaver.exe
- planeweaver-ffmpeg.exe: the trimmed LGPL FFmpeg decoder video needs. It is
  started as a separate process; the players' window stays silent.
- COPYING.LGPLv2.1 and FFMPEG-SOURCE.txt: its licence and source offer.

Console
- An ordinary launch opens no console window.
- From cmd or PowerShell, `planeweaver.exe --help`, `--dump` and
  `--list-displays` print into that window.
- A panic is appended to %LOCALAPPDATA%\Planeweaver\panic.log.

Not included
- No Windows system DLLs.
- The separate planeweaver-cast tool is not included.
- Wine and Faugus are not supported.
- This executable was cross-built on Linux with cargo-xwin; it has not been
  run on Windows here, so runtime behaviour is unverified.
EOF

mkdir -p "$dist"
rm -f "$zip"
(cd "$stage" && zip -q -X "$zip" planeweaver.exe planeweaver-ffmpeg.exe \
    COPYING.LGPLv2.1 FFMPEG-SOURCE.txt README.txt)

printf 'xwin-release: %s (%s bytes)\n' "$zip" "$(stat -c %s "$zip")"
