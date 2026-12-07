# planeweaver-cast

Put the **players' view** of a Planeweaver map on a television over Wi-Fi, so
a DM needs no HDMI cable.

The tool loads a map image and the session file the desktop application writes
beside it, renders the players' view - the published fog, opaque, with only the
tokens the players may see - on a GPU with no window, and streams the frames
with [`tvpipe`](https://crates.io/crates/tvpipe) to a Cast Streaming receiver
(a Chromecast, or a Google TV / Android TV with Chromecast built in).

This is a **separate cargo workspace**, deliberately not a member of the main
workspace, exactly like `tools/cast-matrix`. The main workspace must keep
building without `tvpipe` in its own lockfile; this tool therefore has its own
`Cargo.lock` and depends on the production crates by path.

## Build

From the repository root, the default build produces the application and this
tool:

```bash
tools/dev/build.sh
```

On Windows, the same pair is built by `.\build.ps1` at the repository root
(or double-click `build.cmd`).

The tool lands at `tools/planeweaver-cast/target/release/planeweaver-cast`
(`.exe` on Windows); both build scripts deliberately keep that target rather
than following the main workspace's `CARGO_TARGET_DIR`, so the `tvpipe` cache
is reused.

To build only the sender:

```bash
tools/dev/cargo.sh build --release \
    --manifest-path tools/planeweaver-cast/Cargo.toml
```

On a POSIX system, a development run from the repository root prepares it
automatically: `cargo run -p pw-desktop` builds this workspace through
`.cargo/config.toml`'s runner (`tools/dev/cargo-run.sh`) before starting the
app, so the Chromecast tab works without a second manual build. On Windows,
run `.\build.ps1` first.

`tvpipe` is pinned to `=0.4.1` with `airplay`, `cast`, `player` and `h264`
only: no `fairplay` (LGPL-3.0), no `aac`. The debug profile keeps `tvpipe` and
`ring` at `opt-level = 3`, because the built-in H.264 encoder is unusable at 0.

## Run

```bash
./target/release/planeweaver-cast \
    --map ~/maps/crypt.png \
    --cast 192.168.1.51
```

`--cast` takes an **address**, which is the path that always works: multicast
can be blocked, and a receiver that is perfectly reachable by its address is
then invisible to any browse. A discovered **name** is accepted too. With no
`--cast`, the tool browses for four seconds, lists what it found and exits 2.

Discovery asks mDNS from its standard port (5353) as well as through tvpipe.
That matters in practice: Google Cast receivers ignore the legacy-unicast
queries tvpipe sends from an ephemeral port, so tvpipe alone finds nothing
even on a network where mDNS works. See "Finding receivers" below.

The session file defaults to `<map>.planeweaver.json` (the path
`pw_desktop::session_path` uses). `--session FILE` overrides it. A session that
does not exist is normal: the players get a fully shrouded map.

`--help` is the authority on the flags. The important ones are `--width`,
`--height`, `--fps`, `--poll-ms`, `--reconnect`, `--seconds` and `--dump`.

`--dump frame.png` writes the first rendered frame as a PNG: that is the same
pixels the receiver is sent, and the only way to look at the picture without a
person in front of the television.

### Finding receivers for the desktop Share panel

The desktop Share panel does not guess which receivers exist: it asks this
tool and reads the answer.

```bash
./target/release/planeweaver-cast --discover --json --discover-timeout 2
```

That prints **one JSON array on stdout and nothing else** (progress and errors
stay on stderr):

```json
[{"name":"Living Room","address":"192.168.1.51","kind":"cast"}]
```

`kind` is `"cast"` or `"airplay"`. Finding nothing is `[]` and still exits 0,
which is the normal result on a network that blocks multicast; `--cast
ADDRESS` remains the path for those networks. `--discover` needs no `--map`.

The browse is done twice, at the same time and within the same timeout: once
by tvpipe (all protocols, from an ephemeral port as a legacy-unicast
resolver) and once from UDP port 5353, which shares the port with the system
mDNS responder. The second one is what finds a Google TV: the device answers
a query from 5353 in milliseconds and ignores the same query from an
ephemeral port. A receiver both browsers see is listed once.

`--discover-timeout SECS` bounds the browse: default 4 seconds, clamped to
1-30, so a UI can ask for a short search instead of blocking on the old fixed
four. `--discover` without `--json` prints a tab-separated, human-readable
line per receiver (`NAME ADDRESS KIND`) on stdout, also exiting 0 when empty.
A discovery failure (no backend, a socket error) exits non-zero with a line on
stderr and never a partial array on stdout.

The JSON shape above is a contract with `pw-desktop`'s Share panel (secondary
screen / Chromecast tabs): change it only together with that caller. The old
no-`--cast` path is unchanged: it still browses for a fixed 4 seconds, lists
what it found on stderr and exits 2.

### What it prints

Progress goes to **stderr**, one line at a time:

```
planeweaver-cast: map "crypt" 1400x1050 px, grid 70; fog 1400x1050
planeweaver-cast: receiver 192.168.1.51 at 192.168.1.51 (Cast)
planeweaver-cast: renderer AMD Radeon RX 6700 XT (RADV NAVI22) (Vulkan, DiscreteGpu)
planeweaver-cast: connected in 426 ms; pushing 1280x720 at 30 fps, reconnect window 120 s
planeweaver-cast: frame 1: first frame, rendered in 32.0 ms, queued at 0.459 s
planeweaver-cast: teardown: eof in 628 ms
planeweaver-cast: frames: 1 sent by the pump, 1 written, 1 queued, 0 dropped; ...
planeweaver-cast: receiver 192.168.1.51:8009: connected (counters not reported)
```

A machine-readable summary is printed to **stdout** when the run ends, one
JSON document (`"schema": "planeweaver-cast/run/v1"`): connected and
`connected_after_ms`, `frames_written` / `frames_queued` / `frames_dropped`,
`renders`, `duration_ms`, `throughput_fps`, `video_bytes`, `idle_ms`,
`end_reason`, `teardown_ms`, each receiver's final state and any error.

Exit codes: `0` ok (including `--discover` that found nothing), `1` usage or
internal error (including a discovery failure), `2` no receiver, `3` the
receiver or session failed.

## What is sent, and what is not

* The **published** fog, never the DM's working fog. The session file holds
  the working fog and a `published_fog` snapshot; the tool materialises the
  snapshot with `FogGrid::from_published`.
* A session that predates the published snapshot is treated the way the
  desktop application treats it at startup: its working fog is published, and
  the tool says so.
* The fog is drawn **opaque** because the tool only ever asks `pw_viewer` for
  the player view; that rule is not duplicated here.
* A token the players may not see does not change the picture, so a move of
  one sends nothing.
* Tokens move for the players only on a publish. The session records the
  revision the fog was published at; a save whose document revision is later
  than that has an unpublished token move (the application saves a dragged
  token without publishing), and the tool keeps the last published tokens
  until the next publish.

## A static map goes quiet

The session file is checked every `--poll-ms` (default 250 ms). The check is
cheap and layered:

1. the file's length and modification time are compared; if they did not move,
   nothing is read;
2. if they moved, the bytes are read and compared to the last read; identical
   bytes are not parsed;
3. a parsed save becomes a published snapshot, and
   `FogGrid::apply_published` rewrites only the cells that differ and returns
   `None` when none do.

Only a real change renders a frame. Rendering a 1280x720 frame from the
already-uploaded map takes about 0.7-2 ms once the map texture is in place (a
first frame, which uploads the map, about 30 ms); the renderer reads it back
and `tvpipe` encodes it.

Measured on this machine, with a 1400x1050 map and an unchanged session:

| measurement | value |
|---|---|
| frames sent over 25 s | **1** |
| frames dropped | **0** |
| time with no frame (`idle_ms`) | **20 334 ms** |
| CPU over a 10 s idle window | **0.01 s = 0.1 % of one core** |
| teardown | `eof` in 689 ms |

A session that only moved the working fog (a save in the middle of a stroke)
also sends nothing; that is asserted by the tests.

## A real run against the receiver

The device on this network is a Google TV / "Smart Projector" whose Cast
Streaming endpoint answered at **192.168.1.51:8009**.

```bash
./target/release/planeweaver-cast \
    --map /tmp/opencode/planeweaver-cast-demo/map.png \
    --cast 192.168.1.51 --width 1280 --height 720 --fps 30 \
    --seconds 15
```

A run while a session script moved one player-visible token every 300 ms:

| measurement | value |
|---|---|
| connect | **626 ms** |
| frames written / queued | **29 / 29** |
| frames dropped by the writer | **0** |
| receiver's own counters | **28 pushed, 0 dropped** |
| encoded | **50 912 bytes** |
| render per changed frame | **0.7 - 1.6 ms** (first frame 31.2 ms) |
| throughput | **1.93 fps** over 15 s (one frame per change, not a video rate) |
| teardown | `eof` in 634 ms, receiver still `connected` |

Warm connects measured **375 ms**, **426 ms** (with `--dump`), **626 ms** and
**451 ms** was the harness's earlier figure; the first attempt of a session can
take seconds longer because the television's Wi-Fi sleeps. An earlier live run
of 23 frames had the receiver's own queue drop one (`dropped_waiting`), which
is the receiver applying backpressure, not a writer drop. One attempt **failed
after a 5 011 ms connect timeout** with the receiver reporting
`cast: connect to 192.168.1.51:8009: connection timed out`; the next attempt
connected. The device also stops answering ping and TCP for a few seconds at a
time; that is the network, not the tool, and a retry is the fix.

**The picture itself needs a person.** Nobody was watching the television.
What is provable without eyes is above; the frame sent was also written to a
PNG with `--dump` and inspected: 90.4 % of it is opaque black, the revealed
room and corridor show the map, the fog's edge is smooth (no staircase), the
label "Aria" is legible under its token, and the hidden token's label is
absent. That is the same picture, not a re-render.

## Tests

```bash
cd tools/planeweaver-cast
cargo test
```

22 tests, none needing a television:

* the frame pipeline without hardware (`MemorySink` + a solid producer, and a
  real headless wgpu render on a machine that has an adapter);
* the receiver-by-address path (`Receiver::at_address`, and what counts as an
  address);
* the discovery JSON shape the Share panel reads, including the empty array,
  and the bounded `--discover` flags;
* "an unchanged map sends nothing", including a save that only moved the
  working fog, and a publish that sends exactly one frame;
* a half-written save is skipped, not fatal;
* the published fog is what the players get; a dragged token is not shown
  until it is published; a session with no published snapshot follows the
  app's startup rule; a corrupt session starts shrouded instead of refusing
  to cast.

`examples/demo_session.rs` writes a session for a map image, so the tool can be
run end to end without the desktop application:

```bash
cargo run --release --example demo_session -- map.png
```

## What it does not do

* **No audio.** `aac` is deliberately off; the players get a picture.
* **No pairing.** Cast Streaming needs none. A discovered AirPlay receiver
  travels the same `tvpipe` path, but a PIN or FairPlay is reported and not
  handled (FairPlay is out on licensing grounds).
* **No window capture.** It renders the map itself, headless; there is no
  portal, PipeWire, X11 or Wayland dependency.
* **The map image and its layers are read once at startup.** Changing the map
  file means restarting the tool; fog and token changes in the session file
  are picked up live. Token image files are read once, on first use.
* **One receiver.** `tvpipe` can take several; this tool takes one, which is
  what a table has.
