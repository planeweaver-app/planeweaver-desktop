# Casting to the Smart Projector (192.168.1.51)

Notes from the 2026-12-09 cast investigation. The device is a Xiaomi Smart
Projector L1 Pro (C045RGN, Google TV / mediashell).

## What makes the picture appear

The sender's **500 ms keepalive** is what makes the projector show the
picture. Without a steady cadence the mirroring session goes black and is
torn down; with the keepalive the maintainer sees the map.

## What the two receiver apps report

- **Chrome Mirroring (`0F5096E8`)** accepts the H.264 Cast Streaming session
  and reports `playerState: "PLAYING"`, but `currentTime` stays at 0 for the
  whole run. For H.264 Cast Streaming it accepts the stream and renders
  nothing. Do not use its `currentTime` as picture proof.
- **Default Media Receiver (`CC1AD845`)** plays H.264 (a 1280x720 MP4, and a
  data-URL MP4) and a public HLS playlist; `currentTime` advances normally
  (0.02 to 0.53 for a 3 s clip; 297.6 s of a 5-minute repeated HLS). The
  device's H.264 decoder and display path work.

## Network and HLS

The projector cannot reach this machine's HTTP server on the LAN: requests to
`192.168.1.24:8123`, `:8000` and `:8888` never arrive, while public URLs
(`test-streams.mux.dev`, Catbox) play. A LAN HLS server is therefore not a
product path on this network; a public, mutable HTTPS origin would be
required. HLS also costs latency: about 5 s startup measured, and roughly
6-10 s live at 1 s segments with a 6-segment window. A missing segment gives
`BUFFERING` then `IDLE`/`ERROR`; the end of a playlist gives `FINISHED`.

## Prototype

The HLS prototype (ffmpeg segmenter, static/repeated Catbox playlist, one fog
change) is in `/tmp/opencode/pwcast`; it is not product code.

## Not verified

- Which transport produced the visible picture in the maintainer's last look.
  The instrumented Chrome Mirroring runs never showed a non-zero
  `currentTime`.
- A live, growing HLS playlist from a mutable origin (Catbox is immutable),
  and reconnecting after a media session ends.
- Behaviour beyond the 5-minute repeated playlist.
