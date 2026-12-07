#!/usr/bin/env bash
# The cargo runner for `cargo run -p pw-desktop`.
#
# Cargo builds the app, then calls this with the program and its arguments.
# For the app only, it builds the cast sender's separate workspace first, so
# the Chromecast tab works without a second manual build. Test binaries and
# every other `cargo run` are executed unchanged.
#
# Why a runner and not a build.rs: a build script cannot tell `cargo run` from
# `cargo test`, so it would rebuild tvpipe on the first test run too. A runner
# runs only when a program is executed, and the basename is enough to tell the
# app from a test harness. It is configured in .cargo/config.toml.
set -euo pipefail

root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)
program="${1:?cargo-run.sh: expected the program to run}"

case "$(basename -- "$program")" in
    planeweaver | planeweaver.exe) ;;
    *)
        exec "$@"
        ;;
esac

# The app build is already done. Ensure its separate sender workspace is
# current before the window opens; cargo is incremental when it is already
# built. build.sh owns the machine-wide lock and waits for any other cargo.
# The cargo that invoked this runner is still alive and is expected, so tell
# build.sh not to wait for its own parent.
cast_target="${PLANEWEAVER_CAST_TARGET_DIR:-$root/tools/planeweaver-cast/target}"
if [[ ! -f "$cast_target/release/planeweaver-cast" ]]; then
    printf 'cargo-run: building planeweaver-cast (first run takes a while)\n' >&2
fi
PLANEWEAVER_WAIT_IGNORE_PID="$PPID" \
    "$root/tools/dev/build.sh" --cast-only >/dev/null

exec "$@"
