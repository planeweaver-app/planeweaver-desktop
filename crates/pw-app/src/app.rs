//! The application's state and the one constructor that builds it.

use crate::*;
use std::path::PathBuf;
use std::sync::Arc;

use pw_core::brush::Brush;
use pw_core::map::{AssetRef, MapDocument};
use pw_core::projection::Camera;
use pw_core::token::Token;
use pw_core::Point;
use pw_render::gpu::AssetImage;

/// The window's size when it opens, in logical pixels.
pub const WIDTH: u32 = 1280;
pub const HEIGHT: u32 = 720;

/// What the players' window compares to decide whether it must redraw.
///
/// `published` changes when the document's player-facing state changes;
/// `transient` changes for a ping, a shared measurement or the measure-share
/// option; `presentation` changes when a picture is shown or stopped, or is
/// turned, which is a different picture from the map and not a document
/// edit; `sound` changes when the presented video is muted or unmuted, which
/// the running decoder applies in place. Keeping them separate is what lets
/// the players' window stay idle while the DM pans their own camera, yet
/// animate a transient mark, and what lets a mute not restart the decoder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayersFrameKey {
    pub published: u64,
    pub transient: u64,
    pub presentation: u64,
    pub sound: u64,
}

/// The application: the document, the camera, and the window that shows it.
pub struct App {
    /// Which screen the window shows.
    ///
    /// A bare run opens on [`Screen::Home`], the campaigns and their maps.
    /// Opening a map moves to [`Screen::Editor`], which is everything the
    /// application did before the start screen existed.
    pub screen: Screen,
    /// The start screen's campaigns, when it is the screen.
    ///
    /// `None` in an editor run, so a map path never pays for a library scan.
    pub home: Option<HomeState>,
    /// The document being shown.
    pub document: MapDocument,
    /// The map's pixels.
    ///
    /// Shared rather than copied: a 2100x1400 map is twelve megabytes, and
    /// the renderer asks for the asset's pixels once, when it uploads the
    /// texture. Cloning them into every frame cost a copy of the whole map
    /// per pointer motion.
    pub map: Arc<AssetImage>,
    /// The camera over the document.
    pub camera: Camera,
    /// Whether the players' preview is showing in the DM's window.
    ///
    /// The preview is the players' picture: the published fog and tokens,
    /// and the player camera from the map's `PlayerView`, in the DM window's
    /// own shape. The DM view is the working fog at half opacity through the
    /// DM's own camera.
    ///
    /// This flag belongs to the DM's window alone. The second window, when
    /// it is open, is always the players' picture.
    pub player_view: bool,
    /// Whether the players' window was asked for.
    pub player_window: bool,
    /// A counter that changes exactly when the players' picture changes.
    ///
    /// The shell redraws the players' window on this key. Camera moves,
    /// tool changes and a stroke in progress do not touch it; a publish, an
    /// undo, a map load, a grid change and a players' viewport move do.
    pub(crate) players_revision: u64,
    /// The Share picker's state: its destinations and the live truth the
    /// shell reports about the players' window and the casting process.
    pub share: ShareState,
    /// Where the Share preferences are read from and written to.
    ///
    /// `None` when the platform has no config directory. The path is held
    /// here so a test (or a run with `PLANEWEAVER_PREFERENCES`) reads and
    /// writes the same file for the whole session.
    pub preferences: Option<PathBuf>,
    /// The theme, accent and language chosen for this person.
    ///
    /// They are per-user state, never document state: a theme does not travel
    /// with a map. [`App::save_appearance`] writes them back immediately, so a
    /// crash between a choice and a quit does not lose it.
    pub appearance: Appearance,
    /// Where [`App::appearance`] was read from and is written to.
    pub appearance_path: Option<PathBuf>,
    /// The players' frame shape, width divided by height.
    ///
    /// It is the players' window's own shape when that window exists, and
    /// the DM window's when it does not: the rectangle the DM moves is
    /// screen-shaped even before the projector is open. It is an aspect, not
    /// a size, so a window resize changes how much the players see without
    /// changing the view's centre or zoom.
    pub player_aspect: f32,
    /// Why the players' window may not be where the DM thinks it is.
    ///
    /// The shell sets this when it could not confirm the window on the
    /// second output. `None` while sharing is confirmed, and while it is
    /// not sharing at all.
    pub share_notice: Option<String>,
    /// The DM window's last size in physical pixels.
    ///
    /// The shell updates it every frame. It is what a newly opened map fits
    /// its camera to; the fit itself is recalculated when the window
    /// resizes, so this never has to be exact to the pixel.
    pub view_width: u32,
    pub view_height: u32,
    /// The players' viewport drag in progress, if the Viewport tool has the
    /// pointer down.
    pub(crate) viewport_drag: Option<ViewportDrag>,
    /// The document as last published to the players.
    ///
    /// The player window draws this, not [`App::document`]: painting after
    /// a publish must not reach the players until the next publish. It is a
    /// drawing copy made at publication time, not a second editable grid.
    /// The model's published snapshot is `PublishedFog`, which records the
    /// same cells as a bitmask; the viewer builds from a whole document, so
    /// the snapshot is materialised here and replaced wholesale by
    /// [`App::publish_to_players`].
    pub player_document: MapDocument,
    /// The brush, in fog texels.
    pub brush: Brush,
    /// What the mouse does.
    pub tool: Tool,
    /// Where the map is, so that the token images beside it can be found.
    pub map_directory: Option<std::path::PathBuf>,
    /// The path of the map that is open, when one was opened from a file.
    ///
    /// The library uses it to mark the map a DM is already looking at, and
    /// to start its selection there.
    pub map_path: Option<PathBuf>,
    /// Extra directories the library scans, from `--maps`.
    pub map_directories: Vec<PathBuf>,
    /// Whether the map library panel is showing.
    pub library_open: bool,
    /// The maps the library found, grouped by the directory they came from.
    pub library_entries: Vec<LibraryEntry>,
    /// The directories actually scanned, in scan order.
    pub library_directories: Vec<PathBuf>,
    /// Which library entry the keyboard is on.
    pub library_selection: usize,
    /// What the library last had to report: a map that would not open, or
    /// an empty library. `None` while everything is fine.
    pub library_error: Option<String>,
    /// The campaign library the editor's Map library panel manages.
    ///
    /// `None` until the panel is first opened, so a run that only paints a
    /// map never reads the library configuration. It is the same model the
    /// start screen uses: one scan, one thumbnail cache, one set of import
    /// rules.
    pub campaign_library: Option<pw_store::library::CampaignLibrary>,
    /// The campaign that owns the open map, when one does.
    pub library_campaign: Option<pw_store::library::Campaign>,
    /// The Maps sheet's top-level "All maps" group is folded away.
    ///
    /// The start screen keeps its own fold state in [`crate::HomeState`];
    /// the sheet is a second surface with the same grouping, so it keeps
    /// its own. The two never share a window at once.
    pub library_all_maps_collapsed: bool,
    /// The Maps sheet's category folders folded away, by name.
    pub library_collapsed: Vec<String>,
    /// The Maps sheet's category edit mode: drag grips and delete controls.
    ///
    /// The start screen keeps its own in [`crate::HomeState`]; the sheet is
    /// the same list on a second surface, so it has the same edit mode
    /// without borrowing the screen's state.
    pub library_categories_editing: bool,
    /// The Maps sheet's inline new-category field is open.
    pub library_new_category_open: bool,
    /// The open map card menu: which map, and where the press happened.
    pub library_menu: Option<LibraryMenu>,
    /// The delete confirmation in front of the sheet, if any.
    pub library_delete: Option<LibraryDelete>,
    /// The rename form in front of the sheet, if any.
    pub library_rename: Option<LibraryRename>,
    /// Maps opened in this session, newest first.
    ///
    /// The panel keeps them when no campaign owns the open map: a DM who
    /// opened a map from a shared drive can get back to the others without
    /// a folder of their own.
    pub library_recent: Vec<PathBuf>,
    /// The library panel's success line, for the last add, delete, restore,
    /// move or folder action.
    pub library_notice: Option<String>,
    /// The one action that line can take back, when there is one.
    pub library_notice_action: Option<NoticeAction>,
    /// The screens the application can capture itself onto.
    ///
    /// The registry picks a backend and demotes it if it fails, so a
    /// machine with no working capture backend still runs the projection:
    /// the local screen matters more than the picture on the TV.
    pub capture: Option<pw_capture::CaptureRegistry>,
    /// The image a new token is drawn with.
    ///
    /// `None` means a marker: a plain disc, which is what a token with
    /// no image is.
    pub token_asset: Option<AssetRef>,
    /// The token images a DM can pick, in the order they are listed.
    ///
    /// The `tokens` directory beside the map. A DM's tokens travel with
    /// the map, and the legacy application keeps its token images in a
    /// media library beside the maps for the same reason.
    pub token_images: Vec<AssetRef>,
    /// Which of the token images is picked.
    ///
    /// Zero is the marker, and the images follow: the picker is a cycle,
    /// and a DM who wants a plain disc should be able to get back to one
    /// without typing a flag.
    pub token_image_index: usize,
    /// The token panel: the gallery and the tokens already on the map.
    pub tokens_open: bool,
    /// The Characters panel: the campaign's people, placeable on the map.
    pub characters_open: bool,
    /// Which character the Characters panel points at.
    ///
    /// It is the character the panel's one action would place; the map's own
    /// selection is [`App::token_selection`], a different thing.
    pub character_selection: Option<uuid::Uuid>,
    /// The Characters panel's search field.
    pub character_search: String,
    /// What the Characters panel last did, for its status row.
    pub character_notice: Option<String>,
    /// Why the Characters panel's last action failed, for its status row.
    pub character_error: Option<String>,
    /// The token panel's image source picker is open.
    ///
    /// View state: it never reaches the document or the players' window.
    pub token_image_picker: bool,
    /// The last token-image change, for the token panel's status row.
    pub token_image_notice: Option<String>,
    /// Why the last token-image change failed, for its status row.
    pub token_image_error: Option<String>,
    /// The settings panel.
    pub settings_open: bool,
    /// The media panel: the campaign's pictures, animations and video.
    pub media_open: bool,
    /// The campaign's media, shared by the Media tab and the Media panel.
    pub media: MediaState,
    /// The item open in the app's own media window, when one is. View state:
    /// it never reaches the document or the players' window.
    pub media_viewer: Option<MediaViewer>,
    /// A media delete waiting for its confirmation, naming the item.
    pub media_delete: Option<MediaDelete>,
    /// The Notes panel: the open map's notes and the campaign's notes tree.
    pub notes_open: bool,
    /// The Notes panel's state.
    pub notes_panel: NotesPanelState,
    /// The picture the players' window draws instead of the map, when one
    /// is being shown. View state: closing the panel or leaving the campaign
    /// clears it, and it is never written into a session.
    pub presentation: Option<Presentation>,
    /// A counter that moves exactly when [`App::presentation`] changes, so
    /// the players' window redraws for a picture and stays idle otherwise.
    pub(crate) presentation_revision: u64,
    /// Whether the presented video's sound is muted. See
    /// [`App::presentation_muted`]. Muted is the default: nothing in this
    /// application has ever made a sound.
    pub(crate) media_sound_muted: bool,
    /// The gain of the presented video's sound, from 0.0 to 1.0. It is one
    /// setting for the application's sound, shared by the presentation and
    /// the app's own player, so the two surfaces cannot disagree.
    pub(crate) media_sound_volume: f32,
    /// A counter that moves when the sound is muted or unmuted, so the
    /// players' window applies the change on its next frame without starting
    /// the decoder again.
    pub(crate) sound_revision: u64,
    /// Why the presented video's sound could not start, when it could not.
    ///
    /// The picture plays either way; this is what the sheet says so a silent
    /// film is never a mystery. It is view state and is cleared by the next
    /// presentation or by stopping.
    pub presentation_audio_error: Option<String>,
    /// Which sections the settings panel shows.
    pub settings_scope: SettingsScope,
    /// The library roots the global Settings sheet is editing.
    ///
    /// It is a draft: nothing is written until Apply, so removing a folder
    /// by mistake costs a Reset rather than a lost configuration.
    pub settings_roots: Vec<PathBuf>,
    /// The global sheet's last success, shown as a status row.
    pub settings_notice: Option<String>,
    /// The global sheet's last failure, shown as a status row.
    pub settings_error: Option<String>,
    /// The tokens the DM has selected.
    ///
    /// A selection, not a single id: the panel's single-value controls edit
    /// [`TokenSelection::primary`], and the list rows already ask
    /// [`TokenSelection::contains`], so the next pass can add Ctrl+click
    /// without moving the state.
    pub token_selection: TokenSelection,
    /// The label editor's text while it is being edited.
    ///
    /// It is a draft, not the document: [`App::set_token_label`] is the one
    /// path into the token, and it stamps a revision and touches the
    /// document.
    pub token_label_draft: String,
    /// The size a newly placed token gets, in map pixels.
    ///
    /// It starts as 80% of the grid, which is the legacy's sensible default,
    /// and the settings panel can make it something else. It is a
    /// preference: it never changes a token that already exists.
    pub default_token_size: f32,
    /// Where a placed or dragged token lands on the grid.
    ///
    /// Cell centres are the original application's behaviour and the
    /// default. The Tokens panel can switch to grid vertices. It is a
    /// placement mode, not document state: choosing it does not move a token
    /// that is already on the map, and a token's stored position is still a
    /// map-image point either way.
    pub token_snap: pw_core::token::TokenSnap,
    /// The settings panel's drafts, committed by [`App::apply_settings`].
    pub settings_grid_size: u32,
    pub settings_token_size: f32,
    pub settings_fog_columns: u32,
    pub settings_fog_rows: u32,
    pub settings_grid_to_dm: bool,
    pub settings_grid_to_players: bool,
    /// Whether the settings draft measures in metres; off means feet.
    pub settings_measure_metres: bool,
    /// The settings draft's ping final radius, in logical pixels.
    pub settings_ping_thickness: f32,
    /// The settings draft's ping colour; `None` is the theme's accent.
    pub settings_ping_color: Option<pw_core::token::TokenColor>,
    /// The stroke in progress, if the mouse is down.
    pub painting: Option<Stroke>,
    /// Where the pointer has reached since the last frame that painted.
    ///
    /// A motion event only records this and asks for a frame; the paint
    /// happens once, in [`App::paint_pending`], when the frame is drawn.
    /// A mouse that reports thousands of positions a second otherwise asks
    /// for thousands of brush stamps, and a stamp is a disc of cells: the
    /// event loop cannot paint them as fast as an 8k mouse reports them, the
    /// queue of positions grows without bound, and the window stops
    /// presenting — the freeze that a bigger brush makes worse.
    pub pending_paint: Option<Point>,
    /// The Select tool's drag in progress, if the pointer is down.
    ///
    /// A press on a token is a token drag and a press on empty map is a pan;
    /// the press itself does not decide whether it was a click until the
    /// pointer has moved far enough to be a drag.
    pub(crate) select_drag: Option<SelectDrag>,
    /// The DM's ruler, if one is showing.
    ///
    /// Local view state: it is not in the document, never saved, and a
    /// change of tool drops it. It reaches the players only while
    /// [`App::measure_shared`] is on.
    pub(crate) measurement: Option<Measurement>,
    /// Whether the pointer is down for the Measure tool.
    pub(crate) measure_dragging: bool,
    /// The mode the Measure tool's next drag uses.
    pub measure_mode: MeasureMode,
    /// Whether the Measure tool's drawing is also shown to the players.
    ///
    /// Local view state, like the measurement itself: a preference for this
    /// run, never a document field and never saved. Off is the original's
    /// behaviour.
    pub(crate) measure_shared: bool,
    /// The pings in flight: transient marks on the players' and DM's maps.
    ///
    /// Not in the document, not saved, not merged. A ping carries the instant
    /// it was placed, so both windows agree on its age without either of them
    /// driving the other.
    pub(crate) pings: pw_core::ping::Pings,
    /// Counts changes to transient view state (a ping, a measurement, the
    /// measure-share option) so the players' window knows to redraw without
    /// pretending the published document changed.
    pub(crate) transient_revision: u64,
    /// The tokens Ctrl+C copied, and how many pastes deep the next one is.
    ///
    /// The clipboard is the application's own: copying is a document
    /// operation that must work with no desktop clipboard, and a paste has
    /// to make new token ids rather than refer to the originals.
    pub(crate) token_clipboard: TokenClipboard,
    /// The open document's undo history: fog and token edits in one order.
    ///
    /// It belongs to the document, not to the application: opening another
    /// map starts a new one, and nothing about it reaches the session file.
    /// See the `history` module.
    pub(crate) history: crate::history::History,
    /// A token edit stream that is still one undo step.
    ///
    /// Typing a label, dragging a colour picker or holding a size field is
    /// one edit to the DM, not one per keystroke. The step is committed by
    /// the next edit of another property, a pointer gesture, an undo or the
    /// coalescing window ending.
    pub(crate) pending_token_edit: Option<crate::history::PendingTokenEdit>,
    /// The token a Select drag grabbed, as it was at the press.
    ///
    /// The drag itself moves the token once per pointer report; the undo
    /// step is the whole gesture, so the "before" is taken at the press and
    /// committed at the release.
    pub(crate) drag_before: Option<Token>,
    /// The cursor, in map-image pixels.
    ///
    /// `None` until the pointer has actually moved over the window. A
    /// window that opens with the pointer already inside it never sends a
    /// motion event, so the cursor starts unknown rather than at the
    /// origin: a press would otherwise paint the map's top-left corner,
    /// which is exactly the bug the fog's own brush once had.
    pub cursor: Option<Point>,
    /// The clock the edits are stamped with.
    pub stamp: u64,
    /// Where the fog is saved, when a real map was opened.
    ///
    /// A DM paints for an evening and expects the fog to still be there
    /// tomorrow, so the fog is saved next to the map it belongs to rather
    /// than in the application's own directory: moving the map takes its
    /// fog with it.
    pub session: Option<PathBuf>,
    /// The keyboard modifiers, as the shell last reported them.
    pub modifiers: Modifiers,
    /// When the fog's unsaved changes should be written.
    ///
    /// Saving is the whole document: on a large map it is tens of
    /// milliseconds of JSON. Doing it inside the stroke-end input event
    /// would drop frames every time a DM lifts the brush, so the write is
    /// deferred until the pointer has been still for a moment. Quitting and
    /// an explicit save still write immediately.
    pub save_due: Option<std::time::Instant>,
    /// When the players' copy is next published without an explicit Ctrl+S.
    ///
    /// A stream of small edits (typing a token's label, a colour picker)
    /// would otherwise publish once per keystroke, and each publish makes
    /// the players' window draw a whole scene and upload a full image. The
    /// due time is pushed forward by every request, so a burst coalesces
    /// into one publish.
    pub publish_due: Option<std::time::Instant>,
    /// Whether the last attempt to write the session failed.
    ///
    /// A failed write is unsaved work, and the one glance pill names it
    /// rather than reporting the disk as current.
    pub(crate) save_error: bool,
    /// Counts every request to save, so a background write cannot report a
    /// newer edit as saved.
    pub(crate) save_generation: u64,
    /// The newest save generation, visible to the background writer.
    ///
    /// The writer checks it just before writing: an older snapshot must not
    /// overwrite a newer edit, nor a manual save that happened while it was
    /// serialising.
    pub save_epoch: std::sync::Arc<std::sync::atomic::AtomicU64>,
    /// Whether a background save owns the snapshot right now.
    pub save_in_flight: bool,
}

impl App {
    pub fn new(args: Args) -> Self {
        Self::new_with_preferences(args, crate::share::preferences::preferences_path())
    }

    /// Build the application with an explicit Share preferences path.
    ///
    /// `App::new` resolves the platform's own path; this is the seam a test
    /// uses to prove the tab survives a restart without touching a person's
    /// config directory.
    pub fn new_with_preferences(args: Args, preferences: Option<PathBuf>) -> Self {
        Self::new_with(args, preferences, None)
    }

    /// Build the start screen over a given campaign library.
    ///
    /// The library is normally read from the environment
    /// (`LibraryConfig::load`); this is the seam a test uses to point the
    /// screen at a temporary campaign folder, and an embedder's way to supply
    /// its own roots.
    pub fn new_with_library(args: Args, library: pw_store::library::CampaignLibrary) -> Self {
        let mut app = Self::new_with(
            args,
            crate::share::preferences::preferences_path(),
            Some(library.clone()),
        );
        app.open_home_with(library);
        app
    }

    fn new_with(
        args: Args,
        preferences: Option<PathBuf>,
        library: Option<pw_store::library::CampaignLibrary>,
    ) -> Self {
        let screen = Screen::Editor;
        let home = library
            .as_ref()
            .map(|library| HomeState::new(library.clone()));
        let saved = preferences
            .as_deref()
            .map(crate::share::preferences::load_preferences)
            .unwrap_or_default();
        let appearance_path = crate::appearance::appearance_path();
        let appearance = appearance_path
            .as_deref()
            .map(crate::appearance::load_appearance)
            .unwrap_or_default();
        let (mut document, map) = match args.image.as_deref() {
            Some(path) => load_map(path, args.grid),
            None => (sample_document(args.grid), sample_map()),
        };
        let session = args.image.as_deref().map(session_path);
        if let Some(path) = session.as_deref() {
            load_session(&mut document, path);
        }
        // Continue the stamp where the saved document left it. Starting at
        // one again would stamp the first edit of this run - and the undo
        // of a saved token - older than the session it edits, so a merge
        // would let the state the undo removed win.
        let stamp = document.revision.hlc.wall_time.max(1);
        let (map_width, map_height) = document.size();
        let player_document = document.clone();

        // The brush is a fraction of the fog's own lattice, so it looks the
        // same whatever resolution the fog was stored at. A session whose
        // fog resolution is larger than any the current build writes still
        // lands inside the brush's range rather than starting oversized.
        let (columns, _) = document.fog_resolution();
        let radius = crate::tools::clamp_brush_radius((columns as f32 / 64.0).max(4.0));

        let start_library = args.image.is_none() && !args.maps.is_empty();
        let map_path = args.image.clone();
        let default_token_size = (document.grid.square_size as f32 * 0.8).max(8.0);
        let (settings_fog_columns, settings_fog_rows) = document.fog_resolution();
        let settings_grid_size = document.grid.square_size;
        let settings_grid_to_dm = document.grid.show_to_dm;
        let settings_grid_to_players = document.grid.show_to_players;
        let settings_measure_metres =
            document.grid.measure_unit == pw_core::grid::MeasureUnit::Metres;
        let settings_ping_thickness = document.ping.thickness();
        let settings_ping_color = document.ping.color;
        let mut app = Self {
            screen,
            home,
            camera: Camera {
                center: Point::new(map_width / 2.0, map_height / 2.0),
                zoom: 1.0,
            },
            document,
            map: Arc::new(map),
            player_view: args.player_view,
            player_window: args.player_window,
            players_revision: 0,
            share: ShareState {
                last_destination: saved.last_destination.clone(),
                ..ShareState::default()
            },
            preferences,
            appearance,
            appearance_path,
            player_aspect: 16.0 / 9.0,
            share_notice: None,
            view_width: WIDTH,
            view_height: HEIGHT,
            viewport_drag: None,
            player_document,
            brush: Brush::circle(radius),
            tool: Tool::Reveal,
            token_asset: args.token_image.as_ref().map(|path| {
                AssetRef::new(
                    path.file_name()
                        .map(|name| name.to_string_lossy().to_string())
                        .unwrap_or_default(),
                )
            }),
            token_images: Vec::new(),
            token_image_index: 0,
            tokens_open: false,
            characters_open: false,
            character_selection: None,
            character_search: String::new(),
            character_notice: None,
            character_error: None,
            token_image_picker: false,
            token_image_notice: None,
            token_image_error: None,
            settings_open: false,
            media_open: false,
            media: MediaState::default(),
            media_viewer: None,
            media_delete: None,
            notes_open: false,
            notes_panel: NotesPanelState::default(),
            presentation: None,
            presentation_revision: 0,
            media_sound_muted: true,
            media_sound_volume: 1.0,
            sound_revision: 0,
            presentation_audio_error: None,
            settings_scope: SettingsScope::Document,
            settings_roots: Vec::new(),
            settings_notice: None,
            settings_error: None,
            token_selection: TokenSelection::default(),
            token_label_draft: String::new(),
            default_token_size,
            token_snap: pw_core::token::TokenSnap::default(),
            settings_grid_size,
            settings_token_size: default_token_size,
            settings_fog_columns,
            settings_fog_rows,
            settings_grid_to_dm,
            settings_grid_to_players,
            settings_measure_metres,
            settings_ping_thickness,
            settings_ping_color,
            map_directory: args
                .image
                .as_ref()
                .and_then(|path| path.parent().map(|parent| parent.to_path_buf())),
            map_path,
            map_directories: args.maps.clone(),
            library_open: false,
            library_entries: Vec::new(),
            library_directories: Vec::new(),
            library_selection: 0,
            library_error: None,
            campaign_library: library,
            library_campaign: None,
            library_all_maps_collapsed: false,
            library_collapsed: Vec::new(),
            library_categories_editing: false,
            library_new_category_open: false,
            library_menu: None,
            library_delete: None,
            library_rename: None,
            library_recent: Vec::new(),
            library_notice: None,
            library_notice_action: None,
            capture: None,
            painting: None,
            pending_paint: None,
            select_drag: None,
            measurement: None,
            measure_dragging: false,
            measure_mode: MeasureMode::default(),
            measure_shared: false,
            pings: pw_core::ping::Pings::default(),
            transient_revision: 0,
            token_clipboard: TokenClipboard::default(),
            history: crate::history::History::default(),
            pending_token_edit: None,
            drag_before: None,
            cursor: None,
            stamp,
            session,
            modifiers: Modifiers::default(),
            save_due: None,
            publish_due: None,
            save_error: false,
            save_generation: 0,
            save_epoch: std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)),
            save_in_flight: false,
        };
        app.scan_token_images();
        // A window that opens showing an unpublished fog would show the
        // players nothing at all, or - worse - a stale state. When the
        // session has a published snapshot, restore it; when it does not
        // (an older file, or a brand-new map), publish the working state
        // once, which is the rule that existed before the snapshot.
        app.prepare_player_document();
        if let Some(path) = app.map_path.clone() {
            app.remember_library_map(&path);
        }
        app.refresh_library();
        if start_library {
            // There is no map to show yet, so the list is the first screen.
            app.open_library();
        }
        // Capture hook: `--dump` has no pointer, so it needs a way to open a
        // panel for the frame it writes. It is off unless asked for, like
        // PLANEWEAVER_FRAME_LOG.
        match std::env::var("PLANEWEAVER_PANEL").as_deref() {
            Ok("tokens") => app.open_tokens(),
            Ok("characters") => app.open_characters(),
            Ok("settings") => app.open_settings(),
            _ => {}
        }
        app
    }
}

impl App {
    /// The DM window's title, which says which of *its* views is showing.
    pub fn title(&self) -> String {
        if self.is_home() {
            return pw_i18n::t("app.title.home").to_string();
        }
        let view = if self.player_view {
            pw_i18n::t("app.title.players_preview")
        } else {
            pw_i18n::t("app.title.dm_view")
        };
        pw_i18n::t_args(
            "app.title.editor",
            &[("map", self.document.name.as_str()), ("view", view)],
        )
    }

    /// The player window's title.
    ///
    /// It never says "DM view", because that window is not the DM's.
    pub fn player_title(&self) -> String {
        pw_i18n::t_args(
            "app.title.player_window",
            &[("map", self.document.name.as_str())],
        )
    }
}

impl App {
    /// The next timestamp for an edit.
    pub(crate) fn next_stamp(&mut self) -> u64 {
        self.stamp += 1;
        self.stamp
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args() -> Args {
        Args::parse(std::iter::empty()).unwrap().unwrap()
    }

    #[test]
    fn the_last_destination_survives_a_restart() {
        let directory = std::env::temp_dir().join(format!(
            "planeweaver-share-app-restart-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("preferences.json");
        let destination = crate::ShareDestination::Cast(crate::CastTarget::new(
            "Smart Projector",
            "192.168.1.51",
            crate::CastKind::Cast,
        ));

        {
            let mut first = App::new_with_preferences(args(), Some(path.clone()));
            assert_eq!(first.share.last_destination, None);
            first.share_remember_destination(destination.clone());
        }

        // A second construction is a restart: the destination comes from the
        // small per-user file, not from the map or the session.
        let second = App::new_with_preferences(args(), Some(path.clone()));
        assert_eq!(second.share.last_destination, Some(destination));
        let _ = std::fs::remove_dir_all(&directory);
    }
}
