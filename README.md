English · [Español](README.es.md) · [中文](README.zh-CN.md)

# planeweaver-desktop

The table is the product. A campaign — its maps, its characters, its notes —
belongs in one place, and every player should hold their own sheet in their
own hands. Planeweaver is being built to do exactly that, and the desktop
client is the part of it that runs today.

The desktop client projects a battle map onto a second screen — a TV, a
projector, a spare monitor — while the game master keeps the fog of war, the
tokens and the notes on the laptop. The fog is a cell grid, the brush edits
that grid, and what the players see is a **published snapshot** of the
document rather than the game master's working copy, so the projector never
shows a stroke that is still being painted.

![The desktop client on a battle map, with the fog painted and the party on the map](docs/media/desktop-client.png)

## What the table looks like today

The desktop client opens a campaign and runs the session from it. Everything
in this list is in the running application.

- **Campaigns, maps, characters and notes in one place.** A campaign is a
  folder: its maps, its characters and its notes. The start screen lists the
  campaigns, opens one, and shows its maps, characters and notes with their
  counts.

  ![A campaign in the start screen, with its six maps](docs/media/campaign-library.png)

  The start screen is the same window in another mode, not a second
  application: the campaigns, the library and the keyboard hints, with the
  map's own folder.

  ![The start screen: the campaigns, the library and the keyboard hints](docs/media/start-screen.png)

- **Real fog of war.** Reveal and shroud with a brush, a circle or a square,
  at any size, with undo. The fog is a grid of cells, two bits of state per
  cell, so a 4096×4096 fog on a 7000-pixel map costs 12 MB and paints in
  proportion to the stroke rather than to the map.

- **Tokens that carry their character.** A token has an image, a label, a size
  in grid cells, a rotation, and a flag for whether the players may see it.
  The gallery reads the images from the map's own `tokens/` folder.

  ![The token panel, with the gallery, the tokens on this map and the label editor](docs/media/token-panel.png)

- **A players' view that is a snapshot.** The DM's own view shows the fog at
  half opacity, so the game master can see through it and plan the next
  room. The players' picture shows the *published* fog at full opacity and
  only the tokens the players may see: a token flagged as hidden is not on
  the screen at all, not dimmed.

  ![The players' picture: the explored rooms only, everything else black](docs/media/players-view.png)

- **A second screen or a television.** The Share panel puts the players'
  picture on another screen, or on a Chromecast receiver. The cast sender
  renders the published view headlessly and speaks to the receiver directly,
  so the television gets the projection and not a picture of a window that
  happens to contain it. A Google TV is the proven receiver.

  ![The Share panel, with the Screen and Chromecast tabs](docs/media/share-panel.png)

- **Offline first.** No account, no cloud and no network are needed to run a
  session. The campaign is a folder on the disk.

## What the platform is becoming

The desktop client is the table. The rest of the platform is what lets every
player hold their own sheet while the table runs, and it is not written yet.

- **The mobile companion.** Each player opens their character on their own
  phone: the sheet, the spells, their own notes, and the token they move on
  the shared map. The phone asks the desktop for the session; it does not
  hold a copy of the campaign, and it never sees what the players may not
  see. This is the next piece of work, and there is no picture of it here
  because it does not exist yet.
- **The web client and online sessions.** The same document, rendered to a
  browser canvas, so a table that is not in the same room can run the same
  campaign. The optional server stores documents and feeds a real-time
  session; the desktop client never depends on it and never blocks on it.
- **Characters synced across devices.** A character sheet the game master
  edits once and every player sees on their own screen, with the token
  following the sheet.

How the pieces fit together:

![The Planeweaver platform: the game master's laptop, the projector, each player's phone and an online session, all over one core](docs/media/platform.png)

## Under the hood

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

### Building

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

### Running it

```sh
cargo run -p pw-desktop                      # the start screen: campaigns and their maps
cargo run -p pw-desktop -- map.png           # that map, in the editor
cargo run -p pw-desktop -- map.png --grid 140
cargo run -p pw-desktop -- --player-window   # a second window for the projector
cargo run -p pw-desktop -- --player-view     # start in the players' view
cargo run -p pw-desktop -- --maps ~/maps     # the library panel
cargo run -p pw-desktop -- --list-displays   # the screens, with their names
cargo run -p pw-desktop -- --dump shot.png   # the map and fog, offscreen, no chrome
```

The full behaviour, the keys and the proof hooks are in
[`crates/pw-desktop/README.md`](crates/pw-desktop/README.md). The pictures in
[`docs/media/`](docs/media/README.md) say how each one was made.

## Status

The desktop client works and is in daily use by its author. **Nothing is
released yet**: there is no release, no download and no package to install.
The mobile companion, the web client and online sessions are the platform
being built, not software you can run yet.

## Licence

AGPL-3.0-or-later. The artwork is CC BY 4.0; the name and icon carry a
[trademark policy](https://github.com/planeweaver-app/.github/blob/main/TRADEMARK.md).
The battle map in the pictures is the *Spooky Mausoleum* by DiceGrimorium and
is not covered by this licence.
