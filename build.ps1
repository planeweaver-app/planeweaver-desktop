# Build the two shipped binaries on Windows in one command.
#
#   .\build.ps1
#   build.cmd        (double-click wrapper; bypasses the execution policy for
#                     that one process)
#
# The desktop application and the cast sender are separate cargo workspaces
# (docs/adr/0005-casting-protocols.md): a plain `cargo build` cannot cross
# them, so this is the Windows counterpart of tools/dev/build.sh.
#
# It runs:
#   cargo build --release --locked -p pw-desktop
#   cargo build --release --locked --manifest-path tools\planeweaver-cast\Cargo.toml
#
# The application respects CARGO_TARGET_DIR when it is set. The cast sender
# uses its own target by default (PLANEWEAVER_CAST_TARGET_DIR overrides it for
# a shared cache), so tvpipe never enters the main workspace or Cargo.lock.
# A session-local named mutex keeps two copies of this script from building at
# once. Local\ needs no SeCreateGlobalPrivilege; a single user's desktop is the
# target, so per-session serialization is enough.

$ErrorActionPreference = 'Stop'

$root = $PSScriptRoot
$mutexName = 'Local\PlaneweaverBuild'

function Invoke-Cargo {
    param(
        [Parameter(Mandatory = $true)][string]$What,
        [Parameter(Mandatory = $true)][string[]]$CargoArguments
    )

    & cargo @CargoArguments
    if ($LASTEXITCODE -ne 0) {
        throw "$What failed (cargo exit $LASTEXITCODE)."
    }
}

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    throw 'cargo was not found on PATH. Install Rust from https://rustup.rs first.'
}

$mutex = [System.Threading.Mutex]::new($false, $mutexName)
$holdsMutex = $false
try {
    try {
        $holdsMutex = $mutex.WaitOne(0)
    } catch [System.Threading.AbandonedMutexException] {
        $holdsMutex = $true
    }

    if (-not $holdsMutex) {
        Write-Host 'build.ps1: waiting for another build to finish...'
        try {
            $holdsMutex = $mutex.WaitOne()
        } catch [System.Threading.AbandonedMutexException] {
            $holdsMutex = $true
        }
    }

    Push-Location -LiteralPath $root
    try {
        Invoke-Cargo -What 'the desktop application' -CargoArguments @(
            'build', '--release', '--locked', '--quiet', '-p', 'pw-desktop'
        )

        $castTarget = if ($env:PLANEWEAVER_CAST_TARGET_DIR) {
            $env:PLANEWEAVER_CAST_TARGET_DIR
        } else {
            Join-Path $root 'tools\planeweaver-cast\target'
        }

        $savedTarget = $env:CARGO_TARGET_DIR
        try {
            $env:CARGO_TARGET_DIR = $castTarget
            Invoke-Cargo -What 'the cast sender' -CargoArguments @(
                'build', '--release', '--locked', '--quiet',
                '--manifest-path', 'tools\planeweaver-cast\Cargo.toml'
            )
        } finally {
            if ($null -eq $savedTarget) {
                Remove-Item Env:\CARGO_TARGET_DIR -ErrorAction SilentlyContinue
            } else {
                $env:CARGO_TARGET_DIR = $savedTarget
            }
        }

        $appTarget = if ($env:CARGO_TARGET_DIR) {
            $env:CARGO_TARGET_DIR
        } else {
            Join-Path $root 'target'
        }
        $app = Get-Item -LiteralPath (Join-Path $appTarget 'release\planeweaver.exe')
        $cast = Get-Item -LiteralPath (Join-Path $castTarget 'release\planeweaver-cast.exe')

        # A development run finds the decoder beside the executable. The
        # shipped Windows ZIP gets its copy from tools/dev/xwin-release.sh;
        # without one here, video is unavailable but the app still runs.
        $vendor = if ($env:PLANEWEAVER_BUILD_DIR) {
            Join-Path $env:PLANEWEAVER_BUILD_DIR 'vendor\ffmpeg'
        } else {
            Join-Path $root 'build\vendor\ffmpeg'
        }
        $decoder = Join-Path $vendor 'planeweaver-ffmpeg.exe'
        if (Test-Path -LiteralPath $decoder) {
            Copy-Item -LiteralPath $decoder -Destination (Join-Path $appTarget 'release\planeweaver-ffmpeg.exe') -Force
            Copy-Item -LiteralPath (Join-Path $vendor 'COPYING.LGPLv2.1') -Destination (Join-Path $appTarget 'release\COPYING.LGPLv2.1') -Force
            Copy-Item -LiteralPath (Join-Path $vendor 'SOURCE.txt') -Destination (Join-Path $appTarget 'release\FFMPEG-SOURCE.txt') -Force
            Write-Output ("planeweaver-ffmpeg: {0}" -f (Join-Path $appTarget 'release\planeweaver-ffmpeg.exe'))
        } else {
            Write-Host 'planeweaver: no Windows video decoder here; video is unavailable in this run.' -ForegroundColor Yellow
            Write-Host 'Build it with tools/dev/build-ffmpeg.sh --target windows (needs mingw-w64).' -ForegroundColor Yellow
        }

        Write-Output ("planeweaver: {0} ({1:N0} bytes)" -f $app.FullName, $app.Length)
        Write-Output ("planeweaver-cast: {0} ({1:N0} bytes)" -f $cast.FullName, $cast.Length)
    } finally {
        Pop-Location
    }
} finally {
    if ($holdsMutex) {
        $mutex.ReleaseMutex()
    }
    $mutex.Dispose()
}
