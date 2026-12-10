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
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Presentation {
    /// The item's path under `media/`.
    pub relative: String,
    /// The item's name, for the panel's sentence.
    pub name: String,
    pub path: PathBuf,
    pub kind: MediaKind,
}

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
    /// The last success, for the panel's status row.
    pub notice: Option<String>,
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
                }
            }
            Some(campaign) => {
                if self.media.campaign.as_deref() != Some(campaign.path.as_path()) {
                    self.media = MediaState::for_campaign(&campaign, self.media.view_path.clone());
                    self.stop_presentation();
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
        self.settings_open = false;
        self.notes_open = false;
        self.media.error = None;
        self.media.notice = None;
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
    /// The tab has no players' window to show an item in; a picture starts
    /// presenting from the editor's Media panel, where the projector is.
    pub fn home_media_activate(&mut self) {
        if let Some(MediaRow::Folder { name, .. }) = self.media.selected_row().cloned() {
            self.media_enter_folder(&name);
        }
    }

    /// Enter the selected folder, or show the selected item to the players.
    pub fn media_activate(&mut self) -> Result<(), String> {
        match self.media.selected_row().cloned() {
            Some(MediaRow::Folder { name, .. }) => {
                self.media.enter_folder(&name);
                Ok(())
            }
            Some(MediaRow::Item { relative, .. }) => self.media_present(&relative),
            None => Err(pw_i18n::t("media.error.select").to_string()),
        }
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
        self.presentation = Some(Presentation {
            relative: entry.relative_path(),
            name: entry.name.clone(),
            path: entry.path.clone(),
            kind: entry.kind,
        });
        if !same {
            self.presentation_revision = self.presentation_revision.wrapping_add(1);
        }
        self.media.notice = None;
        self.media.error = None;
        Ok(())
    }

    /// Stop presenting and put the map back in the players' window.
    pub fn stop_presentation(&mut self) {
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
        let Some(entry) = self.media.entry(relative).cloned() else {
            return Err(pw_i18n::t("media.error.missing").to_string());
        };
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
        let Some(moving) = self.media.moving.clone() else {
            return Ok(());
        };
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
