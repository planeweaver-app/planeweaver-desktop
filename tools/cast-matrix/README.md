# cast-matrix

The casting device test matrix harness for Planeweaver. It exercises the
[`tvpipe`](https://crates.io/crates/tvpipe) casting library (the library behind
`pw-cast`) and reports machine-readable JSON results, so that a human only has
to do the parts of the manual device matrix that genuinely need eyes.

This is a **separate cargo workspace** — deliberately not a member of the main
workspace, exactly like `tools/wasm-spike`. The main workspace must keep
building on stable Rust and must not grow a dependency on `tvpipe` in its own
lockfile.

## Build and run

```bash
cd tools/cast-matrix
cargo build
cargo run -- self-test          # needs no receiver, no network
cargo run -- discover           # list receivers on the LAN
cargo run -- discover --json
cargo run -- probe "Living Room"
cargo run -- session "Living Room" --seconds 5 --width 1280 --height 720
cargo run -- session "Living Room" --pin 1234
cargo run -- schema             # print the JSON schema of the results
```

Exit codes: `0` success, `1` usage/internal error, `2` no receivers found /
`no-receiver`, `3` receiver/session failure (refused, `pairing-required`,
`fairplay-required`, …).

## What it reports

- `discover` / `probe` map every device onto the production `pw-cast::Receiver`
  model, and report whether it does Cast Streaming / AirPlay mirroring or is
  **URL-playback-only** (needs the `UrlFlingBackend` fallback).
- `session` / `self-test` open a real session, push a moving test pattern,
  measure queued vs dropped frames and throughput, and finish, then report the
  tvpipe `Stats` and per-receiver state.
- `self-test` uses the built-in `browser` receiver (a player page on
  127.0.0.1), so the whole lifecycle runs with no physical hardware and no
  network.

See `docs/casting-test-matrix.md` for the full manual matrix and the failure
modes that matter, and `docs/casting-hardware-session.md` for the one-sitting
hardware procedure that fills it in (a Chromecast, an Apple TV, and a
URL-only panel).

## Licensing

`tvpipe` is built with `airplay`, `cast`, `player` and `h264` only. The
`fairplay` feature is **not** enabled: it pulls in `tvpipe-fairplay`
(LGPL-3.0), statically linked. Check it stays out with:

```bash
cargo tree -e normal --prefix none --format "{p} {l}" | grep LGPL   # must print nothing
```
