# Media in the players' window

**Status: shipped.** A still, an animated GIF or a video can be shown to the
players, turned to any angle, and a video's sound plays on the machine that
presents. The players' window is the presentation; the DM's own preview draws
the same picture from the same state.

The AppImage is **28,944,888 bytes** with the decoder, its licence and its
source notice. The same tree with no decoder at all is **27,662,840 bytes**,
so the decoder's own share is **1,282,048 bytes (1.22 MiB)**; the sound alone
costs **294,912 bytes (0.28 MiB)** of that. *Sizes* below has every figure and
how each was measured.

## What the players see

One item at a time, full-frame, over the map, on black. A still is letterboxed
with `contain`; an animated GIF keeps its own frame delays; a video is decoded
by a separate process at the window's size. The presentation is view state: it
is never written to the session, never enters the undo history, and stopping
it puts the map back.

The DM's own preview is the **Players** segment of the Display switch. While
something is presented, that segment draws the presentation exactly as the
players' window does — same file, same angle, same letterbox, same sound state
— so a DM can set the angle and see what the room sees in the same window.

## Rotation

The angle belongs to the presentation, not to the file. It is held in the view
state (`pw_app::Presentation::rotation`), the media file and the campaign are
never written, and `stop` drops it: the next presentation starts square.
Rotating the item that is already on the projector keeps its angle, because
asking for the same picture again is not a request to undo a rotation.

- **Free, with a quarter-turn detent.** The rule is the players' viewport's,
  reused rather than reinvented: within six degrees of 0/90/180/270 the angle
  snaps onto it, and anywhere else it is free (`pw_app::normalize_rotation`,
  `ROTATION_DETENT_DEGREES`). The sheet offers the four quarters as chips, a
  field for any angle, and a reset to zero.
- **Aspect and letterboxing follow the picture.** The destination is the
  picture's own *rotated bounding box*, scaled to fit the frame and centred
  (`pw_app::RotatedFit`). A quarter turn swaps the sides exactly; an odd angle
  grows the box to hold the corners, so nothing is ever clipped and the black
  bars follow the box rather than the file's aspect. A 16:9 clip turned 30°
  in a 320×180 frame occupies x 56..263, which is the bounding box to the
  pixel.
- **One geometry, two implementations.** A still is turned in the window
  (`gpui_shell/presentation.rs::rotate_bgra_into`); a video is turned inside
  the decoder (`rotate_free` / `copy_quarters` in `packaging/ffmpeg-runner.c`,
  fed by `pw_app::RotatedFit`'s numbers as `compute_fit`). Both invert the same
  forward transform, sample bilinearly in the source, and treat everything
  outside the picture as the letterbox rather than the picture's edge. A
  quarter turn never resamples twice: the decoder scales to the size the
  picture has *before* it is turned and then moves pixels.
- **A phone's rotation is the file's.** The MP4 display matrix is applied by
  the decoder and composed with the DM's angle; the sheet's angle is only the
  DM's part.

## Sound

- **Default muted.** Nothing in this application has ever made a sound, so a
  video starts silent and the sheet's **Sound on** control is the DM's
  decision. The choice is view state for the session: unmuting one video is
  not undone by presenting the next. A mute or unmute is applied to the
  running decoder in place, on the next graph cycle; the picture keeps its
  place in the file.
- **Where it goes: the machine that presents.** The samples go to the default
  sink of the machine running Planeweaver, through **PipeWire** — the HDMI
  output to the projector when the system's default output is that one.
  Planeweaver does not choose an output and does not follow the DM's window.
- **A cast carries no sound.** Casting to the Chromecast is a separate path
  (`tvpipe`, in `tools/planeweaver-cast`) that moves the players' *picture*.
  Nothing in this work touches it, and no surface says otherwise: the sheet's
  hint names "this machine's default output", and the Share panel promises a
  picture.
- **The decoders.** The runner decodes AAC, Opus, Vorbis and MP3 — what MP4,
  MOV, WebM and Matroska carry for the content this product shows — and
  resamples everything to **48 kHz stereo `s16`** with `libswresample`. The
  output format is fixed, not negotiated, so the application asks PipeWire for
  exactly what the runner produces and nothing resamples twice.
- **The backend.** `pipewire` (MIT) over the MIT `libpipewire` the capture
  path already links; no new runtime library, no GPL, and no Rust audio stack
  of our own. `AudioOut` reads the PCM the runner writes on file descriptor 3
  into a four-second ring and hands it to the graph when the graph asks. When
  the device is late the ring is padded with silence and the padding is
  counted; when it runs ahead the newest samples are kept. macOS and Windows
  have no backend yet, so there the sheet offers no sound control, the video
  stays silent, and the sheet says so.
- **A machine with no PipeWire daemon.** The picture plays and the sheet says
  *The sound could not start: <reason>* in the Presentation section, because a
  silent film with no explanation is a broken control; the message comes from
  the backend's own connect error.

## Sync: audio is the clock, and the drift is measured

The runner writes both streams from **one monotonic clock**. The container's
start time is the origin, every event is due at `started + (media − origin)`,
and the loop writes the sound that is due before a frame's moment, then waits
for the frame. So the file's own offset between picture and sound survives: a
film whose sound begins a second late shows its first second silently.

On the application side the sound keeps **PipeWire's clock**, not the runner's:
the graph pulls samples when it wants them, at its own rate, through its own
resampler. That is the only place a mismatch can appear, so it is the only
place it is looked for.

- **The picture waits for the sound.** PipeWire reports the delay from the
  stream to the speaker. The window holds each decoded frame back by that
  delay plus the ring's depth (`VideoPlayer::hold`, capped at 400 ms), and
  steers it by the error it measures, so the two arrive together instead of
  the picture running a buffer ahead.
- **The drift is compared against the device, not the pipe.** Each frame the
  runner writes carries its own media time in a 16-byte header. Each graph
  cycle records where the sound actually is: `ticks − delay`, minus the
  reported device delay, converted to the file's timeline through the first
  sample's timestamp. The window then compares the frame's media time with the
  sound's media time at the instant it presents:
  `drift = frame_media − sound_media_now`.
- **A run where the sound padded or dropped is reported as unmeasured.** Both
  counters are carried in the trace; a non-zero one suppresses the number,
  because the stream is then not where the file says it is.
- **`PLANEWEAVER_GPUI_AV_TRACE=path.csv`** writes one line per presented video
  frame:
  `frame,wall_ms,media_pts,drift_ms,hold_ms,queued_ms,latency_ms,underflows,overflows,dropped`.
  `wall_ms` against `media_pts` is how a run proves it played in real time;
  the three middle columns are the model's own parts, so a reader can see
  which one moved. The players' trace (`PLANEWEAVER_GPUI_PLAYER_TRACE`)
  carries the same drift in its own last column.

### Measured

Two 120-second clips were played through this code — the DM's own preview in a
nested `niri` compositor, which is the presentation window and owns the sound —
at the shortest and the longest frame interval the player is asked for. The
window was 1280 × 720 and the audio stream was **muted**: muting zeroes the
samples without changing the graph's timing or its reported position, so the
clock is the same and the room stays quiet. `PLANEWEAVER_GPUI_AV_TRACE` wrote
one line per presented frame.

**60 frames per second (16.7 ms, the display's own interval).** 5,725 frames
measured over the clip's 119.9 s, which took 120.1 s of wall clock:

| | value |
|---|---|
| mean offset | 0.0 ms |
| **worst offset** | **−14.3 ms** (the picture's own frame behind the sound) |
| best offset | +3.7 ms |
| standard deviation | 6.4 ms |
| mean of each 20 s window | −0.4, 0.0, 0.0, 0.0, 0.0, 0.0 ms |
| sound underflows / drops | 0 / 0 |

**1 frame per second (1000 ms, a slide-style video).** 118 frames measured
over the clip's 119.0 s, which took 119.8 s of wall clock:

| | value |
|---|---|
| offset | −709 ms mean, from −700 to −718 ms |
| standard deviation | 4.9 ms |
| change from the first minute to the last | 14 ms |
| sound underflows / drops | 0 / 0 |

A frame a second *represents* a whole second of picture, so that offset is not
the same quantity as at 60 fps: the frame's timestamp is the start of the
second it stands for, and by the time it is heard the sound is most of a second
into that second. What matters is that the number does not run away — 14 ms of
change over two minutes — and that every frame was presented within its own
second, which is what the picture's cadence promises. At 60 fps, where a frame
represents a sixteenth of a second, the worst frame of the two minutes is
**14 ms** out, which is under one frame interval.

A later run of the *shipped* build on this machine, while other work shared
the GPU, reproduced the mean: 0.13 ms over 4,648 frames, with two frames
stalled by the machine (one second each) that the trace records as two
outliers. The window drops frames rather than dragging the clock, so the
stalls cost picture and never sound.

**What the formula alone gives, and why there is a loop.** The picture waits
by the ring's depth plus the delay the stream reports to the device
(`pw_time.delay`), and that report does not describe every buffer between the
stream and the speaker. Open loop, the sound led the picture by a steady
**37.0 ms at 60 fps** (worst −54.7, best −20.6, sd 1.7 ms over 7,078 frames)
and by hundreds of milliseconds at 1 fps, where a frame's own second makes the
formula's error larger. Rather than bake a constant into the model, the window
steers the hold by eight percent of the measured error each frame — the same
number the trace reports, so the loop cannot lie to itself — clamped to half a
second. The tables above are what is left after that loop. It settles in about
a second at 60 fps and about half a minute at 1 fps, which is why the first
20-second window is the one that is off.

**An independent check that the sound reaches the device.** A loopback
recording of the default sink's monitor was the first choice and is **not
evidence here**: in this session even a direct `paplay` of a known tone lands
as digital silence in both the sink's monitor and the EasyEffects monitor, so
the recording proves nothing about Planeweaver. What is measured instead:

- `pactl list sink-inputs` shows the presentation's stream on the system's
  audio chain while it plays: `application.name = "Planeweaver"`,
  `media.role = "video"`, `Corked: no` — attached and running, not idle.
- The drift above is derived from the stream's own device position
  (`ticks − delay`). That position cannot stay within 14 ms of the file for
  120 seconds unless the device consumes 48,000 frames every second, so the
  samples are reaching an output that runs in real time.

The output it reaches is the system's **default** sink — on this machine the
USB headset; on a presentation machine the HDMI output to the projector when
that is the default. Planeweaver never picks a device.

## The process

`packaging/ffmpeg-runner.c` is Planeweaver's small front end to the static
FFmpeg libraries:

```text
planeweaver-ffmpeg WIDTH HEIGHT FILE [--rotate DEGREES] [--audio]
```

It opens one file, decodes the best video stream and — only when `--audio` is
given — the best audio stream, scales and turns each frame to the window's
size as BGRA, and writes the frames to standard output together with a 16-byte
header each. With `--audio` it first writes a 24-byte preamble (rate, channels,
format, the first sample's media time) to **file descriptor 3** and then the
samples. A file with no audio stream still gets a preamble, with no channels,
so the application knows the video is silent instead of waiting.

The window reads the pictures on a worker thread and keeps the newest one: a
window that paints slower than the file drops frames instead of holding the
decoder back, so a slow paint costs frames and never memory, the clock or the
sound. That last part matters because the runner writes the picture and the
sound from one loop; a window allowed to block the frame write would starve
the speaker with it. The UI thread never decodes or waits.

The sound goes through its own ring — four seconds of it, padded with silence
when the device is late and trimmed when it is early — and both counters ride
in the trace, so a run that padded or dropped says so.

The application starts the decoder for the current presentation and kills it on
Back to the map, panel close, another map, leaving the campaign or quitting. On
Linux the child also gets `PR_SET_PDEATHSIG`, so a killed application cannot
leave an orphan. A decoder that exits non-zero is reported in the Media sheet
and the presentation stops; the players' window does not stay black.

The decoder is found from `PLANEWEAVER_FFMPEG`, then beside the executable,
then in `../lib/planeweaver` or `../share/planeweaver`, and only last as a
system `ffmpeg` for developer runs. The AppImage's `AppRun` sets
`PLANEWEAVER_FFMPEG` to its absolute AppDir path, so a system FFmpeg can never
shadow the shipped one. The system-FFmpeg fallback plays picture only: it
applies the angle through its own `rotate` filter and writes no sound.

## What was built

The exact configure line (`tools/dev/build-ffmpeg.sh`):

```text
--disable-everything --disable-autodetect --disable-network
--disable-doc --disable-htmlpages --disable-manpages --disable-podpages
--disable-txtpages --disable-debug --disable-shared --enable-static
--enable-small --disable-x86asm --disable-programs
--enable-protocol=file
--enable-demuxer=mov,matroska
--enable-decoder=h264,hevc,vp8,vp9,aac,opus,vorbis,mp3
--enable-parser=h264,hevc,vp8,vp9,aac,mpegaudio,vorbis
--enable-bsf=vp9_superframe
--enable-swscale --enable-swresample --disable-avfilter
```

No encoders, no filters, no network, no GPL components. FFmpeg 7.1.1, sha256
`733984395e0dbbe5c046abda2dc49a5544e7e0e1e2366bba849222ae9e3a03b1`. The
script writes `COPYING.LGPLv2.1` and `SOURCE.txt` beside the binary; the
source archive, the configure line, the runner source and the rebuild command
are the source offer. The runner's source is in this repository, so the LGPL
relinking obligation is met.

`--disable-x86asm` is deliberate: the build machine has no nasm, and the
decoder is fast enough at the players' window size. C-only also keeps the
Windows cross build to a C compiler.

## Sizes

| Artefact | Bytes | Notes |
|---|---:|---|
| `planeweaver-ffmpeg`, picture only (the previous runner) | 2,686,176 | H.264/HEVC/VP8/VP9 and swscale |
| `planeweaver-ffmpeg`, picture and sound (this change) | 3,267,904 | + AAC/Opus/Vorbis/MP3, swresample and the sound loop |
| the runner's growth | **+581,728 (0.55 MiB, +21.7%)** | the whole of the sound in the decoder |
| AppImage with this runner | 28,944,888 | measured after `appimage-release.sh` |
| same tree, previous runner | 28,649,976 | the same AppDir repacked |
| **the sound's share of the AppImage** | **294,912 (0.28 MiB)** | with minus without, same tree |
| same tree, no decoder at all | 27,662,840 | the decoder's total share is 1,282,048 |

The AppImage is built by `tools/dev/appimage-release.sh`, which links the
runner with `tools/dev/build-ffmpeg.sh`. The "same tree" figures are the same
AppDir repacked with the previous runner, and then with the decoder and its
notices removed, so the difference is the decoder and nothing else.

The sound adds **no library to the bundle**: the application already links
`libpipewire` for capture, and the runner is a static binary. The ZIP for
Windows is **not** measured here: the cross build needs mingw-w64, no mingw is
installed on this machine, and `tools/dev/build-ffmpeg.sh --target windows`
stops with a sentence that says so. The Windows release gate still fails when
`planeweaver-ffmpeg.exe` is missing, so video and sound are never silently
absent from a ZIP that ships.

## Coverage, measured

Seven generated 2-second samples plus a rotated one decoded at 320×180, all 48
frames at 25 fps, each run paced to about 1.96 s of real time. Every container
below was also run with `--audio`, and its samples arrived at 48 kHz stereo and
the signal's own frequency (a 440 Hz tone measured 440 Hz after resampling
from 44.1 kHz).

| Container / codec | Picture | Sound |
|---|---|---|
| MP4, H.264, with AAC audio | 50 frames | AAC, 2.02 s |
| WebM, VP9, with Opus audio | 50 frames | Opus, 2.02 s |
| MKV, H.264, with MP3 audio | 50 frames | MP3, 2.02 s |
| MP4, HEVC (`hvc1`) | 48 frames | — |
| fragmented MP4, H.264 | 48 frames | — |
| MOV, H.264, 1:1 aspect | 48 frames, letterboxed | — |
| WebM, VP8 | 48 frames | — |
| MP4, H.264 with a 90° display matrix | 48 frames, portrait and letterboxed | — |

Rotation was checked against a lossless H.264 RGB clip made from a 320×180
picture, so the decoder's output can be compared with the source byte for
byte, at both capture sizes. The "box" column is the picture's rotated
bounding box, scaled to fit the frame and centred — the geometry
`pw_app::RotatedFit` defines:

| Frame | Angle | Drawn | Bounding box |
|---|---|---|---|
| 1280×720 | 0° | every pixel | x 0..1280, y 0..720 |
| 1280×720 | 90° | x 437..841, full height | x 437.5..842.5 |
| 1280×720 | 180° | every pixel | x 0..1280, y 0..720 |
| 1280×720 | 270° | x 437..841, full height | x 437.5..842.5 |
| 1280×720 | 30° | x 222..1057 | x 221.6..1058.4 |
| 1000×620 | 0° | x 0..999, y 28..590 | x 0..1000, y 28.8..591.2 |
| 1000×620 | 90° | x 325..673, full height | x 325.6..674.4 |
| 1000×620 | 180° | x 0..999, y 28..590 | x 0..1000, y 28.7..591.2 |
| 1000×620 | 270° | x 325..673, full height | x 325.6..674.4 |
| 1000×620 | 30° | x 140..859 | x 139.7..860.3 |

At a frame where the scale is exact, the quarter turns are pixel-exact copies
of the source: 320×180 turned 90° into 180×320 gives **57,600 of 57,600**
pixels identical to the clockwise transpose, and the same for 180° and 270°.
0° at 320×180 reproduces the source with **0** differing channels.

A still goes through the window's own rasteriser instead of the decoder's, so
the two are checked against each other: the campaign's `tenna.webp` (402×420)
presented at 45° into a 1280×720 window matches a reference rotation built
from the source, centred on the same box, to a mean channel difference of
**9 of 255** at a 10× downscale, with the same colour at the centre. Turning
is clockwise: the source's top-left corner moves up and to the right, which
is what both measurements show.

A file that is not a video exits non-zero with a one-line reason; the Media
sheet shows it as `Could not play <name>: <reason>` and the map returns.

## The captures

The pictures live in this workshop's diary beside the other media surfaces',
at `docs/media/media/present-*` — not in this repository, which keeps the
mechanism. They are the DM's window on its **Players** segment with
`diego_muere.mp4` turned 30° and unmuted, through the same `App` methods the
sheet's controls call (`PLANEWEAVER_GPUI_MEDIA_PRESENT`,
`PLANEWEAVER_GPUI_MEDIA_ANGLE`, `PLANEWEAVER_GPUI_MEDIA_SOUND`), at
1280 × 720 and 1000 × 620 in Dark and Light. The sound control is a 30 px
toggle, primary when the sound is on: the published four measure `#fafafa` on
the `#0a0a0a` surface in Dark and `#171717` on the `#ffffff` surface in Light,
at both sizes. It is a button rather than a checkbox because gpui-kit's
checkbox paints its indicator from a theme token that, in a window created
after the theme change, still carried the *other* mode's primary: measured
`#171717` on the dark surface at 1000 × 620 while 1280 × 720 read `#fafafa`,
with the app reporting the control checked and the backend available in the
same run.

## The app's own media window

The Media tab and the Media sheet can open an item in a floating window over
the DM's app as well as present it. The window is the note window's chrome: a
title bar with the file's name and kind, maximize/restore and close. Playing
there is not presenting: the players' window keeps its own picture and its
decoder is untouched, opening the window presents nothing, and closing it
stops nothing. The window uses the same trimmed runner, started at its own
frame size, with no sound and no rotation — it is a way to look at a file, not
the projector. Pause stops draining the frame queue so the decoder blocks,
Play resumes, Stop drops the process, and the time readout counts the spans
that were actually playing. An animated GIF keeps its own frame delays.
Closing the window, leaving the surface or deleting the item drops the
process, and a timed proof run checks that no `planeweaver-ffmpeg` child is
left after a stop. There is still no scrub bar and no seeking.

A still fits the frame by default and can be zoomed with the wheel, the −/+
buttons or **1:1**, up to 400 % or the picture's own fit when that is already
larger. Dragging pans only while the picture is larger than the frame, and
**Fit** resets both scale and pan. Zoom and pan are view state in
`pw_app::MediaViewer`; maximizing and restoring the window changes the frame,
never the scale. The geometry is `pw_app::media_fit_scale`,
`media_zoom_range`, `media_effective_scale` and `media_clamp_pan`, each with
its own test.

## Limits

- **The sound is on this machine only.** It goes to the system's default
  output. A cast to the Chromecast is video-only and stays that way.
- **No volume control.** Mute is the whole control: a slider is a new control
  kind for this sheet, and the default-muted rule makes the binary choice the
  one that matters. The device's own volume is where a level is set.
- **macOS and Windows have no sound backend yet.** The Windows runner is built
  with the same audio decoders, but the application asks for no sound there
  because there is no Rust output backend (WASAPI or CoreAudio) in this
  change; the sheet says so instead of offering a dead control — the checkbox
  is not drawn at all where `AudioOut::available()` is false, and the field
  carries only the platform's sentence. The Rust workspace still
  cross-compiles for `x86_64-pc-windows-msvc` (the PipeWire module and its
  dependency are target-gated to Unix), and the Windows ZIP therefore ships a
  picture-only `planeweaver-ffmpeg.exe` whose audio code is never asked for.
- **AV1 is not enabled.** AV1 phone exports are still rare; enabling it would
  add a decoder and a parser and is a measured change, not a silent one.
- **HDR is not tone-mapped.** A 10-bit HDR phone clip decodes and plays, but
  its colour is converted without a tone-mapping filter.
- **Display-matrix flips are ignored** (90/180/270 rotations are applied).
- **No hardware decode** and no seeking: this is a handout player, not a media
  player. There is no scrub bar and no loop.
- **The angle is not remembered.** It lives with the presentation, and the
  presentation is not saved; a saved session never contains a rotation.
- **The Windows ZIP now requires `planeweaver-ffmpeg.exe`** and fails the
  release if it is missing, so video is never silently absent there. The cross
  build needs mingw-w64 (`tools/dev/build-ffmpeg.sh --target windows`); no
  mingw is installed on this machine, so that binary was **not** built or run
  here, and no ZIP size is reported.

## If a pure-Rust swap is wanted later

`openh264` + `libvpx` + an MP4/Matroska demuxer would be roughly 5–8 MB and
would remove the subprocess, but we would own frame pacing, scaling, rotation,
error recovery and the codec gaps, and H.264's patent position is not simpler
in Rust. The player's interface is small — a start, a stream of BGRA frames
with timestamps, a stream of samples, an end or a reason — so swapping the
process for an in-process decoder later is realistic. It is not a drop-in
today: HEVC, fragmented MP4, rotation handling and the audio decoders would all
need equivalent crates.
