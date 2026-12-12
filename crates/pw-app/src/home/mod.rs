//! The start screen: the campaigns, the open one's maps, characters and
//! notes, and the actions.
//!
//! An ordinary run has no map to show yet, so the application opens on this
//! screen instead of on the sample map. A campaign is a project: the library
//! finds them all, the screen points at one, and at most one is open in a
//! window. Opening it shows its maps, characters and notes; opening a map is
//! the transition to the editor, which then behaves exactly as it did before.
//!
//! The campaign model is the library's own ([`pw_store::library`]): discovery,
//! metadata-only scanning, the 320 px thumbnail cache and the import rules.
//! Characters and notes are [`pw_store::characters`] and [`pw_store::notes`],
//! read once when a campaign opens. Nothing here scans a directory a second
//! time or writes a map's session. What this module adds is the state a screen
//! needs: which campaigns exist, which one the list points at, which one is
//! open, the open campaign's characters and notes, the new-campaign form, and
//! the system file dialog's request.
//!
//! # The screen is a mode, not a second application
//!
//! [`Screen`] is the application deciding whether the window is the start
//! screen or the editor. The document is still built in both cases, so the
//! app's own methods keep working for tests and for a shell; what changes is
//! that the start screen has no input path to the fog. The shell does not
//! register the pointer on the map while it is up, and [`crate::App::handle_key`]
//! sends every key to [`crate::App::handle_home_key`], which knows only the
//! arrows and Tab, Enter, the screen's actions and their keys, the form in
//! front, and quitting. No tool key, no stroke and no publish reaches the
//! document until a map has been opened.
//!
//! # The system dialog chooses paths
//!
//! There is no folder browser and no folder text field on the screen itself.
//! Importing and the form ask the shell for a [`PathRequest`]; the shell opens
//! the operating system's own dialog and sends back "a path was chosen",
//! "the dialog was cancelled" or "the dialog could not open". Only the last
//! case shows a typed field, as a plain fallback. The result is applied here,
//! so a chosen folder imports and a chosen image opens without a window.

use crate::*;
use std::path::{Path, PathBuf};

use pw_store::characters::{CharacterEntry, CharacterStore};
use pw_store::library::{
    default_roots, default_thumbnail_dir, import_into_campaign, is_image_path, Campaign,
    CampaignLibrary, ImportReport, LibraryConfig, LibraryIndex, MapEntry, Thumbnail,
};
use pw_store::notes::{NoteEntry, NoteIndex, NoteStore};

pub(crate) mod categories;
mod character;
mod form;
mod icon;
pub(crate) mod note;
mod notes_view;
mod path;
mod screen;

pub use categories::ordered_folders;

pub use icon::{
    campaign_icon_preset, clear_icon, has_icon, icon_file, icon_path, icon_svg_path, set_icon,
    set_preset_icon, CampaignIconPreset, CAMPAIGN_ICON_PRESETS,
};

pub use character::{CharacterNotesBlockView, CharacterSave, CharacterTarget, OpenCharacter};
pub use form::{validate_campaign_name, CampaignForm};
pub use note::{NoteMode, NoteMove, NoteRow, NoteSave, OpenNote};
pub use notes_view::{NoteOpen, NotePreferences, NoteView};
pub use path::{PathKind, PathRequest, PathState, PathTarget};

/// Which screen the application is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    /// The campaigns and their maps, with import; nothing is painted.
    Home,
    /// A map, with the chrome the desktop client has always drawn.
    Editor,
}

/// One map card's place in the start screen's flat list.
///
/// The screen groups maps under their campaign, but the keyboard moves through
/// one list so that an arrow key always has exactly one next card. The row
/// says which campaign and which map it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HomeRow {
    pub campaign: usize,
    pub map: usize,
}

/// Which of the open campaign's collections the screen is showing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HomeSection {
    /// The campaign's maps, as preview cards.
    #[default]
    Maps,
    /// The people in the campaign.
    Characters,
    /// The campaign's written notes.
    Notes,
    /// The pictures, animations and video the campaign shows to the players.
    Media,
}

impl HomeSection {
    /// The sections in the order the tab row draws them.
    pub const ALL: [Self; 4] = [Self::Maps, Self::Characters, Self::Notes, Self::Media];

    /// The one-word name the tab and the heading use.
    pub fn label(self) -> &'static str {
        match self {
            Self::Maps => pw_i18n::t("home.section.maps"),
            Self::Characters => pw_i18n::t("home.section.characters"),
            Self::Notes => pw_i18n::t("home.section.notes"),
            Self::Media => pw_i18n::t("home.section.media"),
        }
    }

    /// The next section, wrapping at both ends.
    pub fn step(self, delta: isize) -> Self {
        let all = Self::ALL;
        let index = all.iter().position(|section| *section == self).unwrap_or(0) as isize;
        all[(index + delta).rem_euclid(all.len() as isize) as usize]
    }
}

/// Which group of the start screen has the keyboard.
///
/// The screen is one focusable surface, as the rest of the shell is: these
/// groups are what the arrows move through, and the group's selected row is
/// the accessibility tree's active descendant. Tab and Shift+Tab step
/// between them in drawing order.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HomeFocus {
    /// The top bar's Settings and New campaign controls.
    Actions,
    /// The campaign list on the left.
    #[default]
    Campaigns,
    /// The Maps / Characters / Notes tabs.
    Sections,
    /// The map cards of the open campaign.
    Cards,
}

/// Which overflow menu is open over the start screen.
///
/// A menu is not a modal: a press outside dismisses it, and the row it
/// belongs to is still visible behind it. The index is the list it was opened
/// from, so every item acts on the campaign or map the DM pointed at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HomeMenu {
    /// A campaign row's menu.
    Campaign { index: usize },
    /// One map card's menu.
    Map { row: HomeRow },
    /// One character row's menu.
    Character { index: usize },
    /// One note row's menu.
    Note { index: usize },
    /// One note folder's menu: the row it is drawn on.
    Folder { row: usize },
    /// One category header's menu, by its place in the section's order.
    Category {
        section: CategorySection,
        index: usize,
    },
}

/// What the start screen is asking the DM to confirm.
///
/// These confirmations are the screen's only destructive actions. A map goes
/// to the campaign's own trash and can be restored; a campaign goes to the
/// system's trash, and the screen says so with the folder's own path. A
/// folder's notes are not deleted with it: they move up one level, and the
/// confirmation says so before anything moves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HomeConfirm {
    /// Move one map into the campaign's trash.
    DeleteMap {
        campaign: PathBuf,
        path: PathBuf,
        name: String,
    },
    /// Delete a whole campaign directory, gated on its typed name.
    DeleteCampaign {
        campaign: PathBuf,
        name: String,
        typed: String,
    },
    /// Delete one character file after a confirmation.
    DeleteCharacter { id: uuid::Uuid, name: String },
    /// Move one note's file to the campaign's notes trash.
    DeleteNote {
        campaign: PathBuf,
        relative_path: String,
        title: String,
    },
    /// Remove one note folder, moving its contents up a level first.
    DeleteFolder {
        campaign: PathBuf,
        path: String,
        count: usize,
    },
}

impl HomeConfirm {
    /// Whether this is the whole-campaign confirmation.
    pub fn is_delete_campaign(&self) -> bool {
        matches!(self, Self::DeleteCampaign { .. })
    }

    /// The campaign the confirmation acts on.
    pub fn campaign(&self) -> &Path {
        match self {
            Self::DeleteMap { campaign, .. }
            | Self::DeleteCampaign { campaign, .. }
            | Self::DeleteNote { campaign, .. }
            | Self::DeleteFolder { campaign, .. } => campaign,
            Self::DeleteCharacter { .. } => Path::new(""),
        }
    }

    /// The character a character delete acts on, when this is one.
    pub fn character_id(&self) -> Option<uuid::Uuid> {
        match self {
            Self::DeleteCharacter { id, .. } => Some(*id),
            _ => None,
        }
    }

    /// The note a note delete acts on, when this is one.
    pub fn note_relative_path(&self) -> Option<&str> {
        match self {
            Self::DeleteNote { relative_path, .. } => Some(relative_path),
            _ => None,
        }
    }

    /// The folder a folder delete acts on, when this is one.
    pub fn folder_path(&self) -> Option<&str> {
        match self {
            Self::DeleteFolder { path, .. } => Some(path),
            _ => None,
        }
    }

    /// The map a map delete acts on, when this is one.
    pub fn map_path(&self) -> Option<&Path> {
        match self {
            Self::DeleteMap { path, .. } => Some(path),
            Self::DeleteCampaign { .. }
            | Self::DeleteCharacter { .. }
            | Self::DeleteNote { .. }
            | Self::DeleteFolder { .. } => None,
        }
    }

    /// What the DM has typed into the name field.
    pub fn typed(&self) -> &str {
        match self {
            Self::DeleteCampaign { typed, .. } => typed,
            Self::DeleteMap { .. }
            | Self::DeleteCharacter { .. }
            | Self::DeleteNote { .. }
            | Self::DeleteFolder { .. } => "",
        }
    }

    /// Record the typed name. Only the campaign confirmation has a field.
    pub fn set_typed(&mut self, text: &str) {
        if let Self::DeleteCampaign { typed, .. } = self {
            *typed = text.to_string();
        }
    }

    /// Whether the typed name equals the campaign's, exactly.
    ///
    /// The delete button is disabled until this is true; the comparison
    /// trims only the field's surrounding whitespace, never the campaign's
    /// own name.
    pub fn typed_matches(&self) -> bool {
        match self {
            Self::DeleteCampaign { name, typed, .. } => typed.trim() == name,
            Self::DeleteMap { .. }
            | Self::DeleteCharacter { .. }
            | Self::DeleteNote { .. }
            | Self::DeleteFolder { .. } => true,
        }
    }
}

/// An operation a notice can take back.
///
/// A notice is a sentence on the screen; this is the same notice with the one
/// action the disk can genuinely reverse. It travels beside `notice`, so a
/// window can offer Undo without knowing which method wrote the sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoticeAction {
    /// Put a map back from the campaign's trash.
    RestoreMap { campaign: Campaign, entry: String },
    /// Put a map back where it was before a move between categories.
    MoveMap {
        path: PathBuf,
        folder: Option<String>,
    },
    /// Put a note back where it was before a move between folders.
    MoveNote {
        relative_path: String,
        folder: Option<String>,
    },
    /// Put a deleted note's file back from the notes trash.
    RestoreNote { trashed: PathBuf, original: PathBuf },
    /// Put a deleted media item back from the campaign's media trash.
    RestoreMedia { campaign: PathBuf, id: String },
    /// Put a media item back in the folder it came from.
    MoveMedia {
        campaign: PathBuf,
        relative: String,
        folder: Option<String>,
    },
}

/// The rename form's draft, opened from one campaign.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CampaignRename {
    /// The campaign being renamed.
    pub campaign: PathBuf,
    /// What the DM has typed.
    pub name: String,
    /// The last validation or filesystem error, shown in the form.
    pub error: Option<String>,
}

/// Which list an item rename belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenameTarget {
    Character,
    Note,
    Map,
    /// A note folder, named by its row in the tree.
    Folder,
    /// A category folder of the Maps or Characters tab.
    Category,
}

/// The inline rename form for a character, a note or a note folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemRename {
    pub target: RenameTarget,
    /// The item's place in `characters()`, `notes()` or the tree's rows.
    pub index: usize,
    /// Its path under `notes/`, for a note or a folder, or its name for a
    /// category.
    pub relative_path: String,
    /// The map file, for a map.
    pub path: Option<PathBuf>,
    /// Which tab's categories a category rename acts on.
    pub section: Option<CategorySection>,
    /// What the DM has typed.
    pub name: String,
    pub error: Option<String>,
}

/// Which collection's categories a shared control acts on.
///
/// The Maps and Characters tabs group their cards and rows under real folders
/// with the same rules: a header folds, a drag reorders, the menu renames,
/// moves and deletes, and deleting a category moves its contents up. The one
/// enum keeps the two sections from growing two versions of that rule.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CategorySection {
    /// A folder directly under the campaign's `maps/`.
    #[default]
    Maps,
    /// A folder directly under the campaign's `characters/`.
    Characters,
}

impl CategorySection {
    /// Which collection the section's cards are in.
    pub fn label(self) -> &'static str {
        match self {
            Self::Maps => pw_i18n::t("home.section.maps"),
            Self::Characters => pw_i18n::t("home.section.characters"),
        }
    }
}

/// One section's category view: the state the header, the drag and the menu
/// share.
///
/// A category is a folder on disk; this is only how the tab shows it. The
/// state is kept per section so switching tabs never folds one collection's
/// groups because the other was left folded.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CategoryView {
    /// Whether edit mode is on: drag grips, delete controls and the
    /// new-category form.
    pub editing: bool,
    /// Whether the top-level group is folded away.
    pub all_collapsed: bool,
    /// The category folders folded away, by name.
    pub collapsed: Vec<String>,
    /// Whether the inline new-category field is showing.
    pub new_open: bool,
}

impl CategoryView {
    /// Turn category editing on or off. Off closes the new-category field.
    pub fn set_editing(&mut self, editing: bool) {
        self.editing = editing;
        if !editing {
            self.new_open = false;
        }
    }

    /// Fold or unfold one category, or the top-level group.
    pub fn toggle(&mut self, folder: Option<&str>) {
        match folder {
            None => self.all_collapsed = !self.all_collapsed,
            Some(folder) => {
                if let Some(index) = self.collapsed.iter().position(|name| name == folder) {
                    self.collapsed.remove(index);
                } else {
                    self.collapsed.push(folder.to_string());
                }
            }
        }
    }

    /// Whether a category is folded away.
    pub fn is_collapsed(&self, folder: Option<&str>) -> bool {
        match folder {
            None => self.all_collapsed,
            Some(folder) => self.collapsed.iter().any(|name| name == folder),
        }
    }

    /// Show or hide the new-category field.
    pub fn set_new_open(&mut self, open: bool) {
        self.new_open = open;
    }
}

/// The start screen's state.
pub struct HomeState {
    /// The campaign model: roots, index and thumbnail cache.
    pub library: CampaignLibrary,
    /// What the last scan found.
    pub index: LibraryIndex,
    /// The campaign that is open, by the path the scan found.
    ///
    /// A campaign is a project: at most one is open in a window, and its
    /// maps, characters and notes are what the screen shows. `None` is the
    /// list on its own, where a map can still be opened from a file.
    pub opened: Option<PathBuf>,
    /// Which of the open campaign's collections is showing.
    pub section: HomeSection,
    /// Which group has the keyboard's arrows.
    pub focus: HomeFocus,
    /// The campaign the campaign list is pointing at, when it points at one.
    ///
    /// A cold start and a return from a closed campaign leave the list with
    /// nothing selected: the rail is a list of projects, not a restore of the
    /// last session, and the empty list must not pretend the DM chose a row.
    /// Opening a campaign selects it while it is open; the arrows select a
    /// row to open, and a press selects the row it opens.
    pub campaign_selection: Option<usize>,
    /// Every map of the open campaign, in display order, for the keyboard.
    pub rows: Vec<HomeRow>,
    /// Which row the keyboard is on.
    pub selection: usize,
    /// The open campaign's characters, read once when it opens.
    pub characters: Vec<CharacterEntry>,
    /// The character category folders under `characters/`, in display order.
    pub character_folders: Vec<String>,
    /// The open campaign's notes, read once when it opens.
    pub notes: Vec<NoteEntry>,
    /// The folder an old-style import call reads, kept for callers that
    /// already had one; the screen itself has no field for it.
    pub import_source: String,
    /// What the last import or creation did, for the screen to say.
    pub notice: Option<String>,
    /// The one action that notice can take back, when there is one.
    pub notice_action: Option<NoticeAction>,
    /// What went wrong: a configuration file, a scan or an import.
    pub error: Option<String>,
    /// Whether the new-campaign form is in front.
    pub form_open: bool,
    /// The system dialog the shell was asked to open, if one is out or its
    /// typed fallback is showing.
    pub path: Option<PathRequest>,
    /// The new-campaign draft. It outlives a dialog the form opens, so
    /// choosing the maps folder returns to the same form.
    pub form: CampaignForm,
    /// Which overflow menu is open, when one is.
    pub menu: Option<HomeMenu>,
    /// Where the pointer was when the menu opened, in window coordinates.
    ///
    /// A menu opened from the pointer belongs under the pointer; one opened
    /// from the keyboard has no pointer to follow and the shell anchors it to
    /// the row or card it belongs to.
    pub menu_at: Option<(f32, f32)>,
    /// The confirmation in front, when one is.
    pub confirm: Option<HomeConfirm>,
    /// The rename form's draft, when it is in front.
    pub rename: Option<CampaignRename>,
    /// The character or note rename form, when it is in front.
    pub item_rename: Option<ItemRename>,
    /// The campaign whose icon dialog is in front.
    pub icon_picker: Option<usize>,
    /// Why the last preset could not be written, inside the dialog.
    pub icon_picker_error: Option<String>,
    /// The campaign whose directory the last scan could not find.
    ///
    /// It is kept instead of silently closing the campaign: the screen names
    /// what disappeared, and the rail keeps the row so the DM can see which
    /// one it was. A scan that finds it again clears this.
    pub missing_campaign: Option<PathBuf>,
    /// Which top-bar action the keyboard is on: 0 Settings, 1 New campaign.
    pub action: usize,
    /// The next dialog request's id, so a late answer from an old dialog is
    /// ignored instead of acting on a newer request.
    next_path_id: u64,
    /// How many times the refresh control was pressed. The number keys the
    /// spin animation, so a new press starts a new one.
    pub refresh_count: u64,
    /// The Maps tab's category view: edit mode, folds and the new field.
    pub map_categories: CategoryView,
    /// The Characters tab's category view, with the same rules.
    pub character_categories: CategoryView,
    /// The open campaign's map category folders, in display order. Read once
    /// per scan, not once per frame.
    pub ordered_folders: Vec<String>,
    /// The character open in the document screen, if any.
    pub open_character: Option<OpenCharacter>,
    /// The note open in the Notes tab, if any.
    pub open_note: Option<OpenNote>,
    /// The campaign's notes and their resolved references.
    pub note_index: Option<NoteIndex>,
    /// The note the Notes list is pointing at.
    pub note_selection: usize,
    /// How the Notes tab lays its notes out: rows or preview cards.
    pub note_view: NoteView,
    /// How many presses a note row takes to open.
    pub note_open: NoteOpen,
    /// Where those choices are remembered, so a change writes the same file
    /// the start-up read.
    pub note_view_path: Option<PathBuf>,
    /// The note folders folded away, by path under `notes/`.
    pub collapsed_note_folders: Vec<String>,
    /// The folder the Notes tab is showing, relative to `notes/`; `None` is
    /// the top level. A file manager advances into a folder instead of
    /// folding it, and this is where it stands.
    pub note_folder: Option<String>,
    /// The note being moved by the internal path picker, when one is.
    pub note_move: Option<NoteMove>,
    /// The new-folder field's draft, when it is open.
    pub note_new_folder: Option<String>,
    /// Why the last folder or move action failed, under the field that asked.
    pub note_folder_error: Option<String>,
}

impl HomeState {
    /// The state for a library, scanned once.
    pub fn new(library: CampaignLibrary) -> Self {
        let note_path = notes_view::notes_view_path();
        let note_preferences = note_path
            .as_deref()
            .map(notes_view::load)
            .unwrap_or_default();
        let mut home = Self {
            library,
            index: LibraryIndex::default(),
            opened: None,
            section: HomeSection::Maps,
            focus: HomeFocus::Campaigns,
            campaign_selection: None,
            rows: Vec::new(),
            selection: 0,
            characters: Vec::new(),
            character_folders: Vec::new(),
            notes: Vec::new(),
            import_source: String::new(),
            notice: None,
            notice_action: None,
            error: None,
            form_open: false,
            path: None,
            form: CampaignForm::default(),
            menu: None,
            menu_at: None,
            confirm: None,
            rename: None,
            item_rename: None,
            icon_picker: None,
            icon_picker_error: None,
            missing_campaign: None,
            action: 0,
            next_path_id: 0,
            refresh_count: 0,
            map_categories: CategoryView::default(),
            character_categories: CategoryView::default(),
            ordered_folders: Vec::new(),
            open_character: None,
            open_note: None,
            note_index: None,
            note_selection: 0,
            note_view: note_preferences.view,
            note_open: note_preferences.open,
            note_view_path: note_path,
            collapsed_note_folders: Vec::new(),
            note_folder: None,
            note_move: None,
            note_new_folder: None,
            note_folder_error: None,
        };
        home.refresh();
        home
    }

    /// The library the environment selects, or the defaults with the
    /// configuration error kept for the screen to show.
    pub fn load() -> Self {
        match LibraryConfig::load() {
            Ok(config) => Self::new(CampaignLibrary::from_config(&config)),
            Err(error) => {
                let mut home = Self::new(CampaignLibrary::new(
                    default_roots(),
                    default_thumbnail_dir(),
                ));
                home.error = Some(error.to_string());
                home
            }
        }
    }

    /// Scan the roots again because the DM pressed the refresh control.
    ///
    /// The count is what the shell keys the spin animation on: a scan that
    /// happens for another reason (an import, a rename) does not spin.
    pub fn refresh_pressed(&mut self) {
        self.refresh_count = self.refresh_count.wrapping_add(1);
        self.refresh();
    }

    /// Scan the roots again and rebuild the flat row list.
    ///
    /// The selection stays on the map it was on when that map is still in the
    /// list: opening a library that just gained maps must not move the
    /// keyboard somewhere else.
    pub fn refresh(&mut self) {
        let previous_map = self.selected_path().map(Path::to_path_buf);
        let opened = self.opened.clone();
        self.index = self.library.scan();
        // The campaign stays open across a scan: it is the same project, even
        // when a map was imported into it or a folder disappeared from it. A
        // campaign the scan no longer finds is kept as `missing_campaign`,
        // not silently closed: the screen says its folder is gone and the
        // rail keeps the row, so the DM can see which one it was.
        if let Some(path) = opened {
            match self.campaign_position(&path) {
                Some(index) => {
                    self.opened = Some(self.index.campaigns[index].path.clone());
                    self.missing_campaign = None;
                }
                None => {
                    self.opened = Some(path.clone());
                    self.missing_campaign = Some(path);
                }
            }
        }
        if self.index.campaigns.is_empty() {
            self.campaign_selection = None;
        } else if let Some(index) = self.campaign_selection {
            self.campaign_selection = Some(index.min(self.index.campaigns.len() - 1));
        }
        self.rebuild_opened(previous_map.as_deref());
    }

    /// Where a campaign with this path sits in the scan.
    ///
    /// The exact comparison comes first because an open campaign always
    /// keeps the path the scan found; canonicalising is only the fallback
    /// for a caller that brought its own spelling.
    fn campaign_position(&self, path: &Path) -> Option<usize> {
        self.index
            .campaigns
            .iter()
            .position(|campaign| campaign.path == path)
            .or_else(|| {
                self.index
                    .campaigns
                    .iter()
                    .position(|campaign| same_path(&campaign.path, path))
            })
    }

    /// Rebuild the open campaign's lists from the current scan.
    ///
    /// The map list, the characters and the notes all belong to the open
    /// campaign. Characters and notes are read here, once per open or
    /// refresh, not on every frame: a note index parses every Markdown file
    /// in the campaign, which is the editor's job, not the frame's.
    fn rebuild_opened(&mut self, keep_map: Option<&Path>) {
        self.rows.clear();
        self.characters.clear();
        self.character_folders.clear();
        self.notes.clear();
        self.ordered_folders.clear();
        let Some(index) = self.opened_index() else {
            self.selection = 0;
            // A sheet belongs to the campaign that owns its file. Without
            // that campaign it is a view of nothing, and its edits would
            // write the character into whichever campaign opened next.
            self.open_character = None;
            return;
        };
        let map_count = self.index.campaigns[index].maps.len();
        for map in 0..map_count {
            self.rows.push(HomeRow {
                campaign: index,
                map,
            });
        }
        if let Some(previous) = keep_map {
            if let Some(position) = self.rows.iter().position(|row| {
                self.map(*row)
                    .is_some_and(|map| same_path(&map.path, previous))
            }) {
                self.selection = position;
            }
        }
        if self.selection >= self.rows.len() {
            self.selection = self.rows.len().saturating_sub(1);
        }
        // Read the two collections once, at open and refresh time. Cloning
        // the scan entry keeps the borrow short and out of the fields being
        // written; a campaign is a handful of paths, not the files.
        let campaign = self.index.campaigns[index].clone();
        let character_scan = CharacterStore::from_campaign(&campaign).scan();
        self.characters = character_scan.characters;
        self.character_folders =
            categories::ordered_character_folders(&campaign, &character_scan.folders);
        // The open sheet is one character in this list. A scan that no
        // longer finds it (the file was deleted outside this screen, or the
        // list was rebuilt after the deletion) closes the sheet instead of
        // leaving a view whose file is gone.
        if self.open_character.as_ref().is_some_and(|open| {
            !self
                .characters
                .iter()
                .any(|entry| entry.character.id == open.character.id)
        }) {
            self.open_character = None;
        }
        let note_index = NoteStore::from_campaign(&campaign).index();
        self.notes = note_index.notes.clone();
        self.note_index = Some(note_index);
        self.reconcile_note_folder();
        self.clamp_note_selection();
        self.ordered_folders = categories::ordered_folders(&campaign);
    }

    /// The campaigns, in the library's display order.
    pub fn campaigns(&self) -> &[Campaign] {
        &self.index.campaigns
    }

    /// How many maps the open campaign lists.
    pub fn map_count(&self) -> usize {
        self.rows.len()
    }

    /// How many maps the whole library holds, open campaign or not.
    pub fn total_map_count(&self) -> usize {
        self.index.campaigns.iter().map(Campaign::map_count).sum()
    }

    /// The open campaign, when one is.
    pub fn opened_campaign(&self) -> Option<&Campaign> {
        self.opened_index()
            .map(|index| &self.index.campaigns[index])
    }

    /// Where the open campaign sits in the list, when one is open.
    pub fn opened_index(&self) -> Option<usize> {
        let path = self.opened.as_deref()?;
        self.campaign_position(path)
    }

    /// Whether a campaign is open.
    pub fn is_campaign_open(&self) -> bool {
        self.opened_index().is_some()
    }

    /// The campaign the list is pointing at, when it points at one.
    pub fn selected_campaign(&self) -> Option<&Campaign> {
        self.campaign_selection
            .and_then(|index| self.index.campaigns.get(index))
    }

    /// Open one campaign: its maps, characters and notes become the screen.
    ///
    /// Opening another campaign replaces the first; nothing is written and
    /// no editor state is touched, so switching is free.
    pub fn open_campaign(&mut self, index: usize) -> bool {
        let Some(campaign) = self.index.campaigns.get(index) else {
            return false;
        };
        let path = campaign.path.clone();
        let changed = self.opened.as_deref() != Some(path.as_path());
        self.opened = Some(path);
        self.missing_campaign = None;
        self.menu = None;
        self.menu_at = None;
        self.confirm = None;
        self.rename = None;
        self.item_rename = None;
        self.icon_picker = None;
        self.icon_picker_error = None;
        self.campaign_selection = Some(index);
        self.reset_category_view();
        if changed {
            self.section = HomeSection::Maps;
            self.selection = 0;
            self.note_folder = None;
            self.note_selection = 0;
            // A copied campaign can reuse a character's id. The sheet still
            // belongs to the campaign that was open when it was opened.
            self.open_character = None;
        }
        self.rebuild_opened(None);
        self.focus = if self.rows.is_empty() || self.section != HomeSection::Maps {
            HomeFocus::Sections
        } else {
            HomeFocus::Cards
        };
        self.error = None;
        true
    }

    /// Open the campaign the list is pointing at, if it points at one.
    pub fn open_selected_campaign(&mut self) -> bool {
        self.campaign_selection
            .is_some_and(|index| self.open_campaign(index))
    }

    /// Close the open campaign and return to the list.
    pub fn close_campaign(&mut self) {
        if self.opened.take().is_none() {
            return;
        }
        self.missing_campaign = None;
        self.menu = None;
        self.menu_at = None;
        self.confirm = None;
        self.rename = None;
        self.item_rename = None;
        self.icon_picker = None;
        self.icon_picker_error = None;
        self.rows.clear();
        self.characters.clear();
        self.notes.clear();
        self.open_character = None;
        self.open_note = None;
        self.note_index = None;
        self.note_selection = 0;
        self.collapsed_note_folders.clear();
        self.note_folder = None;
        self.note_move = None;
        self.note_new_folder = None;
        self.note_folder_error = None;
        self.selection = 0;
        self.section = HomeSection::Maps;
        self.focus = HomeFocus::Campaigns;
        // A return to the library is a fresh list: no row is selected, so
        // the start screen never looks like the campaign is still open.
        self.campaign_selection = None;
        self.error = None;
        self.reset_category_view();
    }

    /// Fold both tabs' category views back to their resting state.
    fn reset_category_view(&mut self) {
        self.map_categories = CategoryView::default();
        self.character_categories = CategoryView::default();
    }

    /// Which collection the open campaign is showing.
    pub fn section(&self) -> HomeSection {
        self.section
    }

    /// Show one of the open campaign's collections.
    ///
    /// The map cards are the only focusable content, so leaving the Maps tab
    /// takes the arrows off them; the tabs have the group instead.
    pub fn set_section(&mut self, section: HomeSection) {
        self.section = section;
        // Maps and Media both draw a keyboard list, so each keeps the card
        // group's arrows; the other tabs own only their header.
        if section != HomeSection::Maps
            && section != HomeSection::Media
            && self.focus == HomeFocus::Cards
        {
            self.focus = HomeFocus::Sections;
        }
    }

    /// Move to the next or previous collection.
    pub fn move_section(&mut self, delta: isize) {
        self.set_section(self.section.step(delta));
    }

    /// The open campaign's category folders, in the order the screen shows
    /// them: the stored preference first, then any new folder alphabetically.
    pub fn ordered_folders(&self) -> Vec<String> {
        self.ordered_folders.clone()
    }

    /// Which group has the arrows.
    pub fn focus(&self) -> HomeFocus {
        self.focus
    }

    /// One section's category view.
    pub fn categories(&self, section: CategorySection) -> &CategoryView {
        match section {
            CategorySection::Maps => &self.map_categories,
            CategorySection::Characters => &self.character_categories,
        }
    }

    /// One section's category view, for a change.
    pub fn categories_mut(&mut self, section: CategorySection) -> &mut CategoryView {
        match section {
            CategorySection::Maps => &mut self.map_categories,
            CategorySection::Characters => &mut self.character_categories,
        }
    }

    /// Turn one section's category editing on or off. Turning it off also
    /// closes the new-category form.
    pub fn set_categories_editing(&mut self, section: CategorySection, editing: bool) {
        self.categories_mut(section).set_editing(editing);
    }

    /// Fold or unfold one category, or the top-level group, in one section.
    pub fn toggle_category(&mut self, section: CategorySection, folder: Option<&str>) {
        self.categories_mut(section).toggle(folder);
    }

    /// Whether a category is folded away in one section.
    pub fn is_collapsed(&self, section: CategorySection, folder: Option<&str>) -> bool {
        self.categories(section).is_collapsed(folder)
    }

    /// Show or hide one section's new-category field.
    pub fn set_new_category_open(&mut self, section: CategorySection, open: bool) {
        self.categories_mut(section).set_new_open(open);
    }

    /// The category folders of one section, in display order.
    pub fn category_folders(&self, section: CategorySection) -> &[String] {
        match section {
            CategorySection::Maps => &self.ordered_folders,
            CategorySection::Characters => &self.character_folders,
        }
    }

    /// The open campaign's characters.
    pub fn characters(&self) -> &[CharacterEntry] {
        &self.characters
    }

    /// Scan the open campaign's characters again.
    ///
    /// The map's Characters panel calls this when it opens: a character
    /// written while the map was open is on disk but not in the list the
    /// campaign read at open time. A sheet that pointed at a character the
    /// scan no longer finds is closed, exactly as the full refresh does.
    pub fn refresh_characters(&mut self) {
        let Some(campaign) = self.opened_campaign().cloned() else {
            self.characters.clear();
            self.character_folders.clear();
            return;
        };
        let character_scan = CharacterStore::from_campaign(&campaign).scan();
        self.characters = character_scan.characters;
        self.character_folders =
            categories::ordered_character_folders(&campaign, &character_scan.folders);
        if self.open_character.as_ref().is_some_and(|open| {
            !self
                .characters
                .iter()
                .any(|entry| entry.character.id == open.character.id)
        }) {
            self.open_character = None;
        }
    }

    /// The open campaign's notes.
    pub fn notes(&self) -> &[NoteEntry] {
        &self.notes
    }

    /// Move the keyboard group by one, in drawing order.
    ///
    /// The card group exists only when a campaign is open, its Maps tab is
    /// showing and it has a map, so Tab never stops on something with nothing
    /// to act on.
    pub fn focus_next(&mut self, backwards: bool) {
        let cards =
            self.is_campaign_open() && self.section == HomeSection::Maps && !self.rows.is_empty();
        let order: Vec<HomeFocus> = if cards {
            vec![
                HomeFocus::Actions,
                HomeFocus::Campaigns,
                HomeFocus::Sections,
                HomeFocus::Cards,
            ]
        } else if self.is_campaign_open() {
            vec![
                HomeFocus::Actions,
                HomeFocus::Campaigns,
                HomeFocus::Sections,
            ]
        } else {
            vec![HomeFocus::Actions, HomeFocus::Campaigns]
        };
        let current = order
            .iter()
            .position(|focus| *focus == self.focus)
            .unwrap_or(0) as isize;
        let step = if backwards { -1 } else { 1 };
        let next = (current + step).rem_euclid(order.len() as isize) as usize;
        self.focus = order[next];
    }

    /// Put the arrows on one group.
    pub fn set_focus(&mut self, focus: HomeFocus) {
        self.focus = focus;
    }

    /// Point the campaign list at one row.
    pub fn select_campaign(&mut self, index: usize) {
        if index < self.index.campaigns.len() {
            self.campaign_selection = Some(index);
        }
    }

    /// Move the campaign list's highlight by `delta`, wrapping at both ends.
    ///
    /// With nothing selected, the first step selects the first row in the
    /// direction it moves (Down the first, Up the last) instead of jumping
    /// from a row the DM never chose.
    pub fn move_campaign(&mut self, delta: isize) {
        if self.index.campaigns.is_empty() {
            self.campaign_selection = None;
            return;
        }
        let count = self.index.campaigns.len() as isize;
        let current = match self.campaign_selection {
            Some(index) => index.min(self.index.campaigns.len() - 1) as isize,
            None => {
                if delta > 0 {
                    -1
                } else {
                    count
                }
            }
        };
        self.campaign_selection = Some((current + delta).rem_euclid(count) as usize);
    }

    /// Whether no campaign was found at all: the empty state.
    pub fn is_empty(&self) -> bool {
        self.index.campaigns.is_empty()
    }

    /// Open one campaign's overflow menu, when it is in the list.
    pub fn open_campaign_menu(&mut self, index: usize) -> bool {
        self.open_campaign_menu_inner(index, None)
    }

    /// Open one campaign's overflow menu under the pointer.
    pub fn open_campaign_menu_at(&mut self, index: usize, at: (f32, f32)) -> bool {
        self.open_campaign_menu_inner(index, Some(at))
    }

    fn open_campaign_menu_inner(&mut self, index: usize, at: Option<(f32, f32)>) -> bool {
        if index >= self.index.campaigns.len() {
            return false;
        }
        self.menu = Some(HomeMenu::Campaign { index });
        self.menu_at = at;
        self.confirm = None;
        self.rename = None;
        self.item_rename = None;
        true
    }

    /// Open one map card's overflow menu.
    pub fn open_map_menu(&mut self, row: HomeRow) -> bool {
        self.open_map_menu_inner(row, None)
    }

    /// Open one map card's overflow menu under the pointer.
    pub fn open_map_menu_at(&mut self, row: HomeRow, at: (f32, f32)) -> bool {
        self.open_map_menu_inner(row, Some(at))
    }

    fn open_map_menu_inner(&mut self, row: HomeRow, at: Option<(f32, f32)>) -> bool {
        if self.map(row).is_none() {
            return false;
        }
        self.menu = Some(HomeMenu::Map { row });
        self.menu_at = at;
        self.confirm = None;
        self.rename = None;
        self.item_rename = None;
        true
    }

    /// Open one category header's menu, by its place in the section's order.
    pub fn open_category_menu(
        &mut self,
        section: CategorySection,
        index: usize,
        at: Option<(f32, f32)>,
    ) -> bool {
        if index >= self.category_folders(section).len() {
            return false;
        }
        self.menu = Some(HomeMenu::Category { section, index });
        self.menu_at = at;
        self.confirm = None;
        self.rename = None;
        self.item_rename = None;
        true
    }

    /// The folder a category menu is pointing at, when one is open.
    pub fn open_category_folder(&self) -> Option<(CategorySection, usize, String)> {
        match self.menu {
            Some(HomeMenu::Category { section, index }) => Some((
                section,
                index,
                self.category_folders(section).get(index)?.clone(),
            )),
            _ => None,
        }
    }

    /// Dismiss whichever menu is open.
    pub fn close_menu(&mut self) {
        self.menu = None;
        self.menu_at = None;
    }

    /// Which top-bar action the keyboard is on: 0 New campaign, 1 Open map,
    /// 2 Settings.
    pub fn action(&self) -> usize {
        self.action.min(2)
    }

    /// Move between the top bar's three controls.
    pub fn move_action(&mut self, delta: isize) {
        let next = (self.action() as isize + delta).rem_euclid(3) as usize;
        self.action = next;
    }

    /// Ask to delete one map: the confirmation in front of the screen.
    pub fn open_delete_map_confirm(&mut self, row: HomeRow) -> bool {
        let Some(campaign) = self.opened_campaign() else {
            return false;
        };
        let campaign_path = campaign.path.clone();
        let Some(map) = self.map(row) else {
            return false;
        };
        self.confirm = Some(HomeConfirm::DeleteMap {
            campaign: campaign_path,
            path: map.path.clone(),
            name: map.name.clone(),
        });
        self.menu = None;
        self.menu_at = None;
        self.rename = None;
        self.item_rename = None;
        self.error = None;
        true
    }

    /// Ask to delete one campaign, which is gated on its typed name.
    pub fn open_delete_campaign_confirm(&mut self, index: usize) -> bool {
        let Some(campaign) = self.index.campaigns.get(index) else {
            return false;
        };
        self.confirm = Some(HomeConfirm::DeleteCampaign {
            campaign: campaign.path.clone(),
            name: campaign.name.clone(),
            typed: String::new(),
        });
        self.menu = None;
        self.menu_at = None;
        self.rename = None;
        self.item_rename = None;
        self.error = None;
        true
    }

    /// Record what the confirmation's name field holds.
    pub fn set_confirm_typed(&mut self, text: &str) {
        if let Some(confirm) = self.confirm.as_mut() {
            confirm.set_typed(text);
        }
    }

    /// Whether the confirmation's primary button may be pressed.
    pub fn confirm_ready(&self) -> bool {
        self.confirm
            .as_ref()
            .is_some_and(HomeConfirm::typed_matches)
    }

    /// Open the rename form for one campaign, with its current name.
    pub fn open_rename_campaign(&mut self, index: usize) -> bool {
        let Some(campaign) = self.index.campaigns.get(index) else {
            return false;
        };
        self.rename = Some(CampaignRename {
            campaign: campaign.path.clone(),
            name: campaign.name.clone(),
            error: None,
        });
        self.menu = None;
        self.menu_at = None;
        self.confirm = None;
        self.item_rename = None;
        self.error = None;
        true
    }

    /// Open the icon dialog for one campaign.
    pub fn open_icon_picker(&mut self, index: usize) -> bool {
        if index >= self.index.campaigns.len() {
            return false;
        }
        self.icon_picker = Some(index);
        self.icon_picker_error = None;
        self.menu = None;
        self.menu_at = None;
        self.confirm = None;
        self.rename = None;
        self.item_rename = None;
        true
    }

    /// Open one character's menu under the pointer.
    pub fn open_character_menu_at(&mut self, index: usize, at: (f32, f32)) -> bool {
        if index >= self.characters.len() {
            return false;
        }
        self.menu = Some(HomeMenu::Character { index });
        self.menu_at = Some(at);
        self.confirm = None;
        self.rename = None;
        self.item_rename = None;
        true
    }

    /// Open one note's menu under the pointer.
    pub fn open_note_menu_at(&mut self, index: usize, at: (f32, f32)) -> bool {
        if index >= self.notes.len() {
            return false;
        }
        self.menu = Some(HomeMenu::Note { index });
        self.menu_at = Some(at);
        self.confirm = None;
        self.rename = None;
        self.item_rename = None;
        true
    }

    /// Open one note folder's menu under the pointer.
    ///
    /// The menu hangs off the row, not the folder's path: the folder a row
    /// names is read when the menu is drawn and when its item runs, so a
    /// rename or a fold while the menu is open cannot leave it pointing at a
    /// folder that left.
    pub fn open_folder_menu_at(&mut self, row: usize, at: (f32, f32)) -> bool {
        if !matches!(self.note_rows().get(row), Some(NoteRow::Folder { .. })) {
            return false;
        }
        self.menu = Some(HomeMenu::Folder { row });
        self.menu_at = Some(at);
        self.confirm = None;
        self.rename = None;
        self.item_rename = None;
        true
    }

    /// The folder a tree row names, when that row is a folder.
    pub fn note_folder_at_row(&self, row: usize) -> Option<String> {
        match self.note_rows().get(row) {
            Some(NoteRow::Folder { path, .. }) => Some(path.clone()),
            _ => None,
        }
    }

    /// Open the rename form for a character or a note.
    pub fn open_item_rename(&mut self, target: RenameTarget, index: usize) -> bool {
        let (name, relative_path, path) = match target {
            RenameTarget::Character => {
                let Some(entry) = self.characters.get(index) else {
                    return false;
                };
                (entry.character.name().to_string(), String::new(), None)
            }
            RenameTarget::Note => {
                let Some(entry) = self.notes.get(index) else {
                    return false;
                };
                (entry.note.title.clone(), entry.relative_path.clone(), None)
            }
            RenameTarget::Map => {
                let Some(row) = self.rows.get(index).copied() else {
                    return false;
                };
                let Some(map) = self.map(row) else {
                    return false;
                };
                (
                    map.path
                        .file_stem()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    String::new(),
                    Some(map.path.clone()),
                )
            }
            RenameTarget::Folder => {
                let Some(folder) = self.note_folder_at_row(index) else {
                    return false;
                };
                (
                    folder.rsplit('/').next().unwrap_or(&folder).to_string(),
                    folder,
                    None,
                )
            }
            // A category needs its section, which this call does not carry;
            // the menu opens it through `open_category_rename`.
            RenameTarget::Category => return false,
        };
        self.item_rename = Some(ItemRename {
            target,
            index,
            relative_path,
            path,
            section: None,
            name,
            error: None,
        });
        self.menu = None;
        self.menu_at = None;
        self.confirm = None;
        self.rename = None;
        self.error = None;
        true
    }

    /// Open the rename form for one category of a section.
    pub fn open_category_rename(&mut self, section: CategorySection, index: usize) -> bool {
        let Some(name) = self.category_folders(section).get(index).cloned() else {
            return false;
        };
        self.item_rename = Some(ItemRename {
            target: RenameTarget::Category,
            index,
            relative_path: name.clone(),
            path: None,
            section: Some(section),
            name,
            error: None,
        });
        self.menu = None;
        self.menu_at = None;
        self.confirm = None;
        self.rename = None;
        self.error = None;
        true
    }

    /// Apply the character or note rename in front.
    pub fn submit_item_rename(&mut self) -> Result<String, String> {
        let Some(rename) = self.item_rename.clone() else {
            return Err("no rename is in front".to_string());
        };
        let name = rename.name.trim().to_string();
        let result = match rename.target {
            RenameTarget::Character => self
                .rename_character(rename.index, &name)
                .map(|()| pw_i18n::t_args("home.character.renamed", &[("name", &name)])),
            RenameTarget::Note => self.rename_note(rename.index, &name),
            RenameTarget::Map => self.rename_map(rename.path.as_deref(), &name),
            RenameTarget::Folder => self.rename_note_folder(&rename.relative_path, &name),
            RenameTarget::Category => self.rename_category(
                rename
                    .section
                    .ok_or_else(|| pw_i18n::t("home.error.category_rename").to_string())?,
                &rename.relative_path,
                &name,
            ),
        };
        match &result {
            Ok(_) => {
                self.item_rename = None;
                self.error = None;
            }
            Err(error) => {
                if let Some(form) = self.item_rename.as_mut() {
                    form.error = Some(error.clone());
                }
            }
        }
        result
    }

    /// Record what the item rename field holds.
    pub fn set_item_rename_name(&mut self, name: &str) {
        if let Some(rename) = self.item_rename.as_mut() {
            rename.name = name.to_string();
            rename.error = None;
        }
    }

    /// Ask to delete one note, gated on a confirmation.
    pub fn open_delete_note_confirm(&mut self, index: usize) -> bool {
        let Some(campaign) = self.opened_campaign().cloned() else {
            return false;
        };
        let Some(entry) = self.notes.get(index) else {
            return false;
        };
        self.confirm = Some(HomeConfirm::DeleteNote {
            campaign: campaign.path.clone(),
            relative_path: entry.relative_path.clone(),
            title: entry.note.title.clone(),
        });
        self.menu = None;
        self.menu_at = None;
        self.rename = None;
        self.item_rename = None;
        self.error = None;
        true
    }

    /// Ask to delete one note folder, with the confirmation in front.
    ///
    /// Nothing moves until the confirmation's button runs: deleting a folder
    /// moves its notes up one level, and a misread menu press must not be
    /// able to do that on its own.
    pub fn open_delete_folder_confirm(&mut self, row: usize) -> bool {
        let Some(campaign) = self.opened_campaign().cloned() else {
            return false;
        };
        let Some(path) = self.note_folder_at_row(row) else {
            return false;
        };
        let count = self
            .note_rows()
            .get(row)
            .and_then(|row| match row {
                NoteRow::Folder { count, .. } => Some(*count),
                NoteRow::Note { .. } => None,
            })
            .unwrap_or(0);
        self.confirm = Some(HomeConfirm::DeleteFolder {
            campaign: campaign.path.clone(),
            path,
            count,
        });
        self.menu = None;
        self.menu_at = None;
        self.rename = None;
        self.item_rename = None;
        self.error = None;
        true
    }

    /// Rename a map's file, keeping its extension and its session beside it.
    ///
    /// The original is never overwritten: a name already taken in the folder
    /// is refused. The session is renamed with the map, and a session rename
    /// that fails puts the map back so the pair is never split.
    pub fn rename_map(&mut self, path: Option<&Path>, name: &str) -> Result<String, String> {
        let path = path.ok_or_else(|| pw_i18n::t("home.error.map_gone").to_string())?;
        let name = name.trim();
        let destination = crate::library::rename_map_file(path, name)?;
        self.refresh();
        if let Some(index) = self.rows.iter().position(|row| {
            self.map(*row)
                .is_some_and(|map| same_path(&map.path, &destination))
        }) {
            self.selection = index;
        }
        let message = pw_i18n::t_args("home.notice.map_renamed", &[("name", name)]);
        self.notice = Some(message.clone());
        self.notice_action = None;
        self.error = None;
        Ok(message)
    }

    /// Rename one category's folder, keeping its place in the order and its
    /// contents.
    ///
    /// A category is a folder: the rename is one `fs::rename` underneath, so
    /// the maps (or characters) inside move with it. The order preferences
    /// follow the new name, and a failed write is reported without undoing
    /// the rename the disk already made.
    pub fn rename_category(
        &mut self,
        section: CategorySection,
        folder: &str,
        name: &str,
    ) -> Result<String, String> {
        let campaign = self
            .opened_campaign()
            .cloned()
            .ok_or_else(|| pw_i18n::t("home.error.open_campaign").to_string())?;
        let renamed = match section {
            CategorySection::Maps => categories::rename_map_folder(&campaign, folder, name),
            CategorySection::Characters => {
                categories::rename_character_folder(&campaign, folder, name)
            }
        }
        .map_err(|reason| {
            let message = pw_i18n::t_args("home.error.category", &[("reason", &reason)]);
            self.error = Some(message.clone());
            message
        })?;
        if let Some(view) = self
            .categories_mut(section)
            .collapsed
            .iter_mut()
            .find(|name| *name == folder)
        {
            *view = renamed.clone();
        }
        self.refresh();
        let message = pw_i18n::t_args("home.notice.category_renamed", &[("category", &renamed)]);
        self.notice = Some(message.clone());
        self.notice_action = None;
        self.error = None;
        Ok(message)
    }

    /// Record what the rename form's field holds.
    pub fn set_rename_name(&mut self, name: &str) {
        if let Some(rename) = self.rename.as_mut() {
            rename.name = name.to_string();
            rename.error = None;
        }
    }

    /// The configured roots, for the empty state to name them.
    pub fn roots(&self) -> &[PathBuf] {
        self.library.roots()
    }

    /// Where thumbnails are cached.
    pub fn thumbnail_dir(&self) -> &Path {
        self.library.thumbnail_dir()
    }

    /// The campaign and map a row names.
    pub fn map(&self, row: HomeRow) -> Option<&MapEntry> {
        self.index.campaigns.get(row.campaign)?.maps.get(row.map)
    }

    /// The map the keyboard is on.
    pub fn selected(&self) -> Option<&MapEntry> {
        self.map(*self.rows.get(self.selection)?)
    }

    /// The path of the map the keyboard is on.
    pub fn selected_path(&self) -> Option<&Path> {
        self.selected().map(|map| map.path.as_path())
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

    /// Put the highlight on a row, ignoring an index that is not there.
    pub fn select(&mut self, index: usize) {
        if index < self.rows.len() {
            self.selection = index;
        }
    }

    /// The 320 px preview of a map, generated into the library's cache on the
    /// first call and reused afterwards.
    pub fn thumbnail(&self, row: HomeRow) -> Result<Thumbnail, String> {
        let map = self.map(row).ok_or("no map at that row")?;
        self.library
            .thumbnail(map)
            .map_err(|error| error.to_string())
    }

    /// Whether the start screen has the form, a confirmation or the dialog's
    /// typed fallback in front.
    ///
    /// A menu is not modal: a press outside it dismisses it, and Escape
    /// closes it, but it does not scrim the screen.
    pub fn is_modal_open(&self) -> bool {
        self.form_open
            || self.confirm.is_some()
            || self.rename.is_some()
            || self.item_rename.is_some()
            || self.icon_picker.is_some()
            || self.path.as_ref().is_some_and(PathRequest::is_unavailable)
    }

    /// Whether the new-campaign form is in front.
    pub fn form_is_open(&self) -> bool {
        self.form_open
    }

    /// The system dialog request, while one is out or its fallback shows.
    pub fn path(&self) -> Option<&PathRequest> {
        self.path.as_ref()
    }

    /// Whether the shell should be opening (or waiting on) the dialog.
    pub fn path_is_opening(&self) -> bool {
        self.path
            .as_ref()
            .is_some_and(|path| path.state.is_opening())
    }

    /// Ask the shell for a path. The returned id identifies the request, so
    /// an answer from an older dialog is ignored.
    pub fn begin_path_request(&mut self, target: PathTarget) -> u64 {
        self.next_path_id = self.next_path_id.wrapping_add(1).max(1);
        let start = match target {
            PathTarget::CampaignFormMaps => self
                .form
                .maps_path()
                .filter(|path| path.is_dir())
                .map(Path::to_path_buf),
            PathTarget::ImportIntoCampaign(index) => self
                .index
                .campaigns
                .get(index)
                .map(|campaign| campaign.path.clone()),
            PathTarget::CampaignIcon(index) => self
                .index
                .campaigns
                .get(index)
                .map(|campaign| campaign.path.clone()),
            PathTarget::CharacterAvatar => self
                .opened_campaign()
                .map(|campaign| campaign.path.join(pw_store::characters::CHARACTERS_DIR)),
            PathTarget::ImportImageIntoOpened => self
                .opened_campaign()
                .map(|campaign| campaign.maps_dir.clone()),
            PathTarget::ImportMedia => self
                .opened_campaign()
                .map(|campaign| campaign.path.join(pw_store::media::MEDIA_DIR)),
            // The token's picture starts where the DM's pictures are: the
            // campaign's media folder, or the map's own folder without one.
            PathTarget::TokenImage => self
                .opened_campaign()
                .map(|campaign| campaign.path.join(pw_store::media::MEDIA_DIR))
                .filter(|path| path.is_dir())
                .or_else(|| {
                    self.opened_campaign()
                        .map(|campaign| campaign.maps_dir.clone())
                }),
            PathTarget::ImportNewCampaign
            | PathTarget::ImportImageNewCampaign
            | PathTarget::LibraryRoot
            | PathTarget::OpenMap => None,
        }
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."));
        self.path = Some(PathRequest::new(self.next_path_id, target, start));
        self.next_path_id
    }

    /// Take the request an answer belongs to, or `None` when it is stale.
    pub fn take_path(&mut self, id: u64) -> Option<PathRequest> {
        if self.path.as_ref().is_some_and(|path| path.id == id) {
            self.path.take()
        } else {
            None
        }
    }

    /// Put a request back after the dialog returned a path the target cannot
    /// use, so the typed fallback can be corrected instead of losing it.
    pub fn reject_path(&mut self, mut request: PathRequest, path: &Path, error: String) {
        request.state = PathState::Unavailable {
            reason: pw_i18n::t("home.error.path_unusable").to_string(),
            typed: path.display().to_string(),
            error: Some(error),
        };
        self.path = Some(request);
    }

    /// The dialog could not open: show why and offer the typed fallback.
    pub fn mark_path_unavailable(&mut self, id: u64, reason: &str) {
        if let Some(request) = self.path.as_mut().filter(|request| request.id == id) {
            request.state = PathState::Unavailable {
                reason: reason.to_string(),
                typed: String::new(),
                error: None,
            };
        }
    }

    /// Clear a request when its dialog was cancelled.
    pub fn clear_path(&mut self, id: u64) {
        if self.path.as_ref().is_some_and(|path| path.id == id) {
            self.path = None;
        }
    }

    /// Record what the fallback's field holds.
    pub fn set_typed_path(&mut self, text: &str) {
        if let Some(PathRequest {
            state: PathState::Unavailable { typed, error, .. },
            ..
        }) = self.path.as_mut()
        {
            *typed = text.to_string();
            *error = None;
        }
    }

    /// Show why a typed path was refused.
    pub fn set_typed_error(&mut self, message: String) {
        if let Some(PathRequest {
            state: PathState::Unavailable { error, .. },
            ..
        }) = self.path.as_mut()
        {
            *error = Some(message);
        }
    }

    /// The fallback request the typed path belongs to.
    pub fn typed_path_id(&self) -> Option<u64> {
        self.path
            .as_ref()
            .filter(|request| request.is_unavailable())
            .map(|request| request.id)
    }

    /// The path the fallback field names, checked against the request's kind.
    pub fn typed_path_candidate(&self) -> Result<PathBuf, String> {
        let request = self
            .path
            .as_ref()
            .ok_or("the system dialog is not asking for a path")?;
        let PathState::Unavailable { typed, .. } = &request.state else {
            return Err("the system dialog is still open".to_string());
        };
        let text = typed.trim();
        if text.is_empty() {
            return Err(pw_i18n::t("home.error.type_path").to_string());
        }
        let path = path::expand_home(text);
        path::check_path(request.kind, &path)?;
        Ok(path)
    }

    /// Delete the campaign the confirmation names, gated on its typed name.
    ///
    /// The directory is moved to the platform's trash; when there is no
    /// trash the library refuses and this returns that error, so nothing is
    /// unlinked. The open campaign closes first so the screen does not draw
    /// a project whose folder is gone.
    pub fn delete_confirmed_campaign(&mut self) -> Result<String, String> {
        let Some(HomeConfirm::DeleteCampaign {
            campaign,
            name,
            typed,
        }) = self.confirm.clone()
        else {
            return Err("no campaign delete is waiting".to_string());
        };
        if typed.trim() != name {
            return Err(pw_i18n::t_args(
                "home.error.type_name_delete",
                &[("name", &name)],
            ));
        }
        let Some(entry) = self
            .index
            .campaigns
            .iter()
            .find(|entry| same_path(&entry.path, &campaign))
            .cloned()
        else {
            return Err(pw_i18n::t("home.error.campaign_gone").to_string());
        };
        let report = self
            .library
            .delete_campaign(&entry)
            .map_err(|error| error.to_string())?;
        if self
            .opened
            .as_deref()
            .is_some_and(|path| same_path(path, &campaign))
        {
            self.opened = None;
        }
        self.missing_campaign = None;
        self.confirm = None;
        self.menu = None;
        self.menu_at = None;
        self.refresh();
        let message = pw_i18n::t_args("home.notice.trashed_system", &[("name", &report.name)]);
        self.notice = Some(message.clone());
        self.notice_action = None;
        self.error = None;
        Ok(message)
    }

    /// Rename the campaign the form names.
    ///
    /// The library's `rename` is one directory rename with the same name
    /// rules a create uses; its error is shown in the form and the form
    /// stays open, so a taken name can be corrected rather than retyped
    /// from the start.
    pub fn rename_campaign(&mut self) -> Result<String, String> {
        let Some(rename) = self.rename.clone() else {
            return Err("the rename form is not open".to_string());
        };
        let Some(entry) = self
            .index
            .campaigns
            .iter()
            .find(|entry| same_path(&entry.path, &rename.campaign))
            .cloned()
        else {
            let message = pw_i18n::t("home.error.campaign_gone").to_string();
            if let Some(form) = self.rename.as_mut() {
                form.error = Some(message.clone());
            }
            return Err(message);
        };
        let renamed = match self.library.rename(&entry, &rename.name) {
            Ok(path) => path,
            Err(error) => {
                let message = error.to_string();
                if let Some(form) = self.rename.as_mut() {
                    form.error = Some(message.clone());
                }
                return Err(message);
            }
        };
        let was_open = self
            .opened
            .as_deref()
            .is_some_and(|path| same_path(path, &entry.path));
        self.rename = None;
        self.refresh();
        if was_open {
            self.opened = Some(renamed.clone());
            self.rebuild_opened(None);
        }
        if let Some(index) = self.campaign_position(&renamed) {
            self.campaign_selection = Some(index);
        }
        let message = pw_i18n::t_args(
            "home.notice.renamed",
            &[("old", &entry.name), ("new", rename.name.trim())],
        );
        self.notice = Some(message.clone());
        self.notice_action = None;
        self.error = None;
        Ok(message)
    }

    /// Close the form, or the dialog's fallback.
    ///
    /// Closing the fallback keeps the form underneath exactly as it was:
    /// cancelling a folder choice must not throw away the name already typed.
    pub fn close_modal(&mut self) {
        if self.confirm.take().is_some()
            || self.rename.take().is_some()
            || self.item_rename.take().is_some()
        {
            return;
        }
        if self.icon_picker.take().is_some() {
            self.icon_picker_error = None;
            return;
        }
        if self.menu.take().is_some() {
            return;
        }
        if self.path.as_ref().is_some_and(PathRequest::is_unavailable) {
            self.path = None;
            return;
        }
        self.form_open = false;
        self.path = None;
    }

    /// Copy the images in `source` into a new campaign under the first root.
    ///
    /// The folder becomes a campaign named after it, with its images in
    /// `maps/`. It copies, never moves, never overwrites an existing campaign
    /// or file, and invents no session, fog or tokens: the images are all it
    /// writes. A campaign directory of the same name becomes `name (2)`.
    pub fn import_new(&mut self, source: &Path) -> Result<String, String> {
        self.import_new_from(source)
    }

    /// Copy a chosen folder into a new campaign under the first root.
    pub fn import_new_from(&mut self, source: &Path) -> Result<String, String> {
        let sources = collect_sources(source)?;
        let root = self
            .library
            .roots()
            .first()
            .cloned()
            .ok_or_else(|| pw_i18n::t("home.form.error.no_folder").to_string())?;
        let name = source_name(source);
        let directory = free_campaign_directory(&root, &name);
        let report = import_into_campaign(&directory, &sources);
        self.after_import(report, Some(directory))
    }

    /// Copy the images in `source` into an existing campaign's maps folder.
    pub fn import_into(&mut self, campaign: usize, source: &Path) -> Result<String, String> {
        self.import_into_path(campaign, source)
    }

    /// Copy a chosen folder's images into one campaign.
    pub fn import_into_path(&mut self, campaign: usize, source: &Path) -> Result<String, String> {
        let sources = collect_sources(source)?;
        let entry = self
            .index
            .campaigns
            .get(campaign)
            .cloned()
            .ok_or("no campaign at that position")?;
        let report = self.library.import(&entry, &sources);
        self.after_import(report, Some(entry.path))
    }

    /// Copy one image into the open campaign.
    ///
    /// The image is the one thing an import needs; the campaign is the one
    /// that is open, so the screen can offer this without a second choice.
    /// It copies, never moves, never overwrites, and opens the campaign it
    /// landed in with the new map selected.
    pub fn import_image_into_opened(&mut self, source: &Path) -> Result<String, String> {
        let index = self
            .opened_index()
            .ok_or_else(|| pw_i18n::t("home.error.open_campaign_import").to_string())?;
        self.import_into_path(index, source)
    }

    fn after_import(
        &mut self,
        report: ImportReport,
        open: Option<PathBuf>,
    ) -> Result<String, String> {
        let message = describe_import(&report);
        let copied: Vec<PathBuf> = report
            .copied()
            .filter_map(|outcome| outcome.destination().map(Path::to_path_buf))
            .collect();
        let opened = open.or_else(|| self.opened.clone());
        self.index = self.library.scan();
        self.opened = opened.and_then(|path| {
            let index = self.campaign_position(&path)?;
            Some(self.index.campaigns[index].path.clone())
        });
        if self.opened.is_some() {
            self.missing_campaign = None;
        }
        if let Some(index) = self.opened_index() {
            self.campaign_selection = Some(index);
        }
        self.section = HomeSection::Maps;
        self.rebuild_opened(None);
        if let Some(first) = copied.first() {
            if let Some(index) = self.rows.iter().position(|row| {
                self.map(*row)
                    .is_some_and(|map| same_path(&map.path, first))
            }) {
                self.selection = index;
            }
        }
        self.focus = if self.rows.is_empty() {
            HomeFocus::Sections
        } else {
            HomeFocus::Cards
        };
        self.notice = Some(message.clone());
        self.notice_action = None;
        self.error = None;
        if report.copied_count() == 0 {
            // Nothing arrived, so this is not a success line. The reason is
            // already in the message; the screen shows it as the error.
            self.error = Some(message.clone());
            return Err(message);
        }
        Ok(message)
    }
}

/// The images directly inside a folder, or the one image a file names.
pub(crate) fn collect_sources(source: &Path) -> Result<Vec<PathBuf>, String> {
    if source.is_file() {
        if !is_image_path(source) {
            return Err(format!("{} is not an image", source.display()));
        }
        return Ok(vec![source.to_path_buf()]);
    }
    let entries =
        std::fs::read_dir(source).map_err(|error| format!("{}: {error}", source.display()))?;
    let mut files: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && is_image_path(path))
        .collect();
    files.sort();
    if files.is_empty() {
        return Err(pw_i18n::t_args(
            "home.error.no_images",
            &[("path", &source.display().to_string())],
        ));
    }
    Ok(files)
}

/// The name a campaign takes from the source it was made from.
///
/// A folder gives its own name. An image gives the folder it sits in, which
/// is what a DM's map set is usually called, falling back to the image's own
/// name when that folder is the home directory.
fn source_name(source: &Path) -> String {
    if source.is_file() {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        if let Some(parent) = source.parent().filter(|path| !path.as_os_str().is_empty()) {
            if home.as_deref() != Some(parent) {
                if let Some(name) = parent.file_name() {
                    return name.to_string_lossy().into_owned();
                }
            }
        }
        return source
            .file_stem()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| pw_i18n::t("home.form.campaign_fallback").to_string());
    }
    source
        .file_name()
        .or_else(|| source.file_stem())
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| pw_i18n::t("home.form.campaign_fallback").to_string())
}

/// The first free `root/name`, `root/name (2)`, ... so an import never
/// overwrites a campaign that is already there.
fn free_campaign_directory(root: &Path, name: &str) -> PathBuf {
    let original = root.join(name);
    if std::fs::symlink_metadata(&original).is_err() {
        return original;
    }
    let mut number = 2_u64;
    loop {
        let candidate = root.join(format!("{name} ({number})"));
        if std::fs::symlink_metadata(&candidate).is_err() {
            return candidate;
        }
        number += 1;
    }
}

/// What an import did, in one sentence the start screen can show.
pub(crate) fn describe_import(report: &ImportReport) -> String {
    let copied = report.copied_count();
    let total = report.outcomes.len();
    let renamed = report
        .copied()
        .filter(|outcome| {
            matches!(
                outcome.status,
                pw_store::library::ImportStatus::Copied { renamed: true, .. }
            )
        })
        .count();
    let images = pw_i18n::tn("home.form.images", total as u64, &[]);
    let mut message = pw_i18n::t_args(
        "home.form.imported",
        &[
            ("copied", &copied.to_string()),
            ("total", &total.to_string()),
            ("images", &images),
            ("path", &report.maps_dir.display().to_string()),
        ],
    );
    if renamed > 0 {
        message.push_str(&pw_i18n::t_args(
            "home.form.renamed",
            &[("renamed", &renamed.to_string())],
        ));
    }
    if let Some(skipped) = report.skipped().next() {
        message.push_str(&pw_i18n::t_args(
            "home.form.skipped",
            &[
                ("name", &skipped.source.display().to_string()),
                (
                    "reason",
                    skipped.reason().unwrap_or(pw_i18n::t("home.no_reason")),
                ),
            ],
        ));
    }
    message
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_campaign_import_never_overwrites_a_folder() {
        let directory =
            std::env::temp_dir().join(format!("planeweaver-home-free-name-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(directory.join("Tomb")).unwrap();

        assert_eq!(
            free_campaign_directory(&directory, "Tomb"),
            directory.join("Tomb (2)")
        );
        assert_eq!(
            free_campaign_directory(&directory, "Cave"),
            directory.join("Cave")
        );
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn renaming_a_map_moves_its_session_and_keeps_the_extension() {
        let directory =
            std::env::temp_dir().join(format!("planeweaver-home-rename-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        let maps = directory.join("campaigns/Tomb/maps");
        std::fs::create_dir_all(&maps).unwrap();
        let image = image::RgbaImage::from_raw(
            8,
            8,
            (0..8 * 8).flat_map(|_| [40u8, 60, 90, 255]).collect(),
        )
        .unwrap();
        let source = maps.join("crypt.png");
        image.save(&source).unwrap();
        std::fs::write(maps.join("crypt.png.planeweaver.json"), "{}").unwrap();

        let library =
            CampaignLibrary::new(vec![directory.join("campaigns")], directory.join("thumbs"));
        let mut home = HomeState::new(library);
        home.open_campaign(0);
        let path = home.selected_path().unwrap().to_path_buf();
        home.rename_map(Some(&path), "Cellar").unwrap();
        assert!(maps.join("Cellar.png").is_file());
        assert!(maps.join("Cellar.png.planeweaver.json").is_file());
        assert!(!source.exists());
        assert_eq!(home.selected_path().unwrap(), maps.join("Cellar.png"));
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn moving_the_highlight_wraps_at_both_ends() {
        let mut home = HomeState {
            library: CampaignLibrary::new(Vec::new(), std::env::temp_dir().join("none")),
            index: LibraryIndex::default(),
            opened: None,
            section: HomeSection::Maps,
            focus: HomeFocus::Campaigns,
            campaign_selection: None,
            rows: vec![
                HomeRow {
                    campaign: 0,
                    map: 0,
                },
                HomeRow {
                    campaign: 0,
                    map: 1,
                },
            ],
            selection: 0,
            characters: Vec::new(),
            character_folders: Vec::new(),
            notes: Vec::new(),
            import_source: String::new(),
            notice: None,
            notice_action: None,
            error: None,
            form_open: false,
            path: None,
            form: CampaignForm::default(),
            menu: None,
            menu_at: None,
            confirm: None,
            rename: None,
            item_rename: None,
            icon_picker: None,
            icon_picker_error: None,
            missing_campaign: None,
            action: 0,
            next_path_id: 0,
            refresh_count: 0,
            map_categories: CategoryView::default(),
            character_categories: CategoryView::default(),
            ordered_folders: Vec::new(),
            open_character: None,
            open_note: None,
            note_index: None,
            note_selection: 0,
            note_view: NoteView::List,
            note_open: NoteOpen::Single,
            note_view_path: notes_view::notes_view_path(),
            collapsed_note_folders: Vec::new(),
            note_folder: None,
            note_move: None,
            note_new_folder: None,
            note_folder_error: None,
        };
        home.move_selection(-1);
        assert_eq!(home.selection, 1);
        home.move_selection(1);
        assert_eq!(home.selection, 0);
        home.select(7);
        assert_eq!(home.selection, 0, "an index that is not there is ignored");
    }

    fn write_image(path: &Path) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        image::RgbaImage::from_raw(2, 2, vec![90; 16])
            .unwrap()
            .save(path)
            .unwrap();
    }

    fn write_character(path: &Path, name: &str) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        let body = format!(
            "{{\n  \"format\": 3,\n  \"id\": \"{}\",\n  \"blocks\": [\n    {{ \"id\": \"{}\", \"type\": \"common\", \"data\": {{ \"name\": \"{name}\" }} }}\n  ]\n}}\n",
            uuid::Uuid::new_v4(),
            uuid::Uuid::new_v4()
        );
        std::fs::write(path, body).unwrap();
    }

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "planeweaver-home-{}-{name}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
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

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn app_with_library(root: &Path, thumbs: &Path) -> App {
        App::new_with_library(
            crate::Args::parse(std::iter::empty()).unwrap().unwrap(),
            CampaignLibrary::new(vec![root.to_path_buf()], thumbs.to_path_buf()),
        )
    }

    #[test]
    fn maps_and_characters_fold_with_one_state_and_keep_it() {
        let directory = TempDir::new("category-fold");
        let root = directory.path().join("campaigns");
        write_image(&root.join("Tomb/maps/Ruins/altar.png"));
        write_image(&root.join("Tomb/maps/Wilds/forest.png"));
        write_character(&root.join("Tomb/characters/Ruins/mira.json"), "Mira");
        write_character(&root.join("Tomb/characters/rowan.json"), "Rowan");
        let mut app = app_with_library(&root, &directory.path().join("thumbs"));
        assert!(app.home_open_campaign(0));
        app.home_set_section(HomeSection::Characters);

        {
            let home = app.home_mut().unwrap();
            home.toggle_category(CategorySection::Characters, Some("Ruins"));
            home.toggle_category(CategorySection::Maps, Some("Wilds"));
            home.toggle_category(CategorySection::Maps, None);
            assert!(home.is_collapsed(CategorySection::Characters, Some("Ruins")));
            assert!(!home.is_collapsed(CategorySection::Characters, None));
            assert!(home.is_collapsed(CategorySection::Maps, Some("Wilds")));
            assert!(home.is_collapsed(CategorySection::Maps, None));
        }

        // Switching tabs and scanning again must not lose a fold: that is
        // the "remembered state" the two sections share.
        app.home_set_section(HomeSection::Maps);
        app.home_set_section(HomeSection::Characters);
        app.refresh_home();
        let home = app.home().unwrap();
        assert!(home.is_collapsed(CategorySection::Characters, Some("Ruins")));
        assert!(home.is_collapsed(CategorySection::Maps, Some("Wilds")));
        assert!(
            !home.is_collapsed(CategorySection::Characters, Some("Wilds")),
            "one section's fold never folds the other's group"
        );
        assert!(!home.is_collapsed(CategorySection::Maps, Some("Ruins")));
    }

    #[test]
    fn the_category_menu_renames_moves_and_deletes_in_both_sections() {
        for section in [CategorySection::Maps, CategorySection::Characters] {
            let name = match section {
                CategorySection::Maps => "category-menu-maps",
                CategorySection::Characters => "category-menu-characters",
            };
            let directory = TempDir::new(name);
            let root = directory.path().join("campaigns");
            let campaign = root.join("Tomb");
            write_image(&campaign.join("maps/Caves/altar.png"));
            write_image(&campaign.join("maps/Ruins/top.png"));
            write_character(&campaign.join("characters/Caves/mira.json"), "Mira");
            write_character(&campaign.join("characters/Ruins/vale.json"), "Vale");
            write_character(&campaign.join("characters/rowan.json"), "Rowan");
            let mut app = app_with_library(&root, &directory.path().join("thumbs"));
            assert!(app.home_open_campaign(0));
            app.home_set_section(match section {
                CategorySection::Maps => HomeSection::Maps,
                CategorySection::Characters => HomeSection::Characters,
            });
            let folders = app.home().unwrap().category_folders(section).to_vec();
            assert_eq!(folders, vec!["Caves", "Ruins"]);

            assert!(app.home_open_category_menu_at(section, 0, (400.0, 200.0)));
            assert_eq!(
                app.home().unwrap().open_category_folder(),
                Some((section, 0, "Caves".to_string()))
            );

            // Rename through the same item form the row menus use.
            {
                let home = app.home_mut().unwrap();
                assert!(home.open_category_rename(section, 0));
                home.set_item_rename_name("Crypts");
                home.submit_item_rename().unwrap();
            }
            assert_eq!(
                app.home().unwrap().category_folders(section),
                &["Crypts".to_string(), "Ruins".to_string()]
            );
            assert!(!campaign
                .join(match section {
                    CategorySection::Maps => "maps/Caves",
                    CategorySection::Characters => "characters/Caves",
                })
                .exists());

            // Move down, then back up through the same model action.
            app.home_move_category(section, 0, 1).unwrap();
            assert_eq!(
                app.home().unwrap().category_folders(section),
                &["Ruins".to_string(), "Crypts".to_string()]
            );
            app.home_move_category(section, 1, 0).unwrap();
            assert_eq!(
                app.home().unwrap().category_folders(section),
                &["Crypts".to_string(), "Ruins".to_string()]
            );

            // Delete: its contents move up, the folder goes, nothing is lost.
            let moved = app.home_delete_category_for(section, "Crypts").unwrap();
            assert_eq!(moved, 1);
            assert!(!campaign
                .join(match section {
                    CategorySection::Maps => "maps/Crypts",
                    CategorySection::Characters => "characters/Crypts",
                })
                .exists());
            match section {
                CategorySection::Maps => assert!(campaign.join("maps/altar.png").is_file()),
                CategorySection::Characters => {
                    assert!(campaign.join("characters/mira.json").is_file())
                }
            }
        }
    }

    /// The start screen with a library whose deleted campaigns go to a
    /// temporary trash, so no test can touch the real one.
    fn app_with_trash(root: &Path, trash: &Path) -> App {
        App::new_with_library(
            crate::Args::parse(std::iter::empty()).unwrap().unwrap(),
            CampaignLibrary::new(vec![root.to_path_buf()], root.join("thumbs"))
                .with_trash_home(trash),
        )
    }

    #[test]
    fn the_folder_gone_state_survives_a_refresh() {
        let directory = TempDir::new("missing-campaign");
        let root = directory.path().join("campaigns");
        write_image(&root.join("Tomb/maps/crypt.png"));
        let mut app = app_with_library(&root, &directory.path().join("thumbs"));
        assert!(app.home_open_campaign(0));
        let folder = root.join("Tomb");

        std::fs::remove_dir_all(&folder).unwrap();
        app.refresh_home();
        {
            let home = app.home().unwrap();
            assert_eq!(home.missing_campaign.as_deref(), Some(folder.as_path()));
            assert_eq!(
                home.opened.as_deref(),
                Some(folder.as_path()),
                "the screen keeps naming what was open"
            );
            assert!(home.opened_index().is_none(), "the scan no longer finds it");
            assert!(home.rows.is_empty());
        }

        // A second scan is the screen's Scan again: the fact is not lost.
        app.refresh_home();
        let home = app.home().unwrap();
        assert_eq!(home.missing_campaign.as_deref(), Some(folder.as_path()));
        assert_eq!(home.opened.as_deref(), Some(folder.as_path()));

        // Escape closes the missing campaign and the state with it.
        app.home_close_campaign();
        assert!(app.home().unwrap().missing_campaign.is_none());
    }

    #[test]
    fn renaming_a_campaign_from_the_screen_keeps_its_maps() {
        let directory = TempDir::new("rename-screen");
        let root = directory.path().join("campaigns");
        write_image(&root.join("Tomb/maps/crypt.png"));
        std::fs::create_dir_all(root.join("Tomb2/maps")).unwrap();
        let mut app = app_with_library(&root, &directory.path().join("thumbs"));

        assert!(app.home_open_rename(0));
        app.home_set_rename_name("The Hollow Crown");
        app.home_submit_rename().expect("the rename succeeds");
        assert!(root.join("The Hollow Crown/maps/crypt.png").is_file());
        assert!(!root.join("Tomb").exists());
        assert!(app
            .home()
            .unwrap()
            .notice
            .as_deref()
            .is_some_and(|notice| notice.contains("The Hollow Crown")));

        // A taken name is refused and the form keeps the error.
        assert!(app.home_open_rename(0));
        app.home_set_rename_name("Tomb2");
        let error = app.home_submit_rename().unwrap_err();
        assert!(error.contains("already exists"), "{error}");
        assert_eq!(
            app.home()
                .unwrap()
                .rename
                .as_ref()
                .unwrap()
                .error
                .as_deref(),
            Some(error.as_str())
        );
        assert!(root.join("The Hollow Crown/maps/crypt.png").is_file());
    }

    #[test]
    fn deleting_a_campaign_goes_to_the_trash_only_after_the_typed_name() {
        let directory = TempDir::new("delete-campaign-screen");
        let root = directory.path().join("campaigns");
        let folder = root.join("The Hollow Crown");
        write_image(&folder.join("maps/crypt.png"));
        std::fs::write(folder.join("notes.md"), b"a note").unwrap();
        let trash = directory.path().join("trash");
        let mut app = app_with_trash(&root, &trash);
        assert!(app.home_open_campaign(0));

        assert!(app.home_confirm_delete_campaign(0));
        app.home_set_confirm_typed("The Hollow");
        assert!(!app.home().unwrap().confirm_ready());
        assert!(app.home_confirm_delete().is_err());
        assert!(folder.is_dir(), "a wrong name deletes nothing");

        app.home_set_confirm_typed("The Hollow Crown");
        assert!(app.home().unwrap().confirm_ready());
        app.home_confirm_delete().expect("the campaign is deleted");
        assert!(!folder.exists());
        assert!(trash
            .join("files/The Hollow Crown/maps/crypt.png")
            .is_file());
        assert!(trash.join("files/The Hollow Crown/notes.md").is_file());
        assert!(app.home().unwrap().opened.is_none(), "the campaign closed");
        assert!(app.home().unwrap().campaigns().is_empty());
    }

    #[test]
    fn a_map_deleted_from_the_screen_restores_from_the_same_confirm() {
        let directory = TempDir::new("delete-map-screen");
        let root = directory.path().join("campaigns");
        let map = root.join("Tomb/maps/crypt.png");
        write_image(&map);
        let mut app = app_with_library(&root, &directory.path().join("thumbs"));
        assert!(app.home_open_campaign(0));
        let row = app.home().unwrap().rows[0];

        assert!(app.home_confirm_delete_map(row));
        app.home_confirm_delete()
            .expect("the map moves to the trash");
        assert!(!map.exists());
        let trash = app.home_trash();
        assert_eq!(trash.len(), 1, "the delete is recoverable");
        assert_eq!(trash[0].name(), "crypt");

        app.home_restore_map(&trash[0].id)
            .expect("the map comes back");
        assert!(map.is_file());
        assert!(app.home_trash().is_empty());
    }

    #[test]
    fn the_new_keys_never_reach_the_document() {
        let directory = TempDir::new("home-keys");
        let root = directory.path().join("campaigns");
        write_image(&root.join("Tomb/maps/crypt.png"));
        std::fs::create_dir_all(root.join("Tomb2/maps")).unwrap();
        let mut app = app_with_library(&root, &directory.path().join("thumbs"));
        assert!(app.home_open_campaign(0));
        let revision = app.document.revision.counter;

        // `,` opens the editor's Settings, scoped to Appearance and Library.
        assert!(!app.handle_key(crate::Key::Comma));
        assert!(app.settings_open);
        assert_eq!(app.settings_scope(), SettingsScope::Global);
        assert!(!app.handle_key(crate::Key::Escape));
        assert!(!app.settings_open);

        // Delete opens the selected map's confirmation.
        assert!(!app.handle_key(crate::Key::Delete));
        assert!(matches!(
            app.home().unwrap().confirm,
            Some(HomeConfirm::DeleteMap { .. })
        ));
        assert!(!app.handle_key(crate::Key::Escape));
        assert!(app.home().unwrap().confirm.is_none());

        // F2 opens the rename form for the selected campaign.
        assert!(!app.handle_key(crate::Key::F2));
        assert!(app.home().unwrap().rename.is_some());
        assert!(!app.handle_key(crate::Key::Escape));

        // Shift+F10 opens the overflow menu of the group with the arrows.
        app.modifiers.shift = true;
        assert!(!app.handle_key(crate::Key::F10));
        assert!(app.home().unwrap().menu.is_some());
        app.modifiers.shift = false;
        assert!(!app.handle_key(crate::Key::Escape));
        assert!(app.home().unwrap().menu.is_none());

        assert_eq!(
            app.document.revision.counter, revision,
            "no start-screen key reached the document"
        );
        assert_eq!(app.screen, crate::Screen::Home);
    }

    #[test]
    fn escape_closes_the_campaign_and_never_quits_the_start_screen() {
        let directory = TempDir::new("home-escape-no-quit");
        let root = directory.path().join("campaigns");
        write_image(&root.join("Tomb/maps/crypt.png"));
        let mut app = app_with_library(&root, &directory.path().join("thumbs"));
        assert!(app.home_open_campaign(0));
        assert!(app.home().unwrap().is_campaign_open());

        // Escape closes the open campaign, the last layer on the screen.
        assert!(!app.handle_key(crate::Key::Escape));
        assert!(!app.home().unwrap().is_campaign_open());
        assert_eq!(app.screen, Screen::Home);

        // With nothing open it does nothing at all; it is not a quit key.
        assert!(
            !app.handle_key(crate::Key::Escape),
            "a bare Escape must not end the session"
        );
        assert_eq!(app.screen, Screen::Home);
        assert!(app.home().is_some());

        // `q` is the quit key the screen still has.
        assert!(
            app.handle_key(crate::Key::Q),
            "Q remains the one quit key on the start screen"
        );
    }

    #[test]
    fn escape_never_quits_the_editor_and_q_still_does() {
        let directory = TempDir::new("editor-escape-no-quit");
        let root = directory.path().join("campaigns");
        std::fs::create_dir_all(&root).unwrap();
        let image = directory.path().join("crypt.png");
        write_image(&image);

        let mut app = app_with_library(&root, &directory.path().join("thumbs"));
        let id = app.home_request_path(PathTarget::OpenMap).unwrap();
        app.home_path_chosen(id, &image).unwrap();
        assert_eq!(app.screen, Screen::Editor);

        // Nothing is open over the map: Escape leaves the session alone.
        assert!(
            !app.handle_key(crate::Key::Escape),
            "a bare Escape must not end the session"
        );
        assert_eq!(app.screen, Screen::Editor);

        // The panels still own Escape: it closes one without quitting.
        assert!(!app.handle_key(crate::Key::Comma));
        assert!(app.settings_open);
        assert!(!app.handle_key(crate::Key::Escape));
        assert!(!app.settings_open);
        assert_eq!(app.screen, Screen::Editor);

        assert!(app.handle_key(crate::Key::Q), "Q remains the quit key");
    }

    #[test]
    fn a_chosen_folder_imports_into_a_new_campaign() {
        let directory = TempDir::new("chosen-new");
        let root = directory.path().join("campaigns");
        let source = directory.path().join("Cave");
        std::fs::create_dir_all(&root).unwrap();
        write_image(&source.join("one.png"));

        let mut app = app_with_library(&root, &directory.path().join("thumbs"));
        let id = app
            .home_request_path(PathTarget::ImportNewCampaign)
            .expect("the start screen takes the request");
        assert!(app.home_path_opening());
        app.home_path_chosen(id, &source)
            .expect("the chosen folder is imported");

        assert!(root.join("Cave/maps/one.png").is_file());
        assert!(source.join("one.png").is_file(), "the source is not moved");
        assert!(app.home_pending_path().is_none(), "the request is finished");
        assert_eq!(app.home().unwrap().map_count(), 1);

        // The same folder again makes `Cave (2)`: a chosen path does not turn
        // off the import's never-overwrite rule.
        let id = app
            .home_request_path(PathTarget::ImportNewCampaign)
            .unwrap();
        app.home_path_chosen(id, &source).unwrap();
        assert!(root.join("Cave (2)/maps/one.png").is_file());
        assert!(root.join("Cave/maps/one.png").is_file());
    }

    #[test]
    fn a_chosen_folder_imports_into_an_existing_campaign() {
        let directory = TempDir::new("chosen-into");
        let root = directory.path().join("campaigns");
        let source = directory.path().join("more");
        std::fs::create_dir_all(root.join("Tomb/maps")).unwrap();
        std::fs::create_dir_all(&root).unwrap();
        write_image(&root.join("Tomb/maps/first.png"));
        write_image(&source.join("second.png"));

        let mut app = app_with_library(&root, &directory.path().join("thumbs"));
        let id = app
            .home_request_path(PathTarget::ImportIntoCampaign(0))
            .unwrap();
        app.home_path_chosen(id, &source).unwrap();

        assert!(root.join("Tomb/maps/second.png").is_file());
        assert!(root.join("Tomb/maps/first.png").is_file());
        assert_eq!(app.home().unwrap().map_count(), 2);
    }

    #[test]
    fn a_chosen_image_opens_the_editor() {
        let directory = TempDir::new("chosen-image");
        let root = directory.path().join("campaigns");
        std::fs::create_dir_all(&root).unwrap();
        let image = directory.path().join("crypt.png");
        write_image(&image);

        let mut app = app_with_library(&root, &directory.path().join("thumbs"));
        let id = app.home_request_path(PathTarget::OpenMap).unwrap();
        app.home_path_chosen(id, &image).unwrap();

        assert_eq!(app.screen, Screen::Editor);
        assert!(app
            .map_path
            .as_deref()
            .is_some_and(|path| path.ends_with("crypt.png")));
    }

    #[test]
    fn a_cancelled_dialog_changes_nothing() {
        let directory = TempDir::new("cancelled");
        let root = directory.path().join("campaigns");
        std::fs::create_dir_all(root.join("Tomb/maps")).unwrap();
        write_image(&root.join("Tomb/maps/first.png"));
        let mut app = app_with_library(&root, &directory.path().join("thumbs"));

        app.home_open_campaign_form();
        app.home_form_set_name("Quiet Tomb");
        let rows = app.home().unwrap().rows.len();
        let notice = app.home().unwrap().notice.clone();
        let id = app.home_request_path(PathTarget::CampaignFormMaps).unwrap();
        app.home_path_cancelled(id);

        let home = app.home().unwrap();
        assert!(home.path.is_none(), "the request is gone");
        assert!(home.form_open, "the form stays open");
        assert_eq!(home.form.name, "Quiet Tomb", "the draft is untouched");
        assert_eq!(home.rows.len(), rows);
        assert_eq!(home.notice, notice);
    }

    #[test]
    fn an_unavailable_dialog_falls_back_without_losing_the_form() {
        let directory = TempDir::new("unavailable");
        let root = directory.path().join("campaigns");
        let source = directory.path().join("Cave");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&source).unwrap();
        write_image(&source.join("one.png"));
        let mut app = app_with_library(&root, &directory.path().join("thumbs"));

        app.home_open_campaign_form();
        app.home_form_set_name("Tomb");
        let id = app.home_request_path(PathTarget::CampaignFormMaps).unwrap();
        app.home_path_unavailable(id, "there is no desktop portal");

        let home = app.home().unwrap();
        assert!(
            home.path().is_some_and(PathRequest::is_unavailable),
            "the fallback is showing"
        );
        assert!(home.form_open, "the form is still there");
        assert_eq!(home.form.name, "Tomb", "the name survived the failure");
        assert!(app.home_modal_open(), "the fallback is in front");

        // A bad path is reported and leaves the field and the form alone.
        app.home_set_typed_path(directory.path().join("gone").to_str().unwrap());
        assert!(app.home_accept_typed_path().is_err());
        assert_eq!(app.home().unwrap().form.name, "Tomb");
        assert!(app
            .home()
            .unwrap()
            .path()
            .is_some_and(PathRequest::is_unavailable));

        app.home_set_typed_path(source.to_str().unwrap());
        app.home_accept_typed_path()
            .expect("the typed folder is used");
        let home = app.home().unwrap();
        assert!(home.path.is_none(), "the fallback closed");
        assert!(home.form_open, "the form returned");
        assert_eq!(home.form.maps_source, source.display().to_string());

        // The form still creates the campaign with the chosen folder.
        app.home_form_create().expect("the campaign is created");
        assert!(root.join("Tomb/maps/one.png").is_file());
    }
}
