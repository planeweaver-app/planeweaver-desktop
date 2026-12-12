# Media

Every screenshot in this folder is a capture of the running application on a
real battle map; `platform.png` is the project's own diagram. Nothing here is
a mock-up.

| File | What it is |
|---|---|
| `desktop-client.png` | The desktop client's own window: the identity card, the tool rail, the brush card, the status pill, the Share control and the map with the fog painted. |
| `players-view.png` | The players' picture: the same map with the fog opaque, the explored rooms only, and the tokens the players may see. |
| `token-panel.png` | The token panel: the token gallery, the tokens on this map, the label editor and the size and rotation controls. |
| `share-panel.png` | The Share panel, with the Screen and Chromecast tabs and the screens the session found. |
| `campaign-library.png` | A campaign in the start screen, with its maps, characters and notes. |
| `platform.png` | The platform diagram: the DM's laptop, the projector, each player's phone and an online session, over one core. It is not a screenshot: it was generated with an AI image tool (not recorded) and the maintainer reviewed and accepted it for documentation on 2026-12-12. It is published under CC BY 4.0 ("Planeweaver platform diagram, © Daniel Cancelas, CC BY 4.0"), the licence for its published form. |
| `notes-file-manager/` | The notes file manager: list and grid selection, the folder menu and the Notes settings, at both sizes and themes. |
| `start-details/` | The start screen's Media tab, the settings sheet and the language menu at both sizes and themes; its README records the state and the hooks. |
| *(the media surfaces are kept outside this repository)* | The Media tab, the Media sheet and a video playing in the players' window, and a presented video turned 30° with the sheet's Rotation and Sound controls. This repository keeps the mechanism (`docs/media.md`). |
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

The presentation pictures are kept outside this repository:
the same kind of capture, with the DM's window on its **Players** segment so
the presentation fills it, the campaign's own `diego_muere.mp4` turned 30°
and unmuted through the `PLANEWEAVER_GPUI_MEDIA_PRESENT`,
`PLANEWEAVER_GPUI_MEDIA_ANGLE` and `PLANEWEAVER_GPUI_MEDIA_SOUND` hooks, which
are the same `App` methods the sheet's controls call. Their state and hooks are
written down beside them.

The map and the token art are the authors' work and are not covered by this
repository's licence.
