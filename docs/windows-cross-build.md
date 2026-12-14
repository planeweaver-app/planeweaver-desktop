# Cross-building the desktop client for Windows

**Status: the static-CRT standard release cross-build works on Linux and is
packaged as a ZIP, and the resulting `.exe` runs on native Windows 10/11: it
starts, shows a system title bar and opens the native file dialogs.** The
supported Windows build remains [`build.ps1`](../build.ps1). This page records
the cargo-xwin path, what it costs, and what is still unverified.

## Prerequisites used

- Rust 1.100.1 on Linux
- `cargo-xwin` 0.24.2 (`cargo install cargo-xwin`)
- the `x86_64-pc-windows-msvc` target (`rustup target add ...`)
- `clang-cl`, `lld-link`, `llvm-rc`, `clang`, `llvm-lib` and `llvm-ar`
- `mingw-w64` (`x86_64-w64-mingw32-gcc`), which cross-builds the ZIP's trimmed
  FFmpeg decoder; the script refuses to package a ZIP without it
- `zip` for the distributable archive
- no Docker: `cargo-xwin` downloads the MSVC CRT and Windows SDK itself

Wine and the Windows SDK's `d3dcompiler_47.dll` are only needed to regenerate
the checked-in shader bytes, not for a normal cross build.

## Command

The reproducible entry point builds the static-CRT executable and the ZIP:

```sh
CARGO_TARGET_DIR=/path/to/target tools/dev/xwin-release.sh
```

Omit `CARGO_TARGET_DIR` to build into the checkout's own `target/`.
`tools/dev/xwin-release.sh --help` prints the usage. The native Windows build
remains [`build.ps1`](../build.ps1); this is the Linux cross-release entry
point. It runs the equivalent of:

```sh
RUSTFLAGS='-C target-feature=+crt-static' \
tools/dev/cargo.sh xwin build --release --locked -p pw-desktop \
    --target x86_64-pc-windows-msvc
```

and writes `$CARGO_TARGET_DIR/dist/planeweaver-windows-x64-static.zip`.
The static build took **4 min 54 s** here; the dynamic build took
1 min 54 s because static linking changes every crate's flags. The MSVC CRT
download is about 23 s and `~/.cache/cargo-xwin` is about 1.2 GiB.

## The `windows` crate in the lock

`wgpu-hal` 30 depends on `windows ^0.62` and hands its own COM types to
`gpu-allocator`'s Direct3D 12 API. `gpu-allocator` 0.28 admits
`>=0.53, <=0.62`, so the lock has to resolve both onto the same 0.62.x. It
drifted three times (`de078b6`, `aef73a8`, `a76dc30`), each time through a
build that resolved without `--locked`: `gpu-allocator` landed on `windows`
0.61.3 while `wgpu-hal` kept 0.62.2, and the Direct3D 12 backend then failed
with ten `E0308`/`E0277` errors in `wgpu-hal/src/dx12/suballocation.rs`
("expected `ID3D12Device`, found a different `ID3D12Device`"). Nothing in
that output names the lock, so the cause had to be read out of the graph.

Two things hold the two crates together now:

- `tools/dev/xwin-release.sh` passes `--locked`, as `tools/dev/build.sh` and
  `tools/dev/appimage-release.sh` already did, so a lock that would have to be
  re-resolved fails this release instead of being quietly rewritten.
- `tools/dev/check-windows-lock.sh` reads `Cargo.lock`, compares the `windows`
  version `wgpu-hal` names with the one `gpu-allocator` names, and fails with
  both versions and the fix when they differ. `xwin-release.sh` runs it before
  the build; it also runs standalone, on a checkout or on any lock file:
  `tools/dev/check-windows-lock.sh path/to/Cargo.lock`.

`windows` 0.61.3 stays in the lock for `windows-capture` 1.5.0 and
`zed-scap`, and 0.57.0 for `sysinfo`. Neither is on the Direct3D 12 path, and
each pins its own version.

## Result

```text
$CARGO_TARGET_DIR/x86_64-pc-windows-msvc/release/planeweaver.exe
PE32+ executable for MS Windows 6.00 (GUI), x86-64, 9 sections
48,119,808 bytes
```

`llvm-readobj --file-headers` reports the subsystem the launcher needs:

```text
Subsystem: IMAGE_SUBSYSTEM_WINDOWS_GUI (0x2)
```

The ZIP is:

```text
$CARGO_TARGET_DIR/dist/planeweaver-windows-x64-static.zip
17,792,631 bytes
```

It contains `planeweaver.exe`, the trimmed `planeweaver-ffmpeg.exe` decoder,
its licence and source offer, and a short `README.txt` with the Windows 10/11
requirements, the static-CRT statement, the contents, and what is not
included. The executable was **not run**.

`llvm-readobj --coff-resources` still reports **10 resources**:

- seven `ICON` images (IDs 1–7, 1128 to 270376 bytes)
- `GROUP_ICON` (ID 14)
- `VERSIONINFO` (ID 16)
- `MANIFEST` (ID 24)

The static build removes the dynamic CRT imports. Before, the imports
included `VCRUNTIME140.dll` and six `api-ms-win-crt-*` DLLs; after, none of
those remain. The `api-ms-win-core-*` and `api-ms-win-winrt-*` imports that
remain are Windows API sets, not the C runtime. `icuuc.dll`, Direct3D 11 and
DirectComposition are still imported.

## The console and panics

The binary uses the Windows **GUI** subsystem
(`#![cfg_attr(windows, windows_subsystem = "windows")]`), so an ordinary
launch does not open a console window. The command-line faces attach to the
console that started the process before printing: `--help`, `--version`, a
parse error, `--dump`, `--list-displays`, `--capture` and `--list-extensions`.
The attachment reopens `CONOUT$`/`CONIN$` and calls `SetStdHandle`; Rust's std
queries the standard handles again on each write, so `println!`/`eprintln!`
reach the parent console. A bare GUI launch does not attach.

A panic in a GUI-subsystem process would otherwise vanish. The binary installs
a panic hook that appends the message and `file:line` to:

```text
%LOCALAPPDATA%\Planeweaver\panic.log
```

The default panic hook still runs, so a panic during a console command can
also reach the attached console. If the log cannot be created, the panic is
only as visible as the GUI subsystem allows; the file path is best-effort.

The separate `planeweaver-cast` sender keeps the console subsystem: it lives in
its own workspace under `tools/planeweaver-cast`, carries no subsystem
attribute, and is a command-line tool that prints receiver discovery and run
progress. It is not built by `tools/dev/xwin-release.sh` and is not in the ZIP;
this change does not touch it.

## What was patched, and why

Without the patch, a Linux release cross-build fails in `gpui-pre-windows`
0.3.15 before reaching the app:

```text
error: couldn't find file `.../release/build/gpui-pre-windows/.../out/shaders_bytes.rs`
  --> .../gpui-pre-windows-0.3.15/src/directx_renderer.rs:1887:5
```

Its build script compiled HLSL only when the **host** was Windows. Two
target-aware changes fix that:

1. **`tools/patches/gpui-pre-windows`**, selected through
   `[patch.crates-io]`, decides from `CARGO_CFG_TARGET_OS` and the target's
   `CARGO_CFG_DEBUG_ASSERTIONS`. A Windows host still compiles the shaders
   with `fxc` exactly as before; a non-Windows host copies the checked-in
   `shaders_bytes.rs` into `OUT_DIR`.
2. **`crates/pw-desktop/build.rs`** decides the icon from
   `CARGO_CFG_TARGET_OS` too. `winresource` is an ordinary build dependency,
   and on a Linux host it uses `llvm-rc`.

The vendored crate also adds `WS_CAPTION` to a normal window whose
`titlebar` requests the system titlebar. The app now passes
`TitlebarOptions { appears_transparent: false, title: ... }` for both the DM
window and the players' window, so the backend's `hide_title_bar` is false
and `WM_NCCALCSIZE` keeps the caption. The window's client size is unchanged:
`calculate_window_rect` and `WM_GETMINMAXINFO` include the non-client offset,
so the 1280x720 initial client and the 1000x620 minimum client still hold.

The vendored shader file is 442,443 bytes. It was generated from
`gpui-pre-windows` 0.3.15's `src/shaders.hlsl` at shader model `vs_4_1` /
`ps_4_1` and optimisation level 3, using the Windows SDK 10.0.19041
`d3dcompiler_47.dll` through Wine. Two independent compilations produced
identical constants; the checked-in file, including its provenance header,
has SHA-256
`5117033f87bb9b8c08247624d0445216996e112ce173e649e47443e1594fe14f`.
It is tied to this GPUI version's shaders; regenerate it when those change.

`tvpipe` is still absent from the main `Cargo.lock`; this change touches only
the GPUI Windows crate and the desktop build script.

## The silent sound backend

`crates/pw-desktop/src/gpui_shell/audio/none.rs` is the backend macOS and
Windows compile: no PipeWire there yet, so it reports that the platform has no
sound output. The media work gave the interface a `queued_seconds` — how much
sound waits in the ring, which the picture is held back by — in `pipewire.rs`
and asked for it from `video.rs`, but the stub never answered it. The Linux
build, which takes `pipewire.rs`, was unaffected; the cross-build stopped at:

```text
error[E0599]: no associated function or constant named `queued_seconds`
  --> crates/pw-desktop/src/gpui_shell/audio/none.rs:27:1
```

The stub now returns `0.0`, which is what a platform with no ring means:
nothing is queued, and the players' window holds its frames on the model
alone. Nothing else in the stub changed.

## Cost

| item | cost |
|---|---|
| `cargo install cargo-xwin` | 1 min 06 s |
| `~/.cache/cargo-xwin` | 1.2 GiB |
| cross target directory | about 7.6 GiB |
| static-CRT release build | 4 min 54 s cold; 1 min 05 s if the graph is built |
| ZIP | 17,792,631 bytes |
| vendored shader bytes | 442,443 bytes |

## What is still unverified

- The `.exe` starts on native Windows, its title bar and its native file
  dialogs work (confirmed by the maintainer on 2026-12-07). Still runtime
  claims: GPUI's DirectX 11 path under load, the precompiled shaders on other
  GPUs, the icon in Explorer, and casting to a receiver. The subsystem change
  to GUI, the console attach for `--help` and the panic log have not been seen
  on Windows yet.
- The ZIP's README states Windows 10 1703+ for ICU, Direct3D 11 and
  DirectComposition. That runtime floor was not tested. The import list still
  includes `icuuc.dll` and the Direct3D/Composition DLLs.
- The subsystem is now **GUI** in the PE header, so the header cannot ask for a
  console. That an ordinary launch therefore shows no console window, and that
  `--help`, `--version`, a parse error, `--dump` and `--list-displays` still
  reach the console they were started from, are runtime claims: `AttachConsole`,
  `CONOUT$`/`CONIN$` and `SetStdHandle` are exercised only by a Windows run.
- The panic log path (`%LOCALAPPDATA%\Planeweaver\panic.log`) was not written
  to on Windows here; the hook is a compile-time check.
- The static link emitted `LNK4099` warnings because the SDK's `libcmt` and
  `libvcruntime` PDBs are absent; they did not stop the link, but those CRT
  objects have no usable debug info.
- The vendored bytes come from Microsoft's `d3dcompiler_47` under Wine, not
  from `fxc.exe` on a Windows host. Their DXBC output is deterministic, but
  byte-for-byte equality with a native Windows release build was not proven.
- The patch is version-specific. It must be removed or refreshed when
  `gpui-pre-windows` changes.
- Wine and Faugus are not supported; the ZIP contains no system DLLs and no
  `planeweaver-cast`.
- The players' window borderless-fullscreen on the picked monitor, including
  two monitors at different DPI scales, is a native-Windows runtime claim:
  it was cross-compiled here, not observed on Windows.
