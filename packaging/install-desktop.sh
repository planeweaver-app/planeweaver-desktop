#!/bin/sh
# Install the desktop entry and the app icons into a hicolor theme.
#
#   packaging/install-desktop.sh              # PREFIX=/usr/local
#   PREFIX=/usr packaging/install-desktop.sh  # distribution packaging
#   DESTDIR=/tmp/pkg PREFIX=/usr packaging/install-desktop.sh
#
# The binary itself is not installed here: `tools/dev/build.sh` produces it
# and whatever package or `install` step ships it must put `planeweaver` on
# PATH. `Icon=planeweaver` in the desktop entry resolves through the hicolor
# sizes installed below.
set -eu

repo=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
prefix=${PREFIX:-/usr/local}
destdir=${DESTDIR:-}
icons="$destdir$prefix/share/icons/hicolor"
apps="$destdir$prefix/share/applications"

install -Dm644 "$repo/packaging/planeweaver.desktop" "$apps/planeweaver.desktop"
install -Dm644 "$repo/assets/branding/pw_logo-padded.svg" \
    "$icons/scalable/apps/planeweaver.svg"
for size in 16 24 32; do
    install -Dm644 "$repo/assets/icons/small/$size.png" \
        "$icons/${size}x${size}/apps/planeweaver.png"
done
for size in 48 64 128 256 512 1024; do
    install -Dm644 "$repo/assets/icons/png/$size.png" \
        "$icons/${size}x${size}/apps/planeweaver.png"
done

if [ -z "$destdir" ]; then
    command -v update-desktop-database >/dev/null 2>&1 &&
        update-desktop-database "$destdir$prefix/share/applications" || true
    command -v gtk-update-icon-cache >/dev/null 2>&1 &&
        gtk-update-icon-cache -q -t -f "$icons" || true
fi
