#!/usr/bin/env python3
"""Vendor the campaign icon presets from Tabler Icons.

The presets are not drawn or generated here: each file is fetched byte for
byte from a pinned Tabler Icons release and checked against the SHA-256 in
`sources.json`. The SVG is the shipped asset; the app tints it with the
theme's ink, so one file works on every theme at any size.

The fetch is a one-time vendoring step, not a build step. Once the files are
committed, `--check` proves they still match the lock without a network:

    python3 tools/dev/vendor-campaign-icons.py --check

A normal run re-fetches the pinned URLs and rewrites the SVGs, which is how a
Tabler bump is made: change `sources.json` first, then run this script.

Pinned source: https://cdn.jsdelivr.net/npm/@tabler/icons@3.57.0/
Licence: MIT, https://github.com/tabler/tabler-icons/blob/v3.57.0/LICENSE
"""

from __future__ import annotations

import argparse
import hashlib
import json
import sys
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
ICON_DIRECTORY = ROOT / "assets" / "campaign-icons"
LOCK = ICON_DIRECTORY / "sources.json"
TIMEOUT_SECONDS = 30


def load_lock() -> dict:
    with LOCK.open(encoding="utf-8") as handle:
        return json.load(handle)


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def fetch(url: str) -> bytes:
    request = urllib.request.Request(url, headers={"User-Agent": "planeweaver-vendor"})
    with urllib.request.urlopen(request, timeout=TIMEOUT_SECONDS) as response:
        return response.read()


def check(lock: dict) -> int:
    failures = 0
    for entry in lock["icons"]:
        path = ICON_DIRECTORY / f"{entry['preset']}.svg"
        if not path.is_file():
            print(f"MISSING  {path.relative_to(ROOT)}")
            failures += 1
            continue
        actual = digest(path.read_bytes())
        if actual != entry["sha256"]:
            print(
                f"MISMATCH {path.relative_to(ROOT)}: "
                f"{actual} != {entry['sha256']}"
            )
            failures += 1
        else:
            print(f"ok       {path.relative_to(ROOT)}  {actual}")
    return 1 if failures else 0


def vendor(lock: dict) -> int:
    ICON_DIRECTORY.mkdir(parents=True, exist_ok=True)
    failures = 0
    for entry in lock["icons"]:
        destination = ICON_DIRECTORY / f"{entry['preset']}.svg"
        try:
            data = fetch(entry["url"])
        except urllib.error.URLError as error:
            print(f"FAILED   {entry['url']}: {error}", file=sys.stderr)
            failures += 1
            continue
        actual = digest(data)
        if actual != entry["sha256"]:
            print(
                f"MISMATCH {entry['url']}: {actual} != {entry['sha256']}",
                file=sys.stderr,
            )
            failures += 1
            continue
        # Write only after the checksum matches, so a broken download never
        # replaces a good file. Bytes are upstream's, untouched.
        destination.write_bytes(data)
        print(
            f"vendored assets/campaign-icons/{destination.name}  "
            f"({entry['icon']}, {len(data)} bytes, {actual})"
        )
    return 1 if failures else 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--check",
        action="store_true",
        help="verify the committed SVGs against sources.json, without a network",
    )
    arguments = parser.parse_args()
    lock = load_lock()
    return check(lock) if arguments.check else vendor(lock)


if __name__ == "__main__":
    sys.exit(main())
