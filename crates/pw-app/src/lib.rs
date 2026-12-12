//! The window-free application: the document, the camera, the tools and the
//! state a shell reads.
//!
//! This crate is what a desktop client, a test or any other surface drives.
//! It owns the application's own types and methods — the map document and its
//! fog, the camera, the brush, the tools, the tokens and their selection, the
//! players' viewport and the published copy, the session file, the map
//! library and the panel flags — and it never opens a window.
//!
//! It has no dependency on a window toolkit: a shell is a window and an input
//! translation around these types, and the GPUI shell lives in `pw-desktop`.
//!
//! # The projection is drawn by the same renderer the tests use
//!
//! There is no second rendering path. Whatever a window shows comes out of
//! [`pw_render::gpu::Renderer`], so what the tests prove about the fog's edge
//! and its opacity is what a person sees. The picture is the evidence, and
//! the picture comes from the product's own renderer.
//!
//! # Where the code is
//!
//! The application is split by what it touches, so that a session working on
//! one part does not collide with every other part:
//!
//! * [`app`] builds the state; [`camera`] owns pan, zoom and the players'
//!   viewport; [`paint`] the fog strokes; [`tokens`] the tokens and their
//!   selection; `history` the one undo history fog and tokens share;
//!   [`measure`] the DM's ruler; [`publish`] what the players see;
//!   [`session`] the file; [`library`] the map list; [`home`] the start
//!   screen's campaigns, its new-campaign form and its system-dialog request; [`panels`]
//!   and [`glance`] what a shell reads; [`share`] the Share picker's destinations, policy,
//!   preferences and rule text; [`keys`] and [`tools`] the input model;
//!   [`document`] and [`assets`] the map's pixels; [`media`] the campaign's
//!   media and what is shown to the players; [`args`] the command line.
//!
//! [`App::handle_key`] is the whole keyboard model and [`Key`] is the
//! application's own vocabulary; a shell translates its keystrokes into those
//! and calls it. Nothing here names a platform key or a window.

pub mod app;
pub mod appearance;
pub mod args;
pub mod assets;
pub mod camera;
pub mod characters;
pub mod document;
pub mod glance;
mod history;
pub mod home;
pub mod keys;
pub mod library;
pub mod measure;
pub mod media;
pub mod notes_panel;
pub mod paint;
pub mod panels;
pub mod ping;
pub mod publish;
pub mod selection;
pub mod session;
pub mod share;
pub mod tokens;
pub mod tools;

pub use app::{App, PlayersFrameKey, HEIGHT, WIDTH};
pub use appearance::{AccentChoice, AccentColor, Appearance, DEFAULT_THEME};
pub use args::{Args, USAGE};
pub use assets::Assets;
pub(crate) use camera::ViewportDrag;
pub use camera::{player_projection, view_projection, ViewportGrab};
pub use document::{
    is_map_asset, load_map, map_asset_name, sample_document, sample_map, try_load_map,
    try_load_map_with_progress, LoadStage, MAP_ASSET,
};
pub use glance::{brush_disc_diameter, GlanceState};
pub use history::UNDO_DEPTH;
pub use home::{
    validate_campaign_name, CampaignForm, CampaignRename, CategorySection, CategoryView,
    CharacterNotesBlockView, CharacterSave, CharacterTarget, HomeConfirm, HomeFocus, HomeMenu,
    HomeRow, HomeSection, HomeState, ItemRename, NoteMode, NoteMove, NoteOpen, NoteRow, NoteSave,
    NoteView, NoticeAction, OpenCharacter, OpenNote, PathKind, PathRequest, PathState, PathTarget,
    RenameTarget, Screen,
};
pub use keys::{Key, Modifiers};
pub use library::{
    load_map_for_open, load_map_for_open_with_progress, rename_map_file, same_path, LibraryDelete,
    LibraryEntry, LibraryMenu, LibraryRename, LoadedMap,
};
pub use measure::{MeasureMode, Measurement, DEFAULT_CELL_FEET, FEET_TO_METRES};
pub use media::{
    load_media_view, media_view_path, normalize_rotation, rotated_extent, save_media_view,
    MediaDelete, MediaMenu, MediaMove, MediaRow, MediaState, MediaTrashEntry, MediaView,
    MediaViewer, MediaViewport, MediaZoom, Presentation, RotatedFit, MEDIA_TRASH_DIR,
    MEDIA_VIEW_ENV, MEDIA_ZOOM_LIMIT, ROTATION_DETENT_DEGREES,
};
pub use notes_panel::{
    notes_panel_body_height, notes_split, NotesPanelConfirm, NotesPanelMenu, NotesPanelRename,
    NotesPanelRenameTarget, NotesPanelState, NotesSplit, NotesSplitDrag, NOTES_PANEL_BODY_CHROME,
    NOTES_SPLIT_BOTTOM_MIN, NOTES_SPLIT_DEFAULT, NOTES_SPLIT_DIVIDER, NOTES_SPLIT_TOP_MIN,
};
pub use paint::Stroke;
pub use panels::{FogPreset, SettingsScope};
pub use ping::Ping;
pub(crate) use selection::{SelectDrag, TokenClipboard};
pub use selection::{SelectionAction, SelectionMenu};
pub use session::{load_session, load_session_with_progress, session_path};
pub use share::{
    destination_list, share_policy, CastKind, CastTarget, Compositor, DestinationList, Discovery,
    Placement, Platform, ScreenTarget, ShareDestination, ShareEnded, ShareKind, SharePolicy,
    SharePreferences, ShareState,
};
pub use tokens::{TokenEdit, TokenSelection};
pub use tools::{clamp_brush_radius, Tool, MAX_BRUSH_RADIUS, MIN_BRUSH_RADIUS};

pub use pw_core::grid::MeasureUnit;

#[cfg(test)]
mod selection_tests {
    use super::TokenSelection;
    use pw_core::grid::GridSpec;
    use pw_core::map::MapDocument;
    use pw_core::token::{Token, TokenSize};
    use pw_core::Point;
    use uuid::Uuid;

    #[test]
    fn the_selection_can_grow_into_a_set() {
        // One token today; the type already holds more, which is what the
        // multi-select pass will need. `primary` stays the one the panel's
        // single-value controls edit.
        let mut selection = TokenSelection::default();
        assert!(selection.is_empty());
        let one = Uuid::new_v4();
        let two = Uuid::new_v4();

        selection.select_only(one);
        assert_eq!(selection.primary(), Some(one));

        selection.toggle(two);
        assert_eq!(selection.len(), 2);
        assert!(selection.contains(one) && selection.contains(two));
        assert_eq!(selection.primary(), Some(one), "the first stays primary");

        selection.toggle(two);
        assert!(!selection.contains(two), "toggling again drops it");
        selection.toggle(one);
        assert!(selection.is_empty(), "the last one can be dropped");

        // A selection on a token that was deleted does not survive.
        let mut document = MapDocument::new("m", GridSpec::new(70, 70, 70));
        let token = Token::new(one, Point::new(35.0, 35.0), TokenSize::ONE);
        document.tokens.push(token);
        selection.select_only(one);
        selection.toggle(two);
        selection.retain_existing(&document);
        assert_eq!(selection.len(), 1);
        assert_eq!(selection.primary(), Some(one));
    }
}
