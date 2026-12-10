//! The note reader and editor: the state behind the Notes tab.
//!
//! A note is Markdown source. The editor writes the body exactly as typed;
//! the reader derives a render source through the core's `render_source`,
//! which rewrites the campaign's references into private `pw:` routes and
//! never writes them back. The file format, the conflict check and the
//! reference grammar are the store's; this module only owns the open note,
//! its mode, its dirty state and the save pipeline.
//!
//! A failed write never drops the buffer. It names the reason, stops the
//! automatic retry, and leaves the text in memory for Try again, Reload or
//! Overwrite. A campaign folder that is gone is not recreated behind the
//! DM's back.

use super::*;
use uuid::Uuid;

use pw_store::notes::{LoadedNote, Note, NoteEntry, NoteError, NoteIndex, NoteStamp};

/// The reader's render source, as the app sees it.
///
/// The grammar lives in the store because it is the same grammar the index
/// resolves; this wrapper keeps the call site in `pw-app` and is what the
/// app's tests exercise.
pub fn render_source(body: &str, index: &NoteIndex, note: &NoteEntry) -> String {
    pw_store::notes::render_source(body, index, note)
}

/// Which half of the note surface is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NoteMode {
    #[default]
    Reader,
    Editor,
}

/// One row of the Notes list: a folder header or a note.
///
/// The list is one flat keyboard group even though it is drawn as a tree, so
/// an arrow key always has exactly one next row. A note's index is its place
/// in `HomeState::notes`; a folder's path is its directory under `notes/`,
/// with the empty string for the top level.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoteRow {
    Folder {
        path: String,
        depth: usize,
        count: usize,
    },
    Note {
        index: usize,
        depth: usize,
    },
}

/// The note the internal file picker is moving.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteMove {
    /// The note's path under `notes/` when the move began.
    pub relative_path: String,
    /// Its title, for the bar's sentence.
    pub title: String,
    /// What the path field holds: the whole destination, not only its folder.
    pub draft: String,
    /// Why the last attempt failed, under the field.
    pub error: Option<String>,
}

/// What the note's status line says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoteSave {
    Saved,
    Unsaved,
    Saving,
    Failed(String),
    ReadOnly,
    ChangedOnDisk,
    Deleted,
    FolderGone,
}

/// The note open in the Notes tab.
#[derive(Debug, Clone)]
pub struct OpenNote {
    pub note: Note,
    pub relative_path: String,
    pub path: PathBuf,
    pub mode: NoteMode,
    pub save: NoteSave,
    pub stamp: NoteStamp,
    pub dirty: bool,
}

impl OpenNote {
    /// A session opened from a file.
    pub fn from_loaded(loaded: LoadedNote) -> Self {
        Self {
            note: loaded.note,
            relative_path: loaded.relative_path,
            path: loaded.path,
            mode: NoteMode::Reader,
            save: NoteSave::Saved,
            stamp: loaded.stamp,
            dirty: false,
        }
    }

    /// Write the session through the store's checked save.
    ///
    /// This is the one save path: the start screen's tab, its floating
    /// window and a note's own OS window all call it, so the `(mtime, len)`
    /// check is the only arbiter between two writers.
    pub fn save_checked(&mut self, store: &NoteStore, force: bool) -> bool {
        if !self.dirty {
            self.save = NoteSave::Saved;
            return true;
        }
        if !store.campaign_root().is_dir() {
            self.save = NoteSave::FolderGone;
            return false;
        }
        // A note deleted while it was open is not overwritten back into
        // existence; every window says it is gone.
        if !self.path.is_file() {
            self.save = NoteSave::Deleted;
            return false;
        }
        self.save = NoteSave::Saving;
        let result = if force {
            store.save(&self.relative_path, &self.note)
        } else {
            store.save_checked(&self.relative_path, &self.note, self.stamp)
        };
        match result {
            Ok(path) => {
                self.path = path;
                self.dirty = false;
                self.save = NoteSave::Saved;
                if let Ok(stamp) = store.stamp(&self.relative_path) {
                    self.stamp = stamp;
                }
                true
            }
            Err(NoteError::ChangedOnDisk { .. }) => {
                self.save = NoteSave::ChangedOnDisk;
                false
            }
            Err(NoteError::FolderGone { .. }) => {
                self.save = NoteSave::FolderGone;
                false
            }
            Err(NoteError::Write { reason, .. })
                if reason.contains("Permission denied")
                    || reason.contains("Read-only")
                    || reason.contains("read-only") =>
            {
                self.save = NoteSave::ReadOnly;
                false
            }
            Err(error) => {
                self.save = NoteSave::Failed(error.to_string());
                false
            }
        }
    }

    /// Read the note back from disk, discarding the buffer.
    pub fn reload(&mut self, store: &NoteStore) -> bool {
        match store.load(&self.relative_path) {
            Ok(loaded) => {
                self.note = loaded.note;
                self.path = loaded.path;
                self.stamp = loaded.stamp;
                self.dirty = false;
                self.save = NoteSave::Saved;
                self.mode = NoteMode::Reader;
                true
            }
            Err(NoteError::FolderGone { .. }) => {
                self.save = NoteSave::FolderGone;
                false
            }
            Err(error) => {
                self.save = NoteSave::Failed(error.to_string());
                false
            }
        }
    }

    /// Mark the note dirty: the buffer is ahead of the disk.
    fn touch(&mut self) {
        self.dirty = true;
        self.save = NoteSave::Unsaved;
    }

    /// Set the tags from the comma-separated Details field.
    pub fn set_tags_text(&mut self, text: &str) {
        let tags: Vec<serde_yaml::Value> = text
            .split(',')
            .map(str::trim)
            .filter(|tag| !tag.is_empty())
            .map(|tag| serde_yaml::Value::String(tag.to_string()))
            .collect();
        if tags.is_empty() {
            self.note.frontmatter.remove("tags");
        } else {
            self.note
                .frontmatter
                .set("tags", serde_yaml::Value::Sequence(tags));
        }
        self.touch();
    }

    /// Attach a map to the note.
    pub fn add_map(&mut self, map: &str) {
        let mut maps = self.note.frontmatter.maps();
        if !maps.iter().any(|existing| existing == map) {
            maps.push(map.to_string());
        }
        set_string_list(&mut self.note, "maps", &maps);
        self.touch();
    }

    /// Remove a map attachment.
    pub fn remove_map(&mut self, map: &str) {
        let maps: Vec<String> = self
            .note
            .frontmatter
            .maps()
            .into_iter()
            .filter(|existing| existing != map)
            .collect();
        set_string_list(&mut self.note, "maps", &maps);
        self.touch();
    }

    /// Attach a character to the note.
    pub fn add_character(&mut self, character: &str) {
        let mut characters = self.note.frontmatter.characters();
        if !characters.iter().any(|existing| existing == character) {
            characters.push(character.to_string());
        }
        set_string_list(&mut self.note, "characters", &characters);
        self.touch();
    }

    /// Remove a character attachment.
    pub fn remove_character(&mut self, character: &str) {
        let characters: Vec<String> = self
            .note
            .frontmatter
            .characters()
            .into_iter()
            .filter(|existing| existing != character)
            .collect();
        set_string_list(&mut self.note, "characters", &characters);
        self.touch();
    }

    /// The note's tags, as the Details field edits them.
    pub fn tags_text(&self) -> String {
        self.note.frontmatter.tags().join(", ")
    }

    /// The note's maps, as campaign-relative paths.
    pub fn maps(&self) -> Vec<String> {
        self.note.frontmatter.maps()
    }

    /// The note's characters, as written names or ids.
    pub fn characters(&self) -> Vec<String> {
        self.note.frontmatter.characters()
    }
}

impl HomeState {
    fn note_store(&self) -> Option<NoteStore> {
        self.opened_campaign().map(NoteStore::from_campaign)
    }

    /// Re-read the campaign's notes and keep the open note's draft.
    pub(crate) fn refresh_note_index(&mut self) {
        let Some(store) = self.note_store() else {
            self.note_index = None;
            return;
        };
        let index = store.index();
        self.notes = index.notes.clone();
        self.note_index = Some(index);
    }

    /// Open a note by its place in the list.
    pub fn open_note(&mut self, index: usize) -> Result<(), String> {
        let entry = self
            .notes
            .get(index)
            .cloned()
            .ok_or_else(|| pw_i18n::t("home.note.error.missing").to_string())?;
        let store = self
            .note_store()
            .ok_or_else(|| pw_i18n::t("home.error.open_campaign").to_string())?;
        let loaded = store
            .load(&entry.relative_path)
            .map_err(|error| error.to_string())?;
        self.open_note = Some(OpenNote::from_loaded(loaded));
        self.error = None;
        Ok(())
    }

    /// Move the Notes list highlight.
    pub fn move_note_selection(&mut self, delta: isize) {
        let rows = self.note_rows().len();
        if rows == 0 {
            self.note_selection = 0;
            return;
        }
        let next = self.note_selection as isize + delta;
        self.note_selection = next.clamp(0, rows as isize - 1) as usize;
    }

    /// The Notes list highlight.
    pub fn note_selection(&self) -> usize {
        self.note_selection
    }

    /// Open the highlighted row.
    ///
    /// A note row opens the note. Folder rows arrive with the folders
    /// themselves; the arm is here so the keyboard model does not change when
    /// they do.
    pub fn open_selected_note(&mut self) -> Result<(), String> {
        match self.note_rows().get(self.note_selection).cloned() {
            Some(NoteRow::Note { index, .. }) => self.open_note(index),
            Some(NoteRow::Folder { .. }) => Ok(()),
            None => Err(pw_i18n::t("home.note.error.missing").to_string()),
        }
    }

    /// The rows the Notes tab draws, in order.
    ///
    /// With no folders the list is the notes alone, as it has always been.
    pub fn note_rows(&self) -> Vec<NoteRow> {
        self.notes
            .iter()
            .enumerate()
            .map(|(index, _)| NoteRow::Note { index, depth: 0 })
            .collect()
    }

    /// How the Notes tab lays its notes out.
    pub fn note_view(&self) -> NoteView {
        self.note_view
    }

    /// Choose the list or the grid, and remember it.
    pub fn set_note_view(&mut self, view: NoteView) {
        self.note_view = view;
        let Some(path) = self.note_view_path.clone() else {
            return;
        };
        if let Err(error) = notes_view::save(&path, view) {
            // A view preference is a convenience: a read-only config
            // directory must not stop the DM writing a note.
            eprintln!(
                "planeweaver: could not remember the notes view at {}: {error}",
                path.display()
            );
        }
    }

    /// Switch between the list and the grid.
    pub fn toggle_note_view(&mut self) {
        self.set_note_view(self.note_view.toggled());
    }

    /// Create a note and open it in the editor.
    pub fn new_note(&mut self) -> Result<(), String> {
        self.new_note_titled(pw_i18n::t("home.note.new_name"))
    }

    /// Create a note with a chosen title and open it in the editor.
    pub fn new_note_titled(&mut self, title: &str) -> Result<(), String> {
        let store = self
            .note_store()
            .ok_or_else(|| pw_i18n::t("home.error.open_campaign").to_string())?;
        let created = store.create(title, "").map_err(|error| error.to_string())?;
        let id = created.note.id;
        self.refresh_note_index();
        let index = self
            .notes
            .iter()
            .position(|entry| entry.note.id == id)
            .ok_or_else(|| pw_i18n::t("home.note.error.missing").to_string())?;
        self.open_note(index)?;
        if let Some(open) = self.open_note.as_mut() {
            open.mode = NoteMode::Editor;
        }
        Ok(())
    }

    /// Leave the note, flushing a pending save first.
    ///
    /// A save that fails keeps the note open: the text is not discarded just
    /// because the disk refused it.
    pub fn close_note(&mut self) -> bool {
        if self.open_note.is_none() {
            return true;
        }
        if self.note_dirty() && !self.save_note() {
            return false;
        }
        self.open_note = None;
        true
    }

    /// The open note, if one is.
    pub fn note(&self) -> Option<&OpenNote> {
        self.open_note.as_ref()
    }

    /// The open note's draft, for a field to change.
    pub fn note_mut(&mut self) -> Option<&mut OpenNote> {
        self.open_note.as_mut()
    }

    /// Whether a note is open.
    pub fn is_note_open(&self) -> bool {
        self.open_note.is_some()
    }

    /// Switch between the reader and the editor.
    pub fn set_note_mode(&mut self, mode: NoteMode) {
        if let Some(open) = self.open_note.as_mut() {
            open.mode = mode;
        }
    }

    /// Whether the open note has changes that are not on disk.
    pub fn note_dirty(&self) -> bool {
        self.open_note.as_ref().is_some_and(|open| open.dirty)
    }

    /// The note's index entry, when the index has it.
    pub fn note_entry(&self) -> Option<&pw_store::notes::NoteEntry> {
        let open = self.open_note.as_ref()?;
        self.note_index.as_ref()?.note(open.note.id)
    }

    /// The open note's headings, for the outline.
    ///
    /// They come from the index, which is rebuilt after every save, so while
    /// the editor is typing the outline is at most one autosave behind; the
    /// reader is always exact.
    pub fn note_headings(&self) -> Vec<pw_store::notes::Heading> {
        self.note_entry()
            .map(|entry| entry.headings.clone())
            .unwrap_or_default()
    }

    /// The reader's render source for the open note.
    pub fn note_render_source(&self) -> String {
        let Some(open) = self.open_note.as_ref() else {
            return String::new();
        };
        match (&self.note_index, self.note_entry()) {
            (Some(index), Some(entry)) => render_source(&open.note.body, index, entry),
            _ => open.note.body.clone(),
        }
    }

    /// References in the open note that did not resolve.
    pub fn note_unresolved(&self) -> Vec<String> {
        let Some(open) = self.open_note.as_ref() else {
            return Vec::new();
        };
        let mut targets = Vec::new();
        if let Some(entry) = self.note_entry() {
            for link in &entry.links {
                if !link.is_resolved() {
                    targets.push(link.target.clone());
                }
            }
        }
        if let Some(index) = self.note_index.as_ref() {
            for link in &index.unresolved {
                if link.note == open.note.id {
                    targets.push(link.target.clone());
                }
            }
        }
        targets.sort();
        targets.dedup();
        targets
    }

    /// Notes that link to the open note.
    pub fn note_backlinks(&self) -> Vec<(Uuid, String)> {
        let Some(open) = self.open_note.as_ref() else {
            return Vec::new();
        };
        self.note_index
            .as_ref()
            .map(|index| {
                index
                    .backlinks_of(open.note.id)
                    .into_iter()
                    .map(|entry| (entry.note.id, entry.note.title.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The note's title, or the file stem when it has none.
    pub fn note_title(&self) -> String {
        self.open_note
            .as_ref()
            .map(|open| open.note.title.clone())
            .unwrap_or_default()
    }

    /// Change the title and mark the note dirty.
    pub fn note_set_title(&mut self, title: &str) {
        if let Some(open) = self.open_note.as_mut() {
            open.note.title = title.to_string();
            open.dirty = true;
            open.save = NoteSave::Unsaved;
        }
    }

    /// Change the body and mark the note dirty.
    pub fn note_set_body(&mut self, body: &str) {
        if let Some(open) = self.open_note.as_mut() {
            open.note.body = body.to_string();
            open.dirty = true;
            open.save = NoteSave::Unsaved;
        }
    }

    /// Set the tags from the comma-separated Details field.
    pub fn note_set_tags(&mut self, text: &str) {
        if let Some(open) = self.open_note.as_mut() {
            open.set_tags_text(text);
        }
    }

    /// Attach a map to the note.
    pub fn note_add_map(&mut self, map: &str) {
        if let Some(open) = self.open_note.as_mut() {
            open.add_map(map);
        }
    }

    /// Attach a character to the note.
    pub fn note_add_character(&mut self, character: &str) {
        if let Some(open) = self.open_note.as_mut() {
            open.add_character(character);
        }
    }

    /// Remove a map attachment.
    pub fn note_remove_map(&mut self, map: &str) {
        if let Some(open) = self.open_note.as_mut() {
            open.remove_map(map);
        }
    }

    /// Remove a character attachment.
    pub fn note_remove_character(&mut self, character: &str) {
        if let Some(open) = self.open_note.as_mut() {
            open.remove_character(character);
        }
    }

    /// Save the open note, checking that the file is still the one read.
    pub fn save_note(&mut self) -> bool {
        self.save_note_inner(false)
    }

    /// Overwrite the file even though it changed on disk.
    pub fn overwrite_note(&mut self) -> bool {
        self.save_note_inner(true)
    }

    fn save_note_inner(&mut self, force: bool) -> bool {
        let store = self.note_store();
        let Some(open) = self.open_note.as_mut() else {
            return false;
        };
        let Some(store) = store else {
            open.save = NoteSave::FolderGone;
            return false;
        };
        let saved = open.save_checked(&store, force);
        if saved {
            self.refresh_note_index();
        }
        saved
    }

    /// Reload the note from disk, discarding the buffer.
    pub fn reload_note(&mut self) -> bool {
        let store = self.note_store();
        let Some(open) = self.open_note.as_mut() else {
            return false;
        };
        let Some(store) = store else {
            open.save = NoteSave::FolderGone;
            return false;
        };
        let reloaded = open.reload(&store);
        if reloaded {
            self.refresh_note_index();
        }
        reloaded
    }

    /// Try the save again after a read-only or folder-gone failure.
    pub fn retry_note(&mut self) -> bool {
        if let Some(open) = self.open_note.as_mut() {
            open.save = NoteSave::Unsaved;
        }
        self.save_note()
    }

    /// The campaign-relative maps available to attach.
    pub fn note_map_choices(&self) -> Vec<String> {
        self.opened_campaign()
            .map(|campaign| {
                campaign
                    .maps
                    .iter()
                    .map(|map| {
                        map.path
                            .strip_prefix(&campaign.path)
                            .unwrap_or(&map.path)
                            .to_string_lossy()
                            .replace('\\', "/")
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The characters available to attach.
    pub fn note_character_choices(&self) -> Vec<(Uuid, String)> {
        self.characters
            .iter()
            .map(|entry| (entry.character.id, entry.character.name().to_string()))
            .collect()
    }

    /// Whether the open note's campaign folder is gone.
    pub fn note_folder_gone(&self) -> bool {
        self.open_note
            .as_ref()
            .is_some_and(|open| open.save == NoteSave::FolderGone)
    }
}

fn set_string_list(note: &mut Note, key: &str, values: &[String]) {
    if values.is_empty() {
        note.frontmatter.remove(key);
    } else {
        note.frontmatter.set(
            key,
            serde_yaml::Value::Sequence(
                values
                    .iter()
                    .map(|value| serde_yaml::Value::String(value.clone()))
                    .collect(),
            ),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pw_store::library::CampaignLibrary;
    use std::path::{Path, PathBuf};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "planeweaver-note-{}-{name}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|duration| duration.as_nanos())
                    .unwrap_or(0)
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(path.join("Tomb/maps")).unwrap();
            std::fs::create_dir_all(path.join("Tomb/notes")).unwrap();
            std::fs::create_dir_all(path.join("Tomb/characters")).unwrap();
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn args() -> crate::Args {
        crate::Args::parse(std::iter::empty()).unwrap().unwrap()
    }

    fn home(name: &str) -> (crate::App, TempDir) {
        let temp = TempDir::new(name);
        let library = CampaignLibrary::new(
            vec![temp.path().to_path_buf()],
            temp.path().join("thumbnails"),
        );
        let mut app = crate::App::new_with_library(args(), library);
        assert!(app.home_open_campaign(0));
        (app, temp)
    }

    fn write_note(temp: &TempDir, relative: &str, source: &str) {
        let path = temp.path().join("Tomb/notes").join(relative);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, source).unwrap();
    }

    fn refresh(app: &mut crate::App) {
        app.refresh_home();
    }

    #[test]
    fn two_sessions_on_one_note_the_second_is_told_and_keeps_its_buffer() {
        let (_app, temp) = home("two-windows");
        write_note(&temp, "Keep.md", "# Keep\n\noriginal\n");
        let store = NoteStore::new(temp.path().join("Tomb"));
        let first = OpenNote::from_loaded(store.load("Keep.md").unwrap());
        let second = OpenNote::from_loaded(store.load("Keep.md").unwrap());
        let mut a = first;
        let mut b = second;

        a.note.body = "written by the first window\n".to_string();
        a.dirty = true;
        assert!(a.save_checked(&store, false), "the first write lands");

        b.note.body = "written by the second window\n".to_string();
        b.dirty = true;
        assert!(!b.save_checked(&store, false), "the second is refused");
        assert_eq!(b.save, NoteSave::ChangedOnDisk);
        assert_eq!(
            b.note.body, "written by the second window\n",
            "the loser keeps its buffer"
        );
        let disk = std::fs::read_to_string(temp.path().join("Tomb/notes/Keep.md")).unwrap();
        assert!(disk.contains("written by the first window"));
        assert!(
            !disk.contains("second window"),
            "nothing was silently overwritten"
        );
    }

    #[test]
    fn a_deleted_note_is_reported_and_never_recreated() {
        let (mut app, temp) = home("deleted");
        write_note(&temp, "Keep.md", "# Keep\n");
        refresh(&mut app);
        app.home_open_note(0).unwrap();
        app.home_note_set_body("text that must not resurrect the file\n");
        std::fs::remove_file(temp.path().join("Tomb/notes/Keep.md")).unwrap();
        assert!(!app.home_save_note());
        assert_eq!(app.home().unwrap().note().unwrap().save, NoteSave::Deleted);
        assert!(
            !temp.path().join("Tomb/notes/Keep.md").exists(),
            "the checked save did not bring the file back"
        );
        assert_eq!(
            app.home().unwrap().note().unwrap().note.body,
            "text that must not resurrect the file\n",
            "the buffer is kept"
        );
    }

    #[test]
    fn escape_leaves_the_editor_for_the_reader_and_then_closes_the_note() {
        let (mut app, temp) = home("escape");
        write_note(&temp, "Keep.md", "# Keep\n");
        refresh(&mut app);
        let index = app
            .home()
            .unwrap()
            .notes()
            .iter()
            .position(|entry| entry.note.title == "Keep")
            .unwrap();
        app.home_open_note(index).unwrap();
        app.home_note_mode(NoteMode::Editor);
        app.home_note_set_body("typed in the editor\n");
        app.handle_key(crate::Key::Escape);
        assert_eq!(
            app.home().unwrap().note().unwrap().mode,
            NoteMode::Reader,
            "the first Escape returns to the reader"
        );
        assert!(
            std::fs::read_to_string(temp.path().join("Tomb/notes/Keep.md"))
                .unwrap()
                .contains("typed in the editor")
        );
        app.handle_key(crate::Key::Escape);
        assert!(app.home().unwrap().note().is_none(), "the second closes it");
        assert!(app.home().unwrap().is_campaign_open());
        app.handle_key(crate::Key::Escape);
        assert!(
            !app.home().unwrap().is_campaign_open(),
            "the third closes the campaign"
        );
    }

    #[test]
    fn closing_the_campaign_flushes_a_dirty_note() {
        let (mut app, temp) = home("close-flush");
        write_note(&temp, "Keep.md", "# Keep\n");
        refresh(&mut app);
        app.home_open_note(0).unwrap();
        app.home_note_set_body("written before closing\n");
        app.home_close_campaign();
        assert!(!app.home().unwrap().is_campaign_open());
        assert!(
            std::fs::read_to_string(temp.path().join("Tomb/notes/Keep.md"))
                .unwrap()
                .contains("written before closing")
        );
    }

    #[test]
    fn a_close_whose_save_fails_keeps_the_note_and_the_campaign_open() {
        use std::os::unix::fs::PermissionsExt;
        let (mut app, temp) = home("close-fail");
        write_note(&temp, "Keep.md", "# Keep\n");
        refresh(&mut app);
        app.home_open_note(0).unwrap();
        app.home_note_set_body("kept in memory\n");
        let notes = temp.path().join("Tomb/notes");
        let mut permissions = std::fs::metadata(&notes).unwrap().permissions();
        permissions.set_mode(0o555);
        std::fs::set_permissions(&notes, permissions).unwrap();
        assert!(!app.home_close_note());
        assert!(app.home().unwrap().note().is_some(), "the note stays open");
        app.home_close_campaign();
        assert!(
            app.home().unwrap().is_campaign_open(),
            "the campaign stays too"
        );
        assert_eq!(
            app.home().unwrap().note().unwrap().note.body,
            "kept in memory\n"
        );
        let mut permissions = std::fs::metadata(&notes).unwrap().permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&notes, permissions).unwrap();
    }

    #[test]
    fn quitting_flushes_the_note_first() {
        let (mut app, temp) = home("quit-flush");
        write_note(&temp, "Keep.md", "# Keep\n");
        refresh(&mut app);
        app.home_open_note(0).unwrap();
        app.home_note_set_body("before quitting\n");
        assert!(app.handle_key(crate::Key::Q), "Q asks to quit");
        assert!(
            std::fs::read_to_string(temp.path().join("Tomb/notes/Keep.md"))
                .unwrap()
                .contains("before quitting")
        );
    }

    #[test]
    fn the_outline_lists_the_open_notes_headings_with_their_lines() {
        let (mut app, temp) = home("outline");
        write_note(&temp, "Keep.md", "# Keep\n\nText\n\n## The gate\n\nMore\n");
        refresh(&mut app);
        app.home_open_note(0).unwrap();
        let headings = app.home().unwrap().note_headings();
        assert_eq!(headings.len(), 2);
        assert_eq!(headings[0].text, "Keep");
        assert_eq!(headings[1].text, "The gate");
        assert_eq!(headings[1].depth, 2);
        assert!(headings[1].line.is_some(), "a heading carries its line");
        app.home_close_note();
        assert!(app.home().unwrap().note_headings().is_empty());
    }

    #[test]
    fn the_notes_view_is_remembered_in_the_preference_file() {
        let (mut app, temp) = home("view");
        let path = temp.path().join("notes.json");
        app.home_mut().unwrap().note_view_path = Some(path.clone());
        assert_eq!(app.home().unwrap().note_view(), NoteView::List);
        app.home_toggle_note_view();
        assert_eq!(app.home().unwrap().note_view(), NoteView::Grid);
        assert_eq!(notes_view::load(&path), NoteView::Grid);
        app.home_toggle_note_view();
        assert_eq!(notes_view::load(&path), NoteView::List);
    }

    #[test]
    fn v_switches_the_view_on_the_notes_tab_and_elsewhere_it_does_not() {
        let (mut app, temp) = home("view-key");
        write_note(&temp, "Keep.md", "# Keep\n");
        refresh(&mut app);
        app.home_set_section(crate::HomeSection::Notes);
        app.handle_key(crate::Key::V);
        assert_eq!(app.home().unwrap().note_view(), NoteView::Grid);
        app.handle_key(crate::Key::V);
        assert_eq!(app.home().unwrap().note_view(), NoteView::List);
        app.home_set_section(crate::HomeSection::Maps);
        app.handle_key(crate::Key::V);
        assert_eq!(
            app.home().unwrap().note_view(),
            NoteView::List,
            "the key is the Notes tab's own"
        );
    }

    #[test]
    fn the_highlighted_row_is_the_note_that_opens() {
        let (mut app, temp) = home("rows");
        write_note(&temp, "Alpha.md", "# Alpha\n");
        write_note(&temp, "Beta.md", "# Beta\n");
        refresh(&mut app);
        app.home_set_section(crate::HomeSection::Notes);
        let rows = app.home().unwrap().note_rows();
        assert_eq!(rows.len(), 2);
        app.home_mut().unwrap().move_note_selection(1);
        app.home_mut().unwrap().open_selected_note().unwrap();
        assert_eq!(app.home().unwrap().note_title(), "Beta");
    }

    #[test]
    fn a_note_opens_with_title_heading_or_stem() {
        let (mut app, temp) = home("titles");
        write_note(
            &temp,
            "Front.md",
            "---\nid: 0d9f5c2e-3d6a-5c1e-8b0d-8f5a2c6e9b11\ntitle: The Gate\n---\n\nBody\n",
        );
        write_note(&temp, "Heading.md", "# From the heading\n\nBody\n");
        write_note(&temp, "Stem.md", "Body only\n");
        refresh(&mut app);
        let titles: Vec<String> = app
            .home()
            .unwrap()
            .notes()
            .iter()
            .map(|entry| entry.note.title.clone())
            .collect();
        assert!(titles.contains(&"The Gate".to_string()));
        assert!(titles.contains(&"From the heading".to_string()));
        assert!(titles.contains(&"Stem".to_string()));
    }

    #[test]
    fn editing_keeps_unknown_frontmatter_and_the_rest_of_the_body() {
        let (mut app, temp) = home("unknown");
        let source = "---\n# the DM's comment\nid: 0d9f5c2e-3d6a-5c1e-8b0d-8f5a2c6e9b11\ntitle: Keep\nowner:\n  name: Rowan\n  level: 4\n---\n\nold body\n";
        write_note(&temp, "Keep.md", source);
        refresh(&mut app);
        let index = app
            .home()
            .unwrap()
            .notes()
            .iter()
            .position(|entry| entry.note.title == "Keep")
            .unwrap();
        app.home_open_note(index).unwrap();
        app.home_note_set_body("new body\n");
        assert!(app.home_save_note());
        let written = std::fs::read_to_string(temp.path().join("Tomb/notes/Keep.md")).unwrap();
        assert!(written.contains("# the DM's comment"));
        assert!(written.contains("owner:"));
        assert!(written.contains("name: Rowan"));
        assert!(written.contains("new body"));
        assert!(!written.contains("old body"));
    }

    #[test]
    fn a_read_only_folder_keeps_the_buffer_and_stops_the_loop() {
        use std::os::unix::fs::PermissionsExt;
        let (mut app, temp) = home("readonly");
        write_note(
            &temp,
            "Keep.md",
            "---\nid: 0d9f5c2e-3d6a-5c1e-8b0d-8f5a2c6e9b11\ntitle: Keep\n---\n\nold\n",
        );
        refresh(&mut app);
        let index = app
            .home()
            .unwrap()
            .notes()
            .iter()
            .position(|entry| entry.note.title == "Keep")
            .unwrap();
        app.home_open_note(index).unwrap();
        let notes = temp.path().join("Tomb/notes");
        let mut permissions = std::fs::metadata(&notes).unwrap().permissions();
        permissions.set_mode(0o555);
        std::fs::set_permissions(&notes, permissions).unwrap();
        app.home_note_set_body("new\n");
        assert!(!app.home_save_note());
        assert!(matches!(
            app.home().unwrap().note().unwrap().save,
            NoteSave::ReadOnly
        ));
        assert_eq!(
            app.home().unwrap().note().unwrap().note.body,
            "new\n",
            "the buffer is kept"
        );
        let mut permissions = std::fs::metadata(&notes).unwrap().permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&notes, permissions).unwrap();
    }

    #[test]
    fn a_file_changed_on_disk_is_not_overwritten() {
        let (mut app, temp) = home("conflict");
        write_note(
            &temp,
            "Keep.md",
            "---\nid: 0d9f5c2e-3d6a-5c1e-8b0d-8f5a2c6e9b11\ntitle: Keep\n---\n\nold\n",
        );
        refresh(&mut app);
        let index = app
            .home()
            .unwrap()
            .notes()
            .iter()
            .position(|entry| entry.note.title == "Keep")
            .unwrap();
        app.home_open_note(index).unwrap();
        let path = temp.path().join("Tomb/notes/Keep.md");
        std::fs::write(&path, "changed elsewhere\n").unwrap();
        app.home_note_set_body("new\n");
        assert!(!app.home_save_note());
        assert_eq!(
            app.home().unwrap().note().unwrap().save,
            NoteSave::ChangedOnDisk
        );
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "changed elsewhere\n"
        );
    }

    #[test]
    fn two_notes_with_one_title_get_two_files_and_two_ids() {
        let (mut app, temp) = home("duplicates");
        app.home_new_note_titled("The Gate").unwrap();
        assert!(app.home_save_note());
        app.home_close_note();
        app.home_new_note_titled("The Gate").unwrap();
        assert!(app.home_save_note());
        let mut files: Vec<String> = std::fs::read_dir(temp.path().join("Tomb/notes"))
            .unwrap()
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        files.sort();
        assert!(files.contains(&"the-gate.md".to_string()));
        assert!(files.contains(&"the-gate (2).md".to_string()));
        let bodies: Vec<String> = files
            .iter()
            .map(|file| std::fs::read_to_string(temp.path().join("Tomb/notes").join(file)).unwrap())
            .collect();
        assert!(bodies.iter().all(|body| body.contains("id:")));
    }

    #[test]
    fn attaching_a_map_and_a_character_writes_the_frontmatter_and_indexes_it() {
        let (mut app, temp) = home("attach");
        std::fs::write(temp.path().join("Tomb/maps/Keep.png"), b"map").unwrap();
        let character = pw_core::character::Character::new(uuid::Uuid::new_v4(), "Rowan");
        std::fs::write(
            temp.path()
                .join("Tomb/characters")
                .join(format!("{}.json", character.id)),
            character.to_json(),
        )
        .unwrap();
        app.refresh_home();
        app.home_new_note_titled("The Gate").unwrap();
        app.home_note_add_map("maps/Keep.png");
        app.home_note_add_character("Rowan");
        assert!(app.home_save_note());
        let path = app.home().unwrap().note().unwrap().path.clone();
        let body = std::fs::read_to_string(path).unwrap();
        assert!(body.contains("maps:"));
        assert!(body.contains("characters:"));
        let home = app.home().unwrap();
        let index = home.note_index.as_ref().unwrap();
        assert_eq!(index.notes_for_map("Keep").len(), 1);
        assert_eq!(index.notes_for_character("Rowan").len(), 1);
    }

    #[test]
    fn a_note_link_and_its_backlink_open_the_other_note() {
        let (mut app, temp) = home("links");
        write_note(
            &temp,
            "Keep.md",
            "---\nid: 0d9f5c2e-3d6a-5c1e-8b0d-8f5a2c6e9b11\ntitle: Keep\n---\n\n# Keep\n",
        );
        write_note(
            &temp,
            "Gate.md",
            "---\nid: 1d9f5c2e-3d6a-5c1e-8b0d-8f5a2c6e9b12\ntitle: Gate\n---\n\n[[Keep|the gate]]\n",
        );
        refresh(&mut app);
        let gate = app
            .home()
            .unwrap()
            .notes()
            .iter()
            .position(|entry| entry.note.title == "Gate")
            .unwrap();
        app.home_open_note(gate).unwrap();
        let home = app.home().unwrap();
        let keep = home
            .notes()
            .iter()
            .find(|entry| entry.note.title == "Keep")
            .unwrap();
        let index = home.note_index.as_ref().unwrap();
        assert_eq!(index.backlinks_of(keep.note.id).len(), 1);
        app.home_open_note_id(keep.note.id).unwrap();
        assert_eq!(app.home().unwrap().note().unwrap().note.title, "Keep");
    }

    #[test]
    fn a_lost_campaign_folder_keeps_the_text_and_reports_the_loss() {
        let (mut app, temp) = home("gone");
        write_note(
            &temp,
            "Keep.md",
            "---\nid: 0d9f5c2e-3d6a-5c1e-8b0d-8f5a2c6e9b11\ntitle: Keep\n---\n\nold\n",
        );
        refresh(&mut app);
        let index = app
            .home()
            .unwrap()
            .notes()
            .iter()
            .position(|entry| entry.note.title == "Keep")
            .unwrap();
        app.home_open_note(index).unwrap();
        std::fs::remove_dir_all(temp.path().join("Tomb")).unwrap();
        app.home_note_set_body("still here\n");
        assert!(!app.home_save_note());
        assert_eq!(
            app.home().unwrap().note().unwrap().save,
            NoteSave::FolderGone
        );
        assert_eq!(
            app.home().unwrap().note().unwrap().note.body,
            "still here\n"
        );
    }

    #[test]
    fn the_app_render_source_rewrites_links_and_leaves_unresolved_text() {
        let (mut app, temp) = home("render");
        write_note(
            &temp,
            "Keep.md",
            "---\nid: 0d9f5c2e-3d6a-5c1e-8b0d-8f5a2c6e9b11\ntitle: Keep\n---\n\n# Keep\n",
        );
        write_note(
            &temp,
            "Gate.md",
            "---\nid: 1d9f5c2e-3d6a-5c1e-8b0d-8f5a2c6e9b12\ntitle: Gate\n---\n\n[[Keep|the gate]] [[Missing]]\n",
        );
        refresh(&mut app);
        let home = app.home().unwrap();
        let index = home.note_index.as_ref().unwrap();
        let gate = index
            .notes
            .iter()
            .find(|entry| entry.note.title == "Gate")
            .unwrap();
        let rendered = render_source(&gate.note.body, index, gate);
        assert!(rendered.contains("[the gate](pw:note/0d9f5c2e-3d6a-5c1e-8b0d-8f5a2c6e9b11)"));
        assert!(rendered.contains("[[Missing]]"));
    }

    #[test]
    fn the_editor_returns_to_the_reader_and_the_reader_to_the_list() {
        let (mut app, temp) = home("modes");
        write_note(
            &temp,
            "Keep.md",
            "---\nid: 0d9f5c2e-3d6a-5c1e-8b0d-8f5a2c6e9b11\ntitle: Keep\n---\n\nold\n",
        );
        refresh(&mut app);
        let index = app
            .home()
            .unwrap()
            .notes()
            .iter()
            .position(|entry| entry.note.title == "Keep")
            .unwrap();
        app.home_open_note(index).unwrap();
        assert_eq!(app.home().unwrap().note().unwrap().mode, NoteMode::Reader);
        app.home_note_mode(NoteMode::Editor);
        assert_eq!(app.home().unwrap().note().unwrap().mode, NoteMode::Editor);
        app.home_note_mode(NoteMode::Reader);
        assert_eq!(app.home().unwrap().note().unwrap().mode, NoteMode::Reader);
        assert!(app.home_close_note());
        assert!(app.home().unwrap().note().is_none());
    }

    #[test]
    fn leaving_the_editor_flushes_a_pending_save() {
        let (mut app, temp) = home("flush");
        write_note(
            &temp,
            "Keep.md",
            "---\nid: 0d9f5c2e-3d6a-5c1e-8b0d-8f5a2c6e9b11\ntitle: Keep\n---\n\nold\n",
        );
        refresh(&mut app);
        let index = app
            .home()
            .unwrap()
            .notes()
            .iter()
            .position(|entry| entry.note.title == "Keep")
            .unwrap();
        app.home_open_note(index).unwrap();
        app.home_note_mode(NoteMode::Editor);
        app.home_note_set_body("flushed\n");
        assert!(app.home_close_note());
        let written = std::fs::read_to_string(temp.path().join("Tomb/notes/Keep.md")).unwrap();
        assert!(written.contains("flushed"));
    }
}
