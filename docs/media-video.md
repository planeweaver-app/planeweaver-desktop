# Video in the players' window

**Status: shipped, silent.** Video plays in the players' window from the
Media sheet through a separate, trimmed FFmpeg process. There is no audio
path anywhere in that window; a video with sound plays picture-only.

The AppImage is **28,744,184 bytes** with the decoder, its licence and its
source notice. Repacking the same tree with the decoder removed gives
**27,757,048 bytes**, so the decoder's own share is **987,136 bytes
(0.94 MiB)**. The rest of the difference from older builds is the code main
landed while this branch was in flight, not video.

## The process

`packaging/ffmpeg-runner.c` is Planeweaver's small front end to the static
FFmpeg libraries. It opens one file, decodes the best video stream, scales
and letterboxes each frame to the players' window size as BGRA, applies the
MP4 display matrix (phone rotation), and writes frames to standard output
paced by their own timestamps. Audio streams are never opened. The players'
window reads the pipe on a worker thread through a queue of three frames;
the decoder blocks when the window is behind, so a slow paint skips frames
instead of growing memory, and the UI thread never decodes or waits.

The application starts it for the current presentation and kills it on
Back to the map, panel close, another map, leaving the campaign or quitting.
On Linux the child also gets `PR_SET_PDEATHSIG`, so a killed application
cannot leave an orphan. A decoder that exits non-zero is reported in the
Media sheet and the presentation stops; the players' window does not stay
black. The presentation is view state: it is never written to the session
and never enters the undo history.

The decoder is found from `PLANEWEAVER_FFMPEG`, then beside the executable,
then in `../lib/planeweaver` or `../share/planeweaver`, and only last as a
system `ffmpeg` for developer runs. The AppImage's `AppRun` sets
`PLANEWEAVER_FFMPEG` to its absolute AppDir path, so a system FFmpeg can
never shadow the shipped one.

## What was built, and its real size

| Artefact | Bytes | Notes |
|---|---:|---|
| `planeweaver-ffmpeg` (runner + static libs, stripped) | 2,686,176 | the shipped decoder |
| trimmed `ffmpeg` CLI, same components plus the rawvideo encoder | 3,128,928 | measured for comparison; not shipped |
| FFmpeg's HEVC decoder | ≈286 KB text+data | included: phone videos are often HEVC |
| AppImage, same tree without the decoder | 27,757,048 | isolates the decoder's share |
| AppImage with the decoder | 28,744,184 | measured after `appimage-release.sh` |
| decoder's compressed share | 987,136 | with minus without |

The runner is smaller than the CLI and removes the CLI's option parser,
filters and encoder from the shipped process, so it is the one used.

The exact configure line (`tools/dev/build-ffmpeg.sh`):

```text
--disable-everything --disable-autodetect --disable-network
--disable-doc --disable-htmlpages --disable-manpages --disable-podpages
--disable-txtpages --disable-debug --disable-shared --enable-static
--enable-small --disable-x86asm --disable-programs
--enable-protocol=file
--enable-demuxer=mov,matroska
--enable-decoder=h264,hevc,vp8,vp9
--enable-parser=h264,hevc,vp8,vp9
--enable-bsf=vp9_superframe
--enable-swscale --disable-avfilter
```

No encoders, no audio, no filters, no network, no GPL components. FFmpeg
7.1.1, sha256
`733984395e0dbbe5c046abda2dc49a5544e7e0e1e2366bba849222ae9e3a03b1`. The
script writes `COPYING.LGPLv2.1` and `SOURCE.txt` beside the binary; the
source archive, the configure line, the runner source and the rebuild
command are the source offer. The runner's source is in this repository, so
the LGPL relinking obligation is met.

`--disable-x86asm` is deliberate: the build machine has no nasm, and the
decoder is fast enough at the players' window size. C-only also keeps the
Windows cross build to a C compiler.

## Coverage, measured

Seven generated 2-second samples plus a rotated one decoded at 320×180,
all 48 frames; each ran in about 1.96 s, so the runner paces itself to real
time:

| Container / codec | Result |
|---|---|
| MP4, H.264, with AAC audio | 48 frames, audio ignored |
| MP4, HEVC (`hvc1`) | 48 frames; HEVC's parser prints warnings on this sample but decodes |
| fragmented MP4, H.264 | 48 frames |
| MOV, H.264, 1:1 aspect | 48 frames, letterboxed |
| WebM, VP9 | 48 frames |
| WebM, VP8 | 48 frames |
| MKV, H.264 | 48 frames |
| MP4, H.264 with a 90° display matrix | 48 frames, rotated portrait and letterboxed, matching FFmpeg's own autorotate within 1.5 mean RGB levels |

A file that is not a video exits non-zero with a one-line reason; the Media
sheet shows it as `Could not play <name>: <reason>` and the map returns.

## The app's own viewer

The Media tab and the Media sheet can open an item in the DM window as well
as present it. Playing there is not presenting: the players' window keeps its
own picture and its decoder is untouched. The viewer uses the same trimmed
runner, started at the DM window's size; Pause stops draining the frame queue
so the decoder blocks, Play resumes, Stop drops the process, and the time
readout counts the spans that were actually playing. A still is contained in
the window; an animated GIF keeps its own frame delays. Closing the viewer,
leaving the surface, presenting anything or deleting the item drops the
process, and a timed proof run checks that no `planeweaver-ffmpeg` child is
left after a stop. There is still no scrub bar and no seeking.

## Gaps

- **AV1 is not enabled.** AV1 phone exports are still rare; enabling it would
  add a decoder and a parser and is a measured change, not a silent one.
- **HDR is not tone-mapped.** A 10-bit HDR phone clip decodes and plays, but
  its colour is converted without a tone-mapping filter.
- **Display-matrix flips are ignored** (90/180/270 rotations are applied).
- **No hardware decode** and no seeking: neither the presented picture nor
  the app's own viewer is a scratchable media player. There is no scrub bar,
  no loop and no audio.
- The Windows ZIP now requires `planeweaver-ffmpeg.exe` and fails the release
  if it is missing, so video is never silently absent there. The cross build
  needs mingw-w64 (`tools/dev/build-ffmpeg.sh --target windows`); no mingw
  is installed on this machine, so that binary was **not** built or run here.
  `build.ps1` copies an existing decoder beside the development executable.

## If a pure-Rust swap is wanted later

`openh264` + `libvpx` + an MP4/Matroska demuxer would be roughly 5–8 MB and
would remove the subprocess, but we would own frame pacing, scaling,
rotation, error recovery and the codec gaps, and H.264's patent position is
not simpler in Rust. The player's interface is small — a start, a stream of
BGRA frames, an end or a reason — so swapping the process for an in-process
decoder later is realistic. It is not a drop-in today: HEVC, fragmented MP4
and rotation handling would all need equivalent crates.
