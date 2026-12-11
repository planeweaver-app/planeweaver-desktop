//! The map's Notes panel: the open map's notes and the campaign's notes tree.
//!
//! The panel has two regions. The top lists the notes attached to the map the
//! DM is looking at, each one opening the note; the bottom is the campaign's
//! whole notes tree, the same file manager the Notes tab draws. The tree's
//! rows come from the same function as the tab's
//! ([`crate::home::note::note_rows_for`]), so the two surfaces cannot drift.
//!
//! # The map's first note
//!
//! A map with no notes yet gets a folder under `notes/` named after it, and
//! the first note goes there with the map in its frontmatter. The name is the
//! store's rule (`pw_store::notes::map_note_folder_name`), which sanitises it
//! and never reuses a folder already on disk. Later notes for the same map go
//! beside the first one; no second folder is made.
//!
//! # A renamed map
//!
//! The association is the campaign-relative map path written when the note
//! was made. Renaming or moving the map later does not move the notes and
//! does not rewrite their frontmatter: the notes stay in the tree, where the
//! DM can find them, and the new path starts with no notes attached. This is
//! deliberate: a silent move would leave links and the folder's name lying
//! about where the note lives.
//!
//! # Closing the panel
//!
//! It hides the sheet and nothing else. A note opened from it is its own
//! session in its own window, with its own autosave; the panel owns no draft
//! to lose.

use crate::*;
use pw_store::library::Campaign;
use pw_store::notes::{LoadedNote, NoteEntry, NoteIndex, NoteStore};
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// The Notes panel's state.
#[derive(Debug, Clone, Default)]
pub struct NotesPanelState {
    /// The campaign the open map belongs to, when one does.
    pub campaign: Option<PathBuf>,
    /// The open map's campaign-relative path, with `/` separators.
    pub map: Option<String>,
    /// The campaign's whole notes index.
    pub index: NoteIndex,
    /// The file manager's flat rows.
    pub rows: Vec<NoteRow>,
    /// The row the keyboard and the tree's highlight are on.
    pub selection: usize,
    /// Folded folder paths.
    pub collapsed: Vec<String>,
    /// The internal path picker, when it is open.
    pub moving: Option<NoteMove>,
    /// The new-folder field's draft.
    pub new_folder: Option<String>,
    /// Why the last folder or move action failed.
    pub folder_error: Option<String>,
    /// The last success, for the panel's status row.
    pub notice: Option<String>,
    /// The last failure, for the panel's status row.
    pub error: Option<String>,
    /// The ids of the notes attached to the open map.
    pub map_notes: Vec<Uuid>,
    /// A note the keyboard asked to open; the shell opens its window.
    pub pending_open: Option<usize>,
    /// How the tree is laid out. The panel always uses the list, the file
    /// manager's shape; the tab keeps its own list/grid preference, which is
    /// not imposed on the sheet.
    pub view: NoteView,
}

impl NotesPanelState {
    /// Forget everything: another campaign, or no campaign at all.
    pub fn clear(&mut self, view: NoteView) {
        *self = Self {
            view,
            ..Self::default()
        };
    }

    /// The note attached to the map, by its place in the top list.
    pub fn map_note(&self, index: usize) -> Option<&NoteEntry> {
        let id = *self.map_notes.get(index)?;
        self.index.note(id)
    }

    /// How many notes the map has.
    pub fn map_note_count(&self) -> usize {
        self.map_notes.len()
    }

    /// Whether a note is attached to the map.
    pub fn has_map_notes(&self) -> bool {
        !self.map_notes.is_empty()
    }

    /// The folder the highlighted tree row lives in.
    pub fn selected_folder(&self) -> String {
        match self.rows.get(self.selection) {
            Some(NoteRow::Folder { path, .. }) => path.clone(),
            Some(NoteRow::Note { index, .. }) => self
                .index
                .notes
                .get(*index)
                .map(crate::home::note::note_folder_of)
                .unwrap_or_default(),
            None => String::new(),
        }
    }

    /// The note the highlighted row names.
    pub fn selected_note(&self) -> Option<usize> {
        match self.rows.get(self.selection) {
            Some(NoteRow::Note { index, .. }) => Some(*index),
            _ => None,
        }
    }

    /// The folder of the first note attached to the map, if it has one.
    ///
    /// This is where a later New note goes: beside the notes the map already
    /// has, whether or not that is the folder named after the map.
    fn map_folder(&self) -> Option<String> {
        let id = *self.map_notes.first()?;
        let entry = self.index.note(id)?;
        let folder = crate::home::note::note_folder_of(entry);
        (!folder.is_empty()).then_some(folder)
    }
}

impl App {
    /// The campaign the Notes panel is about: the open campaign, or the one
    /// that owns the open map.
    pub(crate) fn notes_panel_campaign(&mut self) -> Option<Campaign> {
        if self.screen == Screen::Home {
            self.home
                .as_ref()
                .and_then(HomeState::opened_campaign)
                .cloned()
        } else {
            self.ensure_campaign_library();
            self.find_open_campaign()
        }
    }

    /// The campaign and store the panel reads, when the panel has one.
    pub(crate) fn notes_panel_store(&mut self) -> Option<(Campaign, NoteStore)> {
        let campaign = self.notes_panel_campaign()?;
        let store = NoteStore::from_campaign(&campaign);
        Some((campaign, store))
    }

    /// Open the Notes panel, scanning the campaign's notes again.
    pub fn open_notes_panel(&mut self) {
        self.notes_open = true;
        self.library_open = false;
        self.tokens_open = false;
        self.settings_open = false;
        self.media_open = false;
        self.stop_presentation();
        self.media_close_viewer();
        self.media_delete = None;
        self.notes_panel.notice = None;
        self.notes_panel.error = None;
        self.notes_panel.folder_error = None;
        self.notes_panel.moving = None;
        self.notes_panel.new_folder = None;
        self.sync_notes_panel();
    }

    /// Close the Notes panel. An open note keeps its own window and draft.
    pub fn close_notes_panel(&mut self) {
        self.notes_open = false;
        self.notes_panel.error = None;
        self.notes_panel.folder_error = None;
        self.notes_panel.moving = None;
        self.notes_panel.new_folder = None;
    }

    /// Whether the Notes panel is open.
    pub fn notes_open(&self) -> bool {
        self.notes_open
    }

    /// Re-read the campaign's notes and follow the open map.
    ///
    /// Called when the panel opens, after a structural change, and when a map
    /// is adopted, so the top region always names the map on screen.
    pub fn sync_notes_panel(&mut self) {
        if !self.notes_open {
            return;
        }
        let Some((campaign, store)) = self.notes_panel_store() else {
            self.notes_panel.clear(self.notes_panel.view);
            return;
        };
        let map = map_relative_to(&campaign, self.map_path.as_deref());
        let changed = self.notes_panel.campaign.as_deref() != Some(campaign.path.as_path())
            || self.notes_panel.map != map;
        let view = self.notes_panel.view;
        if changed {
            self.notes_panel.clear(view);
            self.notes_panel.campaign = Some(campaign.path.clone());
            self.notes_panel.map = map;
        }
        self.refresh_notes_panel(&store);
    }

    /// The campaign and the loaded note a top row opens.
    pub fn notes_panel_open_map_note(
        &mut self,
        index: usize,
    ) -> Result<(Campaign, LoadedNote), String> {
        let entry = self
            .notes_panel
            .map_note(index)
            .cloned()
            .ok_or_else(|| pw_i18n::t("notes.panel.error.missing").to_string())?;
        self.notes_panel_load(&entry)
    }

    /// The campaign and the loaded note a tree row opens.
    pub fn notes_panel_open_row(&mut self, index: usize) -> Result<(Campaign, LoadedNote), String> {
        let entry = self
            .notes_panel
            .index
            .notes
            .get(index)
            .cloned()
            .ok_or_else(|| pw_i18n::t("notes.panel.error.missing").to_string())?;
        self.notes_panel_select_note(index);
        self.notes_panel_load(&entry)
    }

    fn notes_panel_load(&mut self, entry: &NoteEntry) -> Result<(Campaign, LoadedNote), String> {
        let (campaign, store) = self
            .notes_panel_store()
            .ok_or_else(|| pw_i18n::t("notes.panel.error.no_campaign").to_string())?;
        let loaded = store
            .load(&entry.relative_path)
            .map_err(|error| error.to_string())?;
        Ok((campaign, loaded))
    }

    /// Create a note for the open map and return it, so the shell can open it
    /// in the note's own window.
    ///
    /// The map's first note creates a folder named after the map and lives
    /// there; later notes join the first one's folder. If the map has no
    /// campaign-relative path, there is no association to record and this
    /// refuses rather than making a note the panel could not list.
    pub fn new_map_note(&mut self) -> Result<(Campaign, LoadedNote), String> {
        let (campaign, store) = self
            .notes_panel_store()
            .ok_or_else(|| pw_i18n::t("notes.panel.error.no_campaign").to_string())?;
        let map = map_relative_to(&campaign, self.map_path.as_deref())
            .ok_or_else(|| pw_i18n::t("notes.panel.error.no_map").to_string())?;
        let folder = if self.notes_panel.map_notes.is_empty() {
            Some(
                store
                    .create_map_folder(&map)
                    .map_err(|error| error.to_string())?,
            )
        } else {
            // A later note joins the map's first one. A first note at the top
            // level means the map has no folder, and none is made now.
            self.notes_panel.map_folder()
        };
        let title = pw_i18n::t("notes.panel.new_note_name");
        let created = store
            .create_in_with_maps(folder.as_deref(), title, "", &[map])
            .map_err(|error| error.to_string())?;
        self.refresh_notes_panel(&store);
        if let Some(index) = self
            .notes_panel
            .index
            .notes
            .iter()
            .position(|entry| entry.note.id == created.note.id)
        {
            self.notes_panel_select_note(index);
        }
        self.notes_panel.notice = Some(pw_i18n::t("notes.panel.notice.created").to_string());
        self.notes_panel.error = None;
        Ok((campaign, created))
    }

    /// Put the tree's highlight on a row.
    pub fn notes_panel_select_row(&mut self, row: usize) {
        if row < self.notes_panel.rows.len() {
            self.notes_panel.selection = row;
        }
    }

    /// Move the tree's highlight by `delta` rows.
    pub fn notes_panel_move(&mut self, delta: isize) {
        let rows = self.notes_panel.rows.len();
        if rows == 0 {
            self.notes_panel.selection = 0;
            return;
        }
        let next = self.notes_panel.selection as isize + delta;
        self.notes_panel.selection = next.clamp(0, rows as isize - 1) as usize;
    }

    /// Activate the highlighted row: a folder folds, a note asks the shell
    /// to open it.
    pub fn notes_panel_activate(&mut self) -> Result<(), String> {
        match self
            .notes_panel
            .rows
            .get(self.notes_panel.selection)
            .cloned()
        {
            Some(NoteRow::Folder { path, .. }) => {
                self.notes_panel_toggle_folder(&path);
                Ok(())
            }
            Some(NoteRow::Note { index, .. }) => {
                self.notes_panel.pending_open = Some(index);
                Ok(())
            }
            None => Err(pw_i18n::t("notes.panel.error.missing").to_string()),
        }
    }

    /// Take the note the keyboard asked to open, if any.
    pub fn take_notes_panel_open(&mut self) -> Option<usize> {
        self.notes_panel.pending_open.take()
    }

    /// Put the highlight on a note, by its place in the flat list.
    pub fn notes_panel_select_note(&mut self, index: usize) {
        if let Some(row) = self.notes_panel.rows.iter().position(
            |row| matches!(row, NoteRow::Note { index: candidate, .. } if *candidate == index),
        ) {
            self.notes_panel.selection = row;
        }
    }

    /// Fold or unfold a folder.
    pub fn notes_panel_toggle_folder(&mut self, folder: &str) {
        if let Some(position) = self
            .notes_panel
            .collapsed
            .iter()
            .position(|path| path == folder)
        {
            self.notes_panel.collapsed.remove(position);
        } else {
            self.notes_panel.collapsed.push(folder.to_string());
        }
        self.rebuild_notes_panel_rows();
    }

    /// Open the new-folder field.
    pub fn notes_panel_open_folder_field(&mut self) {
        self.notes_panel.new_folder = Some(String::new());
        self.notes_panel.folder_error = None;
    }

    /// Close the new-folder field.
    pub fn notes_panel_close_folder_field(&mut self) {
        self.notes_panel.new_folder = None;
        self.notes_panel.folder_error = None;
    }

    /// Record what is typed in the new-folder field.
    pub fn notes_panel_set_folder_draft(&mut self, text: &str) {
        if self.notes_panel.new_folder.is_some() {
            self.notes_panel.new_folder = Some(text.to_string());
        }
    }

    /// Create the folder the field names, inside the selected folder.
    pub fn notes_panel_create_folder(&mut self) -> Result<String, String> {
        let name = self
            .notes_panel
            .new_folder
            .clone()
            .unwrap_or_default()
            .trim()
            .to_string();
        if name.is_empty() {
            let message = pw_i18n::t("home.note.folder.name_required").to_string();
            self.notes_panel.folder_error = Some(message.clone());
            return Err(message);
        }
        let parent = self.notes_panel.selected_folder();
        let relative = if parent.is_empty() {
            name
        } else {
            format!("{parent}/{name}")
        };
        let (_, store) = self
            .notes_panel_store()
            .ok_or_else(|| pw_i18n::t("notes.panel.error.no_campaign").to_string())?;
        match store.create_folder(&relative) {
            Ok(created) => {
                self.notes_panel.new_folder = None;
                self.notes_panel.folder_error = None;
                self.notes_panel.collapsed.retain(|path| path != &created);
                self.refresh_notes_panel(&store);
                if let Some(row) =
                    self.notes_panel.rows.iter().position(
                        |row| matches!(row, NoteRow::Folder { path, .. } if path == &created),
                    )
                {
                    self.notes_panel.selection = row;
                }
                self.notes_panel.notice = Some(pw_i18n::t_args(
                    "home.note.folder.created",
                    &[("name", &created)],
                ));
                Ok(created)
            }
            Err(error) => {
                let message = error.to_string();
                self.notes_panel.folder_error = Some(message.clone());
                Err(message)
            }
        }
    }

    /// Delete a folder: its notes move up, never to the trash.
    pub fn notes_panel_delete_folder(&mut self, folder: &str) -> Result<usize, String> {
        let (_, store) = self
            .notes_panel_store()
            .ok_or_else(|| pw_i18n::t("notes.panel.error.no_campaign").to_string())?;
        match store.delete_folder(folder) {
            Ok(moved) => {
                self.notes_panel
                    .collapsed
                    .retain(|path| path != folder && !path.starts_with(&format!("{folder}/")));
                self.refresh_notes_panel(&store);
                self.notes_panel.notice = Some(pw_i18n::t_args(
                    "home.note.folder.deleted",
                    &[("name", folder), ("count", &moved.to_string())],
                ));
                self.notes_panel.folder_error = None;
                Ok(moved)
            }
            Err(error) => {
                let message = error.to_string();
                self.notes_panel.folder_error = Some(message.clone());
                Err(message)
            }
        }
    }

    /// Move a note into a folder (or the top level) and follow it.
    pub fn notes_panel_move_note_to_folder(
        &mut self,
        relative_path: &str,
        folder: Option<&str>,
    ) -> Result<(), String> {
        let (_, store) = self
            .notes_panel_store()
            .ok_or_else(|| pw_i18n::t("notes.panel.error.no_campaign").to_string())?;
        match store.move_note(relative_path, folder) {
            Ok(moved) => {
                self.refresh_notes_panel(&store);
                if let Some(index) = self
                    .notes_panel
                    .index
                    .notes
                    .iter()
                    .position(|entry| entry.note.id == moved.note.id)
                {
                    self.notes_panel_select_note(index);
                }
                self.notes_panel.notice = Some(match folder {
                    Some(folder) => pw_i18n::t_args(
                        "home.note.folder.moved",
                        &[("name", &moved.note.title), ("folder", folder)],
                    ),
                    None => pw_i18n::t_args(
                        "home.note.folder.moved_top",
                        &[("name", &moved.note.title)],
                    ),
                });
                self.notes_panel.folder_error = None;
                Ok(())
            }
            Err(error) => {
                let message = error.to_string();
                self.notes_panel.folder_error = Some(message.clone());
                Err(message)
            }
        }
    }

    /// Open the internal path picker for a note, by its place in the list.
    pub fn notes_panel_begin_move(&mut self, index: usize) {
        if let Some(row) = self.notes_panel.rows.iter().position(
            |row| matches!(row, NoteRow::Note { index: candidate, .. } if *candidate == index),
        ) {
            self.notes_panel.selection = row;
        }
        let Some(entry) = self.notes_panel.index.notes.get(index) else {
            return;
        };
        self.notes_panel.moving = Some(NoteMove {
            relative_path: entry.relative_path.clone(),
            title: entry.note.title.clone(),
            draft: entry.relative_path.clone(),
            error: None,
        });
        self.notes_panel.folder_error = None;
    }

    /// Record what is typed in the path picker.
    pub fn notes_panel_set_move_draft(&mut self, text: &str) {
        if let Some(moving) = self.notes_panel.moving.as_mut() {
            moving.draft = text.to_string();
            moving.error = None;
        }
    }

    /// Close the path picker.
    pub fn notes_panel_cancel_move(&mut self) {
        self.notes_panel.moving = None;
        self.notes_panel.folder_error = None;
    }

    /// Move the note to the path the picker holds.
    pub fn notes_panel_submit_move(&mut self) -> Result<(), String> {
        let Some(moving) = self.notes_panel.moving.clone() else {
            return Ok(());
        };
        let mut destination = moving.draft.trim().trim_start_matches('/').to_string();
        if destination.is_empty() {
            return Err("a note needs a path".to_string());
        }
        if !destination.to_lowercase().ends_with(".md")
            && !destination.to_lowercase().ends_with(".markdown")
        {
            destination.push_str(".md");
        }
        if destination == moving.relative_path {
            self.notes_panel.moving = None;
            return Ok(());
        }
        let (_, store) = self
            .notes_panel_store()
            .ok_or_else(|| pw_i18n::t("notes.panel.error.no_campaign").to_string())?;
        match store.move_note_to(&moving.relative_path, &destination) {
            Ok(moved) => {
                self.refresh_notes_panel(&store);
                self.notes_panel.moving = None;
                self.notes_panel.folder_error = None;
                if let Some(index) = self
                    .notes_panel
                    .index
                    .notes
                    .iter()
                    .position(|entry| entry.note.id == moved.note.id)
                {
                    self.notes_panel_select_note(index);
                }
                self.notes_panel.notice = Some(pw_i18n::t_args(
                    "home.note.folder.moved_path",
                    &[("path", &moved.relative_path)],
                ));
                Ok(())
            }
            Err(error) => {
                let message = error.to_string();
                if let Some(moving) = self.notes_panel.moving.as_mut() {
                    moving.error = Some(message.clone());
                }
                self.notes_panel.folder_error = Some(message.clone());
                Err(message)
            }
        }
    }

    /// Re-read the campaign and rebuild the rows.
    fn refresh_notes_panel(&mut self, store: &NoteStore) {
        let index = store.index();
        self.notes_panel.map_notes = self
            .notes_panel
            .map
            .as_deref()
            .map(|map| {
                index
                    .notes_for_map(map)
                    .into_iter()
                    .map(|entry| entry.note.id)
                    .collect()
            })
            .unwrap_or_default();
        self.notes_panel.index = index;
        self.rebuild_notes_panel_rows();
    }

    fn rebuild_notes_panel_rows(&mut self) {
        let rows = crate::home::note::note_rows_for(
            &self.notes_panel.index.notes,
            &self.notes_panel.index.folders,
            &self.notes_panel.collapsed,
        );
        self.notes_panel.rows = rows;
        if self.notes_panel.selection >= self.notes_panel.rows.len() {
            self.notes_panel.selection = self.notes_panel.rows.len().saturating_sub(1);
        }
    }
}

/// The open map's path relative to its campaign, with `/` separators.
pub fn map_relative_to(campaign: &Campaign, map: Option<&Path>) -> Option<String> {
    let map = map?;
    let relative = map.strip_prefix(&campaign.path).ok()?;
    let parts: Vec<String> = relative
        .components()
        .filter_map(|component| match component {
            std::path::Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();
    (!parts.is_empty()).then(|| parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pw_store::library::CampaignLibrary;

    fn temporary(name: &str) -> PathBuf {
        let directory = std::env::temp_dir().join(format!(
            "planeweaver-notes-panel-{}-{name}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(directory.join("maps")).unwrap();
        std::fs::create_dir_all(directory.join("notes")).unwrap();
        std::fs::write(directory.join("maps/Keep.png"), b"map").unwrap();
        directory
    }

    fn editor_at(campaign: &Path) -> App {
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
        app.campaign_library = Some(CampaignLibrary::new(
            vec![campaign.to_path_buf()],
            campaign.join("thumbs"),
        ));
        app.map_path = Some(campaign.join("maps/Keep.png"));
        app
    }

    #[test]
    fn a_new_map_note_makes_the_map_folder_and_round_trips_its_association() {
        let directory = temporary("new-map-note");
        let mut app = editor_at(&directory);
        app.open_notes_panel();
        assert!(app.notes_open());
        assert_eq!(app.notes_panel.map_note_count(), 0);

        let (_, created) = app.new_map_note().expect("the map's first note");
        let relative = created.relative_path.replace('\\', "/");
        assert!(
            relative.starts_with("Keep/"),
            "the first note lives in the folder named after the map: {relative}"
        );
        assert_eq!(
            created.note.frontmatter.maps(),
            vec!["maps/Keep.png".to_string()]
        );
        assert_eq!(app.notes_panel.map_note_count(), 1);
        let attached = app.notes_panel.map_note(0).expect("the attached note");
        assert_eq!(attached.note.id, created.note.id);
        assert_eq!(
            app.notes_panel.index.notes_for_map("maps/Keep.png").len(),
            1
        );

        let (_, second) = app.new_map_note().expect("a second map note");
        assert_eq!(
            Path::new(&second.relative_path)
                .parent()
                .map(|folder| folder.to_string_lossy().into_owned()),
            Path::new(&relative)
                .parent()
                .map(|folder| folder.to_string_lossy().into_owned()),
            "later notes join the first one; no second folder is made"
        );
        assert_eq!(
            app.notes_panel
                .index
                .folders
                .iter()
                .filter(|folder| folder.as_str() == "Keep")
                .count(),
            1
        );
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn opening_a_map_note_from_the_panel_loads_that_note() {
        let directory = temporary("open-from-panel");
        let mut app = editor_at(&directory);
        app.open_notes_panel();
        let (_, created) = app.new_map_note().unwrap();
        let (campaign, loaded) = app.notes_panel_open_map_note(0).expect("the note");
        assert_eq!(campaign.path, directory);
        assert_eq!(loaded.note.id, created.note.id);
        assert_eq!(loaded.relative_path, created.relative_path);

        // The tree's Enter path asks the shell for the same note rather than
        // opening a second editor here.
        app.notes_panel_select_row(
            app.notes_panel
                .rows
                .iter()
                .position(|row| matches!(row, NoteRow::Note { .. }))
                .expect("a note row"),
        );
        app.notes_panel_activate().expect("the highlighted note");
        assert_eq!(app.take_notes_panel_open(), Some(0));
        assert_eq!(app.take_notes_panel_open(), None);
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn the_panel_tree_uses_the_tabs_rows_and_moves_a_note() {
        let directory = temporary("tree");
        std::fs::create_dir_all(directory.join("notes/lore")).unwrap();
        std::fs::write(directory.join("notes/lore/Hall.md"), "# Hall\n").unwrap();
        std::fs::write(directory.join("notes/Top.md"), "# Top\n").unwrap();
        let mut app = editor_at(&directory);
        app.open_notes_panel();

        let store = NoteStore::new(&directory);
        let index = store.index();
        let expected = crate::home::note::note_rows_for(&index.notes, &index.folders, &[]);
        assert_eq!(app.notes_panel.rows, expected);
        assert!(matches!(
            app.notes_panel.rows.first(),
            Some(NoteRow::Folder { path, .. }) if path == "lore"
        ));

        app.notes_panel_move(1);
        app.notes_panel_move(1);
        app.notes_panel_move(1);
        assert_eq!(app.notes_panel.selection, 2, "the clamp keeps the last row");
        app.notes_panel_toggle_folder("lore");
        assert!(app
            .notes_panel
            .rows
            .iter()
            .all(|row| !matches!(row, NoteRow::Note { index, .. } if app.notes_panel.index.notes[*index].relative_path.starts_with("lore/"))));

        app.notes_panel_move_note_to_folder("Top.md", Some("lore"))
            .unwrap();
        assert!(directory.join("notes/lore/Top.md").is_file());
        assert!(!directory.join("notes/Top.md").exists());

        app.notes_panel_open_folder_field();
        app.notes_panel_set_folder_draft("Maps");
        assert_eq!(app.notes_panel_create_folder().unwrap(), "lore/Maps");
        assert!(directory.join("notes/lore/Maps").is_dir());
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn closing_the_panel_keeps_the_notes_and_a_renamed_map_starts_empty() {
        let directory = temporary("renamed");
        let mut app = editor_at(&directory);
        app.open_notes_panel();
        let (_, created) = app.new_map_note().unwrap();
        app.notes_panel.notice = Some("draft-safe".to_string());
        app.close_notes_panel();
        assert!(!app.notes_open());
        assert!(directory
            .join("notes")
            .join(&created.relative_path)
            .is_file());

        std::fs::rename(
            directory.join("maps/Keep.png"),
            directory.join("maps/Hall.png"),
        )
        .unwrap();
        app.map_path = Some(directory.join("maps/Hall.png"));
        app.open_notes_panel();
        assert_eq!(
            app.notes_panel.map_note_count(),
            0,
            "a renamed map does not silently inherit the old notes"
        );
        let index = NoteStore::new(&directory).index();
        assert_eq!(
            index.notes_for_map("maps/Keep.png").len(),
            0,
            "the old path no longer resolves because the map file moved"
        );
        assert_eq!(
            NoteStore::new(&directory)
                .load(&created.relative_path)
                .unwrap()
                .note
                .frontmatter
                .maps(),
            vec!["maps/Keep.png".to_string()],
            "the frontmatter is not silently rewritten"
        );
        assert!(
            index
                .unresolved
                .iter()
                .any(|link| link.target == "maps/Keep.png"),
            "the index says the association no longer resolves"
        );
        assert!(app
            .notes_panel
            .rows
            .iter()
            .any(|row| matches!(row, NoteRow::Note { .. })));
        let _ = std::fs::remove_dir_all(&directory);
    }
}
