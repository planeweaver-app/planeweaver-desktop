# Presented media captures

A video shown to the players, turned thirty degrees and unmuted, with the
Media sheet's **Presentation** section beside it: the status line, the four
quarter-turn chips, the free angle field and **Reset**, and the **Sound**
checkbox with its hint. Two window sizes, both themes.

GPUI cannot read its own surface back, so these are compositor captures, not
`--dump` renders.

- **Build:** the `media-sound` branch, `--release` profile, through
  `tools/dev/cargo.sh build --release -p pw-desktop`, into the shared
  `target-agents` cache.
- **Compositor:** a nested `niri` 26.04 on the maintainer's Wayland session.
  Its winit output followed the nested window: 1280 × 720 for the
  `1280x720` pictures and 1000 × 620 for the `1000x620` ones. The nested
  window was moved to the floating layout and sized by its own id; no
  physical output's mode, scale, transform or position was read or changed.
  The nested window was not resized after the app was launched; the app
  window was sized to the output and checked against it before each shot.
- **Capture:** `grim` on the nested `WAYLAND_DISPLAY`, capturing the nested
  output after the size check the script prints.
- **Theme:** `PLANEWEAVER_GPUI_THEME=dark` / `light`.
- **State:** `PLANEWEAVER_GPUI_HOME=open:0:maps` with
  `PLANEWEAVER_GPUI_HOME_MAP=gremoria_fondo.png` opens a campaign map;
  `PLANEWEAVER_GPUI_PLAYER_VIEW=1` is the DM's own **Players** preview, which
  is where the presentation is drawn when the DM looks at it;
  `PLANEWEAVER_GPUI_PANEL=media` opens the sheet;
  `PLANEWEAVER_GPUI_MEDIA_PRESENT=diego_muere.mp4`,
  `PLANEWEAVER_GPUI_MEDIA_ANGLE=30` and `PLANEWEAVER_GPUI_MEDIA_SOUND=on`
  present it, turn it and unmute it. Every one of those is the same `App`
  method the sheet's control calls.
- **Campaign:** a temporary library under `/tmp/opencode/media-fixture` with
  one campaign, one map and the product's own `diego_muere.mp4`; the
  maintainer's campaigns are not touched (`XDG_CONFIG_HOME` and the library
  file point only at the fixture).
- **Decoder:** the built `planeweaver-ffmpeg` from
  `tools/dev/build-ffmpeg.sh`, named by `PLANEWEAVER_FFMPEG` so a system
  FFmpeg can never stand in.

A 30° turn is visible as the picture's top-left corner moving up and to the
right, with black wedges in the corners: that is a clockwise turn, the same
direction the field's number means. The measured rotation geometry is in
`docs/media.md`.

The nested `niri` and the fixture live outside the repository, under
`/tmp/opencode`, and are not committed.
