//! The map library: the directories it scans, the entries it finds, opening one.

use crate::*;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use pw_core::brush::Brush;
use pw_core::map::MapDocument;
use pw_core::projection::Camera;
use pw_core::Point;
use pw_render::gpu::AssetImage;
use pw_store::library::{
    session_path, Campaign, CampaignLibrary, ImportReport, LibraryConfig, MapEntry, TrashEntry,
};

/// A map the library found.
///
/// The directory is part of the entry because the panel groups its rows by
/// it: a DM with maps in a campaign folder and on a shared drive needs to
/// know which is which, and two maps may share a file name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryEntry {
    /// The map image's path.
    pub path: PathBuf,
    /// The directory the library scanned to find it.
    pub directory: PathBuf,
}

/// An open map card menu in the editor's Maps sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct LibraryMenu {
    /// The map whose card was pressed.
    pub path: PathBuf,
    /// Where the press happened, in the window's logical pixels.
    pub at: (f32, f32),
}

/// The delete confirmation in front of the Maps sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct LibraryDelete {
    /// The campaign that owns the map.
    pub campaign: Campaign,
    /// The map file, exactly as the library listed it.
    pub path: PathBuf,
    /// The map's display name.
    pub name: String,
}

/// The rename form in front of the Maps sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRename {
    /// The map file to rename.
    pub path: PathBuf,
    /// What the DM has typed.
    pub name: String,
    /// The last validation or filesystem error, shown in the form.
    pub error: Option<String>,
}

/// A map image and its document, fully decoded and its session applied.
///
/// The desktop shell decodes this on a background thread and installs it
/// with [`App::adopt_loaded`], so opening a large map does not stop the
/// window from drawing while tens of megabytes are parsed.
pub struct LoadedMap {
    pub document: MapDocument,
    pub image: AssetImage,
    pub session: PathBuf,
}

/// Decode a map and restore its session, without touching any `App`.
///
/// This is the expensive half of opening: the image decode, the fog grid
/// allocation, and the session file's JSON. It has no window and no
/// application state, so a shell can run it anywhere and install the
/// result afterwards.
pub fn load_map_for_open(path: &Path, grid: u32) -> Result<LoadedMap, String> {
    load_map_for_open_with_progress(path, grid, &mut |_| {})
}

/// Decode a map and restore its session, reporting each stage.
pub fn load_map_for_open_with_progress(
    path: &Path,
    grid: u32,
    progress: &mut dyn FnMut(crate::LoadStage),
) -> Result<LoadedMap, String> {
    let (mut document, image) =
        try_load_map_with_progress(path, grid, progress).map_err(|error| {
            pw_i18n::t_args(
                "library.error.path",
                &[
                    ("path", &path.display().to_string()),
                    ("error", &error.to_string()),
                ],
            )
        })?;
    let session = session_path(path);
    load_session_with_progress(&mut document, &session, progress);
    Ok(LoadedMap {
        document,
        image,
        session,
    })
}

/// Rename a map file and its session beside it.
///
/// The extension is kept unless the DM typed it, a destination that already
/// exists is refused, and a failed session rename puts the map back. Both the
/// start screen's map menu and the editor's Maps sheet use this one rule, so
/// the two surfaces cannot rename differently.
pub fn rename_map_file(path: &Path, name: &str) -> Result<PathBuf, String> {
    let name = name.trim();
    if name.is_empty() || name.contains('/') || name.contains('\\') {
        return Err(pw_i18n::t("home.error.map_name").to_string());
    }
    let Some(parent) = path.parent() else {
        return Err(pw_i18n::t("home.error.map_name").to_string());
    };
    let extension = path.extension().map(|extension| extension.to_os_string());
    let has_extension = extension.as_ref().is_some_and(|extension| {
        Path::new(name)
            .extension()
            .is_some_and(|typed| typed.eq_ignore_ascii_case(extension))
    });
    let mut file_name = std::ffi::OsString::from(name);
    if let (false, Some(extension)) = (has_extension, extension) {
        file_name.push(".");
        file_name.push(extension);
    }
    let destination = parent.join(&file_name);
    if destination.exists() {
        return Err(pw_i18n::t("home.error.map_exists").to_string());
    }
    std::fs::rename(path, &destination).map_err(|error| error.to_string())?;
    let old_session = session_path(path);
    if old_session.is_file() {
        let new_session = session_path(&destination);
        if let Err(error) = std::fs::rename(&old_session, &new_session) {
            let _ = std::fs::rename(&destination, path);
            return Err(error.to_string());
        }
    }
    Ok(destination)
}

impl App {
    /// Rescan the directories the library knows about.
    ///
    /// Directories are deduplicated by their canonical path, so naming the
    /// open map's own directory with `--maps` does not list it twice. A
    /// directory that does not exist is simply skipped: a campaign folder
    /// on an unplugged drive must not stop the library from showing the
    /// maps that are here.
    ///
    /// Images are listed by extension, not by decoding them: a directory
    /// of forty large maps should not be forty image decodes just to draw
    /// a list. A file that is not really an image is reported when it is
    /// opened, which is the moment it matters.
    pub fn refresh_library(&mut self) {
        let mut directories: Vec<PathBuf> = Vec::new();
        let add = |path: PathBuf, directories: &mut Vec<PathBuf>| {
            let key = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
            if !directories.iter().any(|existing| {
                std::fs::canonicalize(existing).unwrap_or_else(|_| existing.clone()) == key
            }) {
                directories.push(path);
            }
        };
        // The rule, in order: the open map's folder, its maps/ subfolder,
        // then every --maps directory in the order the DM named them.
        if let Some(directory) = self.map_directory.clone() {
            // `Path::parent` of a bare file name is the empty path, which
            // does not name the working directory to `read_dir`.
            let directory = if directory.as_os_str().is_empty() {
                PathBuf::from(".")
            } else {
                directory
            };
            add(directory.clone(), &mut directories);
            add(directory.join("maps"), &mut directories);
        }
        for directory in &self.map_directories {
            add(directory.clone(), &mut directories);
        }

        self.ensure_campaign_library();
        self.library_entries.clear();
        let mut scanned = Vec::new();
        for directory in &directories {
            // A directory that cannot be read is skipped rather than shown
            // empty: a `maps/` subfolder that does not exist is not a place
            // a DM put maps. One that exists and holds no images is shown,
            // because then the empty heading is the answer.
            let Ok(entries) = std::fs::read_dir(directory) else {
                continue;
            };
            let mut files: Vec<PathBuf> = entries
                .filter_map(|entry| entry.ok())
                .filter(|entry| entry.path().is_file())
                .filter(|entry| is_map_image(&entry.path()))
                .map(|entry| entry.path())
                .collect();
            files.sort();
            for path in files {
                self.library_entries.push(LibraryEntry {
                    path,
                    directory: directory.clone(),
                });
            }
            scanned.push(directory.clone());
        }
        self.library_directories = scanned;
        self.library_campaign = self.find_open_campaign();

        // Keep the selection on the map that is open when it is in the
        // list, and inside the list otherwise. The campaign, when there is
        // one, is the list the panel shows and the one the keyboard moves.
        if let Some(campaign) = self.library_campaign.as_ref() {
            if let Some(path) = self.map_path.as_ref() {
                if let Some(index) = campaign
                    .maps
                    .iter()
                    .position(|map| same_path(&map.path, path))
                {
                    self.library_selection = index;
                }
            }
            if self.library_selection >= campaign.maps.len() {
                self.library_selection = campaign.maps.len().saturating_sub(1);
            }
            return;
        }
        if let Some(path) = self.map_path.as_ref() {
            if let Some(index) = self
                .library_entries
                .iter()
                .position(|entry| same_path(&entry.path, path))
            {
                self.library_selection = index;
            }
        }
        if self.library_selection >= self.library_entries.len() {
            self.library_selection = self.library_entries.len().saturating_sub(1);
        }
    }

    /// The campaign library, loading the environment's configuration on
    /// first use so an ordinary editor run never reads it.
    pub(crate) fn ensure_campaign_library(&mut self) {
        if self.campaign_library.is_some() {
            return;
        }
        match CampaignLibrary::load() {
            Ok(library) => self.campaign_library = Some(library),
            Err(error) => {
                if self.library_error.is_none() {
                    self.library_error = Some(error.to_string());
                }
                self.campaign_library =
                    Some(CampaignLibrary::from_config(&LibraryConfig::default()));
            }
        }
    }

    /// The campaign that owns the open map, if any.
    pub(crate) fn find_open_campaign(&self) -> Option<Campaign> {
        let path = self.map_path.as_ref()?;
        let library = self.campaign_library.as_ref()?;
        library
            .scan()
            .campaigns
            .into_iter()
            .find(|campaign| campaign.maps.iter().any(|map| same_path(&map.path, path)))
    }

    /// The campaign the Map library panel is managing, if the open map is
    /// in one.
    pub fn library_campaign(&self) -> Option<&Campaign> {
        self.library_campaign.as_ref()
    }

    /// Whether the Maps sheet has folded a category away. `None` is its
    /// top-level "All maps" group, the same grouping the start screen's
    /// Maps tab shows.
    pub fn library_category_collapsed(&self, folder: Option<&str>) -> bool {
        match folder {
            Some(folder) => self.library_collapsed.iter().any(|name| name == folder),
            None => self.library_all_maps_collapsed,
        }
    }

    /// Fold or unfold one Maps sheet category.
    pub fn library_toggle_category(&mut self, folder: Option<&str>) {
        match folder {
            Some(folder) => {
                if let Some(index) = self
                    .library_collapsed
                    .iter()
                    .position(|name| name == folder)
                {
                    self.library_collapsed.remove(index);
                } else {
                    self.library_collapsed.push(folder.to_string());
                }
            }
            None => self.library_all_maps_collapsed = !self.library_all_maps_collapsed,
        }
    }

    /// Whether the Maps sheet's category edit mode is on.
    pub fn library_categories_editing(&self) -> bool {
        self.library_categories_editing
    }

    /// Turn the Maps sheet's category edit mode on or off.
    ///
    /// Turning it off closes the new-category field, exactly as the start
    /// screen's Edit categories / Done does.
    pub fn library_set_categories_editing(&mut self, editing: bool) {
        self.library_categories_editing = editing;
        if !editing {
            self.library_new_category_open = false;
        }
    }

    /// Whether the sheet's inline new-category field is open.
    pub fn library_new_category_open(&self) -> bool {
        self.library_new_category_open
    }

    /// Show or hide the sheet's inline new-category field.
    pub fn library_set_new_category_open(&mut self, open: bool) {
        self.library_new_category_open = open;
    }

    /// Create a category in the campaign that owns the open map.
    pub fn library_create_category(&mut self, name: &str) -> Result<String, String> {
        let campaign = self
            .library_campaign
            .clone()
            .ok_or_else(|| pw_i18n::t("library.error.no_campaign").to_string())?;
        let library = self
            .campaign_library
            .as_ref()
            .ok_or_else(|| pw_i18n::t("library.error.not_loaded").to_string())?
            .clone();
        let created = crate::home::categories::create_folder(&library, &campaign, name)
            .map_err(|error| error.to_string())?;
        self.library_collapsed.retain(|folder| folder != &created);
        self.library_set_categories_editing(true);
        self.library_set_new_category_open(false);
        self.refresh_library();
        let message = pw_i18n::t_args(
            "library.notice.folder_created",
            &[("folder", created.as_str())],
        );
        self.library_notice = Some(message.clone());
        self.library_notice_action = None;
        self.library_error = None;
        Ok(message)
    }

    /// Move a category to another place in the order.
    ///
    /// The order is the campaign's own `folders.json`, the same file the start
    /// screen's Edit categories writes, so the two surfaces cannot disagree.
    pub fn library_reorder_categories(&mut self, from: usize, to: usize) -> Result<(), String> {
        let campaign = self
            .library_campaign
            .clone()
            .ok_or_else(|| pw_i18n::t("library.error.no_campaign").to_string())?;
        crate::home::categories::reorder(&campaign, from, to).map_err(|error| error.to_string())?;
        self.refresh_library();
        self.library_error = None;
        Ok(())
    }

    /// Delete a category: its maps move to the top level, never to the trash.
    pub fn library_delete_category(&mut self, folder: &str) -> Result<usize, String> {
        let campaign = self
            .library_campaign
            .clone()
            .ok_or_else(|| pw_i18n::t("library.error.no_campaign").to_string())?;
        let library = self
            .campaign_library
            .as_ref()
            .ok_or_else(|| pw_i18n::t("library.error.not_loaded").to_string())?
            .clone();
        let moved = crate::home::categories::remove_folder(&library, &campaign, folder)
            .map_err(|error| error.to_string())?;
        self.library_collapsed.retain(|name| name != folder);
        self.refresh_library();
        let message = if moved == 0 {
            pw_i18n::t_args(
                "library.notice.category_deleted_empty",
                &[("category", folder)],
            )
        } else {
            pw_i18n::t_args(
                "library.notice.category_deleted",
                &[("category", folder), ("count", &moved.to_string())],
            )
        };
        self.library_notice = Some(message);
        self.library_notice_action = None;
        self.library_error = None;
        Ok(moved)
    }

    /// The maps opened in this session, newest first.
    pub fn library_recent(&self) -> &[std::path::PathBuf] {
        &self.library_recent
    }

    /// Remember a map as one of this session's maps.
    pub(crate) fn remember_library_map(&mut self, path: &Path) {
        self.library_recent
            .retain(|existing| !same_path(existing, path));
        self.library_recent.insert(0, path.to_path_buf());
        self.library_recent.truncate(24);
    }

    /// The map the keyboard and the panel's row are on.
    pub fn library_selected_path(&self) -> Option<std::path::PathBuf> {
        if let Some(campaign) = self.library_campaign.as_ref() {
            return campaign
                .maps
                .get(self.library_selection)
                .map(|map| map.path.clone());
        }
        self.library_entries
            .get(self.library_selection)
            .map(|entry| entry.path.clone())
    }

    /// The campaign's trash, newest first.
    pub fn library_trash(&self) -> Vec<TrashEntry> {
        let (Some(campaign), Some(library)) = (
            self.library_campaign.as_ref(),
            self.campaign_library.as_ref(),
        ) else {
            return Vec::new();
        };
        library.trash(campaign)
    }

    /// Copy a folder's images into the campaign that owns the open map.
    pub fn library_import_from(&mut self, source: &Path) -> Result<String, String> {
        let sources = crate::home::collect_sources(source)?;
        self.library_import_sources(&sources)
    }

    /// Copy images into the campaign that owns the open map.
    ///
    /// The files are copied, never moved, and a taken name gets the next
    /// free one: the library's import is the one writer.
    pub fn library_import_sources(&mut self, sources: &[PathBuf]) -> Result<String, String> {
        let campaign = self
            .library_campaign
            .clone()
            .ok_or_else(|| pw_i18n::t("library.error.no_campaign").to_string())?;
        let library = self
            .campaign_library
            .as_ref()
            .ok_or_else(|| pw_i18n::t("library.error.not_loaded").to_string())?
            .clone();
        let report = library.import(&campaign, sources);
        self.finish_library_import(&report)
    }

    fn finish_library_import(&mut self, report: &ImportReport) -> Result<String, String> {
        let message = crate::home::describe_import(report);
        let copied = report
            .copied()
            .filter_map(|outcome| outcome.destination().map(Path::to_path_buf))
            .next();
        self.refresh_library();
        if let Some(copied) = copied {
            if let Some(index) = self.library_campaign.as_ref().and_then(|campaign| {
                campaign
                    .maps
                    .iter()
                    .position(|map| same_path(&map.path, &copied))
            }) {
                self.library_selection = index;
            }
        }
        self.library_notice = Some(message.clone());
        self.library_notice_action = None;
        self.library_error = None;
        Ok(message)
    }

    /// Move a map into the campaign's trash.
    ///
    /// The map is recoverable with [`App::library_restore`]; the original
    /// file an import copied is not touched. The open map is refused: its
    /// document is on screen and its session would be written to a path that
    /// no longer has pixels.
    pub fn library_delete(&mut self, path: &Path) -> Result<String, String> {
        if self
            .map_path
            .as_ref()
            .is_some_and(|open| same_path(open, path))
        {
            return Err(pw_i18n::t("library.error.open_other").to_string());
        }
        let (campaign, map) = self.library_map(path)?;
        let library = self.campaign_library.clone().unwrap_or_else(|| {
            CampaignLibrary::new(
                Vec::new(),
                std::env::temp_dir().join("planeweaver-thumbnails"),
            )
        });
        let report = library
            .delete(&campaign, &map)
            .map_err(|error| error.to_string())?;
        let name = map_display_name(&map);
        self.refresh_library();
        let message = pw_i18n::t_args("library.notice.trashed", &[("name", &name)]);
        self.library_notice = Some(message.clone());
        self.library_notice_action = Some(NoticeAction::RestoreMap {
            campaign: campaign.clone(),
            entry: report.entry.id.clone(),
        });
        self.library_error = None;
        Ok(message)
    }

    /// Move a map of a named campaign into that campaign's trash.
    ///
    /// The editor's panel is bound to the campaign that owns the open map;
    /// the start screen has no open map, so it names the campaign explicitly.
    /// The mechanism is the same [`CampaignLibrary::delete`]: the map and its
    /// session go to `<campaign>/.planeweaver/trash/` and can be restored.
    pub fn library_delete_map_in(
        &mut self,
        campaign: &Campaign,
        path: &Path,
    ) -> Result<String, String> {
        if self
            .map_path
            .as_ref()
            .is_some_and(|open| same_path(open, path))
        {
            return Err(pw_i18n::t("library.error.open_other").to_string());
        }
        let map = campaign
            .maps
            .iter()
            .find(|map| same_path(&map.path, path))
            .cloned()
            .ok_or_else(|| pw_i18n::t("library.error.map_gone").to_string())?;
        let library = self
            .campaign_library
            .as_ref()
            .ok_or_else(|| pw_i18n::t("library.error.not_loaded").to_string())?
            .clone();
        let report = library
            .delete(campaign, &map)
            .map_err(|error| error.to_string())?;
        self.refresh_library();
        self.refresh_home();
        let message = pw_i18n::t_args(
            "library.notice.trashed",
            &[("name", &map_display_name(&map))],
        );
        self.library_notice = Some(message.clone());
        self.library_notice_action = Some(NoticeAction::RestoreMap {
            campaign: campaign.clone(),
            entry: report.entry.id.clone(),
        });
        self.library_error = None;
        Ok(message)
    }

    /// Put one map of a named campaign back from that campaign's trash.
    pub fn library_restore_in(&mut self, campaign: &Campaign, id: &str) -> Result<String, String> {
        let library = self
            .campaign_library
            .as_ref()
            .ok_or_else(|| pw_i18n::t("library.error.not_loaded").to_string())?
            .clone();
        let entry = library
            .trash(campaign)
            .into_iter()
            .find(|entry| entry.id == id)
            .ok_or_else(|| pw_i18n::t("library.error.trash_gone").to_string())?;
        let name = entry.name();
        let report = library
            .restore(campaign, &entry)
            .map_err(|error| error.to_string())?;
        self.refresh_library();
        self.refresh_home();
        let message = if report.renamed {
            pw_i18n::t_args("library.notice.restored_free", &[("name", &name)])
        } else {
            pw_i18n::t_args("library.notice.restored", &[("name", &name)])
        };
        self.library_notice = Some(message.clone());
        self.library_notice_action = None;
        self.library_error = None;
        Ok(message)
    }

    /// Restore one trash entry.
    pub fn library_restore(&mut self, id: &str) -> Result<String, String> {
        let entry = self
            .library_trash()
            .into_iter()
            .find(|entry| entry.id == id)
            .ok_or_else(|| pw_i18n::t("library.error.trash_gone").to_string())?;
        let campaign = self
            .library_campaign
            .clone()
            .ok_or_else(|| pw_i18n::t("library.error.no_campaign").to_string())?;
        let library = self
            .campaign_library
            .as_ref()
            .ok_or_else(|| pw_i18n::t("library.error.not_loaded").to_string())?
            .clone();
        let report = library
            .restore(&campaign, &entry)
            .map_err(|error| error.to_string())?;
        let name = report
            .restored
            .file_stem()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| pw_i18n::t("library.the_map").to_string());
        self.refresh_library();
        if let Some(index) = self.library_campaign.as_ref().and_then(|campaign| {
            campaign
                .maps
                .iter()
                .position(|map| same_path(&map.path, &report.restored))
        }) {
            self.library_selection = index;
        }
        let message = if report.renamed {
            pw_i18n::t_args("library.notice.restored_free", &[("name", &name)])
        } else {
            pw_i18n::t_args("library.notice.restored", &[("name", &name)])
        };
        self.library_notice = Some(message.clone());
        self.library_notice_action = None;
        self.library_error = None;
        Ok(message)
    }

    /// Move a map one place earlier or later.
    pub fn library_reorder(&mut self, path: &Path, delta: isize) -> Result<bool, String> {
        let (campaign, map) = self.library_map(path)?;
        let library = self
            .campaign_library
            .as_ref()
            .ok_or_else(|| pw_i18n::t("library.error.not_loaded").to_string())?
            .clone();
        let moved = library
            .move_in_order(&campaign, &map, delta)
            .map_err(|error| error.to_string())?;
        if moved {
            self.refresh_library();
            if let Some(index) = self.library_campaign.as_ref().and_then(|campaign| {
                campaign
                    .maps
                    .iter()
                    .position(|candidate| same_path(&candidate.path, path))
            }) {
                self.library_selection = index;
            }
            self.library_notice = Some(pw_i18n::t_args(
                "library.notice.moved",
                &[("name", &map_display_name(&map))],
            ));
            self.library_notice_action = None;
            self.library_error = None;
        }
        Ok(moved)
    }

    /// File a map in a subfolder, or back at the top of `maps/`.
    ///
    /// The open map's own path follows the move, so its next save writes
    /// beside the map's new home rather than recreating a session at the old
    /// one.
    pub fn library_move_to_folder(
        &mut self,
        path: &Path,
        folder: Option<&str>,
    ) -> Result<(), String> {
        let (campaign, map) = self.library_map(path)?;
        let previous_folder = map.folder.clone();
        let library = self
            .campaign_library
            .as_ref()
            .ok_or_else(|| pw_i18n::t("library.error.not_loaded").to_string())?
            .clone();
        let destination = library
            .move_to_folder(&campaign, &map, folder)
            .map_err(|error| error.to_string())?;
        if self
            .map_path
            .as_ref()
            .is_some_and(|open| same_path(open, path))
        {
            self.map_path = Some(destination.clone());
            self.session = Some(session_path(&destination));
            self.map_directory = destination.parent().map(Path::to_path_buf);
        }
        self.refresh_library();
        if let Some(index) = self.library_campaign.as_ref().and_then(|campaign| {
            campaign
                .maps
                .iter()
                .position(|candidate| same_path(&candidate.path, &destination))
        }) {
            self.library_selection = index;
        }
        let name = map_display_name(&map);
        self.library_notice = Some(match folder {
            Some(folder) => pw_i18n::t_args(
                "library.notice.filed",
                &[("name", &name), ("folder", folder)],
            ),
            None => pw_i18n::t_args("library.notice.top", &[("name", &name)]),
        });
        self.library_notice_action = Some(NoticeAction::MoveMap {
            path: destination,
            folder: previous_folder,
        });
        self.library_error = None;
        Ok(())
    }

    /// Create a subfolder of the open map's campaign.
    pub fn library_create_folder(&mut self, name: &str) -> Result<String, String> {
        let campaign = self
            .library_campaign
            .clone()
            .ok_or_else(|| pw_i18n::t("library.error.no_campaign").to_string())?;
        let library = self
            .campaign_library
            .as_ref()
            .ok_or_else(|| pw_i18n::t("library.error.not_loaded").to_string())?
            .clone();
        library
            .create_folder(&campaign, name)
            .map_err(|error| error.to_string())?;
        self.refresh_library();
        let message = pw_i18n::t_args("library.notice.folder_created", &[("folder", name.trim())]);
        self.library_notice = Some(message.clone());
        self.library_notice_action = None;
        self.library_error = None;
        Ok(message)
    }

    /// Open the map card's menu under the pointer.
    pub fn library_open_menu_at(&mut self, path: &Path, at: (f32, f32)) -> bool {
        if !self
            .library_campaign
            .as_ref()
            .is_some_and(|campaign| campaign.maps.iter().any(|map| same_path(&map.path, path)))
        {
            return false;
        }
        self.library_menu = Some(LibraryMenu {
            path: path.to_path_buf(),
            at,
        });
        true
    }

    /// Dismiss the map card menu.
    pub fn library_close_menu(&mut self) {
        self.library_menu = None;
    }

    /// Ask to delete a map, putting the confirmation in front.
    ///
    /// The sheet never deletes on the press: the map and its session are
    /// files on disk, so the confirmation names the map first. The open map
    /// is refused here as well as in the menu, because the document on screen
    /// would point at a file that no longer exists.
    pub fn library_request_delete(&mut self, path: &Path) -> Result<(), String> {
        if self
            .map_path
            .as_ref()
            .is_some_and(|open| same_path(open, path))
        {
            return Err(pw_i18n::t("library.delete.open_reason").to_string());
        }
        let (campaign, map) = self.library_map(path)?;
        self.library_delete = Some(LibraryDelete {
            campaign,
            path: map.path.clone(),
            name: map_display_name(&map),
        });
        self.library_menu = None;
        Ok(())
    }

    /// Dismiss the delete confirmation without touching the file.
    pub fn library_cancel_delete(&mut self) {
        self.library_delete = None;
    }

    /// Run the delete confirmation in front.
    pub fn library_confirm_delete(&mut self) -> Result<String, String> {
        let Some(delete) = self.library_delete.clone() else {
            return Err(pw_i18n::t("home.error.nothing_to_delete").to_string());
        };
        let result = self.library_delete_map_in(&delete.campaign, &delete.path);
        if result.is_ok() {
            self.library_delete = None;
        }
        result
    }

    /// Open the rename form on a map card.
    pub fn library_request_rename(&mut self, path: &Path) -> Result<(), String> {
        let (_, map) = self.library_map(path)?;
        let name = map
            .path
            .file_stem()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.library_rename = Some(LibraryRename {
            path: map.path.clone(),
            name,
            error: None,
        });
        self.library_menu = None;
        Ok(())
    }

    /// Record what the rename field holds.
    pub fn library_set_rename_name(&mut self, name: &str) {
        if let Some(rename) = self.library_rename.as_mut() {
            rename.name = name.to_string();
        }
    }

    /// Dismiss the rename form.
    pub fn library_cancel_rename(&mut self) {
        self.library_rename = None;
    }

    /// Apply the rename in front: the map file and its session.
    pub fn library_submit_rename(&mut self) -> Result<String, String> {
        let Some(rename) = self.library_rename.clone() else {
            return Err(pw_i18n::t("home.error.map_gone").to_string());
        };
        if self
            .map_path
            .as_ref()
            .is_some_and(|open| same_path(open, &rename.path))
        {
            let error = pw_i18n::t("library.error.open_other").to_string();
            if let Some(form) = self.library_rename.as_mut() {
                form.error = Some(error.clone());
            }
            return Err(error);
        }
        let name = rename.name.trim().to_string();
        let destination = match rename_map_file(&rename.path, &name) {
            Ok(destination) => destination,
            Err(error) => {
                if let Some(form) = self.library_rename.as_mut() {
                    form.error = Some(error.clone());
                }
                return Err(error);
            }
        };
        self.refresh_library();
        if let Some(index) = self.library_campaign.as_ref().and_then(|campaign| {
            campaign
                .maps
                .iter()
                .position(|map| same_path(&map.path, &destination))
        }) {
            self.library_selection = index;
        }
        let message = pw_i18n::t_args("home.notice.map_renamed", &[("name", &name)]);
        self.library_notice = Some(message.clone());
        self.library_notice_action = None;
        self.library_error = None;
        self.library_rename = None;
        Ok(message)
    }

    /// The campaign and map a path names, when both are in the open
    /// campaign.
    fn library_map(&self, path: &Path) -> Result<(Campaign, MapEntry), String> {
        let campaign = self
            .library_campaign
            .clone()
            .ok_or_else(|| pw_i18n::t("library.error.no_campaign").to_string())?;
        let map = campaign
            .maps
            .iter()
            .find(|map| same_path(&map.path, path))
            .cloned()
            .ok_or_else(|| pw_i18n::t("library.error.map_gone").to_string())?;
        Ok((campaign, map))
    }

    /// Move the selection by `delta` rows, wrapping at both ends.
    ///
    /// Wrapping rather than clamping is deliberate: a DM holding the down
    /// arrow to reach the last map should get back to the first one, and
    /// a list of three maps should not make the up arrow look broken.
    pub fn library_move(&mut self, delta: isize) {
        let count = match self.library_campaign.as_ref() {
            Some(campaign) => campaign.maps.len(),
            None => self.library_entries.len(),
        };
        if count == 0 {
            self.library_selection = 0;
            return;
        }
        let current = self.library_selection.min(count - 1) as isize;
        self.library_selection = (current + delta).rem_euclid(count as isize) as usize;
    }

    /// Open the selected map.
    ///
    /// Returns the same error the panel shows, so a caller that wants to
    /// react to a failure can, while a DM sees it in the panel and keeps
    /// the map they had.
    pub fn open_selected_map(&mut self) -> Result<(), String> {
        let Some(path) = self.library_selected_path() else {
            let message = pw_i18n::t("home.error.no_maps").to_string();
            self.library_error = Some(message.clone());
            eprintln!("planeweaver: {message}");
            return Err(message);
        };
        self.open_map(&path)
    }

    /// Open a map by path, leaving the current one untouched on failure.
    ///
    /// The whole load happens before anything is replaced: the image is
    /// decoded, the document is built and its session is read. Only then
    /// does the application adopt them. A file that is not an image
    /// therefore costs an error message and nothing else - the old map,
    /// its fog and its tokens are still there, and the player window is
    /// still showing what it was showing.
    pub fn open_map(&mut self, path: &Path) -> Result<(), String> {
        let loaded = match load_map_for_open(path, self.document.grid.square_size) {
            Ok(loaded) => loaded,
            Err(error) => {
                eprintln!("planeweaver: could not open {error}");
                self.library_error = Some(error.clone());
                return Err(error);
            }
        };
        self.adopt_loaded(path, loaded, false);
        Ok(())
    }

    /// Adopt a map that has already been decoded and loaded, and make it
    /// the editor's document.
    ///
    /// This is the seam the desktop shell uses to keep a several-hundred-
    /// millisecond decode and a multi-megabyte session parse off the UI
    /// thread: `load_map_for_open` does that work anywhere, and this swaps
    /// the finished document in one step, so the window never draws half a
    /// map.
    pub fn adopt_loaded(&mut self, path: &Path, loaded: LoadedMap, from_home: bool) {
        // The old map's fog is written before its document goes away. It
        // is the same save the quit path does; opening another map is just
        // a less final way of leaving this one. It is a no-op when the
        // application has no session (a start screen over a sample map).
        self.save_session();
        self.save_due = None;
        self.save_error = false;

        let LoadedMap {
            document,
            image,
            session,
        } = loaded;
        self.adopt(path, document, image, session);
        if from_home {
            self.screen = crate::Screen::Editor;
            if let Some(home) = self.home.as_mut() {
                home.error = None;
            }
        }
        // The media panel and the Media tab read the campaign that owns this
        // map; a map opened outside a campaign leaves them empty instead of
        // showing the previous campaign's pictures. The viewer belongs to the
        // surface being left, so it stops with it.
        self.media_close_viewer();
        self.media_delete = None;
        self.sync_media();
    }

    /// Make a freshly loaded map the current one, everywhere.
    ///
    /// The camera is reset the way a new window resets it, the tokens are
    /// re-read from beside the new map, and the players' published copy is
    /// rebuilt whole: a new map is a new fog grid, so the renderer has to
    /// upload a new texture rather than patch the old one.
    fn adopt(&mut self, path: &Path, document: MapDocument, image: AssetImage, session: PathBuf) {
        let (map_width, map_height) = document.size();
        let (columns, _) = document.fog_resolution();

        self.document = document;
        // Undo belongs to the open map: the old document's inverses mean
        // nothing here, and a step that crossed a load would be a lie.
        self.clear_history();
        // The new document's revision is ahead of this run's counter; the
        // next edit has to sort after it, or a merge would prefer the state
        // the edit replaced.
        self.stamp = self.document.revision.hlc.wall_time.max(1);
        self.map = Arc::new(image);
        self.session = Some(session);
        self.map_path = Some(path.to_path_buf());
        self.map_directory = path.parent().map(|parent| parent.to_path_buf());
        self.remember_library_map(path);

        let (view_width, view_height) = self.view_size();
        self.camera = Camera {
            center: Point::new(map_width / 2.0, map_height / 2.0),
            zoom: self.fit_zoom(view_width as f32, view_height as f32),
        };
        // The brush is a fraction of the fog's lattice, so it is recomputed
        // for the new map exactly as it is at startup, through the same clamp
        // every other way of setting it uses.
        let radius = crate::tools::clamp_brush_radius((columns as f32 / 64.0).max(4.0));
        self.brush = Brush::new(self.brush.shape, radius);

        // Token art belongs to the map: a new map brings its own tokens/
        // directory, and the old map's choice would point at a file that
        // is not there.
        self.token_asset = None;
        self.token_image_index = 0;
        self.token_images.clear();
        self.scan_token_images();
        self.default_token_size = (self.document.grid.square_size as f32 * 0.8).max(8.0);
        self.token_selection.clear();
        self.token_label_draft.clear();
        self.sync_settings_drafts();

        // The players' copy is a separate published grid keyed to the old
        // map's shape. Replace it whole with the new map's published
        // snapshot; the dirty region `from_published` marks is what makes
        // the projector rebuild its texture. A session with no snapshot
        // publishes the working map once, as it did before.
        self.prepare_player_document();

        self.painting = None;
        self.cursor = None;
        self.library_open = false;
        self.library_error = None;
        self.tokens_open = false;
        self.settings_open = false;
        self.notes_open = false;
        self.refresh_library();

        eprintln!(
            "planeweaver: opened {} ({}x{} px)",
            path.display(),
            map_width,
            map_height
        );
    }
}

/// The name a map's row shows.
fn map_display_name(map: &MapEntry) -> String {
    map.name.clone()
}

/// Whether two paths name the same file.
///
/// The library sees paths from three places - the command line, `read_dir`
/// and the map's own directory - so `map.png`, `./map.png` and an absolute
/// path to the same file must compare equal. Canonicalisation resolves
/// that when the file exists; before it does, the paths are compared as
/// written.
pub fn same_path(left: &Path, right: &Path) -> bool {
    let left = std::fs::canonicalize(left).unwrap_or_else(|_| left.to_path_buf());
    let right = std::fs::canonicalize(right).unwrap_or_else(|_| right.to_path_buf());
    left == right
}

/// Whether a path names an image the application can open.
///
/// This is the same list the token picker uses. Decoding every candidate
/// just to list a directory would make a large collection slow to open,
/// and a file that lies about its extension is reported when it is
/// actually opened.
fn is_map_image(path: &Path) -> bool {
    path.extension()
        .map(|extension| {
            matches!(
                extension.to_string_lossy().to_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "tif" | "tiff"
            )
        })
        .unwrap_or(false)
}

#[cfg(test)]
mod management_tests {
    use super::*;
    use crate::Args;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct Temp(PathBuf);

    impl Temp {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "planeweaver-panel-{}-{name}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|duration| duration.as_nanos())
                    .unwrap_or(0)
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn write_image(path: &Path) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        image::RgbaImage::from_raw(2, 2, vec![110; 16])
            .unwrap()
            .save(path)
            .unwrap();
    }

    fn args(image: PathBuf) -> Args {
        Args {
            image: Some(image),
            grid: 70,
            maps: Vec::new(),
            player_view: false,
            player_window: false,
            token_image: None,
            list_displays: false,
            capture: None,
            dump: None,
            list_extensions: None,
        }
    }

    fn app(image: &Path, root: &Path, thumbs: &Path) -> App {
        App::new_with_library(
            args(image.to_path_buf()),
            CampaignLibrary::new(vec![root.to_path_buf()], thumbs.to_path_buf()),
        )
    }

    fn names(app: &App) -> Vec<String> {
        app.library_campaign
            .as_ref()
            .map(|campaign| campaign.maps.iter().map(|map| map.name.clone()).collect())
            .unwrap_or_default()
    }

    #[test]
    fn the_maps_sheet_folds_its_groups_without_moving_the_selection() {
        let temp = Temp::new("fold");
        let root = temp.path().join("campaigns");
        let map = root.join("Tomb/maps/crypt.png");
        write_image(&map);
        write_image(&root.join("Tomb/maps/Ruins/altar.png"));
        let mut app = app(&map, &root, &temp.path().join("thumbs"));
        let selection = app.library_selection;

        assert!(!app.library_category_collapsed(None));
        app.library_toggle_category(None);
        assert!(app.library_category_collapsed(None));
        app.library_toggle_category(None);
        assert!(
            !app.library_category_collapsed(None),
            "a second press unfolds"
        );

        app.library_toggle_category(Some("Ruins"));
        assert!(app.library_category_collapsed(Some("Ruins")));
        assert!(
            !app.library_category_collapsed(Some("Crypts")),
            "one category folds alone"
        );
        app.library_toggle_category(Some("Ruins"));
        assert!(!app.library_category_collapsed(Some("Ruins")));
        assert_eq!(
            app.library_selection, selection,
            "folding a group moves no selection"
        );
    }

    #[test]
    fn an_add_copies_into_the_campaign_and_never_moves_the_source() {
        let temp = Temp::new("add");
        let root = temp.path().join("campaigns");
        let map = root.join("Tomb/maps/crypt.png");
        write_image(&map);
        let source = temp.path().join("shared");
        write_image(&source.join("lake.png"));
        let mut app = app(&map, &root, &temp.path().join("thumbs"));
        assert!(
            app.library_campaign.is_some(),
            "the open map has a campaign"
        );

        let message = app
            .library_import_sources(&[source.join("lake.png")])
            .expect("the image is imported");

        assert!(message.contains("Copied 1 of 1"), "{message}");
        assert!(root.join("Tomb/maps/lake.png").is_file());
        assert!(
            source.join("lake.png").is_file(),
            "the source is copied, never moved"
        );
        assert_eq!(names(&app), vec!["crypt", "lake"]);
    }

    #[test]
    fn a_delete_is_refused_on_the_open_map_and_recoverable_on_another() {
        let temp = Temp::new("delete");
        let root = temp.path().join("campaigns");
        let crypt = root.join("Tomb/maps/crypt.png");
        let cave = root.join("Tomb/maps/cave.png");
        write_image(&crypt);
        write_image(&cave);
        let mut app = app(&crypt, &root, &temp.path().join("thumbs"));

        let refused = app.library_delete(&crypt).unwrap_err();
        assert!(refused.contains("another map"), "{refused}");
        assert!(crypt.is_file());

        app.library_delete(&cave).expect("a map that is not open");
        assert!(!cave.exists(), "it left the maps folder");
        assert_eq!(app.library_recent()[0], crypt, "the open map is unchanged");
        let trash = app.library_trash();
        assert_eq!(trash.len(), 1, "the delete is recoverable");
        assert_eq!(trash[0].name(), "cave");
        assert!(trash[0].path.starts_with(root.join("Tomb")));

        app.library_restore(&trash[0].id)
            .expect("the trashed map comes back");
        assert!(cave.is_file());
        assert!(app.library_trash().is_empty());
        assert_eq!(names(&app), vec!["crypt", "cave"]);
    }

    #[test]
    fn reorder_and_folders_change_the_rescan_the_home_page_also_reads() {
        let temp = Temp::new("order-folders");
        let root = temp.path().join("campaigns");
        let first = root.join("Tomb/maps/a.png");
        let second = root.join("Tomb/maps/b.png");
        let third = root.join("Tomb/maps/c.png");
        for path in [&first, &second, &third] {
            write_image(path);
        }
        let mut app = app(&first, &root, &temp.path().join("thumbs"));
        assert_eq!(names(&app), vec!["a", "b", "c"]);

        app.library_reorder(&third, -1).expect("move c up");
        assert_eq!(names(&app), vec!["a", "c", "b"]);

        app.library_create_folder("Ruins").expect("create a folder");
        app.library_move_to_folder(&second, Some("Ruins"))
            .expect("file b under Ruins");

        let campaign = app.library_campaign.as_ref().unwrap();
        assert_eq!(campaign.folders, vec!["Ruins"]);
        let b = campaign.maps.iter().find(|map| map.name == "b").unwrap();
        assert_eq!(b.folder.as_deref(), Some("Ruins"));

        // The start screen reads the same model, so its cards are the same
        // maps in the same order with the same folder.
        let home = crate::HomeState::new(app.campaign_library.clone().unwrap());
        let home_campaign = home.campaigns().iter().find(|c| c.name == "Tomb").unwrap();
        assert_eq!(
            home_campaign
                .maps
                .iter()
                .map(|map| map.name.clone())
                .collect::<Vec<_>>(),
            names(&app)
        );
        assert_eq!(home_campaign.folders, vec!["Ruins"]);
    }

    #[test]
    fn no_campaign_keeps_the_maps_used_in_the_session() {
        let temp = Temp::new("no-campaign");
        let root = temp.path().join("campaigns");
        std::fs::create_dir_all(&root).unwrap();
        let shared = temp.path().join("shared");
        let first = shared.join("one.png");
        let second = shared.join("two.png");
        write_image(&first);
        write_image(&second);
        let mut app = app(&first, &root, &temp.path().join("thumbs"));
        assert!(
            app.library_campaign.is_none(),
            "a map outside every campaign has none"
        );
        assert_eq!(app.library_recent(), std::slice::from_ref(&first));

        app.open_map(&second).expect("another map opens");
        assert!(app.library_campaign.is_none());
        assert_eq!(
            app.library_recent(),
            &[second.clone(), first],
            "newest first, both kept"
        );

        // Deleting and reordering have no campaign to act on.
        assert!(app.library_delete(&second).is_err());
        assert!(app.library_reorder(&second, -1).is_err());
    }

    #[test]
    fn moving_the_open_map_moves_its_session_with_it() {
        let temp = Temp::new("move-open");
        let root = temp.path().join("campaigns");
        let map = root.join("Tomb/maps/Ruins/altar.png");
        write_image(&map);
        let mut app = app(&map, &root, &temp.path().join("thumbs"));
        assert_eq!(app.map_path.as_deref(), Some(map.as_path()));

        app.library_move_to_folder(&map, None)
            .expect("the open map goes to the top level");

        let moved = root.join("Tomb/maps/altar.png");
        assert_eq!(
            app.map_path.as_deref(),
            Some(moved.as_path()),
            "the application follows the image"
        );
        assert_eq!(
            app.session,
            Some(crate::session_path(&moved)),
            "and its fog follows too"
        );
        app.save_session();
        assert!(crate::session_path(&moved).is_file());
        assert!(
            !crate::session_path(&map).exists(),
            "nothing recreates the old session beside the empty folder"
        );
    }

    #[test]
    fn a_home_delete_and_restore_name_the_campaign_and_need_no_open_map() {
        let temp = Temp::new("home-delete-restore");
        let root = temp.path().join("campaigns");
        let map = root.join("Tomb/maps/crypt.png");
        write_image(&map);
        std::fs::write(crate::session_path(&map), b"{\"fog\":\"kept\"}").unwrap();
        let mut app = crate::App::new_with_library(
            crate::Args::parse(std::iter::empty()).unwrap().unwrap(),
            CampaignLibrary::new(vec![root.clone()], temp.path().join("thumbs")),
        );
        assert_eq!(app.screen, crate::Screen::Home);
        assert!(app.map_path.is_none(), "the start screen has no open map");
        assert!(app.home_open_campaign(0));
        let campaign = app
            .home()
            .unwrap()
            .campaigns()
            .iter()
            .find(|campaign| campaign.name == "Tomb")
            .cloned()
            .unwrap();

        app.library_delete_map_in(&campaign, &map)
            .expect("the map goes to the campaign's trash");
        assert!(!map.exists());
        assert!(!crate::session_path(&map).exists());
        let trash = app.home_trash();
        assert_eq!(trash.len(), 1);
        assert_eq!(trash[0].name(), "crypt");

        let campaign = app
            .home()
            .unwrap()
            .campaigns()
            .iter()
            .find(|campaign| campaign.name == "Tomb")
            .cloned()
            .unwrap();
        app.library_restore_in(&campaign, &trash[0].id)
            .expect("the map comes back");
        assert!(map.is_file());
        assert_eq!(
            std::fs::read(crate::session_path(&map)).unwrap(),
            b"{\"fog\":\"kept\"}",
            "the saved session came back with it"
        );
        assert!(app.home_trash().is_empty());
    }
}
