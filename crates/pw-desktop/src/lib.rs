//! The desktop client, as a library.
//!
//! The binary is a thin shell around this: the window, the input handling
//! and the command-line faces that open no window. The application itself —
//! the document, the camera, the fog, the brush, the tools, the tokens, the
//! publish, the session and the panels — is [`pw_app`], and it knows nothing
//! about a window.
//!
//! # One shell
//!
//! GPUI is the application's only shell. It owns its own GPU device and
//! presents its own surface, so the map crosses to it as a read-back and
//! upload: a CPU copy of the frame, about 3-5 ms at the sizes a table uses.
//! That cost is measured and accepted; the chrome is gpui-kit's and lives in
//! the GPUI window.
//!
//! The shell is the window and its input, never the document, the camera,
//! the fog or the session file: [`App`] holds those and [`gpui_shell`] drives
//! them. The `--dump` path renders the map and its fog offscreen and has no
//! chrome, because GPUI exposes no surface readback.
//!
//! # Where the code is
//!
//! * [`pw_app`] is the window-free application: the state, the tools, the
//!   camera, the fog, the tokens, the session and the keyboard model.
//! * [`gpui_shell`] is the only place that knows GPUI: the two windows, the
//!   translation from GPUI keystrokes to [`Key`], the player window's
//!   placement, and the chrome split into modules under `chrome/`.
//! * [`commands`] holds the flags that open no window: screens, capture,
//!   extensions and the offscreen PNG.
//!
//! # Usage
//!
//! ```text
//! planeweaver [MAP-IMAGE] [--grid N] [--maps DIR] [--player-view]
//!             [--player-window] [--token IMAGE] [--shell gpui]
//!             [--list-displays] [--capture DISPLAY] [--list-extensions DIR]
//!             [--dump FILE]
//! ```
//!
//! With no image the window opens on the start screen: the campaigns the
//! campaign library found, their maps as preview cards from the library's
//! 320 px cache, and the import, new-campaign and open-map actions. Picking a
//! map opens it in the editor, where the arrows choose a card and Enter opens
//! it. With an image, that image is
//! opened directly: it is the map, the fog starts fully shrouded, and the
//! left mouse button reveals while the right shrouds. A run that asks for
//! the map view without a map (`--player-view`, `--player-window`,
//! `--dump`) still gets the generated sample map with part of its fog
//! revealed, so the fog's edge and both opacities are visible at once.
//!
//! Keys: `m` opens the map library, `g` the token panel, `,` the settings,
//! `space` toggles the players' preview, the arrows pan, `+`/`-` zoom, `[`/`]`
//! resize the brush, `escape` closes the layer in front (and does nothing
//! when none is open), `q` quits, and the middle mouse button resets the
//! camera.

use std::time::Instant;

pub mod commands;
pub mod gpui_shell;

pub use commands::write_png;
pub(crate) use commands::{parse_dump_size, player_dump_path};
pub use pw_app::{
    brush_disc_diameter, clamp_brush_radius, load_map, load_map_for_open,
    load_map_for_open_with_progress, load_session, load_session_with_progress,
    notes_panel_body_height, notes_split, player_projection, same_path, sample_document,
    sample_map, session_path, try_load_map, try_load_map_with_progress, view_projection, App, Args,
    Assets, CampaignForm, CampaignRename, CategorySection, CategoryView, CharacterSave,
    CharacterTarget, FogPreset, GlanceState, HomeConfirm, HomeFocus, HomeMenu, HomeRow,
    HomeSection, HomeState, ItemRename, Key, LibraryEntry, LoadStage, LoadedMap, MeasureMode,
    MeasureUnit, Measurement, MediaMenu, MediaMove, MediaRow, MediaState, MediaTrashEntry,
    MediaView, Modifiers, NoteMode, NoteMove, NoteOpen, NoteRow, NoteSave, NoteView,
    NotesPanelConfirm, NotesPanelMenu, NotesPanelRename, NotesPanelRenameTarget, NotesPanelState,
    NotesSplit, NotesSplitDrag, NoticeAction, OpenCharacter, OpenNote, PathKind, PathRequest,
    PathState, PathTarget, Presentation, RenameTarget, Screen, SelectionAction, SelectionMenu,
    SettingsScope, Stroke, TokenEdit, TokenSelection, Tool, ViewportGrab, DEFAULT_CELL_FEET,
    FEET_TO_METRES, HEIGHT, MAP_ASSET, MAX_BRUSH_RADIUS, MIN_BRUSH_RADIUS, NOTES_PANEL_BODY_CHROME,
    NOTES_SPLIT_BOTTOM_MIN, NOTES_SPLIT_DEFAULT, NOTES_SPLIT_DIVIDER, NOTES_SPLIT_TOP_MIN,
    UNDO_DEPTH, USAGE, WIDTH,
};

/// When the process started, for the cold-start measurement.
///
/// `main` marks it before anything else; a caller that does not mark it (a
/// test, an embedder) measures from its own first frame instead.
static PROCESS_START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

/// Mark the process's entry point, for `PLANEWEAVER_STARTUP_LOG`.
pub fn mark_process_start() {
    PROCESS_START.get_or_init(Instant::now);
}

/// Log the first presented frame's time since process start, once.
///
/// Off unless `PLANEWEAVER_STARTUP_LOG` is set.
pub fn note_first_frame() {
    static FIRST: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    if FIRST.set(()).is_err() {
        return;
    }
    if std::env::var_os("PLANEWEAVER_STARTUP_LOG").is_some() {
        let started = PROCESS_START.get().copied().unwrap_or_else(Instant::now);
        eprintln!(
            "planeweaver: first frame after {:.0} ms",
            started.elapsed().as_secs_f64() * 1000.0
        );
    }
}

/// Run the application until its window is closed.
///
/// This is the whole program: the window, the input handling and the
/// tools. The binary calls it and reports what went wrong.
pub fn run(args: Args) -> Result<(), String> {
    // The two commands that need no window are about the screens, not
    // about the map.
    if args.list_displays {
        return commands::list_displays();
    }
    if let Some(display) = args.capture.clone() {
        return commands::capture_once(&display);
    }
    if let Some(directory) = args.list_extensions.clone() {
        return commands::list_extensions(&directory);
    }

    // GPUI is the only shell. The library keeps `run` as the one entry point
    // the binary calls; the window and its input live in `gpui_shell`.
    gpui_shell::run(args)
}
