#!/usr/bin/env python3
"""Regenerate every raster icon from the branding SVGs.

The SVGs beside this script are the source of truth in the repository;
`pw_logo.svg` is the maintainer's logo, optimized with svgo, and the other
four are derived from it (padding, a small-size thickening, and two tiles).
Nothing here redraws the mark: it only rasterizes those files and packs the
results into the Windows and macOS containers.

Requirements: rsvg-convert and ImageMagick (`magick`). No network.

    python3 assets/branding/generate.py
"""

from __future__ import annotations

import shutil
import struct
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
BRAND = ROOT / "assets" / "branding"
ICONS = ROOT / "assets" / "icons"
WEB = ROOT / "crates" / "pw-web" / "assets"


def render(svg: Path, size: int, out: Path) -> None:
    out.parent.mkdir(parents=True, exist_ok=True)
    subprocess.run(
        ["rsvg-convert", "-w", str(size), "-h", str(size), str(svg), "-o", str(out)],
        check=True,
    )


def ico(paths: list[Path], out: Path) -> None:
    subprocess.run(["magick", *map(str, paths), str(out)], check=True)


def icns(entries: list[tuple[bytes, Path]], out: Path) -> None:
    """Pack PNGs into an ICNS.

    PNG payloads are legal for every modern type (`icp4` … `ic10`), which is
    what `iconutil` produces on current macOS. `iconutil`/`icnsutil` are not
    available on this machine, so this writes the container directly.
    """
    chunks = bytearray()
    for kind, png in entries:
        data = png.read_bytes()
        chunks += kind + struct.pack(">I", len(data) + 8) + data
    out.write_bytes(b"icns" + struct.pack(">I", len(chunks) + 8) + bytes(chunks))


def main() -> None:
    ICONS.mkdir(parents=True, exist_ok=True)
    WEB.mkdir(parents=True, exist_ok=True)

    # App icons: the mark with breathing room, transparent background.
    for size in (16, 24, 32, 48, 64, 128, 256, 512, 1024):
        render(BRAND / "pw_logo-padded.svg", size, ICONS / "png" / f"{size}.png")

    # The legible small variant, for the sizes where the full mark blobs.
    for size in (16, 24, 32):
        render(BRAND / "pw_logo-small.svg", size, ICONS / "small" / f"{size}.png")

    # Tiles and the opaque square the web and iOS masks use.
    for size in (256, 512, 1024):
        render(
            BRAND / "pw_logo-tile-light.svg",
            size,
            ICONS / "tile" / f"planeweaver-light-{size}.png",
        )
        render(
            BRAND / "pw_logo-tile-dark.svg",
            size,
            ICONS / "tile" / f"planeweaver-dark-{size}.png",
        )
    render(BRAND / "pw_logo-square.svg", 180, WEB / "apple-touch-icon.png")
    render(BRAND / "pw_logo-square.svg", 192, WEB / "icon-192.png")
    render(BRAND / "pw_logo-square.svg", 512, WEB / "icon-512.png")

    # Windows: 16-256, with the thickened mark where it matters.
    ico(
        [
            ICONS / "small" / "16.png",
            ICONS / "small" / "24.png",
            ICONS / "small" / "32.png",
            ICONS / "png" / "48.png",
            ICONS / "png" / "64.png",
            ICONS / "png" / "128.png",
            ICONS / "png" / "256.png",
        ],
        ICONS / "planeweaver.ico",
    )

    # macOS: the tile carries its own background and rounded corners.
    for size in (16, 32, 64, 128):
        render(
            BRAND / "pw_logo-tile-light.svg",
            size,
            ICONS / "tile" / f"planeweaver-light-{size}.png",
        )
    render(BRAND / "pw_logo-tile-light.svg", 32, ICONS / "tile" / "planeweaver-light-32.png")
    render(BRAND / "pw_logo-tile-light.svg", 64, ICONS / "tile" / "planeweaver-light-64.png")
    render(BRAND / "pw_logo-tile-light.svg", 128, ICONS / "tile" / "planeweaver-light-128.png")
    icns(
        [
            (b"icp4", ICONS / "tile" / "planeweaver-light-16.png"),
            (b"icp5", ICONS / "tile" / "planeweaver-light-32.png"),
            (b"icp6", ICONS / "tile" / "planeweaver-light-64.png"),
            (b"ic07", ICONS / "tile" / "planeweaver-light-128.png"),
            (b"ic08", ICONS / "tile" / "planeweaver-light-256.png"),
            (b"ic09", ICONS / "tile" / "planeweaver-light-512.png"),
            (b"ic10", ICONS / "tile" / "planeweaver-light-1024.png"),
        ],
        ICONS / "planeweaver.icns",
    )

    # Web: the stub's assets folder. `favicon.svg` is the small variant, so
    # a browser tab gets the legible mark rather than the hairlines.
    shutil.copyfile(BRAND / "pw_logo-small.svg", WEB / "favicon.svg")
    ico(
        [
            ICONS / "small" / "16.png",
            ICONS / "small" / "32.png",
            ICONS / "png" / "48.png",
        ],
        WEB / "favicon.ico",
    )


if __name__ == "__main__":
    main()
