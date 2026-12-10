# Video in the players' window

**Status: researched; playback is not wired. This is the decision the
maintainer has to make.**

Stills and animated GIFs are presented today: the players' window decodes a
picture into GPUI `RenderImage` frames and draws it over black, and a GIF's
own frame delays pace it. Video needs a decoder this product does not have.

## What the window can already do

`PlayerView` draws either the map's rendered frame or a presented picture. A
presented picture is a decoded `RenderImage` with one or more frames; GPUI
advances multi-frame images itself. A video is only more frames: the missing
piece is turning a container and codec into BGRA frames at a steady pace,
without blocking the frame that draws them.

Two costs will decide the shape:

- **Bandwidth.** A 1080p BGRA frame is 8.3 MB; at 30 fps that is 250 MB/s
  through memory and into the atlas. Decoding to the players' window size
  (1280×720 → 3.7 MB/frame, 110 MB/s) is the difference between comfortable
  and not.
- **Atlas churn.** Every `RenderImage` gets a new id, so the old one must be
  dropped (as the players' window already does for the map's frames). A
  bounded queue of two or three frames is enough; unbounded decoding would
  grow the texture atlas until it fails.

Audio is not part of the players' window and no decision here covers it: a
video with sound would need a second output path and a rule for which device
it uses.

## The options

### 1. An `ffmpeg` subprocess (recommended)

Run `ffmpeg -i FILE -f rawvideo -pix_fmt bgra -vf scale=W:H -` and read one
frame at a time on a worker thread, dropping frames when the reader falls
behind. The application keeps no C dependency.

- **Size.** Measured on this machine: the distro `ffmpeg` needs its eight
  shared `libav*`/`libsw*` libraries, 37 MB together, plus the 439 KB
  executable and their own system dependencies. A self-contained static
  build (the usual distribution artefact) is roughly 70–90 MB. The AppImage
  grows by that amount.
- **Licence.** FFmpeg's own licence depends on how the binary is configured.
  A GPL build (`--enable-gpl`, as this host's is) is GPLv2-or-later; the
  optional GPL parts are encoders (x264/x265) that playback never uses. An
  LGPL build without `--enable-gpl`/`--enable-nonfree` still decodes H.264,
  VP9 and AV1 with FFmpeg's native decoders and is the build to ship.
  Keeping it a separate executable (not linked into `planeweaver`) makes it
  aggregation rather than a combined work; the AppImage must still carry
  FFmpeg's licence text and source offer.
- **AppImage.** `tools/dev/appimage-release.sh` already copies two binaries
  into the AppDir and nothing else. Shipping FFmpeg means copying one more
  file (and its licence) and, for a dynamically linked build, the
  `libav*`/`libsw*` libraries and their loader path. Nothing in the AppImage
  format prevents it; it is a packaging change and a size change.
- **Windows/macOS.** The same subprocess model works with a bundled binary
  per platform, which is a separate packaging job.
- **Cost in this repository.** One module that spawns the process, reads
  fixed-size frames, scales them into `RenderImage`s and stops the child on
  close. No new crate, no build dependency, no `--locked` risk.

### 2. `ffmpeg-next` or `video-rs` (native link)

- `ffmpeg-next` binds libav* through `bindgen`; the build needs `pkg-config`
  and `libclang`, and the release needs the shared libraries at runtime.
  `video-rs` wraps it with a higher-level decoder and pulls Tokio in.
- **Cost.** A new heavy dependency and a build toolchain change, a larger
  AppImage with the same libav* set, and a harder Windows cross build (the
  `xwin` release already carries its own complications). The licence answer
  is the same as option 1, but linked rather than aggregated.
- It buys a cleaner frame callback and hardware-accelerated decode through
  VA-API/NVDEC; this product does not need either for a 720p handout.

### 3. GStreamer

Plugins, a runtime registry and a much larger dependency surface for the
same frames. Not recommended.

### 4. Pure-Rust decoders

No single crate covers both MP4/H.264 and WebM/VP9; H.264 is patent-encumbered
and the maintained crates are partial. It would be several dependencies for
less format coverage than FFmpeg. Not recommended.

## Recommendation

Use option 1: a separate FFmpeg process, an **LGPL** static build, bundled
in the AppImage with its licence, decoding at the players' window size as
BGRA. It adds no Rust dependency, keeps the decode off the UI thread, leaves
the licence boundary at process separation, and its packaging cost is one
file plus a licence and about 70–90 MB in the AppImage (37 MB measured for
a dynamic build's libraries alone). If bundling is rejected, the fallback is
`ffmpeg` from `PATH` and a panel that says video needs it.

Before building it, two behaviours need the maintainer's answer:

1. Is a 70–90 MB larger AppImage acceptable, or should video use a system
   `ffmpeg` and be unavailable without one?
2. Should the players' window play video sound? Nothing in the window can
   play audio today.
