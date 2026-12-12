//! The campaign's media: the Media tab's file manager and the DM's Media
//! panel.
//!
//! The files, their folders and the import are the store's
//! ([`pw_store::media`]). What this module owns is the state a screen needs:
//! which campaign's media are loaded, which folder is showing, what the
//! keyboard is on, the preference for rows or cards, the drafts for a new
//! folder and a move, and the picture currently shown to the players.
//!
//! # One library, two surfaces
//!
//! The start screen's Media tab and the editor's Media panel show the same
//! state. Opening a campaign loads its `media/` folder once; a refresh
//! rescans it. The tab and the panel therefore agree on the folder, the
//! selection and the layout, and a file imported on one surface is on the
//! other by the next frame.
//!
//! # Presentation is not the document
//!
//! [`Presentation`] is a picture handed to the players' window. It is view
//! state, never a document edit: it is not saved in a session, it does not
//! move a token or publish fog, and leaving the campaign or closing the panel
//! clears it. The players' window draws it instead of the map while it is
//! set.

use crate::*;
use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};

use pw_store::media::{
    is_media_path, MediaEntry, MediaImportReport, MediaIndex, MediaKind, MediaStore,
};

/// The environment variable that overrides the layout preference's path.
pub const MEDIA_VIEW_ENV: &str = "PLANEWEAVER_MEDIA_VIEW";

/// How the Media tab lays its items out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaView {
    /// One row per folder or item, the file-manager shape.
    #[default]
    List,
    /// Preview cards, three or four to a row.
    Grid,
}

impl MediaView {
    /// The value written to the preference file.
    pub fn tag(self) -> &'static str {
        match self {
            Self::List => "list",
            Self::Grid => "grid",
        }
    }

    /// Parse the stored value; anything unknown is the list.
    pub fn parse(tag: &str) -> Self {
        match tag.trim().to_ascii_lowercase().as_str() {
            "grid" => Self::Grid,
            _ => Self::List,
        }
    }

    /// The other view.
    pub fn toggled(self) -> Self {
        match self {
            Self::List => Self::Grid,
            Self::Grid => Self::List,
        }
    }
}

/// The layout preference file's shape.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct MediaPreference {
    #[serde(default = "preference_version")]
    version: u32,
    #[serde(default)]
    view: MediaView,
}

fn preference_version() -> u32 {
    1
}

/// Where the Media tab's layout is remembered.
///
/// It is a per-person preference, not campaign state: a DM who prefers the
/// grid wants it for every campaign, and losing the file changes only the
/// layout.
pub fn media_view_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os(MEDIA_VIEW_ENV) {
        return Some(PathBuf::from(path));
    }
    crate::share::preferences::config_directory()
        .map(|directory| directory.join("planeweaver").join("media.json"))
}

/// Read the preference at a path. A missing or damaged file is the list.
pub fn load_media_view(path: &Path) -> MediaView {
    let Ok(body) = std::fs::read_to_string(path) else {
        return MediaView::default();
    };
    match serde_json::from_str::<MediaPreference>(&body) {
        Ok(preference) => preference.view,
        Err(_) => MediaView::default(),
    }
}

/// Write the preference atomically, creating the config directory.
pub fn save_media_view(path: &Path, view: MediaView) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let body = serde_json::to_string_pretty(&MediaPreference { version: 1, view })
        .map_err(io::Error::other)?;
    let temporary = path.with_extension(format!("json.tmp-{}", std::process::id()));
    std::fs::write(&temporary, format!("{body}\n"))?;
    match std::fs::rename(&temporary, path) {
        Ok(()) => Ok(()),
        Err(error) => {
            let _ = std::fs::remove_file(&temporary);
            Err(error)
        }
    }
}

/// One row of the media list: a folder or an item.
///
/// The list is one flat keyboard group even though the view has a breadcrumb,
/// so an arrow key always has exactly one next row. A folder's `path` is its
/// path under `media/`; an item is keyed by its relative path so a rescan
/// keeps the highlight on the same file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaRow {
    Folder { name: String, path: String },
    Item { relative: String, kind: MediaKind },
}

impl MediaRow {
    /// What the row shows: the folder or item name.
    pub fn label(&self) -> &str {
        match self {
            Self::Folder { name, .. } => name,
            Self::Item { relative, .. } => relative.rsplit('/').next().unwrap_or(relative),
        }
    }

    /// The row's path under `media/`.
    pub fn path(&self) -> &str {
        match self {
            Self::Folder { path, .. } => path,
            Self::Item { relative, .. } => relative,
        }
    }
}

/// The item being moved by the Media panel's move field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaMove {
    /// The item's path under `media/` when the move began.
    pub relative: String,
    /// Its name, for the field's sentence.
    pub name: String,
    /// The destination folder's path under `media/`, empty for the root.
    pub folder: String,
}

/// The right-click menu over one media row.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MediaMenu {
    /// The row in [`MediaState::rows`] the menu belongs to.
    pub row: usize,
    /// Where the pointer was when it opened, in window coordinates.
    pub at: Option<(f32, f32)>,
}

/// A picture handed to the players' window.
#[derive(Debug, Clone, PartialEq)]
pub struct Presentation {
    /// The item's path under `media/`.
    pub relative: String,
    /// The item's name, for the panel's sentence.
    pub name: String,
    pub path: PathBuf,
    pub kind: MediaKind,
    /// How far the picture is turned clockwise, in degrees.
    ///
    /// It is the presentation's own angle, not the file's: nothing is
    /// written back to the media or the campaign, and stopping puts the
    /// map back at zero. The display matrix a phone wrote into its MP4 is
    /// the file's own rotation and is applied *under* this one.
    pub rotation: f32,
}

impl Presentation {
    /// The presented item with every angle it is turned by, including a
    /// phone's display matrix, folded into one clockwise angle.
    ///
    /// The runner applies the display matrix itself, so this is only the
    /// angle the DM asked for; it exists as a named accessor so the sheet,
    /// the players' window and the DM's preview cannot disagree about which
    /// number is the picture's.
    pub fn rotation_degrees(&self) -> f32 {
        normalize_rotation(self.rotation)
    }
}

/// How close to a quarter turn the angle snaps.
///
/// The players' viewport uses the same six degrees for the same job, and the
/// media presentation reuses the rule rather than inventing a second one: a
/// DM who has learnt the viewport's grip has learnt this control.
pub const ROTATION_DETENT_DEGREES: f32 = crate::camera::ROTATION_DETENT_DEGREES;

/// A clockwise angle in `[0, 360)`, with a gentle detent at every quarter.
///
/// The angle stays free: only a value within [`ROTATION_DETENT_DEGREES`] of
/// a quarter is pulled onto it, so 45 degrees is 45 and 88 is 90.
pub fn normalize_rotation(angle: f32) -> f32 {
    crate::camera::with_rotation_detent(angle)
}

/// The size of the box a picture of `width` × `height` occupies when it is
/// turned `degrees` clockwise.
///
/// It is the picture's own bounding box, so a quarter turn swaps the sides
/// exactly and an odd angle grows the box to hold the corners. The
/// letterboxing follows this box, which is why an odd angle never clips a
/// corner.
pub fn rotated_extent(width: f32, height: f32, degrees: f32) -> (f32, f32) {
    let angle = normalize_rotation(degrees);
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return (width.max(0.0), height.max(0.0));
    }
    if angle == 0.0 || angle == 180.0 {
        return (width, height);
    }
    if angle == 90.0 || angle == 270.0 {
        return (height, width);
    }
    let (sin, cos) = angle.to_radians().sin_cos();
    (
        (width * cos).abs() + (height * sin).abs(),
        (width * sin).abs() + (height * cos).abs(),
    )
}

/// Where a picture sits once it is rotated and letterboxed into a frame.
///
/// The picture's rotated bounding box is scaled to fit the frame and centred
/// in it, which is what "the aspect and the letterboxing follow" means: the
/// black bars are on the frame's sides, and the picture never spills out of
/// it whatever the angle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RotatedFit {
    /// The frame's width and height.
    pub frame: (f32, f32),
    /// The picture's extent inside the frame: the rotated bounding box,
    /// scaled.
    pub extent: (f32, f32),
    /// The top-left of that extent inside the frame.
    pub offset: (f32, f32),
    /// The uniform scale from source pixels to frame pixels.
    pub scale: f32,
    /// The angle that was applied, normalised.
    pub degrees: f32,
}

impl RotatedFit {
    /// Fit `width` × `height` turned by `degrees` into `frame`.
    pub fn contain(width: f32, height: f32, degrees: f32, frame: (f32, f32)) -> Self {
        let degrees = normalize_rotation(degrees);
        let (bound_width, bound_height) = rotated_extent(width, height, degrees);
        let frame_width = frame.0.max(1.0);
        let frame_height = frame.1.max(1.0);
        if bound_width <= 0.0 || bound_height <= 0.0 {
            return Self {
                frame,
                extent: (0.0, 0.0),
                offset: (0.0, 0.0),
                scale: 1.0,
                degrees,
            };
        }
        let scale = (frame_width / bound_width).min(frame_height / bound_height);
        let extent = (bound_width * scale, bound_height * scale);
        Self {
            frame,
            extent,
            offset: (
                ((frame_width - extent.0) * 0.5).max(0.0),
                ((frame_height - extent.1) * 0.5).max(0.0),
            ),
            scale,
            degrees,
        }
    }

    /// Whether the angle is one of the four quarter turns, which are exact
    /// pixel permutations and are never resampled.
    pub fn is_quarter_turn(&self) -> bool {
        self.degrees == 0.0
            || self.degrees == 90.0
            || self.degrees == 180.0
            || self.degrees == 270.0
    }

    /// Where a source pixel's centre lands in the frame, in frame pixels.
    ///
    /// This is the forward transform the sampler's inverse is derived from,
    /// and the test asserts the two agree.
    pub fn project(&self, source: (f32, f32), source_size: (f32, f32)) -> (f32, f32) {
        let (sin, cos) = self.degrees.to_radians().sin_cos();
        let dx = (source.0 - source_size.0 * 0.5) * self.scale;
        let dy = (source.1 - source_size.1 * 0.5) * self.scale;
        (
            self.offset.0 + self.extent.0 * 0.5 + cos * dx - sin * dy,
            self.offset.1 + self.extent.1 * 0.5 + sin * dx + cos * dy,
        )
    }

    /// The source pixel a frame pixel samples, in source pixels.
    ///
    /// The inverse of [`Self::project`]: a destination pixel's centre is
    /// moved back into the source's own frame and turned the other way.
    pub fn unproject(&self, frame: (f32, f32), source_size: (f32, f32)) -> (f32, f32) {
        let (sin, cos) = self.degrees.to_radians().sin_cos();
        let dx = (frame.0 - self.offset.0 - self.extent.0 * 0.5) / self.scale;
        let dy = (frame.1 - self.offset.1 - self.extent.1 * 0.5) / self.scale;
        (
            cos * dx + sin * dy + source_size.0 * 0.5,
            -sin * dx + cos * dy + source_size.1 * 0.5,
        )
    }
}

/// How the media window scales a still.
///
/// `Fit` is the default and follows the window, so a resize or a maximize
/// never has to be undone; `Actual` is the file's own pixels; `Custom` is a
/// particular number of window points per source pixel, between the bounds
/// [`media_zoom_range`] derives from the picture and the frame.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum MediaZoom {
    /// The whole picture inside the window, centred.
    #[default]
    Fit,
    /// One source pixel per window point.
    Actual,
    /// A scale the DM reached with the wheel or the buttons.
    Custom(f32),
}

/// The largest scale a still may reach, in window points per source pixel.
///
/// It is a limit, not a suggestion: the buttons and the wheel both stop here.
/// A picture whose fit is already larger (a very small file in a large
/// window) keeps its fit as the ceiling so the default is always reachable.
pub const MEDIA_ZOOM_LIMIT: f32 = 4.0;

/// How much one press or one wheel notch changes the scale.
pub const MEDIA_ZOOM_STEP: f32 = 1.25;

/// A still's zoom and pan inside the app's media window.
///
/// The pan is the picture's centre relative to the window's centre, in window
/// points. It is only meaningful when the scaled picture is larger than the
/// window; at or below fit it is always zero. Zoom and pan are view state:
/// maximizing or restoring the window changes neither.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MediaViewport {
    pub zoom: MediaZoom,
    /// The picture's centre relative to the frame's centre, in points.
    pub pan: (f32, f32),
    /// A pan gesture in progress: the pointer and the pan where it started.
    drag: Option<((f32, f32), (f32, f32))>,
}

impl MediaViewport {
    /// The scale the picture is drawn at in a frame of `frame`.
    pub fn scale(&self, image: (f32, f32), frame: (f32, f32)) -> f32 {
        media_effective_scale(self.zoom, image, frame)
    }

    /// The picture's drawn size in a frame of `frame`.
    pub fn display(&self, image: (f32, f32), frame: (f32, f32)) -> (f32, f32) {
        let scale = self.scale(image, frame);
        media_display_size(image, scale)
    }

    /// The pan, clamped so no edge of the picture leaves the frame.
    pub fn clamped_pan(&self, image: (f32, f32), frame: (f32, f32)) -> (f32, f32) {
        media_clamp_pan(self.pan, self.display(image, frame), frame)
    }

    /// Fit the picture and clear the pan: the window's reset.
    pub fn fit(&mut self) {
        self.zoom = MediaZoom::Fit;
        self.pan = (0.0, 0.0);
        self.drag = None;
    }

    /// Show the picture at its own pixels, centred.
    pub fn actual(&mut self, image: (f32, f32), frame: (f32, f32)) {
        let (low, high) = media_zoom_range(image, frame);
        let fit = media_fit_scale(image, frame);
        let scale = 1.0_f32.clamp(low, high);
        self.zoom = if (scale - fit).abs() < 0.001 {
            MediaZoom::Fit
        } else {
            MediaZoom::Actual
        };
        self.pan = (0.0, 0.0);
        self.drag = None;
    }

    /// Multiply the scale by `factor`, keeping the point under `cursor` in
    /// place. `cursor` is in frame points from the frame's top-left.
    pub fn zoom_at(
        &mut self,
        factor: f32,
        cursor: (f32, f32),
        image: (f32, f32),
        frame: (f32, f32),
    ) {
        if !factor.is_finite() || factor <= 0.0 {
            return;
        }
        let before = self.scale(image, frame);
        let fit = media_fit_scale(image, frame);
        let (low, high) = media_zoom_range(image, frame);
        let after = (before * factor).clamp(low, high);
        if (after - before).abs() < 0.0005 {
            return;
        }
        let centre = (frame.0 * 0.5, frame.1 * 0.5);
        let cursor = (cursor.0 - centre.0, cursor.1 - centre.1);
        let ratio = after / before;
        // The source point under the pointer must not move: it is the same
        // picture pixel before and after, so pan' = cursor − (cursor − pan)·r.
        self.pan = (
            cursor.0 - (cursor.0 - self.pan.0) * ratio,
            cursor.1 - (cursor.1 - self.pan.1) * ratio,
        );
        self.zoom = if (after - fit).abs() < 0.0005 {
            MediaZoom::Fit
        } else if (after - 1.0).abs() < 0.0005 {
            MediaZoom::Actual
        } else {
            MediaZoom::Custom(after)
        };
        self.pan = self.clamped_pan(image, frame);
    }

    /// Start a drag at a point in frame coordinates.
    pub fn start_pan(&mut self, at: (f32, f32)) {
        self.drag = Some((at, self.pan));
    }

    /// Move a drag, clamped to the picture's own edges.
    pub fn pan_to(&mut self, at: (f32, f32), image: (f32, f32), frame: (f32, f32)) {
        let Some(((sx, sy), (px, py))) = self.drag else {
            return;
        };
        self.pan = media_clamp_pan(
            (px + at.0 - sx, py + at.1 - sy),
            self.display(image, frame),
            frame,
        );
    }

    /// Finish a drag.
    pub fn end_pan(&mut self) {
        self.drag = None;
    }

    /// Whether a pan gesture is in progress.
    pub fn is_panning(&self) -> bool {
        self.drag.is_some()
    }

    /// The scale as the readout names it: whole percent.
    pub fn percent(&self, image: (f32, f32), frame: (f32, f32)) -> u32 {
        (self.scale(image, frame) * 100.0).round().max(0.0) as u32
    }
}

/// The scale that fits `image` inside `frame`, with no crop.
pub fn media_fit_scale(image: (f32, f32), frame: (f32, f32)) -> f32 {
    if !image.0.is_finite() || !image.1.is_finite() || image.0 <= 0.0 || image.1 <= 0.0 {
        return 1.0;
    }
    let frame_width = frame.0.max(1.0);
    let frame_height = frame.1.max(1.0);
    (frame_width / image.0)
        .min(frame_height / image.1)
        .max(0.0005)
}

/// The lowest and highest scales a still may be drawn at in a frame.
///
/// Fit is always inside the range, and so is 1:1: a picture smaller than the
/// window may zoom out to its own pixels, and a large one may grow to
/// [`MEDIA_ZOOM_LIMIT`] or its fit, whichever is larger. That keeps `Fit` and
/// `1:1` both truthful at every window and file size.
pub fn media_zoom_range(image: (f32, f32), frame: (f32, f32)) -> (f32, f32) {
    let fit = media_fit_scale(image, frame);
    (fit.min(1.0), fit.max(MEDIA_ZOOM_LIMIT))
}

/// The scale a zoom mode means for a picture in a frame.
pub fn media_effective_scale(zoom: MediaZoom, image: (f32, f32), frame: (f32, f32)) -> f32 {
    let (low, high) = media_zoom_range(image, frame);
    match zoom {
        MediaZoom::Fit => media_fit_scale(image, frame),
        MediaZoom::Actual => 1.0_f32.clamp(low, high),
        MediaZoom::Custom(scale) => {
            if scale.is_finite() {
                scale.clamp(low, high)
            } else {
                media_fit_scale(image, frame)
            }
        }
    }
}

/// The drawn size of a source-sized picture at `scale`.
pub fn media_display_size(image: (f32, f32), scale: f32) -> (f32, f32) {
    (image.0.max(0.0) * scale, image.1.max(0.0) * scale)
}

/// Keep a pan inside the picture's edges.
///
/// The picture's centre may move only by the overhang on each axis, so a
/// picture smaller than its frame cannot be dragged at all and a larger one
/// always covers the frame. At or below fit, the result is zero.
pub fn media_clamp_pan(pan: (f32, f32), display: (f32, f32), frame: (f32, f32)) -> (f32, f32) {
    let max_x = ((display.0 - frame.0) * 0.5).max(0.0);
    let max_y = ((display.1 - frame.1) * 0.5).max(0.0);
    (pan.0.clamp(-max_x, max_x), pan.1.clamp(-max_y, max_y))
}

/// The item open in the app's own media window.
///
/// Playing in the app is not presenting: this state only decides what the DM
/// window draws. It is view state like [`Presentation`] and is never written
/// into a session.
#[derive(Debug, Clone, PartialEq)]
pub struct MediaViewer {
    /// The item's path under `media/`.
    pub relative: String,
    /// The item's name, for the viewer's header.
    pub name: String,
    pub path: PathBuf,
    pub kind: MediaKind,
    /// Whether the DM has paused it.
    pub paused: bool,
    /// Bumped when the item is opened again or replayed, so the shell starts
    /// a fresh decoder instead of reusing a finished one.
    pub generation: u64,
    /// The still's zoom and pan. A video ignores it; it is kept so closing
    /// and reopening the same picture is a fresh fit.
    pub viewport: MediaViewport,
}

/// A delete waiting for the confirmation that names the item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaDelete {
    /// The item's path under `media/`.
    pub relative: String,
    pub name: String,
    pub kind: MediaKind,
}

/// One item in the campaign's media trash.
///
/// The trash is the campaign's own: `<campaign>/.planeweaver/media-trash/`,
/// beside the map library's trash, so a delete never leaves the campaign and
/// can always be put back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaTrashEntry {
    pub id: String,
    pub name: String,
    /// The item's path under `media/` when it was deleted.
    pub relative: String,
    pub deleted_at: Option<i64>,
    /// The directory holding the record and the file.
    pub path: PathBuf,
}

/// The record one media trash entry carries.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct MediaTrashRecord {
    original: String,
    deleted_at: Option<i64>,
}

/// The directory, inside a campaign's metadata folder, that deleted media go
/// to.
pub const MEDIA_TRASH_DIR: &str = "media-trash";

/// The file that describes one media trash entry.
const MEDIA_TRASH_RECORD: &str = "entry.json";

/// The media library a screen is showing.
#[derive(Debug, Clone)]
pub struct MediaState {
    /// The campaign whose media are loaded, when one is open.
    pub campaign: Option<PathBuf>,
    store: Option<MediaStore>,
    /// What the last scan found.
    pub index: MediaIndex,
    /// The folder the list is showing, relative to `media/`, `None` for the
    /// library's root.
    pub folder: Option<String>,
    pub view: MediaView,
    /// Where the layout choice is written back.
    pub view_path: Option<PathBuf>,
    /// The rows of the current folder: folders first, then items.
    pub rows: Vec<MediaRow>,
    /// The row the keyboard is on.
    pub selection: usize,
    /// The new-folder field's draft, when it is open.
    pub new_folder: Option<String>,
    /// The move field's draft, when one is open.
    pub moving: Option<MediaMove>,
    /// The open right-click menu, when one is.
    pub menu: Option<MediaMenu>,
    /// The last success, for the toast stack.
    pub notice: Option<String>,
    /// The one action that notice can take back, when there is one.
    pub notice_action: Option<NoticeAction>,
    /// The last failure, for the panel's status row.
    pub error: Option<String>,
}

impl Default for MediaState {
    fn default() -> Self {
        Self::new(media_view_path())
    }
}

impl MediaState {
    /// An empty library, remembering the layout at `view_path`.
    pub fn new(view_path: Option<PathBuf>) -> Self {
        let view = view_path
            .as_deref()
            .map(load_media_view)
            .unwrap_or_default();
        Self {
            campaign: None,
            store: None,
            index: MediaIndex::default(),
            folder: None,
            view,
            view_path,
            rows: Vec::new(),
            selection: 0,
            new_folder: None,
            moving: None,
            menu: None,
            notice: None,
            notice_action: None,
            error: None,
        }
    }

    /// Load a campaign's library and start at its root.
    pub fn for_campaign(
        campaign: &pw_store::library::Campaign,
        view_path: Option<PathBuf>,
    ) -> Self {
        let mut state = Self::new(view_path);
        state.campaign = Some(campaign.path.clone());
        state.store = Some(MediaStore::from_campaign(campaign));
        state.rescan();
        state
    }

    /// Clear the library, as leaving the campaign does.
    pub fn clear(&mut self) {
        let view = self.view;
        let view_path = self.view_path.clone();
        *self = Self::new(view_path);
        self.view = view;
    }

    /// The store, when a campaign is open.
    pub fn store(&self) -> Option<&MediaStore> {
        self.store.as_ref()
    }

    /// The campaign's media directory, when one is loaded.
    pub fn media_dir(&self) -> Option<PathBuf> {
        self.store.as_ref().map(MediaStore::media_dir)
    }

    /// Rescan the loaded campaign and rebuild the current folder's rows.
    ///
    /// The folder and the selected row survive when they still exist: a scan
    /// after an import must not move the DM somewhere else.
    pub fn rescan(&mut self) {
        let Some(store) = self.store.as_ref() else {
            return;
        };
        let previous = self.rows.get(self.selection).cloned();
        self.index = store.index();
        if let Some(folder) = self.folder.as_deref() {
            if !self
                .index
                .folders
                .iter()
                .any(|candidate| candidate == folder)
            {
                self.folder = None;
            }
        }
        self.rebuild_rows(previous);
    }

    /// Show a folder under `media/`, or the root for `None`.
    pub fn go_to(&mut self, folder: Option<&str>) {
        let folder = match folder {
            Some(path) if self.index.folders.iter().any(|candidate| candidate == path) => {
                Some(path.to_string())
            }
            Some(_) => return,
            None => None,
        };
        self.folder = folder;
        self.rebuild_rows(None);
    }

    /// Enter a folder directly below the current one.
    pub fn enter_folder(&mut self, name: &str) {
        let path = match self.folder.as_deref() {
            Some(parent) => format!("{parent}/{name}"),
            None => name.to_string(),
        };
        self.go_to(Some(&path));
    }

    /// Go to the parent folder, or the root when already there.
    pub fn go_up(&mut self) {
        let parent = self.folder.as_deref().and_then(|folder| {
            folder
                .rsplit_once('/')
                .map(|(parent, _)| parent.to_string())
        });
        self.go_to(parent.as_deref());
    }

    /// The breadcrumb: the root and every folder down to the current one.
    pub fn breadcrumb(&self) -> Vec<(String, Option<String>)> {
        let mut crumbs = vec![(pw_i18n::t("home.media.root").to_string(), None)];
        if let Some(folder) = self.folder.as_deref() {
            let mut path = String::new();
            for part in folder.split('/') {
                if !path.is_empty() {
                    path.push('/');
                }
                path.push_str(part);
                crumbs.push((part.to_string(), Some(path.clone())));
            }
        }
        crumbs
    }

    /// Move the highlight by `delta` rows, wrapping at both ends.
    pub fn move_selection(&mut self, delta: isize) {
        if self.rows.is_empty() {
            self.selection = 0;
            return;
        }
        let count = self.rows.len() as isize;
        let current = self.selection.min(self.rows.len() - 1) as isize;
        self.selection = (current + delta).rem_euclid(count) as usize;
    }

    /// Put the highlight on a row, ignoring one that is not there.
    pub fn select(&mut self, index: usize) {
        if index < self.rows.len() {
            self.selection = index;
        }
    }

    /// The row the keyboard is on.
    pub fn selected_row(&self) -> Option<&MediaRow> {
        self.rows.get(self.selection)
    }

    /// The item the keyboard is on, when the row is one.
    pub fn selected_entry(&self) -> Option<&MediaEntry> {
        match self.selected_row()? {
            MediaRow::Item { relative, .. } => self.index.entry(relative),
            MediaRow::Folder { .. } => None,
        }
    }

    /// An item by its path under `media/`.
    pub fn entry(&self, relative: &str) -> Option<&MediaEntry> {
        self.index.entry(relative)
    }

    /// The items directly in the current folder.
    pub fn items(&self) -> Vec<&MediaEntry> {
        self.index.entries_in(self.folder.as_deref())
    }

    /// The folders directly in the current folder.
    pub fn folders(&self) -> Vec<String> {
        self.index.folders_in(self.folder.as_deref())
    }

    fn rebuild_rows(&mut self, keep: Option<MediaRow>) {
        self.rows.clear();
        for name in self.folders() {
            let path = match self.folder.as_deref() {
                Some(parent) => format!("{parent}/{name}"),
                None => name.clone(),
            };
            self.rows.push(MediaRow::Folder { name, path });
        }
        let items: Vec<(String, MediaKind)> = self
            .items()
            .into_iter()
            .map(|entry| (entry.relative_path(), entry.kind))
            .collect();
        for (relative, kind) in items {
            self.rows.push(MediaRow::Item { relative, kind });
        }
        if let Some(keep) = keep {
            if let Some(index) = self.rows.iter().position(|row| *row == keep) {
                self.selection = index;
            }
        }
        if self.selection >= self.rows.len() {
            self.selection = self.rows.len().saturating_sub(1);
        }
    }
}

impl App {
    /// Load the open campaign's media, or clear them when none is open.
    ///
    /// Both surfaces call this at the moments the campaign changes: opening
    /// one, refreshing the screen, opening a map that belongs to one, and
    /// leaving it. The scan is metadata only, so this costs a directory read
    /// and not an image decode.
    pub fn sync_media(&mut self) {
        let campaign = self.media_campaign();
        match campaign {
            None => {
                if self.media.campaign.is_some() {
                    self.media.clear();
                    self.stop_presentation();
                    self.media_close_viewer();
                    self.media_delete = None;
                }
            }
            Some(campaign) => {
                if self.media.campaign.as_deref() != Some(campaign.path.as_path()) {
                    self.media = MediaState::for_campaign(&campaign, self.media.view_path.clone());
                    self.stop_presentation();
                    self.media_close_viewer();
                    self.media_delete = None;
                } else {
                    self.media.rescan();
                }
            }
        }
    }

    /// The campaign whose media the current screen shows.
    fn media_campaign(&self) -> Option<pw_store::library::Campaign> {
        if self.screen == Screen::Home {
            self.home
                .as_ref()
                .and_then(|home| home.opened_campaign())
                .cloned()
        } else {
            self.library_campaign.clone()
        }
    }

    /// Open the Media panel, scanning the campaign's folder again.
    pub fn open_media(&mut self) {
        self.media_open = true;
        self.library_open = false;
        self.tokens_open = false;
        self.characters_open = false;
        self.settings_open = false;
        self.notes_open = false;
        self.media.error = None;
        self.media.notice = None;
        self.media.notice_action = None;
        self.media.menu = None;
        self.media.new_folder = None;
        self.media.moving = None;
        self.sync_media();
    }

    /// Close the Media panel and stop presenting.
    pub fn close_media(&mut self) {
        self.media_open = false;
        self.media.error = None;
        self.media.menu = None;
        self.media.new_folder = None;
        self.media.moving = None;
        self.media_close_viewer();
        self.media_delete = None;
        self.stop_presentation();
    }

    /// Whether the Media panel is open.
    pub fn media_open(&self) -> bool {
        self.media_open
    }

    /// Show one of the current folder's subfolders.
    pub fn media_enter_folder(&mut self, name: &str) {
        self.media.enter_folder(name);
        self.media.menu = None;
    }

    /// Show a folder path under `media/`, or the root for `None`.
    pub fn media_go_to(&mut self, folder: Option<&str>) {
        self.media.go_to(folder);
        self.media.menu = None;
    }

    /// Go to the parent folder.
    pub fn media_go_up(&mut self) {
        self.media.go_up();
        self.media.menu = None;
    }

    /// Move the media highlight by `delta` rows.
    pub fn media_move(&mut self, delta: isize) {
        self.media.move_selection(delta);
    }

    /// Put the highlight on a row.
    pub fn media_select(&mut self, index: usize) {
        self.media.select(index);
    }

    /// The row the Media tab's keyboard is on.
    pub fn home_media_selected_row(&self) -> Option<&MediaRow> {
        self.media.selected_row()
    }

    /// Enter the selected folder on the Media tab.
    ///
    /// An item opens in the app's own media window. The tab has no players'
    /// window, and playing in the app is not presenting.
    pub fn home_media_activate(&mut self) {
        match self.media.selected_row().cloned() {
            Some(MediaRow::Folder { name, .. }) => self.media_enter_folder(&name),
            Some(MediaRow::Item { relative, .. }) => {
                let _ = self.media_open_viewer(&relative);
            }
            None => {}
        }
    }

    /// Enter the selected folder, or open the selected item in the app's
    /// viewer.
    pub fn media_activate(&mut self) -> Result<(), String> {
        match self.media.selected_row().cloned() {
            Some(MediaRow::Folder { name, .. }) => {
                self.media.enter_folder(&name);
                Ok(())
            }
            Some(MediaRow::Item { relative, .. }) => self.media_open_viewer(&relative),
            None => Err(pw_i18n::t("media.error.select").to_string()),
        }
    }

    /// Open one item in the app's own media window.
    ///
    /// This is playback in a floating window over the DM's app, never the
    /// presentation: the players' window is not touched, the incoming window
    /// state is a fresh fit, and Present stays the separate action that drives
    /// the players' screen.
    pub fn media_open_viewer(&mut self, relative: &str) -> Result<(), String> {
        let entry = self
            .media
            .entry(relative)
            .cloned()
            .ok_or_else(|| pw_i18n::t("media.error.missing").to_string())?;
        if !entry.path.is_file() {
            return Err(pw_i18n::t_args(
                "media.error.missing_file",
                &[("name", &entry.name)],
            ));
        }
        if entry.kind != MediaKind::Video {
            image::image_dimensions(&entry.path).map_err(|error| {
                pw_i18n::t_args(
                    "media.error.unreadable",
                    &[("name", &entry.name), ("error", &error.to_string())],
                )
            })?;
        }
        let generation = self
            .media_viewer
            .as_ref()
            .map(|viewer| viewer.generation)
            .unwrap_or(0)
            .wrapping_add(1);
        self.media_viewer = Some(MediaViewer {
            relative: entry.relative_path(),
            name: media_display_name(&entry),
            path: entry.path.clone(),
            kind: entry.kind,
            paused: false,
            generation,
            viewport: MediaViewport::default(),
        });
        self.media.error = None;
        Ok(())
    }

    /// The item open in the app's viewer, when one is.
    pub fn media_viewer(&self) -> Option<&MediaViewer> {
        self.media_viewer.as_ref()
    }

    /// Whether an item is open in the app's viewer.
    pub fn media_viewer_open(&self) -> bool {
        self.media_viewer.is_some()
    }

    /// Close the app's media window, stopping any decoder with it.
    ///
    /// The players' picture is not this window's: closing it never calls
    /// [`App::stop_presentation`].
    pub fn media_close_viewer(&mut self) {
        self.media_viewer = None;
    }

    /// Play or pause the item open in the app's viewer.
    pub fn media_toggle_pause(&mut self) {
        if let Some(viewer) = self.media_viewer.as_mut() {
            viewer.paused = !viewer.paused;
        }
    }

    /// Play a finished video again, or restart an animation.
    pub fn media_restart_viewer(&mut self) {
        if let Some(viewer) = self.media_viewer.as_mut() {
            viewer.paused = false;
            viewer.generation = viewer.generation.wrapping_add(1);
        }
    }

    /// Fit the open still and clear its pan: the window's reset.
    pub fn media_zoom_fit(&mut self) {
        if let Some(viewer) = self.media_viewer.as_mut() {
            viewer.viewport.fit();
        }
    }

    /// Show the open still at its own pixels, centred.
    pub fn media_zoom_actual(&mut self, image: (f32, f32), frame: (f32, f32)) {
        if let Some(viewer) = self.media_viewer.as_mut() {
            viewer.viewport.actual(image, frame);
        }
    }

    /// Zoom the open still by one press of the buttons.
    pub fn media_zoom_in(&mut self, image: (f32, f32), frame: (f32, f32)) {
        if let Some(viewer) = self.media_viewer.as_mut() {
            let centre = (frame.0 * 0.5, frame.1 * 0.5);
            viewer
                .viewport
                .zoom_at(MEDIA_ZOOM_STEP, centre, image, frame);
        }
    }

    /// Zoom the open still out by one press of the buttons.
    pub fn media_zoom_out(&mut self, image: (f32, f32), frame: (f32, f32)) {
        if let Some(viewer) = self.media_viewer.as_mut() {
            let centre = (frame.0 * 0.5, frame.1 * 0.5);
            viewer
                .viewport
                .zoom_at(1.0 / MEDIA_ZOOM_STEP, centre, image, frame);
        }
    }

    /// Zoom the open still around the pointer. `steps` is positive for a
    /// wheel notch towards the DM (zoom in) and negative for one away.
    pub fn media_zoom_wheel(
        &mut self,
        steps: f32,
        cursor: (f32, f32),
        image: (f32, f32),
        frame: (f32, f32),
    ) {
        if !steps.is_finite() || steps == 0.0 {
            return;
        }
        if let Some(viewer) = self.media_viewer.as_mut() {
            viewer
                .viewport
                .zoom_at(MEDIA_ZOOM_STEP.powf(steps), cursor, image, frame);
        }
    }

    /// Start dragging the open still.
    pub fn media_pan_start(&mut self, at: (f32, f32)) {
        if let Some(viewer) = self.media_viewer.as_mut() {
            viewer.viewport.start_pan(at);
        }
    }

    /// Move a pan drag in frame points.
    pub fn media_pan_to(&mut self, at: (f32, f32), image: (f32, f32), frame: (f32, f32)) {
        if let Some(viewer) = self.media_viewer.as_mut() {
            viewer.viewport.pan_to(at, image, frame);
        }
    }

    /// Finish a pan drag.
    pub fn media_pan_end(&mut self) {
        if let Some(viewer) = self.media_viewer.as_mut() {
            viewer.viewport.end_pan();
        }
    }

    /// The open still's scale in a frame, when one is open.
    pub fn media_zoom_scale(&self, image: (f32, f32), frame: (f32, f32)) -> Option<f32> {
        self.media_viewer
            .as_ref()
            .map(|viewer| viewer.viewport.scale(image, frame))
    }

    /// Set the open still's zoom mode directly, centred.
    ///
    /// The buttons and the wheel go through the geometry helpers; this is the
    /// named mode (fit, 1:1, or an absolute scale) a proof or a restored view
    /// asks for before the first frame, when the window's size is not known
    /// yet. The draw clamps it to the frame's own range.
    pub fn media_set_zoom(&mut self, zoom: MediaZoom) {
        if let Some(viewer) = self.media_viewer.as_mut() {
            viewer.viewport.zoom = zoom;
            viewer.viewport.pan = (0.0, 0.0);
            viewer.viewport.drag = None;
        }
    }

    /// Set the open still's pan directly, for a proof shot. The draw clamps it
    /// to the picture's edges.
    pub fn media_set_pan(&mut self, pan: (f32, f32)) {
        if let Some(viewer) = self.media_viewer.as_mut() {
            viewer.viewport.pan = pan;
        }
    }

    /// Ask to delete one item: the confirmation names it before anything
    /// moves.
    pub fn media_request_delete(&mut self, relative: &str) {
        let Some(entry) = self.media.entry(relative) else {
            return;
        };
        self.media_delete = Some(MediaDelete {
            relative: entry.relative_path(),
            name: media_display_name(entry),
            kind: entry.kind,
        });
        self.media.menu = None;
        self.media.error = None;
    }

    /// The delete waiting for its confirmation, when one is.
    pub fn media_delete_confirm(&self) -> Option<&MediaDelete> {
        self.media_delete.as_ref()
    }

    /// Dismiss the delete confirmation, leaving the item where it is.
    pub fn media_cancel_delete(&mut self) {
        self.media_delete = None;
    }

    /// Move the confirmed item into the campaign's media trash.
    ///
    /// Playing and presenting stop first, so no decoder is left reading a
    /// file that is no longer in the library. The item leaves the scan and
    /// the store can put it back from [`App::media_trash`].
    pub fn media_confirm_delete(&mut self) -> Result<(), String> {
        let Some(delete) = self.media_delete.clone() else {
            return Ok(());
        };
        let entry = self
            .media
            .entry(&delete.relative)
            .cloned()
            .ok_or_else(|| pw_i18n::t("media.error.missing").to_string())?;
        let campaign = self
            .media
            .campaign
            .clone()
            .ok_or_else(|| pw_i18n::t("media.error.no_campaign").to_string())?;
        if self
            .media_viewer
            .as_ref()
            .is_some_and(|viewer| viewer.relative == delete.relative)
        {
            self.media_close_viewer();
        }
        if self
            .presentation
            .as_ref()
            .is_some_and(|shown| shown.relative == delete.relative)
        {
            self.stop_presentation();
        }

        let trash = campaign
            .join(pw_store::library::CAMPAIGN_META_DIR)
            .join(MEDIA_TRASH_DIR);
        std::fs::create_dir_all(&trash).map_err(|error| error.to_string())?;
        let id = media_trash_id(&trash);
        let entry_dir = trash.join(&id);
        std::fs::create_dir(&entry_dir).map_err(|error| error.to_string())?;
        let deleted_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()
            .map(|duration| duration.as_millis() as i64);
        let record = MediaTrashRecord {
            original: delete.relative.clone(),
            deleted_at,
        };
        let record_path = entry_dir.join(MEDIA_TRASH_RECORD);
        if let Err(error) = std::fs::write(
            &record_path,
            serde_json::to_string_pretty(&record).map_err(|error| error.to_string())?,
        ) {
            let _ = std::fs::remove_dir_all(&entry_dir);
            return Err(error.to_string());
        }
        let Some(file_name) = entry.path.file_name() else {
            let _ = std::fs::remove_dir_all(&entry_dir);
            return Err(pw_i18n::t("media.error.missing").to_string());
        };
        let trashed = entry_dir.join(file_name);
        if let Err(error) = std::fs::rename(&entry.path, &trashed) {
            let _ = std::fs::remove_dir_all(&entry_dir);
            self.media.error = Some(error.to_string());
            return Err(error.to_string());
        }
        self.media_delete = None;
        self.media.menu = None;
        self.media.rescan();
        self.media.notice = Some(pw_i18n::t_args(
            "media.notice.deleted",
            &[("name", &delete.name)],
        ));
        self.media.notice_action = Some(crate::NoticeAction::RestoreMedia {
            campaign: campaign.clone(),
            id: id.clone(),
        });
        self.media.error = None;
        Ok(())
    }

    /// The campaign's media trash, newest first.
    pub fn media_trash(&self) -> Vec<MediaTrashEntry> {
        let Some(campaign) = self.media.campaign.as_ref() else {
            return Vec::new();
        };
        media_trash_entries(
            &campaign
                .join(pw_store::library::CAMPAIGN_META_DIR)
                .join(MEDIA_TRASH_DIR),
        )
    }

    /// Put one trashed item back into the campaign's media folder.
    ///
    /// A name taken in the meantime is not overwritten: the item comes back
    /// as `name (2).ext`, exactly like a map restored from the map trash.
    pub fn media_restore(&mut self, id: &str) -> Result<(), String> {
        let campaign = self
            .media
            .campaign
            .clone()
            .ok_or_else(|| pw_i18n::t("media.error.no_campaign").to_string())?;
        let trash = campaign
            .join(pw_store::library::CAMPAIGN_META_DIR)
            .join(MEDIA_TRASH_DIR);
        let entry_dir = trash.join(id);
        let record_path = entry_dir.join(MEDIA_TRASH_RECORD);
        let body = std::fs::read_to_string(&record_path).map_err(|error| error.to_string())?;
        let record: MediaTrashRecord =
            serde_json::from_str(&body).map_err(|error| error.to_string())?;
        let relative = PathBuf::from(&record.original);
        if relative
            .components()
            .any(|component| !matches!(component, std::path::Component::Normal(_)))
        {
            return Err(pw_i18n::t("media.error.missing").to_string());
        }
        let wanted = campaign.join(pw_store::media::MEDIA_DIR).join(&relative);
        let Some(parent) = wanted.parent() else {
            return Err(pw_i18n::t("media.error.missing").to_string());
        };
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        let destination = if wanted.exists() {
            free_media_destination(&wanted)
        } else {
            wanted.clone()
        };
        let Some(file_name) = entry_dir.read_dir().ok().and_then(|entries| {
            entries.filter_map(|entry| entry.ok()).find_map(|entry| {
                (entry.path().is_file()
                    && entry.file_name().to_string_lossy() != MEDIA_TRASH_RECORD)
                    .then(|| entry.file_name())
            })
        }) else {
            return Err(pw_i18n::t("media.error.missing").to_string());
        };
        std::fs::rename(entry_dir.join(&file_name), &destination)
            .map_err(|error| error.to_string())?;
        let _ = std::fs::remove_dir_all(&entry_dir);
        self.media.rescan();
        let name = destination
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or(record.original);
        let message = pw_i18n::t_args("media.notice.restored", &[("name", &name)]);
        self.media.notice = Some(message);
        self.media.notice_action = None;
        self.media.error = None;
        Ok(())
    }

    /// Show the selected item to the players.
    pub fn media_present_selected(&mut self) -> Result<(), String> {
        let relative = match self.media.selected_row() {
            Some(MediaRow::Item { relative, .. }) => relative.clone(),
            Some(MediaRow::Folder { .. }) => {
                return Err(pw_i18n::t("media.error.folder_selected").to_string())
            }
            None => return Err(pw_i18n::t("media.error.select").to_string()),
        };
        self.media_present(&relative)
    }

    /// Hand one item to the players' window.
    ///
    /// The still's header is read before the presentation starts, so a file
    /// that disappeared or is not a picture is refused with a sentence
    /// instead of a black projector. Video is refused until the decoding
    /// decision lands: the file is imported and listed, but nothing can show
    /// its frames yet.
    pub fn media_present(&mut self, relative: &str) -> Result<(), String> {
        if self.screen == Screen::Home {
            return Err(pw_i18n::t("media.error.editor_only").to_string());
        }
        // Showing a picture to the players and looking at one in the app's
        // window are independent: the window is not the presentation, it
        // does not own it, and presenting never closes it.
        let entry = self
            .media
            .entry(relative)
            .cloned()
            .ok_or_else(|| pw_i18n::t("media.error.missing").to_string())?;
        if entry.kind == MediaKind::Video {
            // The decoder is a separate process and a video has no cheap
            // header dimension to read here, so the file is checked for
            // existence and the decoder reports what it cannot play.
            if !entry.path.is_file() {
                return Err(pw_i18n::t_args(
                    "media.error.missing_file",
                    &[("name", &entry.name)],
                ));
            }
        } else {
            image::image_dimensions(&entry.path).map_err(|error| {
                pw_i18n::t_args(
                    "media.error.unreadable",
                    &[("name", &entry.name), ("error", &error.to_string())],
                )
            })?;
        }
        let same = self
            .presentation
            .as_ref()
            .is_some_and(|shown| shown.relative == entry.relative_path());
        // A new presentation starts square. Re-showing the item already on
        // the projector keeps the angle the DM set, because asking for the
        // same picture again is not a request to undo their rotation.
        let rotation = if same {
            self.presentation
                .as_ref()
                .map(Presentation::rotation_degrees)
                .unwrap_or(0.0)
        } else {
            0.0
        };
        self.presentation_audio_error = None;
        self.presentation = Some(Presentation {
            relative: entry.relative_path(),
            name: entry.name.clone(),
            path: entry.path.clone(),
            kind: entry.kind,
            rotation,
        });
        if !same {
            self.presentation_revision = self.presentation_revision.wrapping_add(1);
        }
        self.media.notice = None;
        self.media.notice_action = None;
        self.media.error = None;
        Ok(())
    }

    /// Stop presenting and put the map back in the players' window.
    pub fn stop_presentation(&mut self) {
        self.presentation_audio_error = None;
        if self.presentation.take().is_some() {
            self.presentation_revision = self.presentation_revision.wrapping_add(1);
        }
    }

    /// Whether a picture is being presented.
    pub fn presenting(&self) -> Option<&Presentation> {
        self.presentation.as_ref()
    }

    /// The counter the players' window redraws the presented picture on.
    pub fn presentation_revision(&self) -> u64 {
        self.presentation_revision
    }

    /// The picture the players' window must draw, if any.
    pub fn presented_frame(&self) -> Option<&Presentation> {
        self.presentation.as_ref()
    }

    /// Turn the presented picture by `degrees` clockwise.
    ///
    /// The angle is normalised with the same quarter-turn detent as the
    /// players' viewport. It changes the presentation only: the media file,
    /// the campaign and the session are never written, and stopping the
    /// presentation puts the angle back to zero. Returns whether the shown
    /// angle moved, so a caller can avoid a redraw it does not need.
    pub fn rotate_presentation(&mut self, degrees: f32) -> bool {
        let angle = normalize_rotation(degrees);
        let Some(presentation) = self.presentation.as_mut() else {
            return false;
        };
        if presentation.rotation == angle {
            return false;
        }
        presentation.rotation = angle;
        self.presentation_revision = self.presentation_revision.wrapping_add(1);
        true
    }

    /// Turn the presented picture by a quarter turn, clockwise for a
    /// positive `turns`.
    pub fn turn_presentation(&mut self, turns: i32) -> bool {
        let Some(presentation) = self.presentation.as_ref() else {
            return false;
        };
        let angle = presentation.rotation_degrees() + 90.0 * turns as f32;
        self.rotate_presentation(angle)
    }

    /// Put the presented picture back to square.
    pub fn reset_presentation_rotation(&mut self) -> bool {
        self.rotate_presentation(0.0)
    }

    /// The angle the players' window is turning the picture by.
    pub fn presentation_rotation(&self) -> f32 {
        self.presentation
            .as_ref()
            .map(Presentation::rotation_degrees)
            .unwrap_or(0.0)
    }

    /// Whether the presented video's sound is muted.
    ///
    /// The default is muted: nothing in this application has ever made a
    /// sound, and a video that suddenly plays one in a room is a decision
    /// the DM makes, not one a file makes for them. The choice is view state
    /// for the session, so unmuting one video is not undone by the next.
    pub fn presentation_muted(&self) -> bool {
        self.media_sound_muted
    }

    /// Mute or unmute the presented video's sound.
    ///
    /// Nothing is written and no decoder is restarted: the players' window
    /// reads this on its next frame and the sound stops or starts there, so
    /// the picture keeps its place in the file.
    pub fn set_presentation_muted(&mut self, muted: bool) {
        if self.media_sound_muted == muted {
            return;
        }
        self.media_sound_muted = muted;
        self.sound_revision = self.sound_revision.wrapping_add(1);
    }

    /// Toggle the presented video's sound. Returns whether it is now muted.
    pub fn toggle_presentation_sound(&mut self) -> bool {
        self.set_presentation_muted(!self.media_sound_muted);
        self.media_sound_muted
    }

    /// The gain of the sound, from 0.0 to 1.0.
    ///
    /// It is one setting for the application, not one file's: the presented
    /// video and the video in the app's own player both read it, so moving
    /// the volume on one surface moves it on the other.
    pub fn presentation_volume(&self) -> f32 {
        self.media_sound_volume
    }

    /// Set the sound's gain, clamped to 0.0–1.0.
    ///
    /// Nothing is written and no decoder is restarted: the running output
    /// applies the gain on its next graph cycle, so the picture keeps its
    /// place in the file.
    pub fn set_presentation_volume(&mut self, volume: f32) {
        if !volume.is_finite() {
            return;
        }
        let volume = volume.clamp(0.0, 1.0);
        if (self.media_sound_volume - volume).abs() < f32::EPSILON {
            return;
        }
        self.media_sound_volume = volume;
        self.sound_revision = self.sound_revision.wrapping_add(1);
    }

    /// Whether the presented item carries sound at all.
    ///
    /// Only a video can: a still and an animated GIF have no audio stream,
    /// so the sheet does not offer a control that could do nothing.
    pub fn presentation_has_sound(&self) -> bool {
        self.presentation
            .as_ref()
            .is_some_and(|shown| shown.kind == MediaKind::Video)
    }

    /// Whether the selected item is a video, which plays silently.
    pub fn media_video_selected(&self) -> bool {
        self.media
            .selected_entry()
            .is_some_and(|entry| entry.kind == MediaKind::Video)
    }

    /// The Media tab's rows or preview cards.
    pub fn media_toggle_view(&mut self) {
        self.media.view = self.media.view.toggled();
        if let Some(path) = self.media.view_path.clone() {
            let _ = save_media_view(&path, self.media.view);
        }
    }

    /// Open the new-folder field.
    pub fn media_open_new_folder(&mut self) {
        self.media.new_folder = Some(String::new());
        self.media.error = None;
        self.media.menu = None;
    }

    /// Record what the new-folder field holds.
    pub fn media_set_new_folder(&mut self, text: &str) {
        if let Some(draft) = self.media.new_folder.as_mut() {
            *draft = text.to_string();
        }
    }

    /// Cancel the new-folder field.
    pub fn media_cancel_new_folder(&mut self) {
        self.media.new_folder = None;
        self.media.error = None;
    }

    /// Create the folder the field names, inside the folder being shown.
    pub fn media_commit_new_folder(&mut self) -> Result<(), String> {
        let Some(draft) = self.media.new_folder.clone() else {
            return Ok(());
        };
        let name = draft.trim();
        if name.is_empty() {
            self.media.error = Some(pw_i18n::t("media.error.folder_name").to_string());
            return Err(self.media.error.clone().unwrap_or_default());
        }
        let store = self
            .media
            .store()
            .cloned()
            .ok_or_else(|| pw_i18n::t("media.error.no_campaign").to_string())?;
        let parent = self.media.folder.clone();
        match store.create_folder(parent.as_deref(), name) {
            Ok(created) => {
                self.media.new_folder = None;
                self.media.notice = Some(pw_i18n::t_args(
                    "media.notice.folder_created",
                    &[("folder", &created)],
                ));
                self.media.notice_action = None;
                self.media.error = None;
                self.media.rescan();
                Ok(())
            }
            Err(error) => {
                let message = error.to_string();
                self.media.error = Some(message.clone());
                Err(message)
            }
        }
    }

    /// Delete a folder, moving its files into its parent.
    pub fn media_delete_folder(&mut self, folder: &str) -> Result<(), String> {
        self.media_close_viewer();
        let store = self
            .media
            .store()
            .cloned()
            .ok_or_else(|| pw_i18n::t("media.error.no_campaign").to_string())?;
        match store.delete_folder(folder) {
            Ok(report) => {
                self.media.notice = Some(pw_i18n::t_args(
                    "media.notice.folder_deleted",
                    &[
                        ("folder", &report.folder),
                        ("count", &report.moved.to_string()),
                    ],
                ));
                self.media.notice_action = None;
                self.media.error = None;
                self.media.menu = None;
                if self.media.folder.as_deref() == Some(folder) {
                    self.media.go_up();
                }
                self.media.rescan();
                Ok(())
            }
            Err(error) => {
                let message = error.to_string();
                self.media.error = Some(message.clone());
                Err(message)
            }
        }
    }

    /// Move one item straight into a folder, for a drag and drop.
    pub fn media_move_to(&mut self, relative: &str, folder: Option<&str>) -> Result<(), String> {
        self.media_close_viewer();
        let Some(entry) = self.media.entry(relative).cloned() else {
            return Err(pw_i18n::t("media.error.missing").to_string());
        };
        let previous_folder = entry.folder.clone();
        let campaign = self.media.campaign.clone();
        let store = self
            .media
            .store()
            .cloned()
            .ok_or_else(|| pw_i18n::t("media.error.no_campaign").to_string())?;
        match store.move_to_folder(relative, folder) {
            Ok(_) => {
                self.media.notice = Some(pw_i18n::t_args(
                    "media.notice.moved",
                    &[
                        ("name", &entry.name),
                        ("folder", folder.unwrap_or(pw_i18n::t("home.media.root"))),
                    ],
                ));
                self.media.notice_action =
                    campaign.map(|campaign| crate::NoticeAction::MoveMedia {
                        campaign,
                        relative: entry.relative_path(),
                        folder: previous_folder,
                    });
                self.media.error = None;
                self.media.rescan();
                Ok(())
            }
            Err(error) => {
                let message = error.to_string();
                self.media.error = Some(message.clone());
                Err(message)
            }
        }
    }

    /// Begin moving an item, with the field on its current folder.
    pub fn media_begin_move(&mut self, relative: &str) {
        let Some(entry) = self.media.entry(relative) else {
            return;
        };
        self.media.moving = Some(MediaMove {
            relative: entry.relative_path(),
            name: entry.name.clone(),
            folder: entry.folder.clone().unwrap_or_default(),
        });
        self.media.error = None;
        self.media.menu = None;
    }

    /// Record the folder the move field names.
    pub fn media_set_move_folder(&mut self, text: &str) {
        if let Some(moving) = self.media.moving.as_mut() {
            moving.folder = text.to_string();
        }
    }

    /// Cancel the move field.
    pub fn media_cancel_move(&mut self) {
        self.media.moving = None;
        self.media.error = None;
    }

    /// Move the item the move field carries.
    pub fn media_commit_move(&mut self) -> Result<(), String> {
        self.media_close_viewer();
        let Some(moving) = self.media.moving.clone() else {
            return Ok(());
        };
        let previous_folder = self
            .media
            .entry(&moving.relative)
            .and_then(|entry| entry.folder.clone());
        let campaign = self.media.campaign.clone();
        let store = self
            .media
            .store()
            .cloned()
            .ok_or_else(|| pw_i18n::t("media.error.no_campaign").to_string())?;
        let folder = moving.folder.trim();
        let folder = (!folder.is_empty()).then_some(folder);
        match store.move_to_folder(&moving.relative, folder) {
            Ok(_) => {
                self.media.moving = None;
                self.media.notice = Some(pw_i18n::t_args(
                    "media.notice.moved",
                    &[
                        ("name", &moving.name),
                        ("folder", folder.unwrap_or(pw_i18n::t("home.media.root"))),
                    ],
                ));
                self.media.notice_action =
                    campaign.map(|campaign| crate::NoticeAction::MoveMedia {
                        campaign,
                        relative: moving.relative.clone(),
                        folder: previous_folder,
                    });
                self.media.error = None;
                self.media.rescan();
                Ok(())
            }
            Err(error) => {
                let message = error.to_string();
                self.media.error = Some(message.clone());
                Err(message)
            }
        }
    }

    /// Copy a folder's media files into the campaign.
    pub fn media_import_from(&mut self, source: &Path) -> Result<String, String> {
        let sources = collect_media_sources(source)?;
        if sources.is_empty() {
            return Err(pw_i18n::t("media.error.no_files").to_string());
        }
        self.media_import_sources(&sources)
    }

    /// Copy files into the campaign's media folder.
    pub fn media_import_sources(&mut self, sources: &[PathBuf]) -> Result<String, String> {
        let store = self
            .media
            .store()
            .cloned()
            .ok_or_else(|| pw_i18n::t("media.error.no_campaign").to_string())?;
        let report = store.import(sources);
        self.media.rescan();
        self.media.menu = None;
        let message = describe_media_import(&report);
        self.media.notice = Some(message.clone());
        self.media.notice_action = None;
        self.media.error = None;
        Ok(message)
    }

    /// Open the right-click menu over one row.
    pub fn media_open_menu_at(&mut self, row: usize, at: (f32, f32)) -> bool {
        if row >= self.media.rows.len() {
            return false;
        }
        self.media.selection = row;
        self.media.menu = Some(MediaMenu { row, at: Some(at) });
        true
    }

    /// Open the right-click menu over the selected row, for the keyboard.
    pub fn media_open_selected_menu(&mut self) -> bool {
        if self.media.rows.is_empty() {
            return false;
        }
        self.media.menu = Some(MediaMenu {
            row: self.media.selection,
            at: None,
        });
        true
    }

    /// Close the media menu.
    pub fn media_close_menu(&mut self) {
        self.media.menu = None;
    }

    /// The item a media menu acts on.
    pub fn media_menu_entry(&self) -> Option<&MediaEntry> {
        let menu = self.media.menu?;
        match self.media.rows.get(menu.row)? {
            MediaRow::Item { relative, .. } => self.media.entry(relative),
            MediaRow::Folder { .. } => None,
        }
    }

    /// The folder a media menu acts on.
    pub fn media_menu_folder(&self) -> Option<&str> {
        let menu = self.media.menu?;
        match self.media.rows.get(menu.row)? {
            MediaRow::Folder { path, .. } => Some(path),
            MediaRow::Item { .. } => None,
        }
    }
}

/// The name a person sees: the file's own name, extension included.
fn media_display_name(entry: &MediaEntry) -> String {
    entry
        .relative_path()
        .rsplit('/')
        .next()
        .unwrap_or(&entry.name)
        .to_string()
}

/// A fresh id for one media trash entry.
fn media_trash_id(trash: &Path) -> String {
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0);
    let mut suffix = 0u32;
    loop {
        let id = if suffix == 0 {
            format!("{millis}")
        } else {
            format!("{millis}-{suffix}")
        };
        if !trash.join(&id).exists() {
            return id;
        }
        suffix += 1;
    }
}

/// The entries in a campaign's media trash, newest first.
fn media_trash_entries(trash: &Path) -> Vec<MediaTrashEntry> {
    let Ok(entries) = std::fs::read_dir(trash) else {
        return Vec::new();
    };
    let mut found: Vec<MediaTrashEntry> = entries
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.path().is_dir())
        .filter_map(|entry| {
            let path = entry.path();
            let id = entry.file_name().to_string_lossy().into_owned();
            let body = std::fs::read_to_string(path.join(MEDIA_TRASH_RECORD)).ok()?;
            let record: MediaTrashRecord = serde_json::from_str(&body).ok()?;
            let name = record
                .original
                .rsplit('/')
                .next()
                .unwrap_or(&record.original)
                .to_string();
            Some(MediaTrashEntry {
                id,
                name,
                relative: record.original,
                deleted_at: record.deleted_at,
                path,
            })
        })
        .collect();
    found.sort_by_key(|entry| std::cmp::Reverse(entry.deleted_at));
    found
}

/// A free name beside `wanted` for a restored item: `name (2).ext` and up.
fn free_media_destination(wanted: &Path) -> PathBuf {
    let parent = wanted.parent().unwrap_or_else(|| Path::new(""));
    let stem = wanted
        .file_stem()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "media".to_string());
    let extension = wanted
        .extension()
        .map(|extension| extension.to_string_lossy().into_owned());
    for index in 2..10_000u32 {
        let name = match &extension {
            Some(extension) => format!("{stem} ({index}).{extension}"),
            None => format!("{stem} ({index})"),
        };
        let candidate = parent.join(name);
        if !candidate.exists() {
            return candidate;
        }
    }
    parent.join(format!("{stem} (restored)"))
}

/// The media files directly inside a chosen path.
///
/// A folder is imported whole (one level, sorted, like the map library's
/// import); a file is imported on its own. A path that is neither is refused
/// with a sentence. Nothing is walked recursively: a folder of media is a
/// place the DM chose, not a disk crawl.
pub(crate) fn collect_media_sources(source: &Path) -> Result<Vec<PathBuf>, String> {
    if source.is_file() {
        if !is_media_path(source) {
            return Err(pw_i18n::t_args(
                "media.error.not_media",
                &[("path", &source.display().to_string())],
            ));
        }
        return Ok(vec![source.to_path_buf()]);
    }
    if source.is_dir() {
        let entries = std::fs::read_dir(source).map_err(|error| {
            pw_i18n::t_args("media.error.read_folder", &[("error", &error.to_string())])
        })?;
        let mut files: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_file() && is_media_path(path))
            .collect();
        files.sort();
        return Ok(files);
    }
    Err(pw_i18n::t_args(
        "media.error.not_found",
        &[("path", &source.display().to_string())],
    ))
}

/// One sentence on what an import did.
pub(crate) fn describe_media_import(report: &MediaImportReport) -> String {
    let stored = report.stored_count();
    let failed = report.conversion_failures().count();
    let skipped = report.outcomes.len().saturating_sub(stored);
    if failed > 0 {
        return pw_i18n::t_args(
            "media.import.result_conversion_failed",
            &[
                ("stored", &stored.to_string()),
                ("failed", &failed.to_string()),
                ("skipped", &skipped.to_string()),
            ],
        );
    }
    pw_i18n::t_args(
        "media.import.result",
        &[
            ("stored", &stored.to_string()),
            ("skipped", &skipped.to_string()),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Args, Screen};

    /// An editor with no window, for the presentation's view state only.
    fn editor() -> App {
        let mut app = App::new_with_preferences(
            Args {
                image: None,
                grid: 70,
                maps: Vec::new(),
                player_view: false,
                player_window: true,
                token_image: None,
                list_displays: false,
                capture: None,
                dump: None,
                list_extensions: None,
            },
            None,
        );
        app.screen = Screen::Editor;
        app
    }

    fn media_entry(path: PathBuf, kind: MediaKind) -> MediaEntry {
        MediaEntry {
            name: path
                .file_stem()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
            size: std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0),
            modified: std::fs::metadata(&path)
                .ok()
                .and_then(|meta| meta.modified().ok()),
            folder: None,
            relative: PathBuf::from(path.file_name().unwrap_or_default()),
            path,
            kind,
        }
    }

    #[test]
    fn a_picture_moves_the_players_key_and_stopping_puts_the_map_back() {
        let directory =
            std::env::temp_dir().join(format!("planeweaver-media-present-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        let picture = directory.join("tavern.png");
        image::RgbaImage::from_pixel(8, 6, image::Rgba([10, 20, 30, 255]))
            .save(&picture)
            .unwrap();
        let mut app = editor();
        app.media.index.entries = vec![media_entry(picture, MediaKind::Image)];
        let before = app.player_frame_key().presentation;

        app.media_present("tavern.png").expect("the picture");
        assert_eq!(
            app.presenting().map(|shown| shown.name.as_str()),
            Some("tavern")
        );
        assert_ne!(
            app.player_frame_key().presentation,
            before,
            "the players' window must draw the picture"
        );
        let shown = app.player_frame_key().presentation;
        app.media_present("tavern.png")
            .expect("the same picture again");
        assert_eq!(
            app.player_frame_key().presentation,
            shown,
            "asking for the picture already showing does not rebuild it"
        );

        app.stop_presentation();
        assert!(app.presenting().is_none());
        assert_ne!(app.player_frame_key().presentation, shown);
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn the_angle_is_free_snaps_at_a_quarter_and_never_touches_the_file() {
        assert_eq!(normalize_rotation(45.0), 45.0, "an odd angle stays free");
        assert_eq!(normalize_rotation(88.0), 90.0, "a near quarter snaps");
        assert_eq!(normalize_rotation(-90.0), 270.0, "a negative angle wraps");
        assert_eq!(
            normalize_rotation(380.0),
            20.0,
            "and so does one past a turn"
        );
        assert_eq!(
            normalize_rotation(363.0),
            0.0,
            "three degrees past a turn is still inside the detent"
        );
        assert_eq!(
            normalize_rotation(f32::NAN),
            0.0,
            "a broken angle is square"
        );

        let directory =
            std::env::temp_dir().join(format!("planeweaver-media-rotate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        let picture = directory.join("banner.png");
        image::RgbaImage::from_pixel(16, 9, image::Rgba([120, 90, 30, 255]))
            .save(&picture)
            .unwrap();
        let before = std::fs::metadata(&picture).unwrap().len();
        let mut app = editor();
        app.media.index.entries = vec![media_entry(picture.clone(), MediaKind::Image)];
        app.media_present("banner.png").unwrap();
        let straight = app.player_frame_key().presentation;

        assert!(app.rotate_presentation(30.0), "the angle moved");
        assert_eq!(app.presentation_rotation(), 30.0);
        assert_ne!(
            app.player_frame_key().presentation,
            straight,
            "the players' window must redraw for the new angle"
        );
        assert!(
            !app.rotate_presentation(30.0),
            "the same angle is no change"
        );
        assert!(app.turn_presentation(1), "a quarter turn moves it");
        assert_eq!(app.presentation_rotation(), 120.0);
        assert!(app.reset_presentation_rotation());
        assert_eq!(app.presentation_rotation(), 0.0);

        app.rotate_presentation(45.0);
        app.stop_presentation();
        app.media_present("banner.png").unwrap();
        assert_eq!(
            app.presentation_rotation(),
            0.0,
            "a new presentation starts square"
        );
        assert_eq!(
            std::fs::metadata(&picture).unwrap().len(),
            before,
            "the file on disk is never rewritten"
        );
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn a_rotated_picture_fits_its_own_bounding_box() {
        // A 16:9 picture turned a quarter is 9:16 and fills the height.
        let turned = RotatedFit::contain(320.0, 180.0, 90.0, (1280.0, 720.0));
        assert_eq!(turned.extent, (405.0, 720.0));
        assert_eq!(turned.offset, (437.5, 0.0));
        // An odd angle grows the box to hold the corners: 45 degrees of 320x180
        // is 353.55 on both sides, which fits the frame's height.
        let odd = RotatedFit::contain(320.0, 180.0, 45.0, (320.0, 180.0));
        assert!((odd.extent.0 - 180.0).abs() < 0.01);
        assert!((odd.extent.1 - 180.0).abs() < 0.01);
        assert!((odd.offset.0 - 70.0).abs() < 0.01);
        // The forward and inverse transforms agree, which is what the window
        // and the decoder each rely on.
        for angle in [0.0_f32, 30.0, 90.0, 137.0, 270.0] {
            let fit = RotatedFit::contain(320.0, 180.0, angle, (640.0, 480.0));
            let projected = fit.project((11.0, 7.0), (320.0, 180.0));
            let back = fit.unproject(projected, (320.0, 180.0));
            assert!(
                (back.0 - 11.0).abs() < 0.01 && (back.1 - 7.0).abs() < 0.01,
                "angle {angle}: {projected:?} came back as {back:?}"
            );
        }
    }

    #[test]
    fn every_quarter_turn_fits_both_capture_sizes() {
        // The two sizes the captures and the proof runs use. A quarter turn
        // of a 320x180 picture is 180x320; the odd angle is its bounding box.
        for (frame_width, frame_height) in [(1280.0_f32, 720.0), (1000.0, 620.0)] {
            let frame = (frame_width, frame_height);
            let straight = RotatedFit::contain(320.0, 180.0, 0.0, frame);
            assert_eq!(straight.extent.0, 320.0 * straight.scale);
            let turned = RotatedFit::contain(320.0, 180.0, 90.0, frame);
            assert!(
                (turned.extent.0 / turned.extent.1 - 180.0 / 320.0).abs() < 1e-3,
                "a quarter turn is portrait at {frame:?}"
            );
            assert!(
                (turned.extent.1 - frame_height).abs() < 0.01,
                "and fills the height at {frame:?}"
            );
            let upside = RotatedFit::contain(320.0, 180.0, 180.0, frame);
            assert_eq!(
                (upside.extent.0, upside.extent.1),
                (straight.extent.0, straight.extent.1),
                "half a turn is the same box as none"
            );
            let other = RotatedFit::contain(320.0, 180.0, 270.0, frame);
            assert_eq!(other.extent, turned.extent, "270 is 90 mirrored");
            let odd = RotatedFit::contain(320.0, 180.0, 30.0, frame);
            let (sin, cos) = 30.0_f32.to_radians().sin_cos();
            let bound = (320.0 * cos + 180.0 * sin, 320.0 * sin + 180.0 * cos);
            assert!(
                (odd.extent.0 / bound.0 - odd.extent.1 / bound.1).abs() < 1e-3,
                "the odd angle keeps the picture's own scale at {frame:?}"
            );
        }
    }

    #[test]
    fn the_sound_is_muted_until_the_dm_says_otherwise_and_survives_a_picture() {
        let mut app = editor();
        assert!(app.presentation_muted(), "nothing has ever made a sound");
        assert_eq!(
            app.presentation_volume(),
            1.0,
            "the slider starts at the file's own level; muting is what keeps it quiet"
        );
        let key = app.player_frame_key().sound;
        assert!(!app.toggle_presentation_sound(), "the first toggle unmutes");
        assert_ne!(
            app.player_frame_key().sound,
            key,
            "the players' window must hear about it without a new picture"
        );
        app.set_presentation_volume(0.4);
        assert_eq!(app.presentation_volume(), 0.4);
        app.set_presentation_volume(-2.0);
        assert_eq!(app.presentation_volume(), 0.0, "the gain stops at silence");
        app.set_presentation_volume(9.0);
        assert_eq!(app.presentation_volume(), 1.0, "and at the file's level");
        // A new picture keeps the choice: it is a session setting, not one
        // file's.
        app.set_presentation_muted(true);
        assert!(app.presentation_muted());
    }

    #[test]
    fn closing_the_panel_or_a_video_never_leaves_the_picture_up() {
        let directory =
            std::env::temp_dir().join(format!("planeweaver-media-close-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        let picture = directory.join("altar.png");
        image::RgbaImage::from_pixel(4, 4, image::Rgba([1, 2, 3, 255]))
            .save(&picture)
            .unwrap();
        let video = directory.join("intro.mp4");
        std::fs::write(&video, b"pretend video").unwrap();
        let mut app = editor();
        app.media.index.entries = vec![
            media_entry(picture, MediaKind::Image),
            media_entry(video, MediaKind::Video),
        ];

        app.media_present("intro.mp4")
            .expect("a video file is presented to the players' window");
        assert_eq!(
            app.presenting().map(|shown| shown.kind),
            Some(MediaKind::Video),
            "the players' window is told to decode a video, not a still"
        );
        app.stop_presentation();
        app.media_present("altar.png").unwrap();
        app.open_media();
        assert!(app.media_open);
        app.close_media();
        assert!(!app.media_open);
        assert!(
            app.presenting().is_none(),
            "closing the panel puts the map back"
        );
        let _ = std::fs::remove_dir_all(&directory);
    }

    /// A campaign with one picture and one pretend video in `media/`.
    fn campaign_with_media(name: &str) -> (PathBuf, App) {
        let root =
            std::env::temp_dir().join(format!("planeweaver-media-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let media = root.join(pw_store::media::MEDIA_DIR);
        std::fs::create_dir_all(&media).unwrap();
        let picture = media.join("altar.png");
        image::RgbaImage::from_pixel(4, 4, image::Rgba([1, 2, 3, 255]))
            .save(&picture)
            .unwrap();
        std::fs::write(media.join("intro.mp4"), b"pretend video").unwrap();
        let mut app = editor();
        app.media = MediaState::new(None);
        app.media.campaign = Some(root.clone());
        app.media.store = Some(MediaStore::new(root.clone()));
        app.media.rescan();
        (root, app)
    }

    #[test]
    fn escape_closes_the_app_media_window_without_quitting() {
        let (root, mut app) = campaign_with_media("viewer-escape");
        app.media_open_viewer("intro.mp4").expect("the video opens");
        assert!(app.media_viewer_open());

        assert!(
            !app.handle_key(crate::Key::Escape),
            "Escape closes the window; it does not end the session"
        );
        assert!(!app.media_viewer_open(), "the media window closed");
        // With nothing open the same key is inert.
        assert!(!app.handle_key(crate::Key::Escape));
        assert!(app.handle_key(crate::Key::Q), "Q still quits");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_item_opened_in_the_app_is_not_a_presentation_and_neither_owns_the_other() {
        let (root, mut app) = campaign_with_media("viewer");
        app.media_open_viewer("intro.mp4").expect("the video opens");
        assert_eq!(
            app.media_viewer().map(|viewer| viewer.relative.as_str()),
            Some("intro.mp4")
        );
        assert!(
            app.presenting().is_none(),
            "playing in the app is not presenting"
        );
        app.media_present("altar.png")
            .expect("the picture presents");
        assert!(
            app.media_viewer().is_some(),
            "presenting never closes the app's window: the window is not the presentation"
        );
        app.media_close_viewer();
        assert!(app.media_viewer().is_none(), "the window closes");
        assert_eq!(
            app.presenting().map(|shown| shown.relative.as_str()),
            Some("altar.png"),
            "closing the window leaves the players' picture alone"
        );
        app.stop_presentation();
        assert!(app.presenting().is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_still_fits_by_default_reaches_one_to_one_and_stops_at_its_limit() {
        let image = (1600.0, 900.0);
        let frame = (800.0, 600.0);
        // The frame is narrower than the picture's 16:9, so fit is width-led.
        assert_eq!(media_fit_scale(image, frame), 0.5);
        let mut viewport = MediaViewport::default();
        assert_eq!(viewport.scale(image, frame), 0.5);
        assert_eq!(viewport.percent(image, frame), 50);
        viewport.actual(image, frame);
        assert_eq!(viewport.zoom, MediaZoom::Actual);
        assert_eq!(viewport.scale(image, frame), 1.0);
        for _ in 0..40 {
            viewport.zoom_at(MEDIA_ZOOM_STEP, (400.0, 300.0), image, frame);
        }
        assert_eq!(
            viewport.scale(image, frame),
            MEDIA_ZOOM_LIMIT,
            "the wheel and the buttons stop at the limit"
        );
        assert_eq!(viewport.percent(image, frame), 400);
        viewport.fit();
        assert_eq!(viewport.zoom, MediaZoom::Fit);
        assert_eq!(viewport.scale(image, frame), 0.5);
        assert_eq!(viewport.pan, (0.0, 0.0), "the reset clears the pan");
    }

    #[test]
    fn a_small_picture_can_still_reach_its_own_pixels_and_fit_comes_back() {
        let image = (200.0, 100.0);
        let frame = (800.0, 600.0);
        let mut viewport = MediaViewport::default();
        assert_eq!(
            viewport.scale(image, frame),
            4.0,
            "fit upscales a small file"
        );
        viewport.actual(image, frame);
        assert_eq!(viewport.scale(image, frame), 1.0);
        viewport.fit();
        assert_eq!(viewport.scale(image, frame), 4.0);
    }

    #[test]
    fn panning_stops_at_the_picture_edge_and_does_nothing_when_it_fits() {
        let image = (1600.0, 900.0);
        let frame = (800.0, 600.0);
        let mut viewport = MediaViewport::default();
        viewport.start_pan((400.0, 300.0));
        viewport.pan_to((900.0, 900.0), image, frame);
        assert_eq!(
            viewport.pan,
            (0.0, 0.0),
            "a picture at fit is centred and cannot be dragged"
        );
        viewport.end_pan();

        viewport.actual(image, frame);
        viewport.start_pan((400.0, 300.0));
        viewport.pan_to((900.0, 900.0), image, frame);
        // 1600 × 900 points in an 800 × 600 frame leaves 400 points each
        // way on the long side and 150 on the short.
        assert_eq!(viewport.pan, (400.0, 150.0));
        viewport.pan_to((-1000.0, -1000.0), image, frame);
        assert_eq!(viewport.pan, (-400.0, -150.0));
        viewport.end_pan();
        assert!(!viewport.is_panning());
    }

    #[test]
    fn zooming_at_the_pointer_keeps_the_same_pixel_under_it() {
        let image = (1600.0, 900.0);
        let frame = (800.0, 600.0);
        let mut viewport = MediaViewport::default();
        let cursor = (600.0, 300.0);
        let before_scale = viewport.scale(image, frame);
        let before_pan = viewport.pan;
        let image_x_before = (cursor.0 - frame.0 * 0.5 - before_pan.0) / before_scale;
        viewport.zoom_at(2.0, cursor, image, frame);
        let after_scale = viewport.scale(image, frame);
        let image_x_after = (cursor.0 - frame.0 * 0.5 - viewport.pan.0) / after_scale;
        assert!(
            (image_x_before - image_x_after).abs() < 0.01,
            "the pointer's picture pixel moved: {image_x_before} -> {image_x_after}"
        );
    }

    #[test]
    fn deleting_a_playing_item_stops_it_then_moves_it_to_the_trash_and_back() {
        let (root, mut app) = campaign_with_media("delete");
        let source = root.join(pw_store::media::MEDIA_DIR).join("intro.mp4");
        app.media_open_viewer("intro.mp4").expect("the video opens");
        app.media_request_delete("intro.mp4");
        app.media_confirm_delete().expect("the item is trashed");
        assert!(app.media_viewer().is_none(), "a playing item stops first");
        assert!(!source.exists(), "the item left the library");
        assert!(
            app.media.entry("intro.mp4").is_none(),
            "the list no longer holds it"
        );
        let trash = app.media_trash();
        assert_eq!(trash.len(), 1, "the delete is recoverable");
        assert_eq!(trash[0].name, "intro.mp4");
        assert!(trash[0].relative.ends_with("intro.mp4"));
        assert!(matches!(
            app.media.notice_action,
            Some(crate::NoticeAction::RestoreMedia { ref id, .. }) if id == &trash[0].id
        ));
        app.media_restore(&trash[0].id).expect("it comes back");
        assert!(source.exists(), "the file is back where it was");
        assert!(app.media_trash().is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_move_names_the_folder_it_came_from_for_undo() {
        let (root, mut app) = campaign_with_media("move-undo");
        std::fs::create_dir_all(root.join(pw_store::media::MEDIA_DIR).join("Few")).unwrap();
        app.media.rescan();
        app.media_move_to("altar.png", Some("Few"))
            .expect("the item moves");
        let moved = root.join(pw_store::media::MEDIA_DIR).join("Few/altar.png");
        assert!(moved.is_file());
        assert!(matches!(
            app.media.notice_action,
            Some(crate::NoticeAction::MoveMedia {
                folder: None,
                ref relative,
                ..
            }) if relative == "altar.png"
        ));
        assert!(
            app.media
                .notice
                .as_deref()
                .is_some_and(|notice| notice.contains("altar")),
            "the move reports the item by name"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn deleting_the_presented_still_stops_the_projector() {
        let (root, mut app) = campaign_with_media("delete-presented");
        app.media_present("altar.png").expect("the still presents");
        app.media_request_delete("altar.png");
        app.media_confirm_delete().expect("the still is trashed");
        assert!(
            app.presenting().is_none(),
            "the players' window goes back to the map"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_restore_never_overwrites_a_name_taken_meanwhile() {
        let (root, mut app) = campaign_with_media("restore");
        let media = root.join(pw_store::media::MEDIA_DIR);
        let source = media.join("altar.png");
        app.media_request_delete("altar.png");
        app.media_confirm_delete().expect("the item is trashed");
        image::RgbaImage::from_pixel(4, 4, image::Rgba([9, 9, 9, 255]))
            .save(&source)
            .unwrap();
        let trash = app.media_trash();
        app.media_restore(&trash[0].id).expect("it comes back");
        assert!(source.exists(), "the name already there is kept");
        assert!(
            media.join("altar (2).png").exists(),
            "the restored item gets a free name"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn folders_navigate_and_clamp_the_selection() {
        let mut state = MediaState::new(None);
        state.index.folders = vec!["Chapter 1".to_string(), "Chapter 1/Battle".to_string()];
        state.index.entries = vec![
            MediaEntry {
                name: "tavern".to_string(),
                path: PathBuf::from("/media/tavern.webp"),
                size: 10,
                modified: None,
                kind: MediaKind::Image,
                folder: None,
                relative: PathBuf::from("tavern.webp"),
            },
            MediaEntry {
                name: "keep".to_string(),
                path: PathBuf::from("/media/Chapter 1/keep.webp"),
                size: 10,
                modified: None,
                kind: MediaKind::Image,
                folder: Some("Chapter 1".to_string()),
                relative: PathBuf::from("Chapter 1/keep.webp"),
            },
        ];
        state.rebuild_rows(None);
        assert_eq!(state.rows.len(), 2, "a folder first, then the item");
        assert!(matches!(state.rows[0], MediaRow::Folder { .. }));
        state.move_selection(1);
        assert_eq!(
            state.selected_entry().map(|entry| entry.name.as_str()),
            Some("tavern")
        );

        state.go_to(Some("Chapter 1"));
        assert_eq!(state.rows.len(), 2, "the subfolder and the filed picture");
        assert_eq!(state.breadcrumb().len(), 2, "Media and Chapter 1");
        state.go_up();
        assert_eq!(state.folder, None);
    }

    #[test]
    fn a_missing_or_unknown_layout_file_is_the_list() {
        let directory = std::env::temp_dir().join(format!(
            "planeweaver-media-view-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("media.json");
        assert_eq!(load_media_view(&path), MediaView::List);
        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(load_media_view(&path), MediaView::List);
        std::fs::write(&path, r#"{"version":1,"view":"album"}"#).unwrap();
        assert_eq!(load_media_view(&path), MediaView::List);
        save_media_view(&path, MediaView::Grid).unwrap();
        assert_eq!(load_media_view(&path), MediaView::Grid);
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn the_layout_toggles_both_ways() {
        assert_eq!(MediaView::List.toggled(), MediaView::Grid);
        assert_eq!(MediaView::Grid.toggled(), MediaView::List);
        assert_eq!(MediaView::parse("GRID"), MediaView::Grid);
        assert_eq!(MediaView::parse(""), MediaView::List);
    }

    #[test]
    fn choosing_several_files_adds_them_to_the_campaign_not_the_open_folder() {
        let directory = std::env::temp_dir().join(format!(
            "planeweaver-media-add-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&directory);
        let campaign_path = directory.join("Campaign");
        let media_path = campaign_path.join("media");
        std::fs::create_dir_all(media_path.join("Chapter 1")).unwrap();
        let picture = directory.join("still.png");
        image::RgbaImage::from_pixel(8, 6, image::Rgba([11, 22, 33, 255]))
            .save(&picture)
            .unwrap();
        let video = directory.join("intro.mp4");
        std::fs::write(&video, b"pretend video").unwrap();

        let campaign = pw_store::library::Campaign {
            name: "Campaign".to_string(),
            path: campaign_path.clone(),
            maps_dir: campaign_path.join("maps"),
            kind: pw_store::library::CampaignKind::Campaign,
            root: directory.clone(),
            folders: Vec::new(),
            maps: Vec::new(),
        };
        let mut app = editor();
        app.media = MediaState::for_campaign(&campaign, None);
        app.media.go_to(Some("Chapter 1"));
        assert_eq!(app.media.folder.as_deref(), Some("Chapter 1"));

        let notice = app
            .media_import_sources(&[picture.clone(), video.clone()])
            .expect("two chosen files are added");

        assert!(
            media_path.join("still.webp").is_file(),
            "a still becomes WebP in the campaign's own media folder"
        );
        assert!(
            media_path.join("intro.mp4").is_file(),
            "the video is copied unchanged"
        );
        assert!(
            !media_path.join("Chapter 1/still.webp").exists(),
            "Add media imports into the campaign, not the folder being browsed"
        );
        assert_eq!(
            app.media.folder.as_deref(),
            Some("Chapter 1"),
            "the open folder stays where the person left it"
        );
        assert_eq!(app.media.notice.as_deref(), Some(notice.as_str()));
        assert!(app.media.error.is_none());
        let _ = std::fs::remove_dir_all(&directory);
    }
}
