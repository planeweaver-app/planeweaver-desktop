# Linux AppImage

**Status: built; the release gate is an offscreen dump, and video was
verified by running the AppImage in a nested compositor with the players'
window open.** The AppImage inherits this machine's glibc, so it is not a
portable binary for older distributions.

## Command

```sh
CARGO_TARGET_DIR=/path/to/target tools/dev/appimage-release.sh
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

- `usr/bin/planeweaver` — the stripped release binary, 62,892,936 bytes.
- `usr/bin/planeweaver-cast` — the stripped release sender from
  `tools/planeweaver-cast`, built with that workspace's own lockfile. It is
  beside the app on purpose: `locate_cast_tool` looks there before PATH, so
  the Chromecast tab uses the bundled sender and a system copy cannot shadow
  it.
- `usr/lib/planeweaver/planeweaver-ffmpeg` — the trimmed static LGPL
  decoder video is played through, 2,686,176 bytes. `AppRun` names it with
  `PLANEWEAVER_FFMPEG`, so a system FFmpeg can never shadow it.
- `usr/lib/planeweaver/COPYING.LGPLv2.1` and
  `usr/lib/planeweaver/FFMPEG-SOURCE.txt` — its licence and the source offer,
  beside the decoder, with copies in `usr/share/doc/planeweaver/`. The notice
  carries the exact configure line and rebuild command.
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
- The Wayland client library: both GPUI's X11 and Wayland backends are
  compiled into this build (`wayland` and `x11` features), so with
  `WAYLAND_DISPLAY` set it uses native Wayland and on X11 or XWayland it uses
  X11. GPUI's Wayland backend loads `libwayland-client.so.0` at runtime with
  `dlopen`; the AppImage neither links nor bundles it, so the Wayland session's
  system copy is required (it is absent from `usr/lib`).

## Video decoder

The players' window plays video by starting `planeweaver-ffmpeg`, a separate
process linked statically against a deliberately trimmed FFmpeg 7.1.1
(LGPL 2.1, no GPL components; H.264/HEVC/VP8/VP9 with AAC/Opus/Vorbis/MP3;
MP4/MOV and Matroska/WebM). It is not linked into the application and it is
not on `PATH`; the `AppRun` exports its absolute AppDir path as
`PLANEWEAVER_FFMPEG`. A presented video's sound is decoded there as well and
played by the application through PipeWire, which the package already links
for capture, so the sound adds no library to this bundle.

The build is `tools/dev/build-ffmpeg.sh`; it downloads the pinned source
archive, verifies its sha256, builds the libraries and writes the runner,
`COPYING.LGPLv2.1` and `SOURCE.txt`. `appimage-release.sh` calls it before
repacking, so a release built from a clean checkout carries all four.

The AppImage measures **28,944,888 bytes** with this decoder. The same tree
with the previous, picture-only decoder gives **28,649,976 bytes**, so the
sound costs **294,912 bytes (0.28 MiB)** in the bundle, and with no decoder at
all **27,662,840 bytes**. `docs/media.md` has the measurements, the coverage
and the gaps.

The cast sender is an ordinary host binary that shares the AppImage's glibc
floor; it does not bring its own loader. `AppRun` exports the AppImage's
`LD_LIBRARY_PATH`, but the app starts the sender with `LD_LIBRARY_PATH`,
`APPDIR`, `ARGV0` and `OWD` removed, so a bundled library cannot load into it.

## glibc floor

The AppImage does not carry its own C library: it links the glibc of the
machine that built it, so an older distribution cannot start it. The release
artifact is built in CI on Ubuntu 24.04, whose glibc floor is **2.39**
(`readelf --version-info` on the released `planeweaver` reports
`GLIBC_2.39` as its highest requirement). A build made on a newer machine
links that machine's glibc instead: the local build this page was written on
reports `GLIBC_2.44` in `planeweaver` and `planeweaver-cast`.

Bundling the sender does not add a loader or change the floor; it is built
with the app. The script does not claim portability below the glibc of the
build host.

## Verification on this machine

The dump path needs no window, display output change or compositor:

```sh
PLANEWEAVER_DUMP_SIZE=1280x720 \
  target/dist/planeweaver-x86_64.AppImage \
  --appimage-extract-and-run --dump /tmp/planeweaver-frame.png
```

Exit status 0, and it wrote:

```text
/tmp/planeweaver-frame.png
PNG image data, 1280 x 720, 8-bit/color RGBA, non-interlaced
25,484 bytes
```

`--list-displays` through the AppImage also returned both outputs in this
niri session (`DP-3: 2560x1440`, `HDMI-A-1: 1080x1920`); that exercises the
platform/capture probe, not a window.

The AppImage's own sender was run end to end from the extracted AppDir
against the Google TV at `192.168.1.12:8009`: `connected: true` after
3,433 ms, 15 fps requested, one frame for an unchanged map, `status: "ok"`.
The packaged app also cast to the same receiver, and its child was
`/tmp/.mount_*/usr/bin/planeweaver-cast` with `LD_LIBRARY_PATH`, `APPDIR`,
`ARGV0` and `OWD` absent from its environment.

The AppImage at `target/dist/planeweaver-x86_64.AppImage` is
26,425,848 bytes, 4,612,096 bytes (about 4.4 MiB) more than the 21,813,752
bytes of the AppImage without the sender. The packaged `usr/bin/planeweaver-cast`
is 11,798,456 bytes after stripping; the AppImage is compressed with zstd, so
the image grows by much less than the binary. `ldd` on the extracted binary
with
`LD_LIBRARY_PATH=<AppDir>/usr/lib` resolves `libpipewire`,
`libxcb`, `libxkbcommon`, `libxkbcommon-x11`, `libXau`, `libXdmcp` and
`libxcb-xkb` from the AppDir; `libgcc_s`, `libm`, `libc` and the loader come
from the system. The extracted binary has no `DT_NEEDED` entry for
`libwayland-client`: the Wayland backend loads it at runtime with `dlopen`, and
`usr/lib` does not ship it.

## What is still unverified

- No windowed run under Wayland or X11 was attempted. Native Wayland is
  selected when `WAYLAND_DISPLAY` is set and relies on the system's
  `libwayland-client.so.0`; the AppImage's X11 linkage and both displays are
  observed only through `--list-displays`, and a real window, input and the
  players' window remain user-confirmed.
- The dump exercised the host's Vulkan driver, not a bundled driver. A machine
  without a working Vulkan/GL loader and driver is not covered.
- glibc 2.44 is a hard floor; older distributions are not supported by this
  build, and the same floor applies to the bundled sender.
- A failing cast now shows the sender's own last stderr lines in the Share
  panel. Two real failures were captured: a connection refusal (`exit status
  3`), and `exit status 1` from a map whose directory was read-only. In the
  second, the app's save failed, the `--session` path it passes did not
  exist, and the sender refused it; the panel now says exactly that instead
  of only the status. The maintainer's own map was not available, so whether
  its session write failed the same way is not proved; a writable map cast
  to both receivers found on this network.
