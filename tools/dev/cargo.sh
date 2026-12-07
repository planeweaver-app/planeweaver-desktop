#!/usr/bin/env bash
# Run cargo so the machine stays usable while it works.
#
#   tools/dev/cargo.sh test -p pw-core
#   tools/dev/cargo.sh build --release -p pw-desktop
#
# Two rules are enforced here, not remembered:
#
#   * one target directory: CARGO_TARGET_DIR defaults to build/target-agents,
#     the cache every repository and worktree shares. Never the checkout's
#     own target/.
#   * one build at a time: an flock on build/build.lock. A nested cargo that
#     cargo itself starts (the cargo-run hook that builds the cast sender)
#     inherits PLANEWEAVER_LOCK_HELD and does not deadlock against its parent.
#
# The build directory can be moved with PLANEWEAVER_BUILD_DIR; the lock path
# with PLANEWEAVER_BUILD_LOCK. The cap is CARGO_BUILD_JOBS (2 unless set).
set -euo pipefail

root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)
build="${PLANEWEAVER_BUILD_DIR:-$root/build}"
lock="${PLANEWEAVER_BUILD_LOCK:-$build/build.lock}"

mkdir -p "$build"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$build/target-agents}"

if [[ "${PLANEWEAVER_LOCK_HELD:-0}" != "1" ]] && command -v flock >/dev/null 2>&1; then
    exec 9>"$lock"
    if ! flock -w 600 9; then
        printf 'cargo.sh: another build has held %s for ten minutes\n' "$lock" >&2
        exit 1
    fi
    export PLANEWEAVER_LOCK_HELD=1
fi

if ! [[ "${CARGO_BUILD_JOBS:-}" =~ ^[0-9]+$ ]]; then
    export CARGO_BUILD_JOBS=2
fi

if command -v ionice >/dev/null 2>&1; then
    exec nice -n 15 ionice -c 2 -n 7 cargo "$@"
fi
exec nice -n 15 cargo "$@"
