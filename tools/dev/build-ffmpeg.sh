#!/usr/bin/env bash
# Build Planeweaver's trimmed, LGPL video decoder.
#
#   tools/dev/build-ffmpeg.sh                  # the host (Linux) runner
#   tools/dev/build-ffmpeg.sh --target windows # the Windows ZIP's runner
#
# It downloads FFmpeg from the pinned release, verifies the archive, builds
# only the parts a presentation needs, links the small front end in
# packaging/ffmpeg-runner.c against the static libraries, strips it and
# writes, under $PLANEWEAVER_BUILD_DIR/vendor/ffmpeg/:
#
#   planeweaver-ffmpeg[.exe]   the decoder the application starts
#   COPYING.LGPLv2.1           FFmpeg's licence
#   SOURCE.txt                 version, checksum, configure line and the
#                              exact command that rebuilds it
#
# The Windows build needs an x86_64-w64-mingw32 cross compiler; nothing else
# on this machine provides one, so that target fails with a sentence rather
# than quietly producing a ZIP without video.
set -euo pipefail

version=7.1.1
tarball_url="https://ffmpeg.org/releases/ffmpeg-$version.tar.xz"
tarball_sha256=733984395e0dbbe5c046abda2dc49a5544e7e0e1e2366bba849222ae9e3a03b1

usage() {
    cat <<'EOF'
Usage: tools/dev/build-ffmpeg.sh [--target linux|windows] [--force]

Builds the trimmed LGPL decoder the players' window runs as a subprocess.
The result is written under $PLANEWEAVER_BUILD_DIR/vendor/ffmpeg/ and is a
build artifact: it is never committed. --force rebuilds even when the
decoder is already there.
EOF
}

target=linux
force=0
while (( $# > 0 )); do
    case "$1" in
        --target)
            shift
            target=${1:-}
            ;;
        --force)
            force=1
            ;;
        -h | --help)
            usage
            exit 0
            ;;
        *)
            printf 'build-ffmpeg: unknown argument: %s\n' "$1" >&2
            usage >&2
            exit 2
            ;;
    esac
    shift
done
case "$target" in
    linux) binary_name=planeweaver-ffmpeg ;;
    windows) binary_name=planeweaver-ffmpeg.exe ;;
    *)
        printf 'build-ffmpeg: --target must be linux or windows\n' >&2
        exit 2
        ;;
esac

root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)
build_dir="${PLANEWEAVER_BUILD_DIR:-$root/build}"
vendor="$build_dir/vendor/ffmpeg"
source_dir="$vendor/ffmpeg-$version"
build_subdir="$vendor/build-$target"
decoder="$vendor/$binary_name"

if [[ -x "$decoder" && "$force" == 0 ]]; then
    printf 'build-ffmpeg: %s is already there\n' "$decoder"
    exit 0
fi

# One build per machine, like tools/dev/build.sh. A release script that
# already holds the lock sets PLANEWEAVER_LOCK_HELD.
if [[ "${PLANEWEAVER_LOCK_HELD:-0}" != "1" ]] && command -v flock >/dev/null 2>&1; then
    mkdir -p "$build_dir"
    exec 9>"${PLANEWEAVER_BUILD_LOCK:-$build_dir/build.lock}"
    flock -w 600 9 || {
        printf 'build-ffmpeg: another build holds the lock\n' >&2
        exit 1
    }
    export PLANEWEAVER_LOCK_HELD=1
fi

for tool in curl sha256sum tar make; do
    command -v "$tool" >/dev/null 2>&1 || {
        printf 'build-ffmpeg: %s is required\n' "$tool" >&2
        exit 1
    }
done

mkdir -p "$vendor"
tarball="${PLANEWEAVER_FFMPEG_TARBALL:-$vendor/ffmpeg-$version.tar.xz}"
if [[ ! -f "$tarball" ]]; then
    printf 'build-ffmpeg: downloading FFmpeg %s\n' "$version"
    curl -fL --retry 3 -o "$tarball.part" "$tarball_url"
    mv "$tarball.part" "$tarball"
fi
printf '%s  %s\n' "$tarball_sha256" "$tarball" | sha256sum -c -

if [[ ! -d "$source_dir" ]]; then
    tar -C "$vendor" -xf "$tarball"
fi

if [[ "$target" == windows ]]; then
    cross=x86_64-w64-mingw32-
    command -v "${cross}gcc" >/dev/null 2>&1 || {
        printf 'build-ffmpeg: %s is required for the Windows decoder.\n' "${cross}gcc" >&2
        printf 'Install mingw-w64, then run this again. The Windows ZIP refuses to build\n' >&2
        printf 'without the decoder so video is never silently missing there.\n' >&2
        exit 1
    }
    configure_target=(--target-os=mingw32 --arch=x86_64 --cross-prefix="$cross" --enable-w32threads)
    cc="${CC:-${cross}gcc}"
    stripper="${cross}strip"
    link_libs=(-lm -lws2_32 -lbcrypt -lsecur32 -luuid -lole32 -static -static-libgcc)
else
    configure_target=()
    cc="${CC:-cc}"
    stripper=strip
    link_libs=(-lm -lpthread)
fi

mkdir -p "$build_subdir"
cd "$build_subdir"
# The exact build: only the file protocol, MP4/MOV and Matroska/WebM
# demuxers; H.264/HEVC/VP8/VP9 for the picture and AAC/Opus/Vorbis/MP3 for the
# sound; their parsers; swscale for the picture and swresample for the sound.
# No encoders, no filters, no network, no GPL components.
"$source_dir/configure" \
    --prefix="$vendor/install-$target" \
    --disable-everything \
    --disable-autodetect \
    --disable-network \
    --disable-doc --disable-htmlpages --disable-manpages --disable-podpages --disable-txtpages \
    --disable-debug \
    --disable-shared --enable-static \
    --enable-small \
    --disable-x86asm \
    --disable-programs \
    --enable-protocol=file \
    --enable-demuxer=mov,matroska \
    --enable-decoder=h264,hevc,vp8,vp9,aac,opus,vorbis,mp3 \
    --enable-parser=h264,hevc,vp8,vp9,aac,mpegaudio,vorbis \
    --enable-bsf=vp9_superframe \
    --enable-swscale --enable-swresample --disable-avfilter \
    "${configure_target[@]}" \
    > configure.log 2>&1 || {
        tail -20 configure.log >&2
        exit 1
    }
make -j"${CARGO_BUILD_JOBS:-4}" > build.log 2>&1 || {
    tail -20 build.log >&2
    exit 1
}

"$cc" -O2 -I"$source_dir" -I"$build_subdir" \
    -o "$decoder" "$root/packaging/ffmpeg-runner.c" \
    "$build_subdir/libavformat/libavformat.a" \
    "$build_subdir/libavcodec/libavcodec.a" \
    "$build_subdir/libswresample/libswresample.a" \
    "$build_subdir/libswscale/libswscale.a" \
    "$build_subdir/libavutil/libavutil.a" \
    "${link_libs[@]}"
"$stripper" "$decoder" 2>/dev/null || true

install -m644 "$source_dir/COPYING.LGPLv2.1" "$vendor/COPYING.LGPLv2.1"
cat >"$vendor/SOURCE.txt" <<EOF
FFmpeg $version, LGPL version 2.1 or later
===========================================

This is Planeweaver's trimmed decoder, built from the official source:

  $tarball_url
  sha256 $tarball_sha256

Configure line (no GPL components, no encoders, no filters, no network):

  --disable-everything --disable-autodetect --disable-network
  --disable-doc --disable-htmlpages --disable-manpages --disable-podpages
  --disable-txtpages --disable-debug --disable-shared --enable-static
  --enable-small --disable-x86asm --disable-programs
  --enable-protocol=file --enable-demuxer=mov,matroska
  --enable-decoder=h264,hevc,vp8,vp9,aac,opus,vorbis,mp3
  --enable-parser=h264,hevc,vp8,vp9,aac,mpegaudio,vorbis
  --enable-bsf=vp9_superframe
  --enable-swscale --enable-swresample --disable-avfilter

The decoder front end is Planeweaver's own source:

  packaging/ffmpeg-runner.c

Rebuild everything, including the front end, with:

  tools/dev/build-ffmpeg.sh --force

FFmpeg's licence is beside this notice as COPYING.LGPLv2.1. The full
corresponding source for this build is the tarball named above; the build
script above reproduces the binary from it.
EOF

printf 'build-ffmpeg: %s (%s bytes)\n' "$decoder" "$(stat -c %s "$decoder")"
