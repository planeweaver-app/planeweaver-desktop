#!/usr/bin/env bash
# Refuse a Cargo.lock whose Windows bindings disagree.
#
#   tools/dev/check-windows-lock.sh              # this checkout's Cargo.lock
#   tools/dev/check-windows-lock.sh path/to/Cargo.lock
#
# wgpu-hal's Direct3D 12 backend hands its own `windows` COM types to
# gpu-allocator's D3D12 API. The two crates therefore have to resolve the
# `windows` crate to the same version; when they do not, `cargo xwin build`
# stops with ten E0308/E0277 errors in wgpu-hal/src/dx12/suballocation.rs
# ("expected `ID3D12Device`, found a different `ID3D12Device`").
#
# The lock has drifted this way three times (de078b6, aef73a8, a76dc30): a
# build that did not pass --locked resolved gpu-allocator onto an older
# `windows` than wgpu-hal requires, and nothing noticed until a release.
# xwin-release.sh runs this before it builds, so the release says what is
# wrong instead of pointing at wgpu-hal's backend source.
set -euo pipefail

case "${1:-}" in
    -h | --help)
        sed -n '2,17p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
        exit 0
        ;;
    "") lock="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)/Cargo.lock" ;;
    *) lock="$1" ;;
esac

[[ -f "$lock" ]] || {
    printf 'check-windows-lock: %s does not exist\n' "$lock" >&2
    exit 2
}

# Each `[[package]]` block names the versions it depends on; the `windows`
# crate appears as `"windows 0.62.2"` in that dependency list. Read the one
# version wgpu-hal names and the one gpu-allocator names.
read -r hal_version gpu_allocator_version < <(awk '
    /^\[\[package\]\]$/ { package = ""; next }
    /^name = "/ {
        package = $0
        sub(/^name = "/, "", package)
        sub(/"$/, "", package)
        next
    }
    package == "wgpu-hal" && /^ "windows [0-9]/ {
        version = $0
        sub(/^ "windows /, "", version)
        sub(/"?,?$/, "", version)
        if (hal == "") hal = version
    }
    package == "gpu-allocator" && /^ "windows [0-9]/ {
        version = $0
        sub(/^ "windows /, "", version)
        sub(/"?,?$/, "", version)
        if (allocator == "") allocator = version
    }
    END { printf "%s %s\n", hal, allocator }
' "$lock")

[[ -n "$hal_version" ]] || {
    printf 'check-windows-lock: %s has no wgpu-hal package depending on windows\n' "$lock" >&2
    exit 1
}
[[ -n "$gpu_allocator_version" ]] || {
    printf 'check-windows-lock: %s has no gpu-allocator package depending on windows\n' "$lock" >&2
    exit 1
}

if [[ "$hal_version" == "$gpu_allocator_version" ]]; then
    printf 'check-windows-lock: wgpu-hal and gpu-allocator both use windows %s\n' "$hal_version"
    exit 0
fi

{
printf 'check-windows-lock: the Windows bindings in Cargo.lock disagree.\n'
printf '\n'
printf '  wgpu-hal       -> windows %s\n' "$hal_version"
printf '  gpu-allocator  -> windows %s\n' "$gpu_allocator_version"
printf '\n'
cat <<'EOF'
wgpu-hal's Direct3D 12 backend passes its own `windows` types to
gpu-allocator's D3D12 API, so both have to resolve the same `windows` crate.
Two versions make the Windows build fail with ten E0308/E0277 errors in
wgpu-hal/src/dx12/suballocation.rs, not with anything that names this file.

Fix the lock, not the crate: gpu-allocator 0.28 admits `>=0.53, <=0.62`, so
its `windows` edge may point at wgpu-hal's version. Set that edge in the
gpu-allocator [[package]] block of Cargo.lock, then confirm the lock is the
one cargo would write:

  tools/dev/cargo.sh metadata --locked >/dev/null

A build without --locked is how this drifted (de078b6, aef73a8, a76dc30).
EOF
} >&2
exit 1
