# Branding

The product has one mark: the maintainer's logo. It is not redrawn anywhere.
Every file below is either that SVG or a raster of it, and the only extra
drawing is the coloured tile behind it and the padding around it.

## The source

| file | what it is |
|---|---|
| `pw_logo.svg` (maintainer's working copy, outside this repository) | the source of truth |
| `assets/branding/pw_logo.svg` | that file, optimized with `svgo` (16.3 KB → 13.2 KB) |
| the editor's `.vectorcraft` file (outside this repository) | not shipped and not used |

The artwork is three overlapping planes (`#715c9d`) with black outlines, a
teal (`#49cbc3`/`#42cfc7`) eye and four teal strings, all inside a 1080 × 1080
`viewBox`. The visible artwork measures 1017 × 955 at `+13+36`; the empty
margin is what app-icon padding replaces.

## Licence and attribution

The code is **AGPL-3.0-or-later**; the full text is [`LICENSE`](../LICENSE).

The mark and every raster of it in `assets/branding/` and `assets/icons/` are
the maintainer's own work, released under
[Creative Commons Attribution 4.0](https://creativecommons.org/licenses/by/4.0/).
Attribution: "Planeweaver logo, © Daniel Cancelas, CC BY 4.0". The same line
is in [`assets/branding/README.md`](../assets/branding/README.md), and
[`assets/README.md`](../assets/README.md) records where every shipped image
came from.

The name "Planeweaver" and the icon are not granted as trademarks; the
[trademark policy](https://github.com/planeweaver-app/.github/blob/main/TRADEMARK.md)
says how a fork may describe itself.

## The icon set

`assets/branding/generate.py` rasterizes the SVGs; it needs `rsvg-convert`
and ImageMagick and no network. Run it from the repository root:

```sh
python3 assets/branding/generate.py
```

| asset | size | where it is used |
|---|---|---|
| `assets/branding/pw_logo.svg` | vector | the optimized mark, transparent, no padding |
| `assets/branding/pw_logo-padded.svg` | vector | app-icon padding: the mark is 84% of the square |
| `assets/branding/pw_logo-small.svg` | vector | the 16/24/32 variant, mark at 94% |
| `assets/branding/pw_logo-tile-light.svg` | vector | cream tile (`#f7f3ea`), 80% mark, 180 radius |
| `assets/branding/pw_logo-tile-dark.svg` | vector | charcoal tile (`#15121b`) with a cream plate |
| `assets/branding/pw_logo-square.svg` | vector | opaque, square, no radius: iOS and maskable web |
| `assets/icons/png/{16,24,32,48,64,128,256,512,1024}.png` | raster | transparent, padded app icons |
| `assets/icons/small/{16,24,32}.png` | raster | the legible small variant |
| `assets/icons/tile/planeweaver-{light,dark}-{256,512,1024}.png` | raster | the tiles, for docks and the app |
| `assets/icons/planeweaver.ico` | 16–256 | Windows executable and Windows shortcut |
| `assets/icons/planeweaver.icns` | 16–1024 | macOS bundle (unverified, see below) |

### Why a small variant exists

The mark's black outlines and four strings are hairlines at 16 px. The small
variant keeps the same geometry and colours but thickens the plane outline
(40 → 64 units), the eye (50 → 76) and the strings (30 → 52), removes the
three "fix" hairlines, and drops the black rim on the strings so the teal
ribbons survive the downscale. The mark also fills 94% of the square instead
of 84%. It is derived from the source SVG by those four edits, not redrawn.

### Tiles

The logo is black-outlined, so it cannot sit directly on the dark HUD or a
dark dock. Both tiles keep the logo's own colours and proportions; they only
add a ground:

* **light** — cream `#f7f3ea` rounded square, the mark directly on it;
* **dark** — charcoal `#15121b` rounded square with a cream plate inset
  80 px, so the black outlines keep their contrast.

The in-app chrome uses the light tile at 42–56 px. DESIGN.md already names a
10 px radius for the logo tile; the PNG carries its own corners.

## Linux desktop integration

| file | what it does |
|---|---|
| `packaging/planeweaver.desktop` | `Icon=planeweaver`, `StartupWMClass=planeweaver`, `Categories=Graphics;Utility;`, image MIME types |
| `packaging/install-desktop.sh` | installs the entry and the hicolor icons under `$PREFIX` (`/usr/local` by default) |

```sh
packaging/install-desktop.sh                 # /usr/local
PREFIX=/usr packaging/install-desktop.sh     # distribution package
DESTDIR=/tmp/pkg PREFIX=/usr packaging/install-desktop.sh
```

It installs `scalable/apps/planeweaver.svg`, the small variant at 16/24/32,
the padded PNGs at 48–1024, and refreshes the desktop and icon caches when it
is not installing into a `DESTDIR`.

The window's identity is set in `crates/pw-desktop/src/gpui_shell/mod.rs`:
`WindowOptions::app_id` is `"planeweaver"`, which is the Wayland `app_id` and
the X11 `WM_CLASS` instance and class. That is exactly what
`StartupWMClass=planeweaver` and the `planeweaver.desktop` file name match, so
a Wayland compositor finds the icon through the desktop entry. GPUI also
offers `WindowOptions::icon`, which is X11-only; both the DM window and the
players' window set it from `assets/icons/png/256.png`, and gpui-pre-linux
writes it as `_NET_WM_ICON`. Wayland has no per-window icon property, so there
the desktop entry is the only path — which is why `Icon=planeweaver` and the
hicolor install matter. The X11 window icon could not be observed at runtime
here: the nested `xwayland-satellite` exits with status 101, so only the code
path is verified.

## Windows

`crates/pw-desktop/build.rs` embeds `assets/icons/planeweaver.ico` (16, 24,
32 with the small variant, 48–256 padded) as the executable's icon and adds
the product name. The build script decides from `CARGO_CFG_TARGET_OS`, not
the build host; `winresource` is an ordinary build dependency. A Linux or
macOS build compiles it but does not run the resource step, while a
Linux-to-Windows cross release runs it through `llvm-rc`. See
[`windows-cross-build.md`](windows-cross-build.md).

## macOS

`assets/icons/planeweaver.icns` is packed by `generate.py` with PNG payloads
for `icp4`–`ic10` (16–1024, the light tile). `packaging/macos/Info.plist.fragment`
is the key set for a bundle, with `CFBundleIconFile=planeweaver.icns`. Neither
was opened on macOS: `iconutil`, Finder and a bundled run are unverified.

## Web

The web client is not part of this release. It will use the same mark, so the
icons above are the only artwork a web build needs.

## In-app

The mark is compiled into `pw-desktop` and drawn from the light tile:

* the start screen's top bar (30 px, beside "Planeweaver");
* the editor's identity card (42 px).

No new chrome language was introduced: the tile replaces the map glyph that
used to sit in the same slot, at the same size and radius.
