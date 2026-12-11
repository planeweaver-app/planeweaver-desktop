# Media

Every picture in this folder is a capture of the running application on a
real battle map. Nothing here is a mock-up.

| File | What it is |
|---|---|
| `desktop-client.png` | The desktop client's own window: the identity card, the tool rail, the brush card, the status pill, the Share control and the map with the fog painted. |
| `players-view.png` | The players' picture: the same map with the fog opaque, the explored rooms only, and the tokens the players may see. |
| `token-panel.png` | The token panel: the token gallery, the tokens on this map, the label editor and the size and rotation controls. |
| `share-panel.png` | The Share panel, with the Screen and Chromecast tabs and the screens the session found. |
| `campaign-library.png` | A campaign in the start screen, with its maps, characters and notes. |
| `notes-panel/` | The map's Notes sheet at 1280×720 and 1000×620, Dark and Light, with the map's own notes above the campaign's tree. |
| `media/` | The Media tab and the Media sheet at both sizes and themes, and a video playing in the players' window. |
| *(the presentation captures live in the diary)* | A presented video turned 30° with the sheet's Rotation and Sound controls is in this workshop's `docs/media/media/present-*` — not here: the diary keeps the media surfaces' pictures, this repository keeps the mechanism (`docs/media.md`). |
| `start-screen.png` | The start screen: the campaigns, the library and the keyboard hints. |

## How they were made

The map is the *Spooky Mausoleum* by DiceGrimorium (Patreon), cropped to 16:9.
The fog is painted by the application itself, through its own brush and its
own paint path, using the `PLANEWEAVER_GPUI_STEPS` driver hook. The tokens
are the product's own round token art.

The window pictures are compositor screenshots: GPUI cannot read its own
surface back, so a frame with the chrome exists only as a screenshot. They
were taken inside a nested `niri`, which draws in an ordinary window on the
session's display; no output's mode, scale, transform or position was read
or changed. The capture is the nested compositor's own output, so the window
in it is exactly the size the picture claims.

The presentation pictures are the diary's, at `docs/media/media/present-*`:
the same kind of capture, with the DM's window on its **Players** segment so
the presentation fills it, the campaign's own `diego_muere.mp4` turned 30°
and unmuted through the `PLANEWEAVER_GPUI_MEDIA_PRESENT`,
`PLANEWEAVER_GPUI_MEDIA_ANGLE` and `PLANEWEAVER_GPUI_MEDIA_SOUND` hooks, which
are the same `App` methods the sheet's controls call. Their state and hooks are
written down beside them, in the diary's `docs/media/README.md`.

The map and the token art are the authors' work and are not covered by this
repository's licence.
