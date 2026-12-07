English · [Español](README.es.md) · [中文](README.zh-CN.md)

# planeweaver-desktop

The Planeweaver desktop client: a GPUI window over the shared projection. It
loads a battle map, paints the fog, places tokens, shows the players' view on
a second output and streams it to a Cast receiver.

The projection — the document, the fog, the draw list and the wgpu renderer —
comes from [`planeweaver-core`](https://github.com/planeweaver-app/planeweaver-core).
This repository is the window, the chrome, the platform capture and the cast
sender.

| Crate | What it is |
|---|---|
| `pw-desktop` | the GPUI shell, the chrome and the `planeweaver` binary |
| `pw-app` | the application without a window: state, tools, panels, session |
| `pw-capture` | screen enumeration and capture behind one trait |
| `pw-cast` | the receiver model and the cast traits (no sender) |

`tools/planeweaver-cast` is the cast sender: a **separate cargo workspace with
its own lockfile**, so `tvpipe` never enters this repository's main
`Cargo.lock`. `tools/cast-matrix` is the device test matrix, also separate.
The vendored `gpui-pre-windows` fork in `vendor/` makes the Linux→Windows
cross-build target-aware; its shader bytes are checked in.

## Building

Stable Rust 1.100 or newer, a working GPU driver, and on Linux the X11/XKB
and PipeWire development headers.

```sh
tools/dev/build.sh                 # the app and the cast sender, one at a time
tools/dev/cargo.sh test --workspace
```

The default build writes `target/release/planeweaver`; the sender keeps its
own target. A Linux→Windows cross release is
`tools/dev/xwin-release.sh`; the supported native Windows build is
`build.ps1`.

The full behaviour, keys and proof hooks are in
[`crates/pw-desktop/README.md`](crates/pw-desktop/README.md).

## Licence

AGPL-3.0-or-later. The artwork is CC BY 4.0; the name and icon carry a
[trademark policy](https://github.com/planeweaver-app/.github/blob/main/TRADEMARK.md).
