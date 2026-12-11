# Assets: where every shipped image comes from

This directory holds the images and icons the app ships. Each group states
its origin, licence and the command or file that makes it, so an audit does
not have to guess.

## `branding/` and `icons/`

The Planeweaver mark. It is the maintainer's own logo: human-made, released
as **CC BY 4.0**, attribution "Planeweaver logo, © Daniel Cancelas, CC BY
4.0". `branding/README.md` carries the full licence and the trademark note.

The six SVGs in `branding/` are the source of truth. `pw_logo.svg` is the
mark; the padded, small, square and two tile variants are derived from it by
the maintainer. `branding/generate.py` only rasterises those SVGs with
`rsvg-convert` and packs the PNGs into the Windows `.ico` and macOS `.icns`
containers with ImageMagick; it draws nothing. Every file in `icons/` is a
raster of one of those SVGs, so the app icon is derived from the human-made
logo as well. No generated or traced art is involved.

## `campaign-icons/`

The ten campaign presets. They are **Tabler Icons 3.57.0** (outline, MIT),
vendored byte for byte from the pinned release. [`campaign-icons/SOURCES.md`](campaign-icons/SOURCES.md)
names the collection, icon, licence and checksum for each file, and
`tools/dev/vendor-campaign-icons.py` fetches and verifies them. The SVGs are
shipped as they are and tinted with `currentColor`; there are no raster
derivatives in this directory.

Nothing under `assets/` is AI-generated, AI-traced, outpainted or upscaled.
A generated picture used by a test lives in a test fixture or under `/tmp`,
never here.
