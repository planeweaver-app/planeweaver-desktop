# Start screen details: media, language and the rail

The four surfaces that were wrong at `a59856d`, captured from the running
GPUI window in a nested `niri` at 1280 × 720 and 1000 × 620 in Dark and
Light.

- **Build:** `tools/dev/cargo.sh build -p pw-desktop`, debug profile, from
  `fix/start-screen-details`; the shared `target-agents` cache.
- **Compositor:** a nested `niri` 26.04 on the maintainer's Wayland session.
  Its winit output followed the nested window: 1280 × 720 for the
  `1280x720` pictures and 1000 × 620 for the `1000x620` ones. The nested
  window was moved to the floating layout and sized by id; no physical
  output's mode, scale, transform or position was read or changed.
- **Capture:** `grim` on the nested `WAYLAND_DISPLAY`, after fullscreening
  the app inside the nest.
- **Theme:** `PLANEWEAVER_GPUI_THEME=dark` / `light`;
  `PLANEWEAVER_APPEARANCE` points at a fixture file that says English and
  "the theme's own accent" (`{"accent":{"mode":"theme"}}`), so each Light
  picture also shows the accent that follows it (`#171717`).
- **Campaign:** a temporary library under `/tmp/opencode/pw-start-details`
  with `Hollow Crown` (three maps, three pictures and a `Chapter 1` folder
  under `media/`) and `Sunken Vault` (two maps); no personal campaign
  appears.
- **States:**
  - `media-*`: `PLANEWEAVER_GPUI_HOME=open:0:media` with
    `PLANEWEAVER_GPUI_HOME_HOVER=1`, so the rail shows the selected row
    (Hollow Crown: fill, primary edge, open dot) and a hovered row (Sunken
    Vault: lighter fill, raised ink, no edge) in the same frame, beside the
    Media tab's **Add media** header, **New folder** and the list/grid pair.
  - `settings-*`: `PLANEWEAVER_GPUI_HOME=open:0`,
    `PLANEWEAVER_GPUI_PANEL=settings` and
    `PLANEWEAVER_GPUI_LANGUAGE_MENU=1`; the language dropdown shows the
    three names with no per-item icon and the active one filled by the
    primary, and the accent row shows the theme's own `#rrggbb`.

`capture.sh` (kept outside the repository, under `/tmp/opencode`) starts the
nest, sizes the window by id, runs the binary with the hooks above and
captures the nested output; it never focuses or resizes another session's
window.
