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
use pw_store::library::{Campaign, CAMPAIGN_META_DIR};
use pw_store::notes::{LoadedNote, NoteEntry, NoteIndex, NoteStore};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// The smallest the map's own notes region may be.
///
/// It holds the section line, the hint and one 38 px row with its gap, so the
/// region never becomes a title with nothing under it. At the minimum window
/// the two regions still have this much each; a shorter window lets them keep
/// both minima and scrolls the sheet instead of squeezing either to nothing.
pub const NOTES_SPLIT_TOP_MIN: f32 = 176.0;

/// The smallest the campaign's tree may be.
///
/// The header, the breadcrumb, the column head and two rows fit; the tree can
/// still be scrolled, but it is never reduced to a sliver beside the map's
/// notes.
pub const NOTES_SPLIT_BOTTOM_MIN: f32 = 190.0;

/// The divider's own height between the two regions.
pub const NOTES_SPLIT_DIVIDER: f32 = 12.0;

/// The share of the body the map's notes take the first time a map is seen.
pub const NOTES_SPLIT_DEFAULT: f32 = 0.38;

/// Everything the sheet reserves above and below the Notes body.
///
/// The 16 px sheet inset on both sides, the fixed panel header (its 28 px
/// row, the description, which wraps to two lines at 380 px in Spanish and
/// Chinese, the rules and their gaps), the 12 px gap under it and the sheet's
/// border. It is the one number that turns the window's height into the body
/// the two regions divide; a test pins it against the sheet's own constants.
pub const NOTES_PANEL_BODY_CHROME: f32 = 144.0;

/// The two regions' heights for a body, before they are laid out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NotesSplit {
    /// The map-notes region.
    pub top: f32,
    /// The campaign tree.
    pub bottom: f32,
    /// The divider between them.
    pub divider: f32,
    /// Whether both regions fit their minima in the body.
    pub fits: bool,
}

impl NotesSplit {
    /// The height the two regions and their divider need.
    pub fn total(self) -> f32 {
        self.top + self.bottom + self.divider
    }
}

/// The heights of the two regions for an available body.
///
/// A stored `fraction` is the top region's share of the space left after the
/// divider. Each region is clamped to its minimum, so a drag can never hide
/// one. When the body cannot hold both minima the split returns both minima
/// and `fits = false`; the sheet then scrolls, and every row stays reachable.
pub fn notes_split(available: f32, fraction: f32) -> NotesSplit {
    let content = (available - NOTES_SPLIT_DIVIDER).max(0.0);
    if content < NOTES_SPLIT_TOP_MIN + NOTES_SPLIT_BOTTOM_MIN {
        return NotesSplit {
            top: NOTES_SPLIT_TOP_MIN,
            bottom: NOTES_SPLIT_BOTTOM_MIN,
            divider: NOTES_SPLIT_DIVIDER,
            fits: false,
        };
    }
    let fraction = if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        NOTES_SPLIT_DEFAULT
    };
    let top = (content * fraction).clamp(NOTES_SPLIT_TOP_MIN, content - NOTES_SPLIT_BOTTOM_MIN);
    NotesSplit {
        top,
        bottom: content - top,
        divider: NOTES_SPLIT_DIVIDER,
        fits: true,
    }
}

/// The body height a window of `window_height` gives the Notes sheet.
pub fn notes_panel_body_height(window_height: f32) -> f32 {
    (window_height - NOTES_PANEL_BODY_CHROME).max(1.0)
}

/// A divider drag in progress: where the press landed and the share it began
/// from. Kept in the panel state so the model, not the view, owns the gesture
/// and a test can drive it without a window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NotesSplitDrag {
    /// The pointer's y when the press landed.
    pub pointer: f32,
    /// The top region's share at that moment.
    pub base: f32,
}

/// Which overflow menu the panel has open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotesPanelMenu {
    /// A note's menu, by its place in the campaign index.
    Note { index: usize },
    /// A folder's menu, by its row in the flat tree.
    Folder { row: usize },
}

/// The destructive action waiting for the panel's confirmation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotesPanelConfirm {
    /// A note whose file will move to the campaign's notes trash.
    Note {
        relative_path: String,
        title: String,
    },
    /// A folder whose notes move up one level; no note is deleted with it.
    Folder { path: String, count: usize },
}

/// Which item the panel's rename form is editing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotesPanelRenameTarget {
    Note { index: usize },
    Folder { row: usize },
}

/// The panel's inline rename form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotesPanelRename {
    pub target: NotesPanelRenameTarget,
    /// The note's or folder's path under `notes/`.
    pub relative_path: String,
    pub name: String,
    pub error: Option<String>,
}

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
    /// The folder the tree is showing, relative to `notes/`; `None` is the
    /// campaign's top level. The folder advances on a click, as a file
    /// manager's does, and the breadcrumb walks back out.
    pub folder: Option<String>,
    /// The internal path picker, when it is open.
    pub moving: Option<NoteMove>,
    /// The new-folder field's draft.
    pub new_folder: Option<String>,
    /// Why the last folder or move action failed.
    pub folder_error: Option<String>,
    /// The last success, for the panel's status row.
    pub notice: Option<String>,
    /// The one action that notice can take back, when there is one.
    pub notice_action: Option<NoticeAction>,
    /// The last failure, for the panel's status row.
    pub error: Option<String>,
    /// The ids of the notes attached to the open map.
    pub map_notes: Vec<Uuid>,
    /// A note the keyboard asked to open; the shell opens its window.
    pub pending_open: Option<usize>,
    /// How the tree is laid out: the same list/grid pair the tab uses.
    pub view: NoteView,
    /// Each map's divider share for this session, keyed by campaign and map.
    /// A map the DM comes back to keeps the split it was left at; a map they
    /// have not opened starts at [`NOTES_SPLIT_DEFAULT`].
    pub splits: HashMap<String, f32>,
    /// The divider drag in progress, when there is one.
    pub split_drag: Option<NotesSplitDrag>,
    /// The share a map starts at when it has no entry of its own. Normally
    /// `None`, which means [`NOTES_SPLIT_DEFAULT`]; a proof hook can set it
    /// before a map is adopted, and a test can too.
    pub default_split: Option<f32>,
    /// The overflow menu in front, when there is one.
    pub menu: Option<NotesPanelMenu>,
    /// Where the pointer opened that menu, in window coordinates.
    pub menu_at: Option<(f32, f32)>,
    /// The destructive action waiting for confirmation.
    pub confirm: Option<NotesPanelConfirm>,
    /// The rename form in front.
    pub rename: Option<NotesPanelRename>,
}

impl NotesPanelState {
    /// Forget everything: another campaign, or no campaign at all.
    ///
    /// The per-map divider shares stay: they are session state about maps,
    /// not about the rows currently loaded.
    pub fn clear(&mut self, view: NoteView) {
        let splits = std::mem::take(&mut self.splits);
        let default_split = self.default_split;
        *self = Self {
            view,
            splits,
            default_split,
            ..Self::default()
        };
    }

    /// The key a map's divider share is remembered under.
    pub fn split_key(&self) -> String {
        format!(
            "{}|{}",
            self.campaign
                .as_deref()
                .map(|path| path.to_string_lossy().into_owned())
                .unwrap_or_default(),
            self.map.as_deref().unwrap_or_default()
        )
    }

    /// The share of the body the map's notes take now.
    pub fn split_fraction(&self) -> f32 {
        self.splits
            .get(&self.split_key())
            .copied()
            .or(self.default_split)
            .unwrap_or(NOTES_SPLIT_DEFAULT)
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

    /// The folder the tree is showing, as the empty string at the top.
    pub fn shown_folder(&self) -> String {
        self.folder.clone().unwrap_or_default()
    }

    /// The folder the tree is showing.
    pub fn folder(&self) -> Option<&str> {
        self.folder.as_deref()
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
    /// The two regions' heights for the panel's body, from the stored share.
    pub fn notes_panel_split(&self, available: f32) -> NotesSplit {
        notes_split(available, self.notes_panel.split_fraction())
    }

    /// Record a new share for the open map, clamped to both minima.
    ///
    /// A body too short for both minima keeps them and scrolls; a drag there
    /// changes nothing, because there is no room a drag could honestly give.
    pub fn notes_panel_set_split_fraction(&mut self, fraction: f32, available: f32) {
        let split = notes_split(available, fraction);
        if !split.fits {
            return;
        }
        let content = (available - NOTES_SPLIT_DIVIDER).max(1.0);
        let key = self.notes_panel.split_key();
        self.notes_panel
            .splits
            .insert(key, (split.top / content).clamp(0.0, 1.0));
    }

    /// Put the open map's divider back where a fresh map starts.
    pub fn notes_panel_reset_split(&mut self) {
        let key = self.notes_panel.split_key();
        self.notes_panel.splits.remove(&key);
        self.notes_panel.default_split = None;
    }

    /// Set the share a map without an entry starts at, clamped like a drag.
    ///
    /// This is the proof hook's door: it runs before a map is adopted, so it
    /// records the session's starting share instead of a map's own entry.
    pub fn notes_panel_set_default_split_fraction(&mut self, fraction: f32, available: f32) {
        let split = notes_split(available, fraction);
        if !split.fits {
            return;
        }
        let content = (available - NOTES_SPLIT_DIVIDER).max(1.0);
        self.notes_panel.default_split = Some((split.top / content).clamp(0.0, 1.0));
    }

    /// Begin dragging the divider at `pointer`.
    pub fn notes_panel_begin_split_drag(&mut self, pointer: f32) {
        self.notes_panel.split_drag = Some(NotesSplitDrag {
            pointer,
            base: self.notes_panel.split_fraction(),
        });
    }

    /// Continue the divider drag: the pointer's movement is the change in
    /// the map-notes region's height.
    pub fn notes_panel_drag_split(&mut self, pointer: f32, available: f32) {
        let Some(drag) = self.notes_panel.split_drag else {
            return;
        };
        let content = (available - NOTES_SPLIT_DIVIDER).max(1.0);
        let fraction = drag.base + (pointer - drag.pointer) / content;
        self.notes_panel_set_split_fraction(fraction, available);
    }

    /// End the divider drag.
    pub fn notes_panel_end_split_drag(&mut self) {
        self.notes_panel.split_drag = None;
    }

    /// Whether the divider is being dragged.
    pub fn notes_panel_dragging_split(&self) -> bool {
        self.notes_panel.split_drag.is_some()
    }

    /// Open a note's overflow menu under the pointer.
    pub fn notes_panel_open_note_menu_at(&mut self, index: usize, at: (f32, f32)) -> bool {
        if self.notes_panel.index.notes.get(index).is_none() {
            return false;
        }
        self.notes_panel.menu = Some(NotesPanelMenu::Note { index });
        self.notes_panel.menu_at = Some(at);
        true
    }

    /// Open a folder's overflow menu under the pointer.
    pub fn notes_panel_open_folder_menu_at(&mut self, row: usize, at: (f32, f32)) -> bool {
        if !matches!(self.notes_panel.rows.get(row), Some(NoteRow::Folder { .. })) {
            return false;
        }
        self.notes_panel.menu = Some(NotesPanelMenu::Folder { row });
        self.notes_panel.menu_at = Some(at);
        true
    }

    /// Close the overflow menu.
    pub fn notes_panel_close_menu(&mut self) {
        self.notes_panel.menu = None;
        self.notes_panel.menu_at = None;
    }

    /// Close the menu, the rename form or the confirmation, in that order.
    ///
    /// Returns whether something was closed, so Escape can dismiss the panel's
    /// own layer before it closes the panel.
    pub fn notes_panel_dismiss_overlay(&mut self) -> bool {
        if self.notes_panel.confirm.take().is_some() {
            self.notes_panel.folder_error = None;
            return true;
        }
        if self.notes_panel.rename.take().is_some() {
            return true;
        }
        if self.notes_panel.menu.take().is_some() {
            self.notes_panel.menu_at = None;
            return true;
        }
        false
    }

    /// Ask to delete a note, with the confirmation in front.
    pub fn notes_panel_confirm_delete_note(&mut self, index: usize) -> bool {
        let Some(entry) = self.notes_panel.index.notes.get(index) else {
            return false;
        };
        self.notes_panel.confirm = Some(NotesPanelConfirm::Note {
            relative_path: entry.relative_path.clone(),
            title: entry.note.title.clone(),
        });
        self.notes_panel.menu = None;
        self.notes_panel.menu_at = None;
        true
    }

    /// Ask to delete a folder, with the confirmation in front.
    pub fn notes_panel_confirm_delete_folder(&mut self, row: usize) -> bool {
        let Some(NoteRow::Folder { path, count, .. }) = self.notes_panel.rows.get(row).cloned()
        else {
            return false;
        };
        self.notes_panel.confirm = Some(NotesPanelConfirm::Folder { path, count });
        self.notes_panel.menu = None;
        self.notes_panel.menu_at = None;
        true
    }

    /// Close the confirmation without doing anything.
    pub fn notes_panel_cancel_confirm(&mut self) {
        self.notes_panel.confirm = None;
        self.notes_panel.folder_error = None;
    }

    /// Run the confirmation in front.
    pub fn notes_panel_confirm_delete(&mut self) -> Result<String, String> {
        match self.notes_panel.confirm.clone() {
            Some(NotesPanelConfirm::Note {
                relative_path,
                title,
            }) => self.notes_panel_trash_note(&relative_path, &title),
            Some(NotesPanelConfirm::Folder { path, .. }) => {
                let result = self.notes_panel_delete_folder(&path);
                if result.is_ok() {
                    self.notes_panel.confirm = None;
                }
                result.map(|moved| {
                    pw_i18n::t_args(
                        "home.note.folder.deleted",
                        &[("name", &path), ("count", &moved.to_string())],
                    )
                })
            }
            None => Err(pw_i18n::t("home.error.nothing_to_delete").to_string()),
        }
    }

    /// Move one note's file to the campaign's notes trash and leave the
    /// notice that can put it back. The same trash the Notes tab uses.
    fn notes_panel_trash_note(
        &mut self,
        relative_path: &str,
        title: &str,
    ) -> Result<String, String> {
        let (campaign, store) = self
            .notes_panel_store()
            .ok_or_else(|| pw_i18n::t("notes.panel.error.no_campaign").to_string())?;
        let source = store.notes_dir().join(relative_path);
        let trash = campaign.path.join(CAMPAIGN_META_DIR).join("notes-trash");
        std::fs::create_dir_all(&trash).map_err(|error| error.to_string())?;
        let file_name = source
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "note.md".to_string());
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_millis())
            .unwrap_or(0);
        let mut destination = trash.join(format!("{stamp}-{file_name}"));
        let mut counter = 1;
        while destination.exists() {
            destination = trash.join(format!("{stamp}-{counter}-{file_name}"));
            counter += 1;
        }
        std::fs::rename(&source, &destination).map_err(|error| error.to_string())?;
        self.notes_panel.confirm = None;
        self.notes_panel.menu = None;
        self.notes_panel.menu_at = None;
        self.notes_panel.rename = None;
        self.refresh_notes_panel(&store);
        let message = pw_i18n::t_args("home.note.deleted", &[("name", title)]);
        self.notes_panel.notice = Some(message.clone());
        self.notes_panel.notice_action = Some(NoticeAction::RestoreNote {
            trashed: destination,
            original: source,
        });
        self.notes_panel.error = None;
        Ok(message)
    }

    /// Put a deleted note's file back where it was before a delete.
    pub fn notes_panel_restore_note(
        &mut self,
        trashed: &Path,
        original: &Path,
    ) -> Result<String, String> {
        if original.exists() {
            return Err(pw_i18n::t("home.note.restore.exists").to_string());
        }
        if let Some(parent) = original.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        std::fs::rename(trashed, original).map_err(|error| error.to_string())?;
        if let Some((_, store)) = self.notes_panel_store() {
            self.refresh_notes_panel(&store);
        }
        let name = original
            .file_stem()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| pw_i18n::t("home.section.notes").to_string());
        let message = pw_i18n::t_args("home.note.restored", &[("name", &name)]);
        self.notes_panel.notice = Some(message.clone());
        self.notes_panel.notice_action = None;
        self.notes_panel.error = None;
        Ok(message)
    }

    /// Open the rename form for a note.
    pub fn notes_panel_begin_rename_note(&mut self, index: usize) -> Option<String> {
        let entry = self.notes_panel.index.notes.get(index)?.clone();
        self.notes_panel.rename = Some(NotesPanelRename {
            target: NotesPanelRenameTarget::Note { index },
            relative_path: entry.relative_path.clone(),
            name: entry.note.title.clone(),
            error: None,
        });
        self.notes_panel.menu = None;
        self.notes_panel.menu_at = None;
        Some(entry.note.title)
    }

    /// Open the rename form for a folder, by its row in the tree.
    pub fn notes_panel_begin_rename_folder(&mut self, row: usize) -> Option<String> {
        let Some(NoteRow::Folder { path, .. }) = self.notes_panel.rows.get(row).cloned() else {
            return None;
        };
        let name = path.rsplit('/').next().unwrap_or(&path).to_string();
        self.notes_panel.rename = Some(NotesPanelRename {
            target: NotesPanelRenameTarget::Folder { row },
            relative_path: path,
            name: name.clone(),
            error: None,
        });
        self.notes_panel.menu = None;
        self.notes_panel.menu_at = None;
        Some(name)
    }

    /// Record what the rename form holds.
    pub fn notes_panel_set_rename_name(&mut self, name: &str) {
        if let Some(rename) = self.notes_panel.rename.as_mut() {
            rename.name = name.to_string();
            rename.error = None;
        }
    }

    /// Close the rename form.
    pub fn notes_panel_cancel_rename(&mut self) {
        self.notes_panel.rename = None;
    }

    /// Apply the rename in front.
    pub fn notes_panel_submit_rename(&mut self) -> Result<String, String> {
        let Some(rename) = self.notes_panel.rename.clone() else {
            return Ok(String::new());
        };
        let name = rename.name.trim().to_string();
        if name.is_empty() {
            let message = pw_i18n::t("home.note.title_required").to_string();
            if let Some(open) = self.notes_panel.rename.as_mut() {
                open.error = Some(message.clone());
            }
            return Err(message);
        }
        let (_, store) = self
            .notes_panel_store()
            .ok_or_else(|| pw_i18n::t("notes.panel.error.no_campaign").to_string())?;
        let result = match rename.target {
            NotesPanelRenameTarget::Note { index } => {
                let entry = self
                    .notes_panel
                    .index
                    .notes
                    .get(index)
                    .cloned()
                    .ok_or_else(|| pw_i18n::t("notes.panel.error.missing").to_string())?;
                let loaded = store
                    .load(&entry.relative_path)
                    .map_err(|error| error.to_string())?;
                let mut note = loaded.note;
                note.title = name.clone();
                store
                    .save_checked(&entry.relative_path, &note, loaded.stamp)
                    .map_err(|error| error.to_string())?;
                pw_i18n::t_args("home.note.renamed", &[("name", &name)])
            }
            NotesPanelRenameTarget::Folder { .. } => {
                match store.rename_folder(&rename.relative_path, &name) {
                    Ok(renamed) => {
                        let old_prefix = format!("{}/", rename.relative_path);
                        let new_prefix = format!("{renamed}/");
                        if let Some(current) = self.notes_panel.folder.clone() {
                            if current == rename.relative_path {
                                self.notes_panel.folder = Some(renamed.clone());
                            } else if let Some(rest) = current.strip_prefix(&old_prefix) {
                                self.notes_panel.folder = Some(format!("{new_prefix}{rest}"));
                            }
                        }
                        self.notes_panel.collapsed = self
                            .notes_panel
                            .collapsed
                            .iter()
                            .map(|path| {
                                if path == &rename.relative_path {
                                    renamed.clone()
                                } else if let Some(rest) = path.strip_prefix(&old_prefix) {
                                    format!("{new_prefix}{rest}")
                                } else {
                                    path.clone()
                                }
                            })
                            .collect();
                        pw_i18n::t_args("home.note.folder.renamed", &[("name", &renamed)])
                    }
                    Err(error) => {
                        let message = error.to_string();
                        if let Some(open) = self.notes_panel.rename.as_mut() {
                            open.error = Some(message.clone());
                        }
                        return Err(message);
                    }
                }
            }
        };
        self.notes_panel.rename = None;
        self.notes_panel.menu = None;
        self.notes_panel.menu_at = None;
        self.refresh_notes_panel(&store);
        self.notes_panel.notice = Some(result.clone());
        self.notes_panel.notice_action = None;
        self.notes_panel.error = None;
        Ok(result)
    }

    /// Create a campaign note in the highlighted folder, with no map
    /// association, and return it so the shell can open it in its window.
    pub fn notes_panel_new_note(&mut self) -> Result<(Campaign, LoadedNote), String> {
        let (campaign, store) = self
            .notes_panel_store()
            .ok_or_else(|| pw_i18n::t("notes.panel.error.no_campaign").to_string())?;
        let folder = self.notes_panel.shown_folder();
        let created = store
            .create_in(
                (!folder.is_empty()).then_some(folder.as_str()),
                pw_i18n::t("home.note.new_name"),
                "",
            )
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
        self.notes_panel.notice_action = None;
        self.notes_panel.error = None;
        Ok((campaign, created))
    }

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
        self.characters_open = false;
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
        self.notes_panel.menu = None;
        self.notes_panel.menu_at = None;
        self.notes_panel.confirm = None;
        self.notes_panel.rename = None;
        self.notes_panel.split_drag = None;
        self.sync_notes_panel();
    }

    /// Close the Notes panel. An open note keeps its own window and draft.
    pub fn close_notes_panel(&mut self) {
        self.notes_open = false;
        self.notes_panel.error = None;
        self.notes_panel.folder_error = None;
        self.notes_panel.moving = None;
        self.notes_panel.new_folder = None;
        self.notes_panel.menu = None;
        self.notes_panel.menu_at = None;
        self.notes_panel.confirm = None;
        self.notes_panel.rename = None;
        self.notes_panel.split_drag = None;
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
        self.notes_panel.notice_action = None;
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

    /// Activate the highlighted row: a folder advances into it, a note asks
    /// the shell to open it.
    pub fn notes_panel_activate(&mut self) -> Result<(), String> {
        match self
            .notes_panel
            .rows
            .get(self.notes_panel.selection)
            .cloned()
        {
            Some(NoteRow::Folder { path, .. }) => {
                self.notes_panel_enter_folder(&path);
                Ok(())
            }
            Some(NoteRow::Note { index, .. }) => {
                self.notes_panel.pending_open = Some(index);
                Ok(())
            }
            None => Err(pw_i18n::t("notes.panel.error.missing").to_string()),
        }
    }

    /// Show a folder of the campaign's notes, or the top level for `None`.
    pub fn notes_panel_go_to(&mut self, folder: Option<&str>) {
        let Some(folder) = folder else {
            self.notes_panel.folder = None;
            self.notes_panel.selection = 0;
            self.rebuild_notes_panel_rows();
            return;
        };
        if !self
            .notes_panel
            .index
            .folders
            .iter()
            .any(|path| path == folder)
        {
            return;
        }
        self.notes_panel.folder = Some(folder.to_string());
        self.notes_panel.selection = 0;
        self.rebuild_notes_panel_rows();
    }

    /// Advance into one of the current folder's subfolders.
    pub fn notes_panel_enter_folder(&mut self, folder: &str) {
        self.notes_panel_go_to(Some(folder));
    }

    /// Go to the parent folder, or the top level when already there.
    pub fn notes_panel_go_up(&mut self) {
        let parent = self.notes_panel.folder.as_deref().and_then(|folder| {
            folder
                .rsplit_once('/')
                .map(|(parent, _)| parent.to_string())
        });
        self.notes_panel_go_to(parent.as_deref());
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
        let parent = self.notes_panel.shown_folder();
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
                self.notes_panel.notice_action = None;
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
                if self.notes_panel.folder.as_deref().is_some_and(|current| {
                    current == folder || current.starts_with(&format!("{folder}/"))
                }) {
                    let parent = crate::home::note::note_folder_parent(folder);
                    self.notes_panel.folder = (!parent.is_empty()).then(|| parent.to_string());
                    self.notes_panel.selection = 0;
                }
                self.refresh_notes_panel(&store);
                self.notes_panel.notice = Some(pw_i18n::t_args(
                    "home.note.folder.deleted",
                    &[("name", folder), ("count", &moved.to_string())],
                ));
                self.notes_panel.notice_action = None;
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
        let previous_folder = self
            .notes_panel
            .index
            .notes
            .iter()
            .find(|entry| entry.relative_path == relative_path)
            .and_then(|entry| {
                let folder = crate::home::note::note_folder_of(entry);
                (!folder.is_empty()).then_some(folder)
            });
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
                self.notes_panel.notice_action = Some(NoticeAction::MoveNote {
                    relative_path: moved.relative_path.clone(),
                    folder: previous_folder,
                });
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
                self.notes_panel.notice_action = None;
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
        self.reconcile_notes_panel_folder();
        self.rebuild_notes_panel_rows();
    }

    fn rebuild_notes_panel_rows(&mut self) {
        let rows = crate::home::note::note_rows_for(
            &self.notes_panel.index.notes,
            &self.notes_panel.index.folders,
            self.notes_panel.folder.as_deref(),
        );
        self.notes_panel.rows = rows;
        if self.notes_panel.selection >= self.notes_panel.rows.len() {
            self.notes_panel.selection = self.notes_panel.rows.len().saturating_sub(1);
        }
    }

    /// Keep the shown folder inside the campaign's notes.
    fn reconcile_notes_panel_folder(&mut self) {
        let Some(folder) = self.notes_panel.folder.clone() else {
            return;
        };
        if self
            .notes_panel
            .index
            .folders
            .iter()
            .any(|path| path == &folder)
        {
            return;
        }
        let mut parent = folder
            .rsplit_once('/')
            .map(|(parent, _)| parent.to_string());
        while let Some(candidate) = parent {
            if self
                .notes_panel
                .index
                .folders
                .iter()
                .any(|path| path == &candidate)
            {
                self.notes_panel.folder = Some(candidate);
                self.notes_panel.selection = 0;
                return;
            }
            parent = candidate
                .rsplit_once('/')
                .map(|(parent, _)| parent.to_string());
        }
        self.notes_panel.folder = None;
        self.notes_panel.selection = 0;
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
        // opening a second editor here. The new map note sits in the map's
        // own folder, so the tree advances into it first.
        let folder = created
            .relative_path
            .rsplit_once('/')
            .map(|(folder, _)| folder.to_string())
            .unwrap_or_default();
        app.notes_panel_go_to((!folder.is_empty()).then_some(folder.as_str()));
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
        let expected = crate::home::note::note_rows_for(&index.notes, &index.folders, None);
        assert_eq!(app.notes_panel.rows, expected);
        assert!(matches!(
            app.notes_panel.rows.first(),
            Some(NoteRow::Folder { path, .. }) if path == "lore"
        ));

        app.notes_panel_move(1);
        app.notes_panel_move(1);
        app.notes_panel_move(1);
        assert_eq!(app.notes_panel.selection, 1, "the clamp keeps the last row");
        app.notes_panel_go_to(Some("lore"));
        assert!(app
            .notes_panel
            .rows
            .iter()
            .all(|row| matches!(row, NoteRow::Note { index, .. } if app.notes_panel.index.notes[*index].relative_path.starts_with("lore/"))));
        app.notes_panel_go_up();
        assert_eq!(app.notes_panel.folder, None);

        app.notes_panel_move_note_to_folder("Top.md", Some("lore"))
            .unwrap();
        assert!(directory.join("notes/lore/Top.md").is_file());
        assert!(!directory.join("notes/Top.md").exists());

        app.notes_panel_go_to(Some("lore"));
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
        let folder = created
            .relative_path
            .rsplit_once('/')
            .map(|(folder, _)| folder.to_string())
            .unwrap_or_default();
        app.notes_panel_go_to((!folder.is_empty()).then_some(folder.as_str()));
        assert!(app
            .notes_panel
            .rows
            .iter()
            .any(|row| matches!(row, NoteRow::Note { .. })));
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn the_divider_keeps_a_minimum_for_each_region() {
        let available = notes_panel_body_height(720.0);
        assert_eq!(available, 576.0);
        let content = available - NOTES_SPLIT_DIVIDER;

        let at_top = notes_split(available, 0.0);
        assert!(at_top.fits);
        assert_eq!(at_top.top, NOTES_SPLIT_TOP_MIN);
        assert_eq!(at_top.bottom, content - NOTES_SPLIT_TOP_MIN);

        let at_bottom = notes_split(available, 1.0);
        assert!(at_bottom.fits);
        assert_eq!(at_bottom.bottom, NOTES_SPLIT_BOTTOM_MIN);
        assert_eq!(at_bottom.top, content - NOTES_SPLIT_BOTTOM_MIN);

        let middle = notes_split(available, NOTES_SPLIT_DEFAULT);
        assert!(middle.fits);
        assert!((middle.top - content * NOTES_SPLIT_DEFAULT).abs() < 0.01);
        assert_eq!(middle.total(), available);

        // A body too short for both minima keeps both and reports that it
        // does not fit, so the sheet scrolls instead of hiding a region.
        let short = notes_split(300.0, 0.5);
        assert!(!short.fits);
        assert_eq!(short.top, NOTES_SPLIT_TOP_MIN);
        assert_eq!(short.bottom, NOTES_SPLIT_BOTTOM_MIN);
        assert!(short.total() > 300.0);
    }

    #[test]
    fn a_drag_moves_the_divider_within_bounds_and_the_share_survives_a_map_change() {
        let directory = temporary("split");
        let mut app = editor_at(&directory);
        app.open_notes_panel();
        let available = notes_panel_body_height(720.0);
        let content = available - NOTES_SPLIT_DIVIDER;
        let start = app.notes_panel_split(available).top;

        app.notes_panel_begin_split_drag(300.0);
        app.notes_panel_drag_split(350.0, available);
        let dragged = app.notes_panel_split(available);
        assert!((dragged.top - (start + 50.0)).abs() < 0.01);
        assert!(dragged.fits);

        // A drag past the top minimum stops at the minimum.
        app.notes_panel_begin_split_drag(500.0);
        app.notes_panel_drag_split(-10_000.0, available);
        assert_eq!(app.notes_panel_split(available).top, NOTES_SPLIT_TOP_MIN);

        // And past the bottom minimum stops at the bottom minimum.
        app.notes_panel_begin_split_drag(100.0);
        app.notes_panel_drag_split(10_000.0, available);
        assert_eq!(
            app.notes_panel_split(available).bottom,
            NOTES_SPLIT_BOTTOM_MIN
        );
        app.notes_panel_end_split_drag();
        assert!(!app.notes_panel_dragging_split());

        // A double-click's reset returns the open map to the fresh share.
        app.notes_panel_reset_split();
        assert!(
            (app.notes_panel_split(available).top - content * NOTES_SPLIT_DEFAULT).abs() < 0.01
        );

        // The share is remembered per map for the session.
        let key = app.notes_panel.split_key();
        app.notes_panel.splits.insert(key, 0.62);
        let remembered = app.notes_panel_split(available).top;
        app.notes_panel.map = Some("maps/Hall.png".to_string());
        assert!(
            (app.notes_panel_split(available).top - content * NOTES_SPLIT_DEFAULT).abs() < 0.01
        );
        app.notes_panel.map = Some("maps/Keep.png".to_string());
        assert!((app.notes_panel_split(available).top - remembered).abs() < 0.01);

        // A body too short to hold both minima refuses the drag; the regions
        // keep their minima and the sheet scrolls.
        app.notes_panel_begin_split_drag(100.0);
        app.notes_panel_drag_split(400.0, 240.0);
        assert!(!app.notes_panel_split(240.0).fits);
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn a_divider_drag_changes_the_share_and_a_move_with_no_press_does_nothing() {
        let directory = temporary("split-drag-model");
        let mut app = editor_at(&directory);
        app.open_notes_panel();
        let available = notes_panel_body_height(720.0);
        let before = app.notes_panel_split(available).top;

        // A move that was never preceded by a press is not a drag.
        app.notes_panel_drag_split(400.0, available);
        assert_eq!(app.notes_panel_split(available).top, before);
        assert!(!app.notes_panel_dragging_split());

        // Down, move, up: the pointer's 60 px become the share's 60 px.
        app.notes_panel_begin_split_drag(300.0);
        app.notes_panel_drag_split(360.0, available);
        assert!((app.notes_panel_split(available).top - (before + 60.0)).abs() < 0.01);
        app.notes_panel_end_split_drag();
        assert!(!app.notes_panel_dragging_split());

        // The release happened far outside the divider's row. A move after
        // that release has no press and must not move the divider again.
        let released = app.notes_panel_split(available).top;
        app.notes_panel_drag_split(10_000.0, available);
        assert_eq!(app.notes_panel_split(available).top, released);
        assert!(!app.notes_panel_dragging_split());

        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn deleting_a_map_note_uses_the_tabs_trash_and_the_notice_restores_it() {
        let directory = temporary("trash");
        let mut app = editor_at(&directory);
        app.open_notes_panel();
        let (_, created) = app.new_map_note().unwrap();
        let index = app
            .notes_panel
            .index
            .notes
            .iter()
            .position(|entry| entry.note.id == created.note.id)
            .unwrap();
        assert!(app.notes_panel_confirm_delete_note(index));
        app.notes_panel_confirm_delete().expect("the delete runs");

        let trash = directory.join(CAMPAIGN_META_DIR).join("notes-trash");
        let files: Vec<_> = std::fs::read_dir(&trash)
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .collect();
        assert_eq!(files.len(), 1, "one file moved to the campaign's trash");
        assert!(!directory
            .join("notes")
            .join(&created.relative_path)
            .exists());
        assert_eq!(app.notes_panel.map_note_count(), 0);

        let Some(NoticeAction::RestoreNote { trashed, original }) =
            app.notes_panel.notice_action.clone()
        else {
            panic!("the delete leaves the one action that can put it back");
        };
        app.notes_panel_restore_note(&trashed, &original)
            .expect("the file goes back");
        assert!(directory
            .join("notes")
            .join(&created.relative_path)
            .is_file());
        assert_eq!(app.notes_panel.map_note_count(), 1);
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn a_folder_menu_deletes_only_after_the_confirmation_and_moves_its_notes_up() {
        let directory = temporary("folder-menu");
        std::fs::create_dir_all(directory.join("notes/lore")).unwrap();
        std::fs::write(directory.join("notes/lore/Hall.md"), "# Hall\n").unwrap();
        let mut app = editor_at(&directory);
        app.open_notes_panel();
        let row = app
            .notes_panel
            .rows
            .iter()
            .position(|row| matches!(row, NoteRow::Folder { path, .. } if path == "lore"))
            .expect("the folder row");

        assert!(app.notes_panel_open_folder_menu_at(row, (700.0, 300.0)));
        assert_eq!(
            app.notes_panel.menu,
            Some(NotesPanelMenu::Folder { row }),
            "the menu names the pressed folder"
        );
        assert!(app.notes_panel_confirm_delete_folder(row));
        assert!(
            app.notes_panel.menu.is_none(),
            "a menu becomes a confirmation"
        );
        assert!(
            directory.join("notes/lore").is_dir(),
            "nothing before the press"
        );
        app.notes_panel_confirm_delete().expect("the delete runs");
        assert!(!directory.join("notes/lore").exists());
        assert!(
            directory.join("notes/Hall.md").is_file(),
            "the note moves up"
        );
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn the_folder_and_note_rename_forms_write_the_tree() {
        let directory = temporary("rename");
        std::fs::create_dir_all(directory.join("notes/lore")).unwrap();
        std::fs::write(directory.join("notes/lore/Hall.md"), "# Hall\n").unwrap();
        let mut app = editor_at(&directory);
        app.open_notes_panel();
        let row = app
            .notes_panel
            .rows
            .iter()
            .position(|row| matches!(row, NoteRow::Folder { path, .. } if path == "lore"))
            .unwrap();
        assert_eq!(
            app.notes_panel_begin_rename_folder(row).as_deref(),
            Some("lore")
        );
        app.notes_panel_set_rename_name("legend");
        app.notes_panel_submit_rename().unwrap();
        assert!(directory.join("notes/legend/Hall.md").is_file());

        app.refresh_notes_panel(&NoteStore::new(&directory));
        let index = app
            .notes_panel
            .index
            .notes
            .iter()
            .position(|entry| entry.relative_path == "legend/Hall.md")
            .unwrap();
        app.notes_panel_begin_rename_note(index);
        app.notes_panel_set_rename_name("The Hall");
        app.notes_panel_submit_rename().unwrap();
        let loaded = NoteStore::new(&directory).load("legend/Hall.md").unwrap();
        assert_eq!(loaded.note.title, "The Hall");
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn the_two_regions_are_the_maps_notes_and_the_whole_campaign_tree() {
        let directory = temporary("two-regions");
        std::fs::create_dir_all(directory.join("notes/Keep")).unwrap();
        std::fs::write(directory.join("notes/Keep/Attached.md"), "# Attached\n").unwrap();
        std::fs::write(directory.join("notes/Elsewhere.md"), "# Elsewhere\n").unwrap();
        let mut app = editor_at(&directory);
        app.open_notes_panel();
        let store = NoteStore::new(&directory);
        let attached =
            store.create_in_with_maps(Some("Keep"), "Attached", "", &["maps/Keep.png".to_string()]);
        let attached = attached.unwrap();
        app.refresh_notes_panel(&store);
        // The top region is only what carries the map.
        assert_eq!(app.notes_panel.map_note_count(), 1);
        assert_eq!(
            app.notes_panel.map_note(0).unwrap().note.id,
            attached.note.id
        );
        // The tree is the campaign's whole notes folder.
        let tree_paths: Vec<&str> = app
            .notes_panel
            .index
            .notes
            .iter()
            .map(|entry| entry.relative_path.as_str())
            .collect();
        assert!(tree_paths.contains(&"Keep/Attached.md"));
        assert!(tree_paths.contains(&"Elsewhere.md"));
        // The picked campaign-note action writes no map association.
        let (_, created) = app.notes_panel_new_note().unwrap();
        assert!(created.note.frontmatter.maps().is_empty());
        let _ = std::fs::remove_dir_all(&directory);
    }
}
