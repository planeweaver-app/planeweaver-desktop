#!/usr/bin/env bash
# Build the two shipped binaries in one command.
#
#   tools/dev/build.sh
#   tools/dev/build.sh --cast-only   (the cargo runner's first-run step)
#
# The desktop application and the cast sender live in two cargo workspaces
# (docs/adr/0005-casting-protocols.md): a plain `cargo build` cannot cross
# them, so this is the documented default build. It runs the application build
# first, then the cast tool's own build, both through tools/dev/cargo.sh so the
# machine stays usable: capped jobs, low priority, idle disk I/O.
#
# Both builds are --locked --quiet and run through tools/dev/cargo.sh, which
# caps jobs (CARGO_BUILD_JOBS=2 unless already set), lowers priority and asks
# for idle disk I/O. With a warm cargo cache they do not touch the network; a
# fresh clone fetches its dependencies on the first run.
#
# The application keeps whatever CARGO_TARGET_DIR the caller uses (a normal
# checkout gets target/release/planeweaver; agents point it at target-agents).
# The cast tool uses its own target by default, so tvpipe's existing cache is
# reused and the artifact is
# tools/planeweaver-cast/target/release/planeweaver-cast. Its separate
# workspace and lockfile stay exactly that: tvpipe never enters Cargo.lock.
set -euo pipefail

cast_only=0
# `--locked` is accepted because every cargo call below already passes it;
# release scripts and the agent release gate spell it out, so the command
# they read and the command that runs are the same one.
while (( $# > 0 )); do
    case "$1" in
        --cast-only)
            cast_only=1
            ;;
        --locked)
            ;;
        *)
            printf 'build.sh: unknown argument: %s\n' "$1" >&2
            exit 2
            ;;
    esac
    shift
done

root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)
build_dir="${PLANEWEAVER_BUILD_DIR:-$root/build}"
mkdir -p "$build_dir"
lock="${PLANEWEAVER_BUILD_LOCK:-$build_dir/build.lock}"
ignore_pid="${PLANEWEAVER_WAIT_IGNORE_PID:-}"

# One build per machine. cargo.sh caps the jobs; this keeps two invocations of
# this script, or of another agent's copy of it, from running at once. flock
# releases the lock when the process dies; the mkdir fallback (macOS without
# util-linux) removes a lock left by a dead PID.
if [[ "${PLANEWEAVER_LOCK_HELD:-0}" == "1" ]]; then
    : # the cargo wrapper that started us already holds the machine lock
elif command -v flock >/dev/null 2>&1; then
    exec 9>"$lock"
    flock 9
    export PLANEWEAVER_LOCK_HELD=1
else
    while ! mkdir "$lock.d" 2>/dev/null; do
        if [[ -f "$lock.d/pid" ]]; then
            pid=$(cat "$lock.d/pid" 2>/dev/null || true)
            if [[ -n "$pid" ]] && ! kill -0 "$pid" 2>/dev/null; then
                rm -rf "$lock.d"
                continue
            fi
        fi
        printf 'build.sh: waiting for another build (lock %s)\n' "$lock.d" >&2
        sleep 2
    done
    printf '%s\n' "$$" >"$lock.d/pid"
    trap 'rm -rf "$lock.d"' EXIT
fi

# A cargo someone else started does not take the lock. Wait it out rather
# than adding jobs to the machine. The cargo runner passes the parent cargo it
# is running under, so a `cargo run` does not wait for itself.
wait_for_idle() {
    if ! command -v pgrep >/dev/null 2>&1; then
        return 0
    fi
    while :; do
        busy=0
        while read -r pid; do
            [[ -n "$ignore_pid" && "$pid" == "$ignore_pid" ]] && continue
            busy=1
        done < <(pgrep -x cargo 2>/dev/null || true)
        (( busy == 0 )) && break
        printf 'build.sh: waiting for another cargo build to finish\n' >&2
        sleep 2
    done
}

# The application. The binary is unchanged: -p pw-desktop's [[bin]] name.
if (( cast_only == 0 )); then
    wait_for_idle
    "$root/tools/dev/cargo.sh" build --release --locked --quiet \
        --manifest-path "$root/Cargo.toml" -p pw-desktop
fi

# The cast sender. Force its own target directory even when the caller exports
# CARGO_TARGET_DIR for the main workspace, so this reuses the tvpipe cache
# that is already there instead of rebuilding it under target-agents.
# PLANEWEAVER_CAST_TARGET_DIR may name an existing cache from another
# checkout (an absolute path); it must be the exact path cargo saw, not a
# symlink to it, or the fingerprints stop matching and everything rebuilds.
cast_target="${PLANEWEAVER_CAST_TARGET_DIR:-$root/tools/planeweaver-cast/target}"
wait_for_idle
(
    unset CARGO_TARGET_DIR
    export CARGO_TARGET_DIR="$cast_target"
    "$root/tools/dev/cargo.sh" build --release --locked --quiet \
        --manifest-path "$root/tools/planeweaver-cast/Cargo.toml"
)

if (( cast_only == 0 )); then
    app_target="${CARGO_TARGET_DIR:-${PLANEWEAVER_BUILD_DIR:-$root/build}/target-agents}"
    printf 'planeweaver: %s\n' "$app_target/release/planeweaver"
fi
printf 'planeweaver-cast: %s\n' "$cast_target/release/planeweaver-cast"
