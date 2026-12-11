//! The character document screen's state and operations.
//!
//! Opening a character reads its file once and keeps the draft here, in the
//! window-free application, so the screen can edit it, run a rest, place a
//! token or save it without the shell owning any rule. Every committed edit
//! writes the file through [`CharacterStore`]; a failed write leaves the draft
//! in memory, records the reason and retries on the next edit.
//!
//! The computed numbers are never recalculated here: the model's own methods
//! (`pw_core::character::Sheet`) answer them, and the `*_terms` companions
//! explain them. This module only moves values between a target and the
//! character.

use super::note::render_source;
use super::*;
use uuid::Uuid;

use pw_core::character::{Block, Character, CharacterAttribute, NotesBlock};

/// One editable field of the open character.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CharacterTarget {
    Name,
    Description,
}

/// The save state the top bar names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CharacterSave {
    Saved,
    Unsaved,
    Failed(String),
}

/// The character open in the document screen.
#[derive(Debug, Clone)]
pub struct OpenCharacter {
    pub character: Character,
    pub path: PathBuf,
    pub save: CharacterSave,
    /// The block the rail points at.
    pub block: usize,
}

/// A notes block, resolved against the campaign's note index for drawing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharacterNotesBlockView {
    pub title: String,
    pub note: Option<Uuid>,
    pub note_title: Option<String>,
    pub source: String,
    pub missing: bool,
}

impl HomeState {
    /// The store for the open campaign, when one is.
    fn character_store(&self) -> Option<CharacterStore> {
        self.opened_campaign().map(CharacterStore::from_campaign)
    }

    /// Open a character by its place in the campaign's list.
    pub fn open_character(&mut self, index: usize) -> Result<(), String> {
        let id = self
            .characters
            .get(index)
            .map(|entry| entry.character.id)
            .ok_or_else(|| pw_i18n::t("character.error.missing").to_string())?;
        let store = self
            .character_store()
            .ok_or_else(|| pw_i18n::t("home.error.open_campaign").to_string())?;
        let character = store.load(id).map_err(|error| error.to_string())?;
        let path = store
            .path_of(id)
            .ok_or_else(|| pw_i18n::t("character.error.missing").to_string())?;
        let block = character
            .blocks()
            .iter()
            .position(|block| block.common().is_some())
            .unwrap_or(0);
        self.open_character = Some(OpenCharacter {
            character,
            path,
            save: CharacterSave::Saved,
            block,
        });
        self.error = None;
        Ok(())
    }

    /// Create a character with a fresh id and open it.
    pub fn new_character(&mut self) -> Result<(), String> {
        let store = self
            .character_store()
            .ok_or_else(|| pw_i18n::t("home.error.open_campaign").to_string())?;
        let character = store
            .create(pw_i18n::t("character.new_name"))
            .map_err(|error| error.to_string())?;
        let id = character.id;
        self.rebuild_opened(None);
        if let Some(index) = self
            .characters
            .iter()
            .position(|entry| entry.character.id == id)
        {
            self.open_character(index)
        } else {
            Err(pw_i18n::t("character.error.missing").to_string())
        }
    }

    /// Return to the campaign's Characters tab.
    pub fn close_character(&mut self) {
        if self.open_character.take().is_some() {
            self.section = HomeSection::Characters;
            self.error = None;
        }
    }

    /// The character open in the document screen, if any.
    pub fn character(&self) -> Option<&OpenCharacter> {
        self.open_character.as_ref()
    }

    /// The open character's draft, for a field to change.
    pub fn character_mut(&mut self) -> Option<&mut OpenCharacter> {
        self.open_character.as_mut()
    }

    /// Whether a character is open.
    pub fn is_character_open(&self) -> bool {
        self.open_character.is_some()
    }

    /// The block the rail points at.
    pub fn character_block(&self) -> usize {
        self.open_character
            .as_ref()
            .map(|open| open.block)
            .unwrap_or(0)
    }

    /// Point the rail at one block.
    pub fn set_character_block(&mut self, index: usize) {
        if let Some(open) = self.open_character.as_mut() {
            if index < open.character.blocks().len() {
                open.block = index;
            }
        }
    }

    /// The character category folders under `characters/`.
    pub fn character_folders(&self) -> &[String] {
        &self.character_folders
    }

    pub fn set_character_categories_editing(&mut self, editing: bool) {
        self.character_categories_editing = editing;
        if !editing {
            self.new_character_category_open = false;
        }
    }

    pub fn toggle_character_category(&mut self, folder: Option<&str>) {
        match folder {
            None => {}
            Some(folder) => {
                if let Some(index) = self
                    .character_collapsed
                    .iter()
                    .position(|name| name == folder)
                {
                    self.character_collapsed.remove(index);
                } else {
                    self.character_collapsed.push(folder.to_string());
                }
            }
        }
    }

    pub fn is_character_collapsed(&self, folder: Option<&str>) -> bool {
        match folder {
            None => false,
            Some(folder) => self.character_collapsed.iter().any(|name| name == folder),
        }
    }

    pub fn set_new_character_category_open(&mut self, open: bool) {
        self.new_character_category_open = open;
    }

    pub fn create_character_category(&mut self, name: &str) -> Result<(), String> {
        let store = self
            .character_store()
            .ok_or_else(|| pw_i18n::t("home.error.open_campaign").to_string())?;
        store
            .create_folder(name)
            .map_err(|error| error.to_string())?;
        self.rebuild_opened(None);
        self.new_character_category_open = false;
        Ok(())
    }

    pub fn delete_character_category(&mut self, folder: &str) -> Result<(), String> {
        let store = self
            .character_store()
            .ok_or_else(|| pw_i18n::t("home.error.open_campaign").to_string())?;
        let moved = store
            .delete_folder(folder)
            .map_err(|error| error.to_string())?;
        self.rebuild_opened(None);
        self.notice = Some(pw_i18n::t_args(
            "home.character.category.deleted",
            &[("count", &moved.to_string())],
        ));
        self.notice_action = None;
        Ok(())
    }

    pub fn move_character_to_folder(
        &mut self,
        index: usize,
        folder: Option<&str>,
    ) -> Result<(), String> {
        let id = self
            .characters
            .get(index)
            .map(|entry| entry.character.id)
            .ok_or_else(|| pw_i18n::t("character.error.missing").to_string())?;
        let store = self
            .character_store()
            .ok_or_else(|| pw_i18n::t("home.error.open_campaign").to_string())?;
        store
            .move_to_folder(id, folder)
            .map_err(|error| error.to_string())?;
        self.rebuild_opened(None);
        Ok(())
    }

    pub fn move_character_in_order(&mut self, index: usize, delta: isize) -> Result<(), String> {
        let id = self
            .characters
            .get(index)
            .map(|entry| entry.character.id)
            .ok_or_else(|| pw_i18n::t("character.error.missing").to_string())?;
        let store = self
            .character_store()
            .ok_or_else(|| pw_i18n::t("home.error.open_campaign").to_string())?;
        store
            .move_in_order(id, delta)
            .map_err(|error| error.to_string())?;
        self.rebuild_opened(None);
        Ok(())
    }

    pub fn rename_character(&mut self, index: usize, name: &str) -> Result<(), String> {
        let id = self
            .characters
            .get(index)
            .map(|entry| entry.character.id)
            .ok_or_else(|| pw_i18n::t("character.error.missing").to_string())?;
        let store = self
            .character_store()
            .ok_or_else(|| pw_i18n::t("home.error.open_campaign").to_string())?;
        store.rename(id, name).map_err(|error| error.to_string())?;
        self.rebuild_opened(None);
        Ok(())
    }

    pub fn open_delete_character_confirm(&mut self, index: usize) -> bool {
        let Some(entry) = self.characters.get(index) else {
            return false;
        };
        self.confirm = Some(HomeConfirm::DeleteCharacter {
            id: entry.character.id,
            name: entry.character.name().to_string(),
        });
        self.menu = None;
        self.menu_at = None;
        self.error = None;
        true
    }

    pub fn delete_confirmed_character(&mut self) -> Result<String, String> {
        let Some(HomeConfirm::DeleteCharacter { id, name }) = self.confirm.clone() else {
            return Err(pw_i18n::t("home.error.nothing_to_delete").to_string());
        };
        let store = self
            .character_store()
            .ok_or_else(|| pw_i18n::t("home.error.open_campaign").to_string())?;
        store.delete(id).map_err(|error| error.to_string())?;
        self.confirm = None;
        self.menu = None;
        self.menu_at = None;
        // The document screen draws whatever `open_character` holds. It is
        // this character's sheet, not a copy that outlives it: keeping it
        // after the file is gone leaves a view whose next edit would write
        // the character back, and whose portrait and blocks refer to a file
        // the campaign no longer has.
        if self
            .open_character
            .as_ref()
            .is_some_and(|open| open.character.id == id)
        {
            self.open_character = None;
        }
        self.rebuild_opened(None);
        let message = pw_i18n::t_args("home.character.deleted", &[("name", &name)]);
        self.notice = Some(message.clone());
        self.notice_action = None;
        self.error = None;
        Ok(message)
    }

    /// Add an empty notes block and select it.
    pub fn character_add_notes_block(&mut self) {
        if let Some(open) = self.open_character.as_mut() {
            open.character
                .add_block(Block::new_notes(NotesBlock::default()));
            open.block = open.character.blocks().len() - 1;
            open.save = CharacterSave::Unsaved;
        }
        self.save_character();
    }

    /// Remove one block, keeping the common block.
    pub fn character_remove_block(&mut self, index: usize) {
        if let Some(open) = self.open_character.as_mut() {
            if open
                .character
                .block(index)
                .is_some_and(|block| block.common().is_some())
            {
                return;
            }
            open.character.remove_block(index);
            if open.character.blocks().is_empty() {
                open.character.ensure_common();
            }
            open.block = open
                .block
                .min(open.character.blocks().len().saturating_sub(1));
            open.save = CharacterSave::Unsaved;
        }
        self.save_character();
    }

    /// Move one block one place earlier or later.
    pub fn character_move_block(&mut self, index: usize, delta: isize) {
        if let Some(open) = self.open_character.as_mut() {
            if open.character.move_block(index, delta) {
                let target = (index as isize + delta)
                    .clamp(0, open.character.blocks().len().saturating_sub(1) as isize)
                    as usize;
                if open.block == index {
                    open.block = target;
                } else if open.block == target {
                    open.block = index;
                }
                open.save = CharacterSave::Unsaved;
            }
        }
        self.save_character();
    }

    /// A notes block resolved for drawing.
    pub fn character_notes_block_view(&self, index: usize) -> Option<CharacterNotesBlockView> {
        let open = self.open_character.as_ref()?;
        let block = open.character.block(index)?;
        let notes = block.notes()?;
        let (note_title, source, missing) = match notes.note {
            Some(id) => match self.note_index.as_ref().and_then(|index| index.note(id)) {
                Some(entry) => (
                    Some(entry.note.title.clone()),
                    render_source(
                        &entry.note.body,
                        self.note_index.as_ref().expect("an index"),
                        entry,
                    ),
                    false,
                ),
                None => (None, String::new(), true),
            },
            None => (None, String::new(), false),
        };
        Some(CharacterNotesBlockView {
            title: if notes.title.trim().is_empty() {
                note_title.clone().unwrap_or_default()
            } else {
                notes.title.clone()
            },
            note: notes.note,
            note_title,
            source,
            missing,
        })
    }

    /// Attach a campaign note to a notes block, or detach it.
    pub fn character_set_notes_block_note(&mut self, index: usize, note: Option<Uuid>) {
        if let Some(open) = self.open_character.as_mut() {
            if let Some(notes) = open.character.block_mut(index).and_then(Block::notes_mut) {
                notes.note = note;
                if notes.title.trim().is_empty() {
                    if let Some(title) = note
                        .and_then(|id| self.note_index.as_ref()?.note(id))
                        .map(|entry| entry.note.title.clone())
                    {
                        notes.title = title;
                    }
                }
                open.save = CharacterSave::Unsaved;
            }
        }
        self.save_character();
    }

    /// Close the character and open the note a notes block points at.
    pub fn open_character_note(&mut self, note: Uuid) -> Result<(), String> {
        let index = self
            .notes
            .iter()
            .position(|entry| entry.note.id == note)
            .ok_or_else(|| pw_i18n::t("character.block.notes.missing").to_string())?;
        self.close_character();
        self.set_section(HomeSection::Notes);
        self.open_note(index)
    }

    /// Save the draft, recording the reason when the write fails.
    ///
    /// A failed write leaves the draft exactly as it was; the next edit calls
    /// this again and retries. The list entry is refreshed on success so the
    /// Characters tab shows the new name and details without a rescan.
    pub fn save_character(&mut self) -> bool {
        let store = self.character_store();
        let Some(open) = self.open_character.as_mut() else {
            return false;
        };
        let Some(store) = store else {
            open.save = CharacterSave::Failed(pw_i18n::t("home.error.open_campaign").to_string());
            return false;
        };
        match store.save(&open.character) {
            Ok(path) => {
                open.path = path;
                open.save = CharacterSave::Saved;
                let saved = open.character.clone();
                if let Some(entry) = self
                    .characters
                    .iter_mut()
                    .find(|entry| entry.character.id == saved.id)
                {
                    entry.character = saved;
                }
                true
            }
            Err(error) => {
                open.save = CharacterSave::Failed(error.to_string());
                false
            }
        }
    }

    /// Change the character through one edit and save it.
    fn edit_character(&mut self, change: impl FnOnce(&mut Character)) {
        let Some(open) = self.open_character.as_mut() else {
            return;
        };
        change(&mut open.character);
        self.save_character();
    }

    /// The text a target currently holds.
    pub fn character_target_value(&self, target: CharacterTarget) -> String {
        let Some(open) = self.open_character.as_ref() else {
            return String::new();
        };
        match target {
            CharacterTarget::Name => open.character.name().to_string(),
            CharacterTarget::Description => open
                .character
                .common()
                .map(|common| common.description.clone())
                .unwrap_or_default(),
        }
    }

    /// Apply typed text to one target, then leave the draft to be saved.
    ///
    /// The screen owns the common block's name and description; a rules
    /// system's sheet belongs to an extension, so there is no other target.
    pub fn apply_character_target(
        &mut self,
        target: CharacterTarget,
        text: &str,
    ) -> Result<(), String> {
        let text = text.trim().to_string();
        let Some(open) = self.open_character.as_mut() else {
            return Ok(());
        };
        match target {
            CharacterTarget::Name => {
                if text.is_empty() {
                    return Err(pw_i18n::t("character.error.name").to_string());
                }
                open.character.set_name(text);
            }
            CharacterTarget::Description => {
                open.character.ensure_common().description = text;
            }
        }
        open.save = CharacterSave::Unsaved;
        Ok(())
    }

    /// Set a custom attribute, keeping the v1 escape hatch editable.
    pub fn character_set_attribute(&mut self, key: &str, value: &str) {
        let key = key.to_string();
        let value = value.to_string();
        self.edit_character(|character| {
            if value.is_empty() {
                character.remove_attribute(&key);
            } else {
                character.set_attribute(key, value);
            }
        });
    }

    /// Copy an image into the campaign and make it the open character's
    /// avatar.
    ///
    /// The store writes `characters/avatars/<id>.<extension>` and the common
    /// block keeps the campaign-relative reference, never an absolute path.
    /// A file that cannot be read or copied is reported and changes nothing.
    pub fn character_set_avatar(&mut self, source: &Path) -> Result<(), String> {
        let store = self
            .character_store()
            .ok_or_else(|| pw_i18n::t("home.error.open_campaign").to_string())?;
        let Some(open) = self.open_character.as_mut() else {
            return Err(pw_i18n::t("character.error.missing").to_string());
        };
        // A readable file is the first condition: a failed read leaves the
        // reference and the campaign untouched.
        std::fs::File::open(source).map_err(|error| {
            pw_i18n::t_args(
                "character.avatar.error",
                &[("reason", error.to_string().as_str())],
            )
        })?;
        store
            .set_avatar(&mut open.character, source)
            .map_err(|error| error.to_string())?;
        open.save = CharacterSave::Unsaved;
        self.save_character();
        Ok(())
    }

    /// Clear the open character's avatar reference.
    ///
    /// The image itself stays on disk: a token may still be drawing it, and
    /// deleting the character is the only action that owns the file.
    pub fn character_remove_avatar(&mut self) {
        if let Some(open) = self.open_character.as_mut() {
            open.character.set_avatar(None);
            open.save = CharacterSave::Unsaved;
        }
        self.save_character();
    }

    /// The open character's avatar as an absolute path, when it has one.
    pub fn character_avatar_path(&self) -> Option<PathBuf> {
        let open = self.open_character.as_ref()?;
        self.avatar_path_of(&open.character)
    }

    /// One character's avatar as an absolute path in the open campaign.
    pub fn avatar_path_of(&self, character: &Character) -> Option<PathBuf> {
        let avatar = character.avatar()?;
        Some(self.opened_campaign()?.path.join(avatar))
    }

    /// Add a custom attribute row.
    pub fn character_add_attribute(&mut self) {
        self.edit_character(|character| {
            let key = pw_i18n::t("character.custom_field_new").to_string();
            if character.attribute(&key).is_none() {
                character
                    .attributes_mut()
                    .push(CharacterAttribute::text(key, ""));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pw_store::library::CampaignLibrary;
    use std::path::{Path, PathBuf};

    pub(super) struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "planeweaver-character-{}-{name}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|duration| duration.as_nanos())
                    .unwrap_or(0)
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(path.join("Tomb/maps")).unwrap();
            Self(path)
        }

        pub(super) fn path(&self) -> &Path {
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

    /// A start screen over a campaign with one character on disk.
    pub(super) fn home_with_character(name: &str) -> (crate::App, TempDir) {
        let character = Character::new(Uuid::new_v4(), "Rowan");
        home_with_character_body(name, &character.id.to_string(), &character.to_json())
    }

    /// A start screen over a campaign holding one character file, byte for
    /// byte as given.
    pub(super) fn home_with_character_body(
        name: &str,
        id: &str,
        body: &str,
    ) -> (crate::App, TempDir) {
        let temp = TempDir::new(name);
        let campaign = temp.path().join("Tomb");
        std::fs::create_dir_all(campaign.join("characters")).unwrap();
        std::fs::write(campaign.join("characters").join(format!("{id}.json")), body).unwrap();
        let library = CampaignLibrary::new(
            vec![temp.path().to_path_buf()],
            temp.path().join("thumbnails"),
        );
        let mut app = crate::App::new_with_library(args(), library);
        assert!(app.home_open_campaign(0));
        (app, temp)
    }

    fn open(app: &mut crate::App) {
        assert!(app.home_open_character(0).is_ok());
        assert!(app.home_character_open());
    }

    #[test]
    fn a_new_character_opens_on_its_common_block_and_has_no_sheet() {
        let (mut app, _temp) = home_with_character("blocks-new");
        open(&mut app);
        let home = app.home().unwrap();
        let open = home.character().unwrap();
        assert_eq!(open.block, 0, "a new character opens on its common block");
        assert_eq!(open.character.blocks().len(), 1);
        assert_eq!(open.character.blocks()[0].type_name(), "common");
        assert!(open
            .character
            .blocks()
            .iter()
            .all(|block| block.type_name() != "dnd5e"));
    }

    #[test]
    fn adding_reordering_and_removing_a_block_reaches_the_file() {
        let (mut app, _temp) = home_with_character("blocks-edit");
        open(&mut app);
        let path = app.home().unwrap().character().unwrap().path.clone();
        {
            let home = app.home_mut().unwrap();
            home.character_add_notes_block();
            assert_eq!(home.character().unwrap().character.blocks().len(), 2);
            assert_eq!(home.character().unwrap().block, 1);
            assert!(home
                .character()
                .unwrap()
                .character
                .block(1)
                .unwrap()
                .notes()
                .is_some());
            home.character_move_block(1, -1);
            assert_eq!(home.character().unwrap().block, 0);
            assert_eq!(
                home.character().unwrap().character.blocks()[0].type_name(),
                "notes"
            );
            home.character_remove_block(0);
            assert_eq!(home.character().unwrap().character.blocks().len(), 1);
        }
        let body = std::fs::read_to_string(&path).unwrap();
        assert!(body.contains("\"type\": \"common\""));
        assert!(!body.contains("\"type\": \"notes\""));
    }

    #[test]
    fn a_notes_block_renders_the_note_it_points_at() {
        let (mut app, temp) = home_with_character("blocks-note");
        let campaign = temp.path().join("Tomb");
        std::fs::create_dir_all(campaign.join("notes")).unwrap();
        std::fs::write(
            campaign.join("notes/Gate.md"),
            "---\nid: 00000000-0000-0000-0000-0000000000aa\ntitle: The Gate\n---\n# The Gate\n\nThe gate is held by [[Rowan]].\n",
        )
        .unwrap();
        {
            let home = app.home_mut().unwrap();
            home.refresh_note_index();
        }
        open(&mut app);
        let note_id = app.home().unwrap().notes()[0].note.id;
        {
            let home = app.home_mut().unwrap();
            home.character_add_notes_block();
            home.character_set_notes_block_note(1, Some(note_id));
            let view = home.character_notes_block_view(1).unwrap();
            assert_eq!(view.note, Some(note_id));
            assert!(view.source.contains("The gate is held"));
            assert!(!view.missing);
        }
    }

    #[test]
    fn the_common_description_is_written_in_the_common_block() {
        let (mut app, _temp) = home_with_character("common-description");
        open(&mut app);
        let path = app.home().unwrap().character().unwrap().path.clone();
        {
            let home = app.home_mut().unwrap();
            home.apply_character_target(CharacterTarget::Description, "A quiet captain.")
                .unwrap();
            home.save_character();
        }
        let body = std::fs::read_to_string(&path).unwrap();
        assert!(body.contains("A quiet captain."));
        let reloaded = Character::from_json(&body).unwrap();
        assert_eq!(reloaded.common().unwrap().description, "A quiet captain.");
    }

    #[test]
    fn character_categories_are_real_folders_and_move_both_ways() {
        let (mut app, temp) = home_with_character("character-categories");
        let id = app.home().unwrap().characters()[0].character.id;
        {
            let home = app.home_mut().unwrap();
            home.create_character_category("Ruins").unwrap();
            home.move_character_to_folder(0, Some("Ruins")).unwrap();
            assert_eq!(home.character_folders(), &["Ruins".to_string()]);
            assert_eq!(home.characters()[0].folder.as_deref(), Some("Ruins"));
        }
        assert!(temp
            .path()
            .join("Tomb/characters/Ruins")
            .join(format!("{id}.json"))
            .is_file());
        {
            let home = app.home_mut().unwrap();
            home.delete_character_category("Ruins").unwrap();
            assert!(home.character_folders().is_empty());
            assert_eq!(home.characters()[0].folder, None);
        }
        assert!(!temp.path().join("Tomb/characters/Ruins").exists());
        assert!(temp
            .path()
            .join("Tomb/characters")
            .join(format!("{id}.json"))
            .is_file());
    }

    #[test]
    fn deleting_a_character_asks_first_and_removes_only_its_file() {
        let (mut app, temp) = home_with_character("character-delete");
        let id = app.home().unwrap().characters()[0].character.id;
        let path = temp
            .path()
            .join("Tomb/characters")
            .join(format!("{id}.json"));
        assert!(path.is_file());
        {
            let home = app.home_mut().unwrap();
            assert!(home.open_delete_character_confirm(0));
            assert!(home.confirm.is_some());
            home.delete_confirmed_character().unwrap();
            assert!(home.characters().is_empty());
            assert!(home.confirm.is_none());
        }
        assert!(!path.is_file());
    }

    #[test]
    fn deleting_the_character_whose_portrait_is_shown_closes_its_sheet() {
        let (mut app, temp) = home_with_character("delete-portrait-open");
        open(&mut app);
        let id = app.home().unwrap().characters()[0].character.id;
        let source = temp.path().join("rowan.png");
        png_at(&source);
        {
            let home = app.home_mut().unwrap();
            home.character_set_avatar(&source).unwrap();
            assert!(home.open_delete_character_confirm(0));
            home.delete_confirmed_character().unwrap();
        }
        // The sheet was a view of the deleted character: it must not survive
        // the file, or its next edit would write the character back.
        assert!(app.home().unwrap().character().is_none());
        assert!(!app.home_character_open());
        assert!(app.home().unwrap().characters().is_empty());
        assert!(!temp
            .path()
            .join("Tomb/characters")
            .join(format!("{id}.json"))
            .is_file());
        // A placed token may still draw the portrait, so the image stays.
        assert!(temp
            .path()
            .join("Tomb/characters/avatars")
            .join(format!("{id}.png"))
            .is_file());
    }

    #[test]
    fn deleting_the_character_with_the_selected_notes_block_closes_its_sheet() {
        let (mut app, _temp) = home_with_character("delete-selected-block");
        open(&mut app);
        {
            let home = app.home_mut().unwrap();
            home.character_add_notes_block();
            home.set_character_block(1);
            assert_eq!(home.character_block(), 1);
            assert!(home.open_delete_character_confirm(0));
            home.delete_confirmed_character().unwrap();
        }
        assert!(app.home().unwrap().character().is_none());
        assert_eq!(app.home().unwrap().character_block(), 0);
        assert!(app.home().unwrap().characters().is_empty());
    }

    #[test]
    fn deleting_a_character_placed_on_the_map_keeps_the_token_and_closes_its_sheet() {
        let (mut app, _temp) = home_with_character("delete-placed-token");
        open(&mut app);
        let character = app.home().unwrap().characters()[0].character.id;
        let token_id = app.home_place_character_token().unwrap();
        assert_eq!(
            app.document
                .tokens
                .iter()
                .find(|token| token.id == token_id)
                .and_then(|token| token.character),
            Some(character)
        );
        {
            let home = app.home_mut().unwrap();
            assert!(home.open_delete_character_confirm(0));
            home.delete_confirmed_character().unwrap();
        }
        assert!(app.home().unwrap().character().is_none());
        assert!(!app.home_character_open());
        // The token is the map's, not the character's: it keeps its id and
        // label, and its portrait is why the avatar file stays.
        let kept = app
            .document
            .tokens
            .iter()
            .find(|candidate| candidate.id == token_id)
            .expect("the placed token stays on the map");
        assert_eq!(kept.character, Some(character));
        assert!(app.home_place_character_token().is_err());
    }

    #[test]
    fn closing_the_campaign_closes_the_character_sheet() {
        let (mut app, _temp) = home_with_character("delete-campaign-close");
        open(&mut app);
        assert!(app.home_character_open());
        app.home_close_campaign();
        // Escape on the sheet must return to the list; it must never close
        // the campaign under a sheet that still holds one of its characters.
        assert!(app.home().unwrap().character().is_none());
    }

    #[test]
    fn renaming_a_character_keeps_its_id_and_path() {
        let (mut app, temp) = home_with_character("character-rename");
        let id = app.home().unwrap().characters()[0].character.id;
        let path = temp
            .path()
            .join("Tomb/characters")
            .join(format!("{id}.json"));
        {
            let home = app.home_mut().unwrap();
            home.rename_character(0, "Captain Rowan").unwrap();
            assert_eq!(home.characters()[0].character.id, id);
            assert_eq!(home.characters()[0].character.name(), "Captain Rowan");
        }
        assert!(path.is_file());
        let reloaded = Character::from_json(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(reloaded.name(), "Captain Rowan");
    }

    #[test]
    fn a_typed_edit_is_unsaved_until_the_save_and_then_reaches_the_file() {
        let (mut app, _temp) = home_with_character("typed");
        open(&mut app);
        let path = app.home().unwrap().character().unwrap().path.clone();
        let before = std::fs::read_to_string(&path).unwrap();
        {
            let home = app.home_mut().unwrap();
            home.apply_character_target(CharacterTarget::Name, "Captain Rowan")
                .unwrap();
            assert_eq!(
                home.character().unwrap().save,
                CharacterSave::Unsaved,
                "the draft is in memory, not on disk"
            );
        }
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
        assert!(app.home_mut().unwrap().save_character());
        assert!(std::fs::read_to_string(&path)
            .unwrap()
            .contains("Captain Rowan"));
    }

    #[test]
    fn a_failed_save_keeps_the_draft_and_the_next_edit_retries() {
        let (mut app, _temp) = home_with_character("failed");
        open(&mut app);
        let path = app.home().unwrap().character().unwrap().path.clone();
        // Make the write impossible: the characters path is a file, so the
        // store cannot create its directory.
        let directory = path.parent().unwrap().to_path_buf();
        std::fs::remove_dir_all(&directory).unwrap();
        std::fs::write(&directory, b"not a directory").unwrap();
        {
            let home = app.home_mut().unwrap();
            home.apply_character_target(CharacterTarget::Name, "Unwritten")
                .unwrap();
            assert!(!home.save_character());
            assert!(matches!(
                home.character().unwrap().save,
                CharacterSave::Failed(_)
            ));
            assert_eq!(home.character().unwrap().character.name(), "Unwritten");
        }
        // Restore the directory; the next edit retries and succeeds.
        std::fs::remove_file(&directory).unwrap();
        std::fs::create_dir_all(&directory).unwrap();
        let home = app.home_mut().unwrap();
        home.apply_character_target(CharacterTarget::Name, "Captain Unwritten")
            .unwrap();
        assert!(home.save_character());
        assert_eq!(
            home.character().unwrap().save,
            CharacterSave::Saved,
            "the retry cleared the error"
        );
        let body = std::fs::read_to_string(&path).unwrap();
        assert!(body.contains("Captain Unwritten"));
    }

    pub(super) fn png_at(path: &Path) {
        image::RgbaImage::from_raw(2, 2, vec![10; 16])
            .unwrap()
            .save(path)
            .unwrap();
    }

    #[test]
    fn choosing_an_avatar_copies_it_into_the_campaign_and_saves_the_relative_reference() {
        let (mut app, temp) = home_with_character("avatar-choose");
        open(&mut app);
        let id = app.home().unwrap().characters()[0].character.id;
        let source = temp.path().join("rowan.png");
        png_at(&source);
        let path = app.home().unwrap().character().unwrap().path.clone();
        {
            let home = app.home_mut().unwrap();
            home.character_set_avatar(&source).unwrap();
        }
        let reference = format!("characters/avatars/{id}.png");
        let character = &app.home().unwrap().character().unwrap().character;
        assert_eq!(character.avatar(), Some(reference.as_str()));
        assert!(temp.path().join("Tomb").join(&reference).is_file());
        let body = std::fs::read_to_string(&path).unwrap();
        assert!(body.contains(&reference));
        assert!(
            !body.contains(&temp.path().display().to_string()),
            "the file keeps no absolute path"
        );
        assert!(body.contains("\"format\": 3"));
    }

    #[test]
    fn an_avatar_survives_a_campaign_folder_move() {
        let (mut app, temp) = home_with_character("avatar-move");
        open(&mut app);
        let id = app.home().unwrap().characters()[0].character.id;
        let source = temp.path().join("rowan.png");
        png_at(&source);
        {
            let home = app.home_mut().unwrap();
            home.character_set_avatar(&source).unwrap();
        }
        let path = app.home().unwrap().character().unwrap().path.clone();
        let moved = temp.path().join("Crypt");
        std::fs::rename(temp.path().join("Tomb"), &moved).unwrap();
        let moved_path = moved.join("characters").join(format!("{id}.json"));
        let body = std::fs::read_to_string(&moved_path).unwrap();
        assert_ne!(path, moved_path);
        let reloaded = Character::from_json(&body).unwrap();
        let reference = reloaded.avatar().expect("the avatar survived the move");
        assert!(reference.starts_with("characters/avatars/"));
        assert!(moved.join(reference).is_file());
    }

    #[test]
    fn removing_the_avatar_clears_the_reference_and_keeps_the_file() {
        let (mut app, temp) = home_with_character("avatar-remove");
        open(&mut app);
        let id = app.home().unwrap().characters()[0].character.id;
        let source = temp.path().join("rowan.png");
        png_at(&source);
        {
            let home = app.home_mut().unwrap();
            home.character_set_avatar(&source).unwrap();
            home.character_remove_avatar();
        }
        let reference = format!("characters/avatars/{id}.png");
        let character = &app.home().unwrap().character().unwrap().character;
        assert_eq!(character.avatar(), None);
        assert!(
            temp.path().join("Tomb").join(&reference).is_file(),
            "the image itself is not deleted"
        );
        let path = app.home().unwrap().character().unwrap().path.clone();
        let body = std::fs::read_to_string(&path).unwrap();
        assert!(!body.contains("avatars/"));
    }

    #[test]
    fn an_unreadable_avatar_changes_nothing() {
        let (mut app, temp) = home_with_character("avatar-unreadable");
        open(&mut app);
        let missing = temp.path().join("not-there.png");
        let home = app.home_mut().unwrap();
        assert!(home.character_set_avatar(&missing).is_err());
        assert_eq!(home.character().unwrap().character.avatar(), None);
    }

    #[test]
    fn choosing_an_avatar_feeds_the_token_place_on_map_creates() {
        let (mut app, temp) = home_with_character("avatar-token");
        open(&mut app);
        let source = temp.path().join("rowan.png");
        png_at(&source);
        {
            let home = app.home_mut().unwrap();
            home.character_set_avatar(&source).unwrap();
        }
        let id = app.home_place_character_token().unwrap();
        let token = app
            .document
            .tokens
            .iter()
            .find(|token| token.id == id)
            .expect("the token was placed");
        assert!(token.image.is_some(), "the token draws the avatar");
    }

    #[test]
    fn placing_a_character_token_links_the_id_name_and_avatar() {
        let (mut app, _temp) = home_with_character("token");
        open(&mut app);
        let id = app.home_place_character_token().unwrap();
        let token = app
            .document
            .tokens
            .iter()
            .find(|token| token.id == id)
            .expect("the token was placed");
        let character = &app.home().unwrap().character().unwrap().character;
        assert_eq!(token.character, Some(character.id));
        assert_eq!(token.label, character.name());
        assert_eq!(token.image, character.avatar_asset());
    }
}

#[cfg(test)]
mod section_tests {
    use super::*;

    #[test]
    fn a_dnd5e_block_is_read_only_and_survives_open_edit_and_save_byte_for_byte() {
        let body = r#"{
            "format": 3,
            "id": "00000000-0000-0000-0000-000000000001",
            "blocks": [
                { "id": "00000000-0000-0000-0000-000000000002", "type": "common", "data": { "name": "Rowan" } },
                {
                    "id": "00000000-0000-0000-0000-000000000003",
                    "type": "dnd5e",
                    "title": "D&D 5e",
                    "data": {
                        "zeta": { "nested": [1, 2, 3] },
                        "abilities": { "dexterity": 16, "charisma": 8 },
                        "ruleset": "dnd5e-2014"
                    }
                }
            ]
        }"#;
        // The file as the app would have written it, so bytes are comparable.
        let canonical = Character::from_json(body).unwrap().to_json();
        let (mut app, _temp) = super::tests::home_with_character_body(
            "sheet-kept",
            "00000000-0000-0000-0000-000000000001",
            &canonical,
        );
        assert!(app.home_open_character(0).is_ok());
        let path = app.home().unwrap().character().unwrap().path.clone();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), canonical);
        {
            let home = app.home().unwrap();
            let block = home.character().unwrap().character.block(1).unwrap();
            assert_eq!(block.type_name(), "dnd5e");
            assert!(block.title == "D&D 5e");
            assert!(!block.is_known(), "the sheet is not this build's to edit");
        }
        {
            let home = app.home_mut().unwrap();
            home.apply_character_target(CharacterTarget::Name, "Rowan the Quick")
                .unwrap();
            assert!(home.save_character());
        }
        let after = std::fs::read_to_string(&path).unwrap();
        let expected = canonical.replace("\"name\": \"Rowan\"", "\"name\": \"Rowan the Quick\"");
        assert_eq!(after, expected, "only the common name changed");

        // A portrait edit is another common-block edit; the opaque block's
        // bytes, key order included, are still what they were.
        let before: serde_json::Value = serde_json::from_str(&after).unwrap();
        let source = _temp.path().join("rowan.png");
        super::tests::png_at(&source);
        {
            let home = app.home_mut().unwrap();
            home.character_set_avatar(&source).unwrap();
        }
        let with_avatar = std::fs::read_to_string(&path).unwrap();
        let written: serde_json::Value = serde_json::from_str(&with_avatar).unwrap();
        assert_eq!(
            written["blocks"][0]["data"]["avatar"],
            format!("characters/avatars/{}.png", written["id"].as_str().unwrap()).as_str()
        );
        assert_eq!(
            serde_json::to_string(&written["blocks"][1]).unwrap(),
            serde_json::to_string(&before["blocks"][1]).unwrap(),
            "the D&D block did not change"
        );
    }

    #[test]
    fn a_v1_avatar_survives_the_migration_to_format_three() {
        let body = r#"{
            "id": "00000000-0000-0000-0000-000000000001",
            "name": "Old Rowan",
            "avatar": "characters/avatars/00000000-0000-0000-0000-000000000001.png"
        }"#;
        let (mut app, temp) = super::tests::home_with_character_body(
            "avatar-v1",
            "00000000-0000-0000-0000-000000000001",
            body,
        );
        assert!(app.home_open_character(0).is_ok());
        {
            let home = app.home_mut().unwrap();
            home.apply_character_target(CharacterTarget::Description, "Migrated.")
                .unwrap();
            assert!(home.save_character());
        }
        let path = temp
            .path()
            .join("Tomb/characters/00000000-0000-0000-0000-000000000001.json");
        let written = std::fs::read_to_string(path).unwrap();
        assert!(written.contains("\"format\": 3"));
        let reloaded = Character::from_json(&written).unwrap();
        assert_eq!(
            reloaded.avatar(),
            Some("characters/avatars/00000000-0000-0000-0000-000000000001.png")
        );
    }

    #[test]
    fn the_app_offers_no_way_to_add_a_dnd5e_block() {
        let (mut app, _temp) = super::tests::home_with_character("no-sheet");
        assert!(app.home_open_character(0).is_ok());
        let home = app.home_mut().unwrap();
        home.character_add_notes_block();
        assert_eq!(
            home.character()
                .unwrap()
                .character
                .blocks()
                .iter()
                .filter(|block| block.type_name() == "dnd5e")
                .count(),
            0
        );
    }
}
