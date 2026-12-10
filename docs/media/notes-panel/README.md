# Notes panel captures

The real GPUI window, with the Notes sheet open, at the two supported minimums
in both themes. GPUI cannot read its own surface back, so these are compositor
captures, not `--dump` renders.

- **Build:** the branch under test (`notes-panel`), debug profile, through
  `tools/dev/cargo.sh build -p pw-desktop`.
- **Compositor:** a nested `niri` 26.04 on the maintainer's Wayland session.
  Its winit output followed the nested window: 1280×720 for the `-1280x720`
  pictures and 1000×620 for the `-1000x620` ones. The nested window was
  resized; no physical output's mode, scale, transform or position was read
  or changed.
- **Capture:** `niri msg action screenshot-screen -p false --path <file>` from
  the nested session, after fullscreening the app.
- **Theme:** `PLANEWEAVER_GPUI_THEME=dark` / `light`.
- **Panel:** `PLANEWEAVER_GPUI_PANEL=notes` runs the same
  `App::open_notes_panel` the `N` key and the bottom row call.
- **Campaign:** a temporary loose-folder campaign under a temporary
  `XDG_CONFIG_HOME`. Its `maps/Keep.png` is open; `notes/Keep/` holds three
  notes with `maps: maps/Keep.png` in their frontmatter, `notes/Lore/` and
  `notes/Places/` hold other folders, and `notes/Timeline.md` sits at the top
  level. The library configuration points only at that temporary campaign
  folder, so no personal campaign appears.
- **Map:** a generated 1680×1050 stone-floor picture; the fog is the app's own
  starting fog, not an edit.

Sizes: 1280×720 and 1000×620, Dark and Light. The pictures are
`notes-panel-<size>-<theme>.png`.
