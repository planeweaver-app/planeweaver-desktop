# Linux AppImage

**Status: built and verified with an offscreen dump; no window was opened.**
The AppImage inherits this machine's glibc, so it is not a portable binary for
older distributions.

## Command

```sh
CARGO_TARGET_DIR=/home/kioraga/Proyectos/planeweaver/target-agents \
tools/dev/appimage-release.sh
```

`--help` prints the same usage. The script builds through
[`tools/dev/cargo.sh`](../tools/dev/cargo.sh), so the build is capped and uses
the caller's `CARGO_TARGET_DIR` (default `target/`). It writes:

```text
$CARGO_TARGET_DIR/dist/planeweaver-x86_64.AppImage
```

The second run is cheap: cargo reports a no-op build and appimagetool repacks
the AppDir. The AppImage and AppDir are ignored build artifacts.

## Desktop registration

A plain launch is read-only and does not nag. To make a dock show the
Planeweaver mark and the name instead of the lowercase `planeweaver` app_id,
run the AppImage once with `--install`:

```sh
./planeweaver-x86_64.AppImage --install
./planeweaver-x86_64.AppImage --uninstall
./planeweaver-x86_64.AppImage --help
```

`--install` writes only under `$XDG_DATA_HOME` (default
`$HOME/.local/share`), needs no root and no network, and:

- copies `planeweaver.desktop` to `applications/`, with `Exec` rewritten to
  the AppImage file's **absolute** path and `%f` left as the map-file field
  code;
- copies the hicolor icons 16–1024 and the SVG;
- runs `update-desktop-database` and `gtk-update-icon-cache` when present;
- records every installed file, including cache files, in
  `$XDG_DATA_HOME/planeweaver/appimage-install.manifest`.

`--uninstall` reads that manifest, removes only its entries and empty
directories, and is safe to run twice. `--install` is idempotent: unchanged
files are not rewritten.

The X11 window icon (`WindowOptions::icon`, written as `_NET_WM_ICON`) is
unchanged. It cannot fix the dock under Wayland: Wayland has no per-window
icon property, so the compositor resolves the icon and label from the
`.desktop` file matched by the app_id `planeweaver` (and
`StartupWMClass=planeweaver`). `--install` supplies that desktop entry.

## Packaging tool without FUSE or patchelf

`appimagetool` is not installed on this machine, so the script caches the
official 1.9.1 AppImage under `$CARGO_TARGET_DIR/appimage-tools/` and verifies:

| file | version | SHA-256 |
|---|---|---|
| `appimagetool-x86_64.AppImage` | 1.9.1 | `ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0` |
| `runtime-x86_64` | type2-runtime 20251108 | `2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d` |

It runs with `--appimage-extract-and-run`, so neither FUSE nor a system
installation is needed. The runtime file is passed explicitly, so a second
run does not download it again. No binary blob is committed.

The AppDir is built file by file. `strip --strip-unneeded` is used on the
executable and the bundled libraries; `patchelf` is not needed, because
`AppRun` sets `LD_LIBRARY_PATH` to `$APPDIR/usr/lib`.

## What is inside

The AppDir contains:

- `usr/bin/planeweaver` — the stripped release binary, 58,637,832 bytes.
- `planeweaver.desktop`, `usr/share/applications/planeweaver.desktop`, the
  hicolor icons at 16/24/32/48/64/128/256/512/1024 plus the scalable SVG, and
  `planeweaver.png`/`.DirIcon`.
- `AppRun`.
- `usr/lib/` with the non-universal libraries the binary links:
  `libpipewire-0.3.so.0`, `libxcb.so.1`, `libxkbcommon.so.0`,
  `libxkbcommon-x11.so.0`, `libxcb-xkb.so.1`, `libXau.so.6`,
  `libXdmcp.so.6`.

Deliberately **not** bundled:

- glibc and its base libraries (`libc`, `libm`, `libdl`, `libpthread`,
  `librt`, the dynamic loader), and `libgcc_s`.
- The Vulkan loader and Mesa drivers. The binary finds those at runtime; the
  AppImage does not ship a GPU driver.
- Fontconfig/freetype and GTK/GLib. The app does not link them in this build;
  the system's fonts and the XDG desktop portal are used. `rfd`'s Linux path
  is the XDG portal, with zenity/kdialog only as its fallback.
- Native Wayland client libraries: this build has GPUI's X11 feature, not the
  Wayland backend. On a Wayland session it needs XWayland.
- `planeweaver-cast`: the separate cast-sender workspace with `tvpipe` is not
  part of the desktop AppImage. Build it from the repository if casting is
  needed.

## glibc floor

This binary is built against the host's glibc 2.44. `readelf --version-info`
includes `GLIBC_2.44`, so the AppImage will not start on distributions with
an older glibc. The script does not claim portability below 2.44.

## Verification on this machine

The dump path needs no window, display output change or compositor:

```sh
PLANEWEAVER_DUMP_SIZE=1280x720 \
  target-agents/dist/planeweaver-x86_64.AppImage \
  --appimage-extract-and-run --dump /tmp/opencode/appimage-proof-final/frame.png
```

Exit status 0, and it wrote:

```text
/tmp/opencode/appimage-proof-final/frame.png
PNG image data, 1280 x 720, 8-bit/color RGBA, non-interlaced
25,484 bytes
```

`--list-displays` through the AppImage also returned both outputs in this
niri session (`DP-3: 2560x1440`, `HDMI-A-1: 1080x1920`); that exercises the
platform/capture probe, not a window.

The AppImage at `target-agents/dist/planeweaver-x86_64.AppImage` is
21,666,296 bytes. `ldd` on the extracted binary with
`LD_LIBRARY_PATH=<AppDir>/usr/lib` resolves `libpipewire`,
`libxcb`, `libxkbcommon`, `libxkbcommon-x11`, `libXau`, `libXdmcp` and
`libxcb-xkb` from the AppDir; `libgcc_s`, `libm`, `libc` and the loader come
from the system.

## What is still unverified

- No windowed run under Wayland or X11 was attempted. The AppImage's X11
  linkage and both displays are observed only through `--list-displays`; a
  real window, input and the players' window remain user-confirmed.
- The dump exercised the host's Vulkan driver, not a bundled driver. A machine
  without a working Vulkan/GL loader and driver is not covered.
- glibc 2.44 is a hard floor; older distributions are not supported by this
  build.
- The cast sender is not in the AppImage, so the Chromecast tab reports it
  absent unless a user supplies it separately.
