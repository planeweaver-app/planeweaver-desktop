# pw-desktop

The desktop client, `planeweaver`: a window that shows a map and its fog,
painted with the mouse, saved next to the map.

## One shell, one application

`cargo build --release -p pw-desktop` builds the app, and `planeweaver` with
no arguments opens it in **GPUI**, the only shell, by the maintainer's
decision. The
start screen, map, fog, tokens, tools, panels and session are one
`pw_app::App`, re-exported as `pw_desktop::App`; the shell is the window and
its input, and nothing that changes the document lives in it.

There is no second build: `--no-default-features` compiles the same
application. `--shell gpui` is accepted as a deprecated no-op, and
`--shell winit` fails with a sentence that says GPUI is the only shell.

The choice is not free, and this README says where it costs:

* GPUI has no surface readback, so `--dump` renders the **map and its fog**
  offscreen through `pw-render`, at the requested size, with no window and
  **no chrome**. The chrome is GPUI's; it cannot be in that picture. A proof
  that needs the whole window is a screenshot.
* Placing the players' window is one compositor path (niri's IPC) when GPUI's
  `display_id` is ignored. On another compositor the shell says in the DM's
  chrome that it could not confirm the output.
* The binary is large: the release binary is 72,073,864 B (68.7 MiB)
  unstripped and 52,664,168 B (50.2 MiB) stripped. Those are the numbers the
  decision was made against.

## What draws the picture

The shell draws the map the same way the rest of the project does. The
document becomes a draw list in `pw-viewer`, and `pw-render`'s wgpu executor
draws that list. Nothing in this crate draws a map or a fog itself, so what
the renderer's tests prove about the fog's edge and its opacity is what a
person sees on the projector.

That frame is drawn into a `Bgra8Unorm` texture - the channel
order GPUI's atlas stores a picture in, so no swap is needed - read back
through one reused buffer and copied once into the image GPUI uploads, because
GPUI owns a different wgpu device. That copy is the price of this shell:
**0.85 ms** of frame work for a pan and **1.28 ms** for a stroke at
2560×1440, on top of GPUI's own draw and atlas upload, which puts a frame at
about 2.7–3.7 ms of CPU and one vblank (163 fps on a 165 Hz panel) while the
window is alone on its output, and 0 frames and 0 CPU ticks in 10 s at rest.
The before and after, the tool-switch latency and what a separate surface
would buy are in the project's engineering notes. The chrome is
GPUI's own and is drawn over that image; it is not part of the offscreen
`--dump` picture.

The player-facing window has none of the chrome. It is the players'
picture: the same map, the same camera and an opaque published fog, and no
chip, pill, rail, sheet or navigation can appear on the projector.

### The colours are the file's colours

The map is uploaded as the bytes that are in the PNG and composited in that
same space, so a pixel leaves the renderer as the byte that entered it and a
50% token over a grey is the 50% a person computing in the file's own space
would predict. That takes one format decision per link, and they have to agree:

* `pw-render` uploads pictures as `Rgba8Unorm` (no sRGB decode on sample) and
  draws into `*Unorm` targets (no sRGB encode on write);
* the shell's present path is `Bgra8Unorm` and GPUI's atlas stores those
  bytes raw, so GPUI applies no transform of its own.

`pw-render`'s `tests/colour_chain.rs` proves the formats and the arithmetic
without a GPU, and `tests/present_path.rs` proves the presented pixels with
one. The before/after measurements, the commands and
the proof pictures are in
the project's engineering notes, outside this repository.

## The start screen

A bare `planeweaver` opens on the campaigns, the way the legacy application
greeted a DM; `planeweaver map.png` still opens that map directly. The screen
is a **mode of the same window and the same `App`**, not a second application:
`App::open_home` sets `Screen::Home`, returning from the editor sets it again,
and opening a map returns to `Screen::Editor`, which is everything the rest of
this README describes.

**A campaign is a project, and one is open at a time.** The 248 px rail lists
every campaign the library found: a `book-open` icon for a campaign, a
`folder` for a loose folder of images, its name and its map count. The row the
keyboard is on carries the focus border; the open campaign carries the word
`Open` and a muted fill. The pane beside the rail previews the campaign the
rail points at — its first map from the library's 320 px cache, its kind, its
map count, its folder and an *Open campaign* key — so a press or Enter opens
what the DM is looking at. Opening another campaign replaces the first; the
switch writes nothing.

**One campaign open: its maps, characters and notes.** The header has the
campaign's name at 30 px, its counts (`5 maps · 4 characters · 4 notes`), its
folder, *Open map…* and *Import image…*. Below it, the Maps / Characters /
Notes tabs show one collection at a time with its count. A map card's preview
is the library's cached 320 px PNG (`pw_store::library::CampaignLibrary`),
decoded once per map, never the full map. Characters come from
`<campaign>/characters/` and notes from `<campaign>/notes/`, read once when
the campaign opens; they are lists to read, not editors yet. A campaign with
no maps shows the empty state that carries the import; an empty character or
note list says where its files live.

**Import is an image, and it copies.** *Import image…* asks the system dialog
for one image and copies it into the open campaign's `maps/`; with no campaign
open it makes a new campaign named after the image's folder. *New campaign*
opens the form: a name and an optional folder of maps. Both go through the
library's own import: images are copied, never moved or overwritten, a taken
name gets ` (2)`, and no session, fog or tokens are invented for them.
*Open map…* opens a loose image as the map, outside any campaign.

**Path selection is the operating system's dialog, not a second browser.**
Every action that needs a path asks `rfd` for the real desktop chooser, using
its `xdg-portal` backend, so the dialog is the one the person already knows and
the build needs no GTK headers. With a campaign open, *Import image…* asks for
one image filtered to the formats the library reads; *Open map…* asks for one
image too, and opens it rather than copying it. The new-campaign form's folder
is a folder. The blocking call runs on GPUI's background executor and its
answer returns as a model message: a chosen path imports or opens, a
cancellation changes nothing. If no dialog can open (no display, no session
bus and no zenity or kdialog helper), the UI says why and shows one typed
field as the fallback; that field is not the default path.

**New campaign** opens a small form: the name, an optional folder of maps
chosen with the same system dialog, and Create/Cancel. The name may not be
empty, may not contain a path separator, and may not be `.` or `..`; a name
already used by a campaign (case-insensitively) is a message in the form, not
a silent suffix. Nothing is overwritten: the form creates `<campaigns
folder>/<name>/maps/` and refuses if that directory exists. With no folder the
campaign starts legitimately empty, and it opens on its own empty state.

**The keyboard is the screen's own model.** Tab steps the groups — the
campaign rail, the tabs, the map cards — the arrows move inside the group that
has them, and Enter opens the campaign or the map. `N` opens the new-campaign
form, `O` opens a map on its own, `I` imports an image, Escape closes the open
campaign and `Q` quits; the bottom hint row spells them. The group with the
arrows always shows it: the row's border, the tab group's border, or the
card's border. While the form or the dialog's typed fallback is in front it
owns the keyboard, so the arrows cannot move the list underneath and Escape
closes the modal instead of closing the campaign. Escape on the rail, with
nothing open, still quits.

Every control has an accessible name and a role, the page title is a level-1
heading, and the selected row or tab is the accessibility tree's active
descendant while the screen holds focus. The rail's rows are buttons, the
tabs are tabs with `aria-selected`, and the character and note rows are read-
only list items rather than buttons that do nothing.

While the start screen is up, the map frame is not built, the pointer handlers
that reach the fog are not registered, no players' window can open
(`open_player_window_now` refuses), no session is written (there is no map
path), and `App::handle_key` sends every key to the start screen's own model.
A tool key cannot change the fog until a map has been opened. The editor's
back arrow returns to the same campaign with the same map selected; the
document is left in place, so opening that map again returns to it.

## The DM's chrome

The map is the page: there are no docked bars, and the map pass still fills the
window. The chrome floats over it in the lineage of Dungeon Revealer Desktop —
white surfaces, a deep teal accent, real Lucide icons — and every surface is
fully opaque. Nothing dims to a ghost while the DM is looking at the map; the
test for that is the chrome's own, in `tests/hud.rs` and the shell's unit
tests.

* The top-left **identity card** is the map's identity: a teal map mark, the
  name at 13 px, its size and fog at 11 px, and a back arrow that returns to
  the campaign start screen. It saves the editor's session first and leaves
  the document in place, so opening the same map again returns to it; the
  window is not reloaded. A failed save keeps the editor open and the hint
  line says the map is not on disk, so the back control never leaves
  silently.
* Under it the **tool dock** is `Tool::ALL`: seven 44 px rows, each with a real
  icon, its title and its number key. The tool in hand is filled teal; the
  rest are ghost rows on the same white card. Under Reveal and Shroud the
  **brush card** appears: a true-scale disc, the radius, `−`/`+` steps, a
  Circle/Square pair and a whole-map action. Under Measure the card is a
  2x2 grid of equal tiles - **Line/Circle** over **Cone/Square** - and a
  **Show to players** toggle. With Select, Token or the viewport in hand the
  card is not there and its pixels belong to the map.
* The top-right **status pill** is one combined fact, not two: the published
  picture leads and the disk qualifies it. `Live` (success, radio),
  `Live · unsaved` (warning), `Stale` (warning), `Stale · unsaved` (warning),
  `Saved` (neutral, check: never published), `Unsaved` (warning). The word
  carries the state; colour and icon are supplements. It is display only:
  saving never publishes, publishing never saves. Under it is **Share**;
  while a share is live it reads **Sharing** in the danger tone and still
  opens the picker.
* The bottom row reads left to right: the **navigation** (`Maps` / `Tokens` /
  `Settings` with their keys on one white card), the **DM view / Players**
  switch, and the **hint**, a compact card of the four shortcuts a DM needs:
  tools, players' view, brush and undo. The switch centres on the stage
  between the navigation and an open sheet, so opening a sheet never buries
  it; the hint yields its place when the stage is too narrow for both, and
drops its last shortcuts whole rather than wrapping one inside a word.

A pointer over the identity card, a pill, the dock, a brush card, the view
switch, the navigation, the hint or a panel never reaches the map: no fog is
painted, no token is dragged and the camera does not pan. A click on a row acts
on the row. When a text field has the keyboard, the application's shortcuts
stay out of the way; otherwise the keys below still work. A drag that started
on the map and ended over the chrome still finishes there, so the stroke is
published and saved.

Maps, Tokens and document Settings are right-hand sheets: 380 px wide, 16 px
in from the window edge, 14 px radius, fully opaque, because no text sits on
translucency. Their header is an icon, a sentence-case title, a one-line
purpose and a close button. The global Settings screen on the start screen is
a full-window mode. Share is a popover under its own control, not a sheet:
any of those sheets can stay open beside it, and closing either surface
leaves the other where it was. The corner chrome moves left of a sheet rather
than being buried, and the view switch stays centred on the window in both
dock states and beside an open sheet; the sheet's content keeps a 2 px
clearance for the switch at the 1000 × 620 minimum.

`PLANEWEAVER_DUMP_SIZE=1280x720` is honoured **only with `--dump`**: it sizes
the offscreen picture instead of using 1280x720. Without `--dump` the variable
is ignored and the window uses its real size.

The shell also accepts `PLANEWEAVER_GPUI_PANEL=library|tokens|settings|share`, and
the older `PLANEWEAVER_PANEL=tokens|settings` name still opens those two, so a
proof script keeps working. The rest of its hooks are in its own section below.

The map library is part of the DM's window, not a system file dialog, and the
players' picture is a second window under the DM's control; closing it does
not close the DM's window.


## Building it

```sh
tools/dev/build.sh                    # the application and the cast sender
tools/dev/cargo.sh build --release -p pw-desktop   # the application alone
```

```powershell
.\build.ps1                           # Windows: the application and the cast sender
```

The default build is [`tools/dev/build.sh`](../../tools/dev/build.sh) on POSIX
systems and [`build.ps1`](../../build.ps1) (or `build.cmd`) on Windows. It
leaves the binary at `target/release/planeweaver` (or
`$CARGO_TARGET_DIR/release/planeweaver`) and also builds
`tools/planeweaver-cast/target/release/planeweaver-cast`; on Windows the two
artifacts end in `.exe`.

It needs a Vulkan (or GL) device at run time. It does **not** need a display
to build or to test: the tests drive `App` and the shell's pure layout and
routing functions, not a window.

The GPUI stack is linked into every build. A clean release build took
**226 s (3 min 46 s)** on this machine; the stripped and unstripped binary
sizes and the cold-start numbers are in the project's architecture notes.

## Running it

```sh
cargo run -p pw-desktop                       # the start screen: campaigns and their maps
cargo run -p pw-desktop -- map.png            # that map, in the editor
cargo run -p pw-desktop -- map.png --grid 140 # a different square size
cargo run -p pw-desktop -- --maps ~/maps      # the library panel, over the sample map
cargo run -p pw-desktop -- --maps a --maps b  # more than one library folder
cargo run -p pw-desktop -- --player-view      # start in the player's view
cargo run -p pw-desktop -- --player-window    # a second window for the projector
cargo run -p pw-desktop -- --token orc.png    # draw new tokens with an image
cargo run -p pw-desktop -- --list-displays    # the screens, with their names
cargo run -p pw-desktop -- --capture DP-3     # grab one frame from a screen
cargo run -p pw-desktop -- --dump shot.png    # the map and fog, offscreen, no chrome
```

`cargo run -p pw-desktop` also prepares the cast sender: the repository's
Cargo runner (`.cargo/config.toml` runs `tools/dev/cargo-run.sh`) builds
`tools/planeweaver-cast/target/release/planeweaver-cast` before starting the
app, and the app finds it in the cast workspace's own target. The Chromecast
tab therefore works without a second manual build. The sender keeps its
separate workspace and lockfile; `cargo build -p pw-desktop` alone does not
build it, and `tools/dev/build.sh` is the non-run build of both.

`--shell gpui` is accepted as a deprecated no-op. `--shell winit` fails with
a sentence that says the winit shell was removed. `--list-displays` and
`--capture` need no window.

### `--dump`

GPUI exposes no surface readback, so `--dump` renders the map through
`pw-render` into an offscreen texture at `PLANEWEAVER_DUMP_SIZE` (or
1280×720) and writes that PNG. It creates no window and needs no display
session (a GPU device is still required). **The file is the map and its fog;
the chrome is not in it**, because the chrome is GPUI's and there is no honest
way to read the window back. A proof that needs the whole frame, chrome
included, is a window screenshot.

With `--player-window`, the dump also writes `shot.player.png`, the players'
picture at the same size with the published fog.

With `--player-window` there are two windows: the DM's, where the map shows
through a translucent fog, and the players', where the fog is opaque. The
players' window goes fullscreen on the second monitor when there is one:
Windows, X11 and macOS request the platform fullscreen after opening there
(macOS uses simple fullscreen — borderless, covering the screen including the
menu bar — rather than a native fullscreen Space, so the projector fills the
panel at once and cannot be animated or hidden by Mission Control), and other
Wayland compositors receive a fullscreen request with the compositor choosing
the output. It draws
the map's own `PlayerView` (centre, zoom and rotation) with its own window's
aspect, so the two cameras are independent: panning or zooming the DM's view
cannot move the players' picture, and resizing the players' window shows more
of the map at the same centre and zoom. The window opens without stealing
keyboard focus from the DM; F11 in either window toggles its fullscreen, a
left drag moves it, and closing it does not close the DM's window. There is
no OS-global hotkey: on Wayland that would need the desktop portal's
GlobalShortcuts, which this build does not implement, so F11 works while one
of Planeweaver's windows has keyboard focus.

The DM's own window can show the same picture. The **Players** side of the
view switch draws the published fog opaque, with the player camera and the
player's tokens, and a `PLAYERS' PREVIEW` badge says which view is showing;
the **DM view** side returns to the translucent working fog. The projector is
unaffected either way.

### Sharing the players' view

The **Share** control opens one picker, not a pair of tabs: screens and
Chromecast/AirPlay receivers are the same list, each row saying what it is.
The destination used last is remembered per user, appears first and is
preselected, so reopening the picker puts the choice the DM keeps reaching for
under the pointer. The preference lives in a small per-user file (see
[Where the Share preferences live](#where-the-share-preferences-live)); it is
never written into a map or a session.

The control is truthful. It reads **Sharing** exactly while the players'
window exists or the casting child process is alive, and **Share** otherwise.
Its cast mark and word take the highest-contrast foreground token against the
button's composited fill, so the sharing tint stays legible in both themes.
A window the compositor closed, or a cast whose process ended, changes the
word without anyone pressing Stop. The control always opens the picker; while
a share is live the picker shows the live destination and a fixed danger
**Stop sharing** foot, so switching destination never needs a stop first.
There is one share at a time: choosing any destination stops the current one
first, and the picker says which one it stopped.

Share is a floating card, not a mode. Opening it does not close Maps, Tokens
or document Settings, and closing a sheet does not close the picker. The
global Settings screen on the start screen is a full-window mode, so opening
it closes the picker instead of hiding it behind the screen. While a share is live, a press on the map paints without
dismissing the card, so the DM can keep working with the cast's progress in
view. Without a live share, a press
on the map dismisses the picker and reaches the map in the same gesture.

#### Screen placement, by platform

The placement decision is one `pw_app::share::SharePolicy` value computed from
the detected platform and, for Hyprland, from whether its IPC answered. Its
table is what the shell reads; there are no platform `if`s in the picker.

| Session | Picker | What the shell does |
| --- | --- | --- |
| Windows | lists `Display N` with its physical size, position and primary mark | opens the players' window on the chosen monitor with its bounds and `display_id`, then borderless-fullscreens it on that monitor when there is more than one display |
| X11 | lists RandR monitors with their connector name, size, root-window position and primary mark, consistent with `--list-displays` | opens the players' window on the chosen monitor's rectangle (`WindowBounds::Windowed` at the RandR rect; GPUI's X11 `display_id` is only the X screen index for visual selection), then requests `_NET_WM_STATE_FULLSCREEN` when there is more than one monitor. A window manager may still override the initial placement or the fullscreen request |
| macOS | lists displays with their real CoreGraphics origins, size and primary mark, consistent with `--list-displays` | opens the players' window on the chosen display with its bounds and `display_id`, then enters simple fullscreen (borderless, covering the screen) on that display when there is more than one display |
| Wayland, niri | lists the outputs | opens the window, moves it with `niri msg action move-window-to-monitor` when it is not on the target output, fullscreens it with `fullscreen-window` and reads the placement back; on a single display it skips the move and still fullscreens it. F11 also toggles fullscreen through niri's IPC |
| Wayland, Hyprland | lists `hyprctl monitors -j` outputs when it answers | no live move: the window is opened where Hyprland puts it with the auto notice, asks for fullscreen, and the picker says a listed row cannot pin the output. An empty `hyprctl monitors` array is reported as no monitors, not as a failed answer |
| Other Wayland (GNOME, KDE, Sway, …) | no list | the picker explains that the compositor chooses the output, offers one action to open the players' window, and says to move it with the compositor's shortcut or a window rule; the window requests fullscreen |

This build writes no compositor window rule. The old per-screen **Rule…**
action, its preview block and the backed-up write path are gone, so nothing
writes `niri/config.kdl` or `hypr/hyprland.conf`. niri still gets live
placement through its IPC; Windows, X11 and macOS get the window manager's own
display placement (X11 through the RandR rectangle, with the window manager
free to override it); Hyprland and the remaining Wayland compositors place
the window themselves, the picker says how to move it with the compositor's
own shortcut or rule, and never claims a monitor was chosen.

#### Chromecast

Discovery runs `planeweaver-cast --discover --json --discover-timeout 2` in
the background, whether or not a screen is also listed. The picker shows
**Searching…** while it runs, then the receivers from the agreed
`[{name, address, kind}]` array. An empty array, or a tool that could not run,
is explained as a normal state — on many networks mDNS/SSDP multicast is
blocked — and never raised as a dialog.

There is no typed-address fallback in the picker and no list of addresses that
worked before: discovery is the only way it lists a receiver. On a network
that blocks multicast the picker explains the empty result and offers **Search
again**; the cast tool's own by-address path is unchanged. Starting a cast
spawns

```
planeweaver-cast --map <map path> --session <session path> --cast <address-or-name>
```

and keeps the child. Stop sends SIGTERM (so the tool tears its Cast session
down), waits for it, and kills and reaps it only if it does not exit. If
`planeweaver-cast` is on neither `PATH`, beside the Planeweaver binary, nor
in the cast workspace's target, the picker says so and names
`cargo run -p pw-desktop` and `tools/dev/build.sh`; it does not pretend to
cast. The lookup also honours `PLANEWEAVER_CAST_TARGET_DIR`, the shared-cache
override `tools/dev/build.sh` uses.

The tool reads the map and the session file itself and materialises the
**published** view; the desktop application sends it no frames. Opening a cast
writes the session once first, so the first frame is current.

#### Where the Share preferences live

The last destination is one small JSON file:

| Platform | Path |
| --- | --- |
| Linux and other Unix | `$XDG_CONFIG_HOME/planeweaver/preferences.json`, or `$HOME/.config/planeweaver/preferences.json` |
| macOS | `$HOME/Library/Application Support/planeweaver/preferences.json` |
| Windows | `%APPDATA%\planeweaver\preferences.json` |

`PLANEWEAVER_PREFERENCES` overrides the whole path. A missing or damaged file
falls back to the defaults; it never stops the application. A file written
before the picker (with a `tab` or remembered addresses) still opens; those
fields are ignored.

The **Viewport** tool (key `5`) draws the players' frame on the DM's map as a
rectangle in the `PlayerView`'s own rotation. Drag inside it to move it, drag a
corner to resize it from the opposite corner (the frame's shape is fixed), and
drag the round grip above the top edge to turn it. Every drag goes through
`PlayerView::with_center`, `PlayerView::for_rect` or
`PlayerView::with_rotation` and is saved with the document. The rectangle is
drawn only while the Viewport tool is in hand and the DM's window is in the DM
view; the players' window never draws it.

Placement follows the Share policy above. On Windows and macOS the shell uses
GPUI's own placement (`display_id` plus the target display's bounds), and the
window manager honours it. On X11 GPUI's `app.displays()` lists X screens, not
monitors, so the shell enumerates RandR monitors through `pw-capture` (the same
list `--list-displays` uses), picks the target monitor, and opens the players'
window on that monitor's root rectangle; GPUI's X-screen id is only used for
the visual choice. A window manager may still override that initial geometry.
With more than one display the shell then asks GPUI to fullscreen the window
on the display it opened on: Windows borderless-fullscreens it, the Windows
backend creates the window on the target monitor directly so a mixed-DPI move
does not rescale the bounds, and fullscreen covers that monitor; X11 requests
`_NET_WM_STATE_FULLSCREEN`; macOS uses simple fullscreen (borderless, covering
the screen including the menu bar) instead of a native fullscreen Space, so a
projector fills the panel immediately and is not moved or animated by Mission
Control. On a single display those platforms keep the windowed placement. On
niri the shell asks the compositor where the window landed, moves it through
niri's IPC if it is on the wrong output, and reads the result back; on a
single display it still fullscreens the window through niri's IPC. GPUI's
fullscreen request is a no-op under niri, so F11 goes through niri's IPC as
well. `niri msg -j windows` does not report fullscreen state, so the shell
remembers the state it set per niri window id (a new window starts windowed);
that keeps a second open from toggling a fullscreen window back out, while
each F11 toggles once. The action takes the window id directly, so the DM's
window keeps its focus. On other Wayland compositors the shell does not claim
a placement at all: it requests fullscreen, the compositor chooses the output,
and the Share picker says to move the window with the compositor's shortcut
or a window rule (a Hyprland monitor row opens through the same auto path and
shows the auto notice).
`PLANEWEAVER_PLAYER_OUTPUT=NAME` names niri's output explicitly for a startup
window and is read only under niri; it has no effect on Windows, X11, macOS or
other Wayland compositors. This is the one compositor-specific path in the
product.

The players' window shows the **published** fog: what the DM last published,
not what they are painting right now. Publishing happens when a stroke ends,
which is what the existing desktop application does, so the players see a
finished stroke and never half of one.

The application builds on **stable** Rust and is built and tested here on
Linux/Wayland; GPUI's own platform support is the limit. It needs a working
GPU driver. On a Wayland session, run it with the Wayland display set; on a
bare X11 session, with `DISPLAY`.

## Keys and mouse

| Input | Effect |
| --- | --- |
| `1` | Select: click, Ctrl+click, drag tokens, pan on empty map |
| `2` | the reveal brush |
| `3` | the shroud brush |
| `4` | put a token down |
| `5` | the players' viewport tool: move, resize and rotate the frame |
| `6` | Measure: drag a line, a circle from its centre, a 53-degree cone, or an axis-aligned square |
| `7` | Ping: click the map to mark a spot for the DM and the players |
| left click/drag | select or drag a token, pan, reveal the fog, edit the frame, measure, or ping |
| right drag | shroud it again (or edit the frame, like the left button); with Select it opens the token menu |
| middle click | fit the whole map in the window |
| shift | invert the brush: reveal becomes shroud |
| alt | pan the map without touching the fog |
| `space` or `p` | toggle the DM's view and the players' preview |
| `ctrl+tab` | switch between the DM's view and the players' preview |
| `f11` | toggle fullscreen of the players' window (from either window; under niri through its IPC) |
| `ctrl+s` | publish the fog to the players |
| `ctrl+z` | undo the last fog edit |
| `enter` | publish the fog to the players |
| arrows | pan |
| `+` / `-`, wheel | zoom |
| `[` / `]` | shrink or grow the brush |
| `t` | pick the next token image |
| `s` | save the fog now |
| `m` | open the map library |
| `g` | open the token panel (`g` again closes it) |
| `n` | open the notes panel (`n` again closes it) |
| `,` | open the settings (`g` and `,` switch panels; Escape closes) |
| `escape` | close an open panel; with none open, save and quit |
| `q` | save and quit (never while a panel or text field owns the keyboard) |

The brush is measured in the fog's own cells, so it covers the same fraction
of the map whatever resolution the fog was stored at. Its size, shape and
**Whole map** controls live in the rail only while Reveal or Shroud is in
hand.

A **tool** is a mode, not a state: the mouse button that acts is still the
mouse button that acts, so switching tools never changes what the left button
does by surprise. Shift inverts the brush, so one brush does both.

**Whole map** belongs to the brush tool it sits under: Reveal reveals every
fog cell, Shroud shrouds every fog cell. It is one button, not a fourth brush
mode, so it acts once and a press on the map still paints with the brush. It
is one undoable fog edit; on a map that is already fully revealed (under
Reveal) or fully hidden (under Shroud) it changes nothing at all, so there is
no revision, no timestamp, no publish, no save and no undo entry.

The **Measure** tool drags a straight line, a circle from its centre out for
a radius, a 53-degree cone from its apex, or an axis-aligned square from its
first corner. Its four modes are a 2x2 grid of equal tiles under the rail,
all visible with the one in hand filled, the same segmented choice as the
brush's shape. Settings chooses feet or metres; the choice is saved
with the map's settings. One grid square is 5 ft (1.524 m), because a map
does not carry a physical cell size in this version. The reading is local
view state: it is never in the document and never saved, and it is gone when
the tool changes. It belongs to the DM by default; the card's **Show to
players** toggle draws the same mark **and its distance** on the players'
window while the option is on; off is the original's behaviour and the window
shows neither mark nor number. The number is the DM's own text in the map's
unit (feet or metres), 16 px light glyphs on an eight-direction dark halo,
sitting above the line's midpoint, the circle's centre, the cone's axis or
the square's top edge. The mark is drawn with the same halo under a light
line, the token labels' own treatment, so it reads over a dark map as well
as a bright one.

A **square** takes the drag's longer dimension as its side and keeps the
first corner as its anchor, so a 3-cell by 2-cell drag is a 15 ft square and
the pointer lies on its edge, not its corner. Its label is the side, the
same number a line of that length reads; the area is not a second number.

The **Ping** tool is the original's Mark tool: a click publishes a transient
ring at that spot, shown on the DM's map and on the players' window. The ring
starts small, grows and fades over 900 ms, then removes itself. A ping
is never in the document, never saved and never merged; a new ping prunes an
expired one, and an expired ping is simply not drawn. On the players' window
it is one of the few things that redraws without a new published revision.

A **token** snaps to the centre of the grid cell it is dropped in, the way
the existing application's tokens do. The hit test is the model's own: the
token's **rotated** footprint, so a token that has been turned is hit where
it is drawn. A token with an image is drawn as that image; a token without
one is a marker, a disc with a ring around it.

The token images are the images in a `tokens` directory **beside the map**,
because a DM's tokens travel with the map. Press `t` to cycle through them, or
pick one in the token panel; both go through the same selection. The marker is
part of the cycle, so a plain disc is always one press away. `--token IMAGE`
starts the cycle on that image instead. The renderer looks in `tokens/` first
and then beside the map, so an image picked from the gallery is the one that
is drawn.

The tokens are drawn **above** the fog. The fog hides the *map* from the
players; a token is the DM's own thing, and the existing application hides a
token from the players with its own flag rather than with the fog.


## The token panel

`g`, or the **Tokens** button in the bottom-right navigation, opens the token
sheet with three parts.
The top is a grid of the `tokens` directory's images, with **Marker** first
(index zero of the same selection `t` cycles). The selected entry is marked,
and clicking an entry selects it exactly as `t` does. The middle lists the
tokens on the current map by label. The bottom is the selected token's
properties.

A token's properties are the model's own, and every control writes through
`App::apply_token_edit`, so the token's revision moves and the change merges
and saves like any other token edit:

* **Size**, in grid cells: the original's five presets (¼, ½, 1, 2 and 3
  cells) are buttons, and the free size is the same value typed as a number
  of cells. A preset is just a particular number of cells.
* **Rotation**, clockwise in degrees, with 0°, 90°, 180° and 270° one click
  away. The label stays upright when the token turns.
* **Colours**: the token's own body colour and its label's colour, each with
  a colour picker. The model stores opaque sRGB channels, so a translucent
  pick is drawn opaque.
* **Locked**: the token stays selectable, so the DM can open this panel and
  unlock it, but it cannot be dragged.
* **Visible to players**: a hidden token is drawn here at half opacity and
  is absent from the projector's picture. **Players may move it** is
  disabled while the token is hidden, because the model does not let players
  move what they cannot see.
* **Note**: the note the token is linked to, shown by its id. There is no
  note editor in this build, and the panel does not pretend there is; a token
  with no note says so.

These are **document state**. The panel updates the token's own revision and
touches the document, and it does **not** touch the published-token snapshot:
the players see the new size, rotation, colour or label only after the next
publish (`enter` or `ctrl+s`), exactly as they see a moved token only after a
publish.

A new token starts hidden from the players, unlocked, in the original's red,
with a light label. Nothing shows it on the projector until the DM turns
**Visible to players** on and publishes.

Thumbnails are the real files. Each is decoded once, scaled to at most 96 px
on its long side, and cached as a texture for as long as the map is
open; the gallery never decodes a PNG per frame and never keeps a full-size
token image in memory. A file that will not decode is cached as its error and
shown as "won't load", but it is still listed and selectable. Empty states
say which of the three cases applies: no map folder, no `tokens/` directory,
or a `tokens/` directory with no images.

## Settings

`,`, or the **Settings** button in the bottom-right navigation, opens the
document's Settings sheet:

* every theme gpui-kit ships, listed by name (the default pair and all 36
  themes from gpui-kit's `themes/` directory), not just the registered pair;
* the gameplay grid's square size, on a slider, and whether the DM and the
  players see it;
* the fog resolution, on two sliders, applied through
  `MapDocument::set_fog_resolution`, which **resamples** the existing fog - a
  migration, not a re-import. The migration is committed once, on the
  slider's release, never on each drag step;
* the players' view rotation, as four quarter-turn stops (0°, 90°, 180°, 270°);
* the default size for newly placed tokens, in grid cells (a preference:
  existing tokens keep their size).

The fog's 50% DM opacity and the players' opaque fog are **not** settings.
They are the rule the renderer derives from the view, and making them
adjustable would let the projector leak the map.

A panel's body scrolls with gpui-kit's themed scrollbar, and only when its
content overflows; a panel whose content fits has no scrollbar. The settings
theme list is long enough to show it at the minimum window.

The players' view is always on a quarter turn. Its rotation is snapped to the
nearest 90° on read and on set, and the viewport tool's rotation grip snaps
the drag result too. A session saved at 37° opens at 0°; the session keeps
the number as an `f32` for compatibility, and the next save writes the
snapped quarter.

Grid, grid visibility and fog-resolution changes are document edits and move
the document revision; they are **not** in `ctrl+z`. The existing undo is the
fog grid's edit inverse, and these settings are migrations of the document,
not fog strokes. The settings panel says so where a DM can read it. The
default token size is a session preference and does not touch the document.
The document settings are saved in the map's session, so the grid size and a
fog migration come back on restart; `load_session` adopts the saved grid and
fog when the map image is the same size.

A panel owns the keyboard while it is open: the map's tool, pan, zoom and
publish shortcuts do not fire. `escape` closes it, `g`, `,` and `n` switch
panels, and `m` switches to the map library. While a text field has focus,
even those keys are text.

## The map library

`m`, or the **Maps** button in the bottom-right navigation, opens the library
sheet, listing the maps the application knows about. Its rows are placed by
the same layout function the hit test uses, so the hit test and the drawing
cannot disagree. A DM picks one and keeps working: the
map, its fog session, its tokens and the player window all follow, without
restarting.

The list comes from a fixed rule, and the panel shows the folders it
scanned as headings:

1. the directory of the map that is open,
2. a `maps` subdirectory beside it,
3. every `--maps DIR` on the command line, in the order given.

Directories are deduplicated, so naming the open map's own folder again
does not list it twice. A `--maps` directory that does not exist is
skipped: an unplugged drive must not hide the maps that are here. With
`--maps` and no map image, the application starts with the library open,
because there is no map to show yet.

| Input | Effect |
| --- | --- |
| `m` | open the library; `m` again closes it |
| `up` / `down` | move the selection, wrapping at both ends |
| `enter` | open the selected map |
| `escape` | close the library and keep the map |
| left click | select the card and open its map, as on the start screen |

The campaign's maps are the start screen's Maps tab in the sheet: the same
preview cards, the same "All maps" and category groups (foldable), the same
selection and the same press-to-open. `enter` opens the selected card too.
While the panel is open it owns the keyboard and the pointer: arrows do not
pan the map and a drag does not paint the fog behind the panel.

Opening a map decodes the image, builds its document with the current grid
size, loads the session saved beside it, publishes the fog for the player
window, resets the camera and updates both window titles. A file that is
not a readable image is reported in the panel with its name and the
reason, and **nothing is replaced**: the old map, its fog, its tokens and
the players' picture are exactly as they were. Maps are listed by file
extension and decoded only when opened, so a large collection lists
quickly and a broken file is reported at the moment it matters.

## The notes panel

`n`, or the **Notes** button beside Maps, Tokens, Media and Settings, opens
the campaign's notes over the map. The top region is about the map on screen:
its notes, each opening the note in the same surface as the Notes tab, and
**New note**. A map with no notes yet gets a folder under `notes/` named after
it (sanitised, and ` (2)` when the name is taken); the note records the map in
its `maps:` frontmatter. Renaming or moving the map later does not move the
notes or rewrite that path. The bottom region is the campaign's whole notes
tree, drawn by the same component as the Notes tab: breadcrumb, folders first,
fold, drag onto a folder, the internal path picker, and create or delete a
folder. It has its own scroll and a fixed height, so the map's notes cannot
eat the tree. Closing the sheet hides it and nothing else; an open note keeps
its own window and draft.

## The DM's view and the players' preview

The preview is the players' whole picture, not only their fog: it uses the
published fog and tokens, the player camera from the map's `PlayerView`, and
the DM's window's own aspect. A `PLAYERS' PREVIEW` badge and the window title
say which view is showing, and the DM view / Players control (or `space`,
`p`, `ctrl+tab`) switches between them. The projector window is unaffected:
it always shows the players' picture. `--player-view` starts in the preview
so a capture harness gets a deterministic picture.

## Where the fog is saved

Next to the map, as `<map file name>.planeweaver.json` — a whole serialised
document, not just the fog, because the grid, the layers and the fog's own
resolution have to agree with the map they were painted on. Moving the map
takes its fog with it. The file also records the published snapshot - the fog
and the tokens the players last saw - so a restart shows them that state, not
the DM's working edits. The file is written when the brush is lifted, on `s`,
and on the way out; a fresh map with no session file starts fully shrouded.

## The sample map

A run that asks for the map view without giving a map — `--player-view`,
`--player-window`, `--dump` — opens a generated 700×700 map of rooms on a
70 px grid, with the top third of the fog revealed. That is deliberate: it
shows the fog's edge and both opacities without anyone painting first, which
makes it the picture to capture when checking a change to the renderer. A bare
run opens the start screen instead; the sample map is no longer what greets a
DM.

## The shell

`cargo build -p pw-desktop` builds it, and `planeweaver` with no arguments
opens it. `--shell gpui` still selects it explicitly, which is what a script
written before the removal does:

```sh
cargo build --release -p pw-desktop
cargo run -p pw-desktop -- map.png --player-window
```

**It is the real session, not a demo.** The shell owns the same
`pw_desktop::App` (defined in `pw-app`): the same document, camera, fog,
brush, tools, tokens, publish, undo and session file. It adds a window and its input, and drives
`App`'s own methods for every action: `begin_tool`, `paint_later`,
`end_stroke`, `paint_to`, `move_token_to`, `undo`, `publish_to_players`,
`handle_key` and `save_session`. Nothing that changes the document lives in
the shell. The map is opened from the positional image or, with `--maps` and
no image, the first map the library scan found; the library, token and
settings panels drive the same `App` fields and methods. The fog keeps saving
beside the map, and quitting writes it.

The keys are the table above, unchanged: the GPUI keystroke is translated
into the shell-neutral `Key` vocabulary once, then handed to
`App::handle_key`, the application's one keyboard model. Panning (arrows,
alt-drag), zoom (wheel, `+`/`-`), the seven tools, shift-inversion, brush size,
paint and erase, token place, drag and delete, the viewport frame, ping,
the view switch, undo, publish and the save all work.

`--player-window` opens a second GPUI window with the map's `PlayerView` and
its own window aspect, the published fog, an opaque fog and no chrome. It
opens without taking the DM's keyboard focus; F11 in either window toggles its
fullscreen and a left drag moves it. There is no OS-global hotkey (Wayland
would need the desktop portal's GlobalShortcuts, which this build does not
use), so F11 needs keyboard focus on one of the two windows. The DM's window
can preview the same picture with the Players side of the view switch; the
**Share** control opens the picker, which opens the projector window or
starts a cast. A startup window follows the same placement policy as a picker
choice; `PLANEWEAVER_PLAYER_OUTPUT=NAME` names niri's output only under niri.
Closing the players' window does not close the DM's window.

The chrome is built from **gpui-kit's own components**: `Button` for the tool
dock, the navigation, the view switch, Share and every panel action; `Icon`
for the tool, navigation, status and panel glyphs; `Kbd` for every shortcut;
`Input` inside `Field` for the token label and the settings fields;
`Checkbox` for the grid switches; `ListItem` for library and token
rows; `Separator` for the settings dividers. The identity card and the
status pill are GPUI primitives with the theme's colours, because gpui-kit's
`Badge` is a notification bubble rather than a labelled status pill. The
true-scale brush disc, the accessible row labels and the opaque surfaces are
rules the shell's own tests pin.

| gpui-kit component | Where it is used | What the DM sees |
| --- | --- | --- |
| `Button` | dock, navigation, view switch, Share, panel actions | teal filled selection, ghost rows, outline secondary actions |
| `Icon` | tool, navigation, status and panel glyphs | Lucide icons at 13–26 px, never a Unicode stand-in |
| `Kbd` | tool numbers, navigation keys, the hint line | one keycap style for every shortcut |
| `Input` + `Field` | token label, settings, the campaign form | label, field, supporting text |
| `Checkbox` | DM grid, players' grid, show hidden | labelled two-state controls |
| `ListItem` | library and token rows | one selectable row, with an accessible name |
| `Separator` | settings sections, panel header | one hairline rhythm |
| `Alert` | campaign form errors and the typed-path fallback | a message with its own surface, not red text on the page |
| `Theme` | the whole shell | light chrome, teal accent, AA ink; the map stays dark |
| brush disc | none: a `div` disc | the disc at the painted diameter |

### What the picture costs

GPUI owns its own wgpu device, so the map reaches it by the only bridge GPUI
offers: `pw-render` renders the frame into a `Bgra8Unorm` target - the channel
order GPUI's atlas stores a picture in, so no swap is needed - reads it back
through a buffer that is reused, and copies it once into the image GPUI
uploads. That round trip is the price of the shell: **0.85 ms** of work for a
pan and **1.28 ms** for a stroke at 2560×1440, about **2.7–3.7 ms of CPU a
frame** once GPUI's own draw and atlas copy are counted, and one vblank per
frame (interval p50 6.05 ms, p95 6.24 ms) at a 165 Hz panel.

The other half of the feel is the **frame clock**. GPUI parks the frame loop
when nothing is invalidated, so with no help the frames follow the pointer's
report rate: at 125 reports a second, 36% of drag frames were held for three
or four vblanks (18–24 ms) while the frame itself cost 1.4 ms. While the DM is
painting, panning or wheeling, the shell now asks for a frame after every
presented one, and the display sets the rhythm; a still window still presents
**0 frames and 0 CPU ticks in 10 s**. A fog change reaches the screen in about
6 ms at 2560×1440.

The project's engineering notes have the per-stage numbers, the
before/after, the tool-switch latency and what a separate surface would buy.
The maintainer accepted the copy as the price of GPUI; the architecture notes
record the decision and the measurements that led to it.

### Development hooks

Only for the proof; they change nothing unless set.

* `PLANEWEAVER_GPUI_SIZE=WxH` opens the DM's window at that size and keeps the
  whole map fitted while the window is resized.
* `PLANEWEAVER_GPUI_MEASURE=1` runs the measurement sequence and writes its
  JSON to `PLANEWEAVER_GPUI_OUT`; `/tmp/opencode/gpui-shell-ready` marks it.
* `PLANEWEAVER_FOG_SIZE=WxH` sets the fog's resolution (the measurement uses
  the full 4096 over the real 2100×1400 map).
* `PLANEWEAVER_GPUI_REVEAL=1` paints one committed reveal stroke before the
  first frame, so a screenshot shows the fog's edge.
* `PLANEWEAVER_GPUI_STEPS` runs driver steps through `App`'s own paint and
  undo methods, then quits; `PLANEWEAVER_GPUI_PROBE` prints whether the fog
  covers a few points after loading. The two together are the session round
  trip.
* `PLANEWEAVER_GPUI_LOG_INPUT=1` logs the pointer's window positions.
* `PLANEWEAVER_GPUI_PANEL=library|tokens|settings|share` opens one panel (or
  the Share picker) before the first frame. Two names joined by `+`, such as
  `tokens+share`, open both, for the coexistence proof.
* `PLANEWEAVER_GPUI_SHARE_FOUND='[{...}]'` seeds the picker's receiver list
  with the same array `--discover --json` prints, so a capture does not depend
  on the LAN.
* `PLANEWEAVER_GPUI_SHARE_PROBE=1` opens the Share picker, starts the players'
  window, prints the control's word while it exists, stops it, prints the word
  again and quits. It is the headless proof for the Share control.
* `PLANEWEAVER_CAST=/path/to/planeweaver-cast` names the casting tool instead
  of searching `PATH`, the binary's own directory and the cast workspace's
  target. `PLANEWEAVER_CAST_LOG=1` prints the path the lookup chose.
* `PLANEWEAVER_PREFERENCES=/path/to/preferences.json` overrides the Share
  preferences file.
* `PLANEWEAVER_GPUI_TOKEN=X,Y` places a token at that fraction of the map so
  the label editor has something to edit.
* `PLANEWEAVER_PLAYER_OUTPUT=NAME` names the output the players' window must
  land on under niri; other platforms ignore it.
* `PLANEWEAVER_STARTUP_LOG=1` prints the milliseconds from process start to
  the first presented frame; the shell honours it, so cold start is
  measured at the same event.
* `PLANEWEAVER_GPUI_TRACE=path.csv` writes one line per presented frame: the
  edit, the draw-list build, the map pass, the GPU wait, the copy, the
  interval since the last frame and the input-to-present latency. It is the
  instrument the project's engineering notes were taken with.
* `PLANEWEAVER_GPUI_SCENARIO=pan|zoom|paint|tool|static` drives one gesture
  through the `App` methods the pointer and keys call, for
  `PLANEWEAVER_GPUI_SECONDS` (6), at `PLANEWEAVER_GPUI_REPORT_HZ` (125)
  reports a second, after `PLANEWEAVER_GPUI_WAIT_MS` (0) of settling.
  `PLANEWEAVER_GPUI_BRUSH` sets the paint scenario's radius in fog texels (30),
  and `PLANEWEAVER_GPUI_FREE_RUN=1` applies one gesture per frame with no
  timer, which measures the frame path's ceiling rather than a DM's hand.
