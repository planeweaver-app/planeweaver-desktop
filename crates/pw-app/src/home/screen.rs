//! The start screen's methods on the application: opening it, the modal
//! actions, and the one keyboard model that knows about both.
//!
//! These are thin translations from the shell's clicks and keys to the
//! window-free state in [`super::HomeState`], its [`super::PathRequest`] and
//! [`super::form::CampaignForm`]. Keeping them here leaves `mod.rs` to the
//! campaign state and the screen's own list.

use super::*;
use std::path::{Path, PathBuf};

impl App {
    /// Become the start screen, reading the library the environment selects.
    ///
    /// The editor is what [`App::new`] builds; a shell that was started with
    /// no map to show calls this instead. The document underneath is left
    /// exactly as it was, so a map can still be opened from the cards.
    pub fn open_home(&mut self) {
        self.show_home(HomeState::load());
    }

    /// Become the start screen over a given campaign library.
    pub fn open_home_with(&mut self, library: pw_store::library::CampaignLibrary) {
        self.show_home(HomeState::new(library));
    }

    fn show_home(&mut self, home: HomeState) {
        // The screen and the editor's library panel then read the same
        // roots, thumbnail cache and import rules; opening a map from here
        // never re-reads the configuration behind the screen's back.
        self.campaign_library = Some(home.library.clone());
        self.screen = Screen::Home;
        self.home = Some(home);
        self.close_panels();
    }

    /// Whether the start screen is the window.
    pub fn is_home(&self) -> bool {
        self.screen == Screen::Home
    }

    /// The start screen's state, when it is the window.
    pub fn home(&self) -> Option<&HomeState> {
        self.home.as_ref()
    }

    /// The start screen's state, for a field to change.
    pub fn home_mut(&mut self) -> Option<&mut HomeState> {
        self.home.as_mut()
    }

    /// Scan the campaign library again.
    pub fn refresh_home(&mut self) {
        if let Some(home) = self.home.as_mut() {
            home.refresh();
        }
        self.sync_media();
    }

    /// Scan again because the refresh control was pressed, and count the
    /// press so the control can spin.
    pub fn home_refresh_pressed(&mut self) {
        if let Some(home) = self.home.as_mut() {
            home.refresh_pressed();
        }
        self.sync_media();
    }

    /// Put the highlight on one card.
    pub fn set_home_selection(&mut self, index: usize) {
        if let Some(home) = self.home.as_mut() {
            home.select(index);
        }
    }

    /// Put the highlight on a card by the row it names.
    pub fn home_select_row(&mut self, row: HomeRow) {
        if let Some(home) = self.home.as_mut() {
            if let Some(index) = home.rows.iter().position(|candidate| *candidate == row) {
                home.select(index);
            }
        }
    }

    /// Move the highlight by `delta` cards.
    pub fn home_move(&mut self, delta: isize) {
        if let Some(home) = self.home.as_mut() {
            home.move_selection(delta);
        }
    }

    /// Open one campaign: its maps, characters and notes become the screen.
    pub fn home_open_campaign(&mut self, index: usize) -> bool {
        let opened = self
            .home
            .as_mut()
            .is_some_and(|home| home.open_campaign(index));
        if opened {
            self.sync_media();
        }
        opened
    }

    /// Open the campaign a path names, when the scan has it.
    ///
    /// The editor uses this on its way home: a DM who was painting a map of
    /// a campaign comes back to that campaign, not to a bare list.
    pub fn home_open_campaign_path(&mut self, path: &Path) -> bool {
        let Some(home) = self.home.as_mut() else {
            return false;
        };
        let Some(index) = home.campaign_position(path) else {
            return false;
        };
        let opened = home.open_campaign(index);
        if opened {
            self.sync_media();
        }
        opened
    }

    /// Put the map cards' highlight on the map a path names, when the open
    /// campaign holds it.
    ///
    /// The editor uses this on its way home: the DM comes back to the map
    /// they were painting, not to the first card in the folder.
    pub fn home_select_path(&mut self, path: &Path) -> bool {
        let Some(home) = self.home.as_mut() else {
            return false;
        };
        let index = home
            .rows
            .iter()
            .position(|row| home.map(*row).is_some_and(|map| same_path(&map.path, path)));
        match index {
            Some(index) => {
                home.select(index);
                home.set_focus(HomeFocus::Cards);
                true
            }
            None => false,
        }
    }

    /// Open the campaign the campaign list is pointing at.
    pub fn home_open_selected_campaign(&mut self) -> bool {
        self.home
            .as_mut()
            .is_some_and(HomeState::open_selected_campaign)
    }

    /// Close the open campaign and show the list on its own.
    ///
    /// A note in front is flushed first; a save the disk refused keeps both
    /// the note and the campaign open, so the text is never dropped by a
    /// close.
    pub fn home_close_campaign(&mut self) {
        if !self.home_close_note() {
            return;
        }
        self.media_close_viewer();
        self.media_delete = None;
        if let Some(home) = self.home.as_mut() {
            home.close_campaign();
            home.notice = None;
        }
    }

    /// Turn one section's category editing on or off.
    pub fn home_set_categories_editing(&mut self, section: super::CategorySection, editing: bool) {
        if let Some(home) = self.home.as_mut() {
            home.set_categories_editing(section, editing);
        }
    }

    /// Fold or unfold one category, or the top-level group, in one section.
    pub fn home_toggle_category(&mut self, section: super::CategorySection, folder: Option<&str>) {
        if let Some(home) = self.home.as_mut() {
            home.toggle_category(section, folder);
        }
    }

    /// Show or hide one section's new-category field.
    pub fn home_set_new_category_open(&mut self, section: super::CategorySection, open: bool) {
        if let Some(home) = self.home.as_mut() {
            home.set_new_category_open(section, open);
        }
    }

    /// Open one category header's menu, by its place in the section's order.
    pub fn home_open_category_menu_at(
        &mut self,
        section: super::CategorySection,
        index: usize,
        at: (f32, f32),
    ) -> bool {
        self.home
            .as_mut()
            .is_some_and(|home| home.open_category_menu(section, index, Some(at)))
    }

    /// Create a category folder in the open campaign and put it last.
    pub fn home_create_category(&mut self, name: &str) -> Result<(), String> {
        let campaign = self
            .home
            .as_ref()
            .and_then(HomeState::opened_campaign)
            .cloned()
            .ok_or_else(|| pw_i18n::t("home.error.open_campaign").to_string())?;
        let library = self
            .campaign_library
            .as_ref()
            .ok_or_else(|| pw_i18n::t("library.error.not_loaded").to_string())?
            .clone();
        let created = match super::categories::create_folder(&library, &campaign, name) {
            Ok(created) => created,
            Err(error) => {
                return Err(self.home_fail(pw_i18n::t_args(
                    "home.error.category",
                    &[("reason", &error)],
                )))
            }
        };
        if let Some(home) = self.home.as_mut() {
            home.set_categories_editing(super::CategorySection::Maps, true);
            home.set_new_category_open(super::CategorySection::Maps, false);
            home.map_categories
                .collapsed
                .retain(|folder| folder != &created);
            home.notice = Some(pw_i18n::t_args(
                "home.notice.category_created",
                &[("category", &created)],
            ));
            home.notice_action = None;
            home.error = None;
            home.refresh();
        }
        Ok(())
    }

    /// Move a category to another place in the order.
    pub fn home_reorder_categories(&mut self, from: usize, to: usize) -> Result<(), String> {
        let campaign = self
            .home
            .as_ref()
            .and_then(HomeState::opened_campaign)
            .cloned()
            .ok_or_else(|| pw_i18n::t("home.error.open_campaign").to_string())?;
        if let Err(error) = super::categories::reorder(&campaign, from, to) {
            return Err(self.home_fail(pw_i18n::t_args(
                "home.error.category",
                &[("reason", &error)],
            )));
        }
        if let Some(home) = self.home.as_mut() {
            home.error = None;
            home.refresh();
        }
        Ok(())
    }

    /// Delete a category: its maps move to the top level, never to the trash.
    pub fn home_delete_category(&mut self, folder: &str) -> Result<usize, String> {
        let campaign = self
            .home
            .as_ref()
            .and_then(HomeState::opened_campaign)
            .cloned()
            .ok_or_else(|| pw_i18n::t("home.error.open_campaign").to_string())?;
        let library = self
            .campaign_library
            .as_ref()
            .ok_or_else(|| pw_i18n::t("library.error.not_loaded").to_string())?
            .clone();
        let moved = match super::categories::remove_folder(&library, &campaign, folder) {
            Ok(moved) => moved,
            Err(error) => {
                return Err(self.home_fail(pw_i18n::t_args(
                    "home.error.category",
                    &[("reason", &error)],
                )))
            }
        };
        if let Some(home) = self.home.as_mut() {
            home.map_categories.collapsed.retain(|name| name != folder);
            home.notice = Some(if moved == 0 {
                pw_i18n::t_args(
                    "home.notice.category_deleted_empty",
                    &[("category", folder)],
                )
            } else {
                pw_i18n::t_args(
                    "home.notice.category_deleted",
                    &[("category", folder), ("count", &moved.to_string())],
                )
            });
            home.notice_action = None;
            home.error = None;
            home.refresh();
        }
        Ok(moved)
    }

    /// Rename one category, whichever section it belongs to.
    pub fn home_rename_category(
        &mut self,
        section: super::CategorySection,
        folder: &str,
        name: &str,
    ) -> Result<String, String> {
        match self.home.as_mut() {
            Some(home) => home.rename_category(section, folder, name),
            None => Err(pw_i18n::t("home.error.open_campaign").to_string()),
        }
    }

    /// Move one category to another place in its section's order.
    pub fn home_move_category(
        &mut self,
        section: super::CategorySection,
        from: usize,
        to: usize,
    ) -> Result<(), String> {
        match section {
            super::CategorySection::Maps => self.home_reorder_categories(from, to),
            super::CategorySection::Characters => match self.home.as_mut() {
                Some(home) => home.move_character_category(from, to),
                None => Err(pw_i18n::t("home.error.open_campaign").to_string()),
            },
        }
    }

    /// Delete one category of either section: its contents move up first.
    pub fn home_delete_category_for(
        &mut self,
        section: super::CategorySection,
        folder: &str,
    ) -> Result<usize, String> {
        match section {
            super::CategorySection::Maps => self.home_delete_category(folder),
            super::CategorySection::Characters => match self.home.as_mut() {
                Some(home) => home.delete_character_category(folder),
                None => Err(pw_i18n::t("home.error.open_campaign").to_string()),
            },
        }
    }

    /// Move one map into a category, or back to the top level.
    pub fn home_move_map_to_category(
        &mut self,
        path: &Path,
        folder: Option<&str>,
    ) -> Result<(), String> {
        let campaign = self
            .home
            .as_ref()
            .and_then(|home| {
                home.campaigns()
                    .iter()
                    .find(|campaign| {
                        campaign
                            .maps
                            .iter()
                            .any(|map| crate::same_path(&map.path, path))
                    })
                    .cloned()
            })
            .ok_or_else(|| pw_i18n::t("home.error.campaign_gone").to_string())?;
        let library = self
            .campaign_library
            .as_ref()
            .ok_or_else(|| pw_i18n::t("library.error.not_loaded").to_string())?
            .clone();
        let name = campaign
            .maps
            .iter()
            .find(|map| crate::same_path(&map.path, path))
            .map(|map| map.name.clone())
            .unwrap_or_default();
        let previous_folder = campaign
            .maps
            .iter()
            .find(|map| crate::same_path(&map.path, path))
            .and_then(|map| map.folder.clone());
        let destination = match super::categories::move_map(&library, &campaign, path, folder) {
            Ok(destination) => destination,
            Err(error) => {
                return Err(self.home_fail(pw_i18n::t_args(
                    "home.error.category",
                    &[("reason", &error)],
                )))
            }
        };
        if let Some(home) = self.home.as_mut() {
            home.notice = Some(match folder {
                Some(folder) => pw_i18n::t_args(
                    "home.notice.map_moved",
                    &[("name", &name), ("category", folder)],
                ),
                None => pw_i18n::t_args("home.notice.map_moved_top", &[("name", &name)]),
            });
            home.notice_action = Some(super::NoticeAction::MoveMap {
                path: destination.clone(),
                folder: previous_folder,
            });
            home.error = None;
            home.refresh();
        }
        self.home_select_path(&destination);
        Ok(())
    }

    /// Choose or replace one campaign's icon.
    pub fn home_set_campaign_icon(
        &mut self,
        index: usize,
        source: &Path,
    ) -> Result<String, String> {
        let campaign = self
            .home
            .as_ref()
            .and_then(|home| home.campaigns().get(index))
            .cloned()
            .ok_or_else(|| pw_i18n::t("home.error.campaign_gone").to_string())?;
        if let Err(reason) = super::icon::set_icon(&campaign, source) {
            return Err(self.home_fail(pw_i18n::t_args("home.error.icon", &[("reason", &reason)])));
        }
        if let Some(home) = self.home.as_mut() {
            home.icon_picker = None;
            home.icon_picker_error = None;
            home.notice = Some(pw_i18n::t_args(
                "home.notice.icon_set",
                &[("name", &campaign.name)],
            ));
            home.notice_action = None;
            home.error = None;
            home.refresh();
        }
        Ok(campaign.name)
    }

    /// Open a campaign's icon dialog.
    pub fn home_open_icon_picker(&mut self, index: usize) -> bool {
        self.home
            .as_mut()
            .is_some_and(|home| home.open_icon_picker(index))
    }

    /// Store one of the shipped presets as a campaign's icon.
    ///
    /// A preset that will not write is reported inside the dialog and the
    /// dialog stays open; nothing is written and no other tile is affected.
    pub fn home_choose_icon_preset(&mut self, id: &str) -> Result<(), String> {
        let Some(index) = self.home.as_ref().and_then(|home| home.icon_picker) else {
            return Err(pw_i18n::t("home.error.campaign_gone").to_string());
        };
        let Some(campaign) = self
            .home
            .as_ref()
            .and_then(|home| home.campaigns().get(index))
            .cloned()
        else {
            return Err(pw_i18n::t("home.error.campaign_gone").to_string());
        };
        let Some(preset) = super::campaign_icon_preset(id) else {
            let message = pw_i18n::t("home.error.icon_preset").to_string();
            if let Some(home) = self.home.as_mut() {
                home.icon_picker_error = Some(message.clone());
            }
            return Err(message);
        };
        if let Err(reason) = super::icon::set_preset_icon(&campaign, preset.svg) {
            let message = pw_i18n::t_args("home.error.icon", &[("reason", &reason)]);
            if let Some(home) = self.home.as_mut() {
                home.icon_picker_error = Some(message.clone());
            }
            return Err(message);
        }
        if let Some(home) = self.home.as_mut() {
            home.icon_picker = None;
            home.icon_picker_error = None;
            home.notice = Some(pw_i18n::t_args(
                "home.notice.icon_set",
                &[("name", &campaign.name)],
            ));
            home.notice_action = None;
            home.error = None;
            home.refresh();
        }
        Ok(())
    }

    /// Remove one campaign's icon.
    pub fn home_clear_campaign_icon(&mut self, index: usize) -> Result<String, String> {
        let campaign = self
            .home
            .as_ref()
            .and_then(|home| home.campaigns().get(index))
            .cloned()
            .ok_or_else(|| pw_i18n::t("home.error.campaign_gone").to_string())?;
        let removed = match super::icon::clear_icon(&campaign) {
            Ok(removed) => removed,
            Err(reason) => {
                return Err(
                    self.home_fail(pw_i18n::t_args("home.error.icon", &[("reason", &reason)]))
                )
            }
        };
        if removed {
            if let Some(home) = self.home.as_mut() {
                home.notice = Some(pw_i18n::t_args(
                    "home.notice.icon_removed",
                    &[("name", &campaign.name)],
                ));
                home.notice_action = None;
                home.error = None;
                home.refresh();
            }
        }
        Ok(campaign.name)
    }

    /// Show one of the open campaign's collections.
    pub fn home_set_section(&mut self, section: HomeSection) {
        if section != HomeSection::Media {
            // Leaving the Media tab leaves its viewer: the player is a part
            // of that surface, not a window that follows the DM around.
            self.media_close_viewer();
            self.media_delete = None;
        }
        if let Some(home) = self.home.as_mut() {
            home.set_section(section);
        }
    }

    /// Move the section tab by one.
    pub fn home_move_section(&mut self, delta: isize) {
        if let Some(home) = self.home.as_mut() {
            home.move_section(delta);
        }
    }

    /// Step the keyboard group.
    pub fn home_focus_next(&mut self, backwards: bool) {
        if let Some(home) = self.home.as_mut() {
            home.focus_next(backwards);
        }
    }

    /// Put the arrows on one group.
    pub fn home_set_focus(&mut self, focus: HomeFocus) {
        if let Some(home) = self.home.as_mut() {
            home.set_focus(focus);
        }
    }

    /// Move the campaign list's highlight by one.
    pub fn home_move_campaign(&mut self, delta: isize) {
        if let Some(home) = self.home.as_mut() {
            home.move_campaign(delta);
        }
    }

    /// Point the campaign list at one row.
    pub fn home_select_campaign(&mut self, index: usize) {
        if let Some(home) = self.home.as_mut() {
            home.select_campaign(index);
        }
    }

    /// Whether the start screen has a modal in front.
    pub fn home_modal_open(&self) -> bool {
        self.home.as_ref().is_some_and(HomeState::is_modal_open)
    }

    /// Show the new-campaign form with a fresh draft.
    pub fn home_open_campaign_form(&mut self) {
        if let Some(home) = self.home.as_mut() {
            home.open_campaign_form();
        }
    }

    /// Open the Settings sheet over the start screen.
    pub fn home_open_settings(&mut self) {
        self.open_home_settings();
    }

    /// The library roots the global Settings sheet is editing.
    pub fn home_settings_roots(&self) -> &[PathBuf] {
        &self.settings_roots
    }

    /// Which sections the sheet draws.
    pub fn settings_scope(&self) -> SettingsScope {
        self.settings_scope
    }

    /// Open one campaign's overflow menu.
    pub fn home_open_campaign_menu(&mut self, index: usize) -> bool {
        self.home
            .as_mut()
            .is_some_and(|home| home.open_campaign_menu(index))
    }

    /// Open one campaign's overflow menu under the pointer.
    pub fn home_open_campaign_menu_at(&mut self, index: usize, at: (f32, f32)) -> bool {
        self.home
            .as_mut()
            .is_some_and(|home| home.open_campaign_menu_at(index, at))
    }

    /// Open one map card's overflow menu.
    pub fn home_open_map_menu(&mut self, row: HomeRow) -> bool {
        self.home
            .as_mut()
            .is_some_and(|home| home.open_map_menu(row))
    }

    /// Open one character's menu under the pointer.
    pub fn home_open_character_menu_at(&mut self, index: usize, at: (f32, f32)) -> bool {
        self.home
            .as_mut()
            .is_some_and(|home| home.open_character_menu_at(index, at))
    }

    /// Open one note's menu under the pointer.
    pub fn home_open_note_menu_at(&mut self, index: usize, at: (f32, f32)) -> bool {
        self.home
            .as_mut()
            .is_some_and(|home| home.open_note_menu_at(index, at))
    }

    /// Open one note folder's menu under the pointer.
    pub fn home_open_folder_menu_at(&mut self, row: usize, at: (f32, f32)) -> bool {
        self.home
            .as_mut()
            .is_some_and(|home| home.open_folder_menu_at(row, at))
    }

    /// Ask to delete a folder, with the confirmation in front.
    pub fn home_confirm_delete_folder(&mut self, row: usize) -> bool {
        self.home
            .as_mut()
            .is_some_and(|home| home.open_delete_folder_confirm(row))
    }

    /// Open a character's or a note's rename form.
    pub fn home_open_item_rename(&mut self, target: super::RenameTarget, index: usize) -> bool {
        self.home
            .as_mut()
            .is_some_and(|home| home.open_item_rename(target, index))
    }

    /// Record what the item rename field holds.
    pub fn home_set_item_rename_name(&mut self, name: &str) {
        if let Some(home) = self.home.as_mut() {
            home.set_item_rename_name(name);
        }
    }

    /// Apply the item rename in front.
    pub fn home_submit_item_rename(&mut self) -> Result<(), String> {
        // A map that is open in the editor keeps its document and session
        // path in `App`; renaming the file behind it would leave both
        // pointing at a file that no longer exists.
        if let Some(rename) = self
            .home
            .as_ref()
            .and_then(|home| home.item_rename.as_ref())
        {
            if rename.target == super::RenameTarget::Map {
                if let (Some(path), Some(open)) = (rename.path.as_ref(), self.map_path.as_ref()) {
                    if same_path(path, open) {
                        return Err(pw_i18n::t("library.error.open_other").to_string());
                    }
                }
            }
        }
        let result = self
            .home
            .as_mut()
            .ok_or("the start screen is not showing")?
            .submit_item_rename();
        self.finish_home_action(result)
    }

    /// Open one map card's overflow menu under the pointer.
    pub fn home_open_map_menu_at(&mut self, row: HomeRow, at: (f32, f32)) -> bool {
        self.home
            .as_mut()
            .is_some_and(|home| home.open_map_menu_at(row, at))
    }

    /// Open the overflow menu for whatever the keyboard is on.
    pub fn home_open_selected_menu(&mut self) -> bool {
        let Some(home) = self.home.as_ref() else {
            return false;
        };
        match home.focus() {
            HomeFocus::Cards => home
                .rows
                .get(home.selection)
                .copied()
                .is_some_and(|row| self.home_open_map_menu(row)),
            HomeFocus::Campaigns => home
                .campaign_selection
                .is_some_and(|index| self.home_open_campaign_menu(index)),
            // The tabs and the top bar have no row of their own; their menu
            // is the selected campaign's, or the open campaign's when the
            // rail points at nothing.
            _ => home
                .campaign_selection
                .or_else(|| home.opened_index())
                .is_some_and(|index| self.home_open_campaign_menu(index)),
        }
    }

    /// Dismiss the open menu.
    pub fn home_close_menu(&mut self) {
        if let Some(home) = self.home.as_mut() {
            home.close_menu();
        }
    }

    /// Move between the top bar's Settings and New campaign controls.
    pub fn home_move_action(&mut self, delta: isize) {
        if let Some(home) = self.home.as_mut() {
            home.move_action(delta);
        }
    }

    /// Ask to delete the selected map card.
    pub fn home_confirm_delete_map(&mut self, row: HomeRow) -> bool {
        self.home
            .as_mut()
            .is_some_and(|home| home.open_delete_map_confirm(row))
    }

    /// Ask to delete one campaign, gated on its typed name.
    pub fn home_confirm_delete_campaign(&mut self, index: usize) -> bool {
        self.home
            .as_mut()
            .is_some_and(|home| home.open_delete_campaign_confirm(index))
    }

    /// Record what the confirmation's typed-name field holds.
    pub fn home_set_confirm_typed(&mut self, text: &str) {
        if let Some(home) = self.home.as_mut() {
            home.set_confirm_typed(text);
        }
    }

    /// Run the confirmation in front, if its button is enabled.
    pub fn home_confirm_delete(&mut self) -> Result<(), String> {
        let Some(confirm) = self.home.as_ref().and_then(|home| home.confirm.clone()) else {
            return Err(pw_i18n::t("home.error.nothing_to_delete").to_string());
        };
        if !confirm.typed_matches() {
            return Err(pw_i18n::t("home.error.type_name").to_string());
        }
        if confirm.character_id().is_some() {
            let result = self
                .home
                .as_mut()
                .expect("the confirmation came from the start screen")
                .delete_confirmed_character();
            return self.finish_home_action(result);
        }
        if confirm.note_relative_path().is_some() {
            let result = self
                .home
                .as_mut()
                .expect("the confirmation came from the start screen")
                .delete_confirmed_note();
            return self.finish_home_action(result);
        }
        if confirm.folder_path().is_some() {
            let result = self
                .home
                .as_mut()
                .expect("the confirmation came from the start screen")
                .delete_confirmed_folder();
            return self.finish_home_action(result);
        }
        if let Some(path) = confirm.map_path() {
            let entry = self
                .home
                .as_ref()
                .and_then(|home| {
                    home.campaigns()
                        .iter()
                        .find(|campaign| same_path(&campaign.path, confirm.campaign()))
                })
                .cloned();
            let Some(entry) = entry else {
                return Err(pw_i18n::t("home.error.campaign_gone").to_string());
            };
            let result = self.library_delete_map_in(&entry, path);
            match result {
                Ok(message) => {
                    if let Some(home) = self.home.as_mut() {
                        home.confirm = None;
                        home.notice = Some(message);
                        home.notice_action =
                            home.library.trash(&entry).into_iter().next().map(|trash| {
                                super::NoticeAction::RestoreMap {
                                    campaign: entry.clone(),
                                    entry: trash.id,
                                }
                            });
                        home.error = None;
                        home.refresh();
                    }
                    Ok(())
                }
                Err(error) => {
                    if let Some(home) = self.home.as_mut() {
                        home.error = Some(error.clone());
                    }
                    Err(error)
                }
            }
        } else {
            let result = self
                .home
                .as_mut()
                .expect("the confirmation came from the start screen")
                .delete_confirmed_campaign();
            self.finish_home_action(result)
        }
    }

    /// Put a deleted note's file back from the campaign's notes trash.
    ///
    /// The editor's Notes panel deletes into the same trash, so with no start
    /// screen open the panel's own reader puts the file back and refreshes
    /// the tree it is showing.
    pub fn home_restore_note(&mut self, trashed: &Path, original: &Path) -> Result<(), String> {
        if self.home.is_none() {
            return self.notes_panel_restore_note(trashed, original).map(|_| ());
        }
        let result = self
            .home
            .as_mut()
            .expect("the start screen is open")
            .restore_trashed_note(trashed, original);
        self.finish_home_action(result)
    }

    /// Put one trashed map of the open campaign back.
    pub fn home_restore_map(&mut self, id: &str) -> Result<(), String> {
        let Some(campaign) = self
            .home
            .as_ref()
            .and_then(|home| home.opened_campaign().cloned())
        else {
            return Err(pw_i18n::t("home.error.open_campaign").to_string());
        };
        let result = self.library_restore_in(&campaign, id);
        match result {
            Ok(message) => {
                if let Some(home) = self.home.as_mut() {
                    home.notice = Some(message);
                    home.notice_action = None;
                    home.error = None;
                    home.refresh();
                }
                Ok(())
            }
            Err(error) => {
                if let Some(home) = self.home.as_mut() {
                    home.error = Some(error.clone());
                }
                Err(error)
            }
        }
    }

    /// Open the rename form for one campaign.
    pub fn home_open_rename(&mut self, index: usize) -> bool {
        self.home
            .as_mut()
            .is_some_and(|home| home.open_rename_campaign(index))
    }

    /// Record what the rename form's field holds.
    pub fn home_set_rename_name(&mut self, name: &str) {
        if let Some(home) = self.home.as_mut() {
            home.set_rename_name(name);
        }
    }

    /// Rename the campaign the form names.
    pub fn home_submit_rename(&mut self) -> Result<(), String> {
        let result = self
            .home
            .as_mut()
            .ok_or("the start screen is not showing")?
            .rename_campaign();
        self.finish_home_action(result)
    }

    /// The folder of one campaign in the list, for the file manager.
    pub fn home_campaign_folder(&self, index: usize) -> Option<PathBuf> {
        self.home
            .as_ref()?
            .campaigns()
            .get(index)
            .map(|campaign| campaign.path.clone())
    }

    /// The file of one map card, for the file manager.
    pub fn home_map_file(&self, row: HomeRow) -> Option<PathBuf> {
        self.home.as_ref()?.map(row).map(|map| map.path.clone())
    }

    /// The open campaign's trash, newest first.
    pub fn home_trash(&self) -> Vec<pw_store::library::TrashEntry> {
        let Some(home) = self.home.as_ref() else {
            return Vec::new();
        };
        home.opened_campaign()
            .map(|campaign| home.library.trash(campaign))
            .unwrap_or_default()
    }

    /// Close the form or the dialog fallback without doing anything.
    pub fn home_close_modal(&mut self) {
        if let Some(home) = self.home.as_mut() {
            home.close_modal();
        }
    }

    /// The new-campaign draft, when the start screen is up.
    pub fn home_form(&self) -> Option<&CampaignForm> {
        self.home.as_ref().map(|home| &home.form)
    }

    /// Set the form's name. Typing clears the previous error.
    pub fn home_form_set_name(&mut self, name: &str) {
        if let Some(home) = self.home.as_mut() {
            home.form.name = name.to_string();
            home.form.error = None;
        }
    }

    /// Create the campaign the form describes, reporting failures in the form.
    pub fn home_form_create(&mut self) -> Result<(), String> {
        let Some(home) = self.home.as_mut() else {
            return Err("the start screen is not showing".to_string());
        };
        match home.create_campaign() {
            Ok(_) => Ok(()),
            Err(error) => {
                if let Some(home) = self.home.as_mut() {
                    home.form.error = Some(error.clone());
                }
                Err(error)
            }
        }
    }

    /// Ask the shell to open the system file dialog for `target`.
    ///
    /// The application records the request and returns its id; the shell
    /// opens the operating system's dialog and reports the answer back with
    /// `home_path_chosen`, `home_path_cancelled` or `home_path_unavailable`.
    pub fn home_request_path(&mut self, target: PathTarget) -> Option<u64> {
        self.home
            .as_mut()
            .map(|home| home.begin_path_request(target))
    }

    /// The dialog request the shell should be opening.
    pub fn home_pending_path(&self) -> Option<&PathRequest> {
        self.home.as_ref()?.path()
    }

    /// Whether the dialog is still out.
    pub fn home_path_opening(&self) -> bool {
        self.home.as_ref().is_some_and(HomeState::path_is_opening)
    }

    /// Finish the request with the path the system dialog returned.
    ///
    /// A result for a request that is no longer in front (a dialog that was
    /// cancelled or replaced) changes nothing.
    pub fn home_path_chosen(&mut self, id: u64, path: &Path) -> Result<(), String> {
        let request = {
            let Some(home) = self.home.as_mut() else {
                return Err("the start screen is not showing".to_string());
            };
            let Some(request) = home.take_path(id) else {
                return Ok(());
            };
            if let Err(error) = path::check_path(request.kind, path) {
                home.reject_path(request, path, error.clone());
                return Err(error);
            }
            request
        };
        match request.target {
            PathTarget::CampaignFormMaps => {
                if let Some(home) = self.home.as_mut() {
                    home.form.maps_source = path.display().to_string();
                    home.form.error = None;
                    home.form_open = true;
                }
                Ok(())
            }
            PathTarget::LibraryRoot => {
                self.settings_add_root(path);
                Ok(())
            }
            PathTarget::ImportNewCampaign => {
                let result = self
                    .home
                    .as_mut()
                    .expect("the request came from the start screen")
                    .import_new_from(path);
                self.finish_home_action(result)
            }
            PathTarget::ImportIntoCampaign(campaign) => {
                let result = self
                    .home
                    .as_mut()
                    .expect("the request came from the start screen")
                    .import_into_path(campaign, path);
                self.finish_home_action(result)
            }
            PathTarget::ImportImageNewCampaign => {
                let result = self
                    .home
                    .as_mut()
                    .expect("the request came from the start screen")
                    .import_new_from(path);
                self.finish_home_action(result)
            }
            PathTarget::ImportImageIntoOpened => {
                let result = self
                    .home
                    .as_mut()
                    .expect("the request came from the start screen")
                    .import_image_into_opened(path);
                self.finish_home_action(result)
            }
            PathTarget::ImportMedia => {
                let result = self
                    .media
                    .campaign
                    .clone()
                    .ok_or_else(|| pw_i18n::t("media.error.no_campaign").to_string())
                    .and_then(|_| self.media_import_from(path));
                self.finish_media_import(result)
            }
            PathTarget::OpenMap => self.home_open_path(path),
            PathTarget::CampaignIcon(index) => {
                let result = self.home_set_campaign_icon(index, path);
                self.finish_home_action(result)
            }
            PathTarget::CharacterAvatar => {
                let result = self
                    .home
                    .as_mut()
                    .ok_or_else(|| pw_i18n::t("home.error.open_campaign").to_string())
                    .and_then(|home| home.character_set_avatar(path).map(|_| String::new()));
                self.finish_home_action(result)
            }
            PathTarget::TokenImage => {
                // The dialog's answer reaches a sheet that is still open, so
                // a refused picture is reported there and not only in the
                // shell's log.
                let result = self.token_image_import(path).map(|_| ());
                if let Err(error) = &result {
                    self.token_image_error = Some(error.clone());
                }
                result
            }
        }
    }

    /// Finish the request with the files the media picker returned.
    ///
    /// This is the "Add media" half of the same dialog machinery: the picker
    /// offers several media files at once, each is validated with the same
    /// rule the typed fallback uses, and the store copies them (stills
    /// become WebP) into the campaign's media folder. An empty answer is a
    /// cancellation, not a notice about zero files.
    pub fn home_paths_chosen(&mut self, id: u64, paths: &[PathBuf]) -> Result<(), String> {
        let request = {
            let Some(home) = self.home.as_mut() else {
                return Err("the start screen is not showing".to_string());
            };
            let Some(request) = home.take_path(id) else {
                return Ok(());
            };
            request
        };
        if request.target != PathTarget::ImportMedia {
            return Err(pw_i18n::t("home.error.path_unusable").to_string());
        }
        if paths.is_empty() {
            return Ok(());
        }
        for path in paths {
            if let Err(error) = path::check_path(request.kind, path) {
                if let Some(home) = self.home.as_mut() {
                    home.reject_path(request, path, error.clone());
                }
                return Err(error);
            }
        }
        let sources: Vec<PathBuf> = paths.to_vec();
        let result = self
            .media
            .campaign
            .clone()
            .ok_or_else(|| pw_i18n::t("media.error.no_campaign").to_string())
            .and_then(|_| self.media_import_sources(&sources));
        self.finish_media_import(result)
    }

    /// Take an OpenMap dialog result for the shell to load in the
    /// background.
    ///
    /// Returns `None` when the pending request is for another target, so
    /// the caller can hand it to [`App::home_path_chosen`] unchanged. The
    /// path is validated and the request is cleared here, exactly as the
    /// synchronous path does.
    pub fn home_take_open_map(&mut self, id: u64, path: &Path) -> Result<Option<PathBuf>, String> {
        let Some(home) = self.home.as_mut() else {
            return Ok(None);
        };
        let is_open_map = home
            .path
            .as_ref()
            .is_some_and(|request| request.id == id && request.target == PathTarget::OpenMap);
        if !is_open_map {
            return Ok(None);
        }
        let Some(request) = home.take_path(id) else {
            return Ok(None);
        };
        if let Err(error) = path::check_path(request.kind, path) {
            home.reject_path(request, path, error.clone());
            return Err(error);
        }
        Ok(Some(path.to_path_buf()))
    }

    /// Take the typed fallback when it is opening a map.
    ///
    /// The dialog's typed path is the third way into the editor (the
    /// library and the cards are the others), and it goes through the same
    /// background load as the other two.
    pub fn home_take_typed_open_map(&mut self) -> Result<Option<PathBuf>, String> {
        let Some(home) = self.home.as_mut() else {
            return Ok(None);
        };
        let is_open_map = home
            .path
            .as_ref()
            .is_some_and(|request| request.target == PathTarget::OpenMap);
        if !is_open_map {
            return Ok(None);
        }
        let path = match home.typed_path_candidate() {
            Ok(path) => path,
            Err(error) => {
                home.set_typed_error(error.clone());
                return Err(error);
            }
        };
        let Some(id) = home.typed_path_id() else {
            return Err("the system dialog is not asking for a path".to_string());
        };
        self.home_take_open_map(id, &path)
    }

    /// The system dialog was cancelled: change nothing.
    pub fn home_path_cancelled(&mut self, id: u64) {
        if let Some(home) = self.home.as_mut() {
            home.clear_path(id);
        }
    }

    /// The system dialog could not open: say why and show its typed fallback.
    pub fn home_path_unavailable(&mut self, id: u64, reason: &str) {
        if let Some(home) = self.home.as_mut() {
            home.mark_path_unavailable(id, reason);
        }
    }

    /// What the fallback field holds.
    pub fn home_set_typed_path(&mut self, text: &str) {
        if let Some(home) = self.home.as_mut() {
            home.set_typed_path(text);
        }
    }

    /// Accept the typed path when the dialog could not open.
    pub fn home_accept_typed_path(&mut self) -> Result<(), String> {
        let Some(home) = self.home.as_mut() else {
            return Err("the start screen is not showing".to_string());
        };
        let path = match home.typed_path_candidate() {
            Ok(path) => path,
            Err(error) => {
                home.set_typed_error(error.clone());
                return Err(error);
            }
        };
        let Some(id) = home.typed_path_id() else {
            return Err("the system dialog is not asking for a path".to_string());
        };
        self.home_path_chosen(id, &path)
    }

    /// Put a failed start-screen action in the status line as well as
    /// returning it, so a button that ignores the Result still shows why.
    fn home_fail(&mut self, error: String) -> String {
        if let Some(home) = self.home.as_mut() {
            home.error = Some(error.clone());
        }
        error
    }

    fn finish_home_action(&mut self, result: Result<String, String>) -> Result<(), String> {
        match result {
            Ok(_) => {
                if let Some(home) = self.home.as_mut() {
                    home.error = None;
                }
                Ok(())
            }
            Err(error) => {
                if let Some(home) = self.home.as_mut() {
                    home.error = Some(error.clone());
                }
                Err(error)
            }
        }
    }

    pub fn set_home_error(&mut self, error: String) {
        if let Some(home) = self.home.as_mut() {
            home.error = Some(error);
        }
    }

    /// Report an Add media result where the Media tab draws it.
    ///
    /// The tab reads the media state's own notice and error, not the start
    /// screen's: an import that fails must say so in the tab the person is
    /// looking at, and one that works must show the store's counts.
    fn finish_media_import(&mut self, result: Result<String, String>) -> Result<(), String> {
        if let Err(error) = &result {
            self.media.error = Some(error.clone());
        }
        self.finish_home_action(result)
    }

    /// Open a map by path and become the editor; a failure stays on the
    /// start screen and is reported where the choice was made.
    pub fn home_open_path(&mut self, path: &Path) -> Result<(), String> {
        let loaded = match crate::library::load_map_for_open(path, self.document.grid.square_size) {
            Ok(loaded) => loaded,
            Err(error) => {
                self.set_home_error(error.clone());
                return Err(error);
            }
        };
        self.adopt_loaded(path, loaded, true);
        Ok(())
    }

    /// Open the highlighted map, and become the editor.
    ///
    /// A map that will not open leaves the start screen exactly where it was
    /// and reports why; the transition only happens after the document has
    /// been loaded.
    pub fn open_home_map(&mut self) -> Result<(), String> {
        let path = self
            .home
            .as_ref()
            .and_then(HomeState::selected_path)
            .map(Path::to_path_buf)
            .ok_or_else(|| pw_i18n::t("home.error.no_maps").to_string())?;
        self.home_open_path(&path)
    }

    /// Import the folder an old caller put in `import_source` as a new
    /// campaign.
    pub fn home_import_new(&mut self) -> Result<String, String> {
        let source = self
            .home
            .as_ref()
            .map(|home| PathBuf::from(home.import_source.trim()))
            .filter(|path| !path.as_os_str().is_empty())
            .ok_or_else(|| pw_i18n::t("home.error.type_folder").to_string())?;
        let result = self
            .home
            .as_mut()
            .expect("the source came from the start screen")
            .import_new(&source);
        if let Err(error) = &result {
            if let Some(home) = self.home.as_mut() {
                home.error = Some(error.clone());
            }
        }
        result
    }

    /// Import the folder an old caller put in `import_source` into one
    /// campaign.
    pub fn home_import_into(&mut self, campaign: usize) -> Result<String, String> {
        let source = self
            .home
            .as_ref()
            .map(|home| PathBuf::from(home.import_source.trim()))
            .filter(|path| !path.as_os_str().is_empty())
            .ok_or_else(|| pw_i18n::t("home.error.type_folder").to_string())?;
        let result = self
            .home
            .as_mut()
            .expect("the source came from the start screen")
            .import_into(campaign, &source);
        if let Err(error) = &result {
            if let Some(home) = self.home.as_mut() {
                home.error = Some(error.clone());
            }
        }
        result
    }

    /// The start screen's whole keyboard model.
    ///
    /// Only navigation, opening, the screen's three actions, the modal in
    /// front and quitting exist here. Every editing key is deliberately
    /// absent, so the map's fog cannot change while the start screen is what
    /// the DM is looking at.
    ///
    /// The screen keeps one focus handle and moves a group between the
    /// campaign list, the tabs and the map cards; Tab steps the groups, the
    /// arrows move inside the one that has them, and Enter acts on its
    /// selected row. The importing and opening actions have their own keys,
    /// so they are never mouse-only.
    pub fn handle_home_key(&mut self, code: Key) -> bool {
        // While the native dialog is out, the application window must not
        // move its own selection behind the dialog.
        if self.home_path_opening() {
            return false;
        }
        // The Settings sheet owns Escape and its own key while it is open;
        // nothing behind it moves.
        if self.settings_open {
            if matches!(code, Key::Escape | Key::Comma) {
                self.close_settings();
            }
            return false;
        }
        let confirmation = self.home.as_ref().and_then(|home| home.confirm.clone());
        if let Some(confirm) = confirmation {
            match code {
                Key::Escape => self.home_close_modal(),
                Key::Enter if confirm.typed_matches() => {
                    let _ = self.home_confirm_delete();
                }
                _ => {}
            }
            return false;
        }
        if self.home.as_ref().is_some_and(|home| home.rename.is_some()) {
            match code {
                Key::Escape => self.home_close_modal(),
                Key::Enter => {
                    let _ = self.home_submit_rename();
                }
                _ => {}
            }
            return false;
        }
        if self
            .home
            .as_ref()
            .is_some_and(|home| home.item_rename.is_some())
        {
            match code {
                Key::Escape => self.home_close_modal(),
                Key::Enter => {
                    let _ = self.home_submit_item_rename();
                }
                _ => {}
            }
            return false;
        }
        if self.home.as_ref().is_some_and(|home| home.menu.is_some()) {
            if code == Key::Escape {
                self.home_close_menu();
                return false;
            }
            // A menu dismisses on any other key, and that key then acts on
            // the screen, exactly as a press outside would.
            self.home_close_menu();
        }
        if self.media.menu.is_some() {
            if code == Key::Escape {
                self.media_close_menu();
                return false;
            }
            self.media_close_menu();
        }
        if self.home_modal_open() {
            let typed_fallback = self
                .home
                .as_ref()
                .and_then(HomeState::path)
                .is_some_and(PathRequest::is_unavailable);
            match code {
                Key::Escape => self.home_close_modal(),
                Key::Enter => {
                    if typed_fallback {
                        let _ = self.home_accept_typed_path();
                    } else if self.home.as_ref().is_some_and(HomeState::form_is_open) {
                        let _ = self.home_form_create();
                    }
                }
                _ => {}
            }
            return false;
        }
        // The character document screen is in front: Escape returns to the
        // Characters tab, exactly like Back. Letting the key fall through
        // would close the campaign under a sheet that is still holding one
        // of its characters.
        if self.home_character_open() && code == Key::Escape {
            self.home_close_character();
            return false;
        }
        let Some((focus, campaign_open, has_maps, section, action, note_open)) =
            self.home.as_ref().map(|home| {
                (
                    home.focus,
                    home.is_campaign_open(),
                    !home.rows.is_empty(),
                    home.section(),
                    home.action(),
                    home.is_note_open(),
                )
            })
        else {
            return false;
        };
        match code {
            // A dirty note is flushed before the app goes away; a save that
            // fails keeps the window up so the text is not lost.
            Key::Q => {
                if note_open && !self.home_close_note() {
                    return false;
                }
                return true;
            }
            // The note is in front of the screen: Escape leaves the editor for
            // the reader, and the reader for the list, before the campaign.
            Key::Escape if note_open => {
                self.home_escape_note();
            }
            // An open campaign is the last layer Escape closes. With none
            // open it does nothing: it never ends the session.
            Key::Escape => {
                if campaign_open {
                    self.home_close_campaign();
                }
            }
            // The screen behind a floating note does not move: its list, tabs
            // and rail keep the state they had when the note opened.
            Key::Tab | Key::ArrowLeft | Key::ArrowUp | Key::ArrowRight | Key::ArrowDown
                if note_open => {}
            Key::Tab => self.home_focus_next(false),
            Key::ArrowLeft | Key::ArrowUp | Key::ArrowRight | Key::ArrowDown => {
                let backwards = matches!(code, Key::ArrowLeft | Key::ArrowUp);
                let delta = if backwards { -1 } else { 1 };
                match focus {
                    HomeFocus::Actions => self.home_move_action(delta),
                    HomeFocus::Campaigns => self.home_move_campaign(delta),
                    HomeFocus::Sections => self.home_move_section(delta),
                    HomeFocus::Cards if section == HomeSection::Media => self.media_move(delta),
                    HomeFocus::Cards => self.home_move(delta),
                }
            }
            Key::Enter => match focus {
                HomeFocus::Actions => match action {
                    0 => self.home_open_campaign_form(),
                    1 => {
                        self.home_request_path(PathTarget::OpenMap);
                    }
                    _ => self.home_open_settings(),
                },
                HomeFocus::Campaigns => {
                    self.home_open_selected_campaign();
                }
                HomeFocus::Sections => {
                    let maps_have_cards = section == HomeSection::Maps && has_maps;
                    let media_has_rows =
                        section == HomeSection::Media && self.home_media_selected_row().is_some();
                    if maps_have_cards || media_has_rows {
                        self.home_set_focus(HomeFocus::Cards);
                    }
                }
                HomeFocus::Cards if section == HomeSection::Media => {
                    self.home_media_activate();
                }
                HomeFocus::Cards => {
                    let _ = self.open_home_map();
                }
            },
            // The Settings entry. The editor's own `,` never sees a key while
            // the start screen is up, so the screen handles it here.
            Key::Comma => self.home_open_settings(),
            // Rename the campaign the rail points at, or the open one when
            // the rail points at no row.
            Key::F2 => {
                let index = self
                    .home
                    .as_ref()
                    .and_then(|home| home.campaign_selection.or_else(|| home.opened_index()));
                if let Some(index) = index {
                    self.home_open_rename(index);
                }
            }
            // Delete the selected map card, never a file behind a menu. On
            // the Media tab it asks to delete the selected media item.
            Key::Delete if focus == HomeFocus::Cards => {
                if section == HomeSection::Media {
                    if let Some(row) = self.home_media_selected_row() {
                        let relative = row.path().to_string();
                        if matches!(row, crate::MediaRow::Item { .. }) {
                            self.media_request_delete(&relative);
                        }
                    }
                } else if let Some(row) = self
                    .home
                    .as_ref()
                    .and_then(|home| home.rows.get(home.selection).copied())
                {
                    self.home_confirm_delete_map(row);
                }
            }
            // The context menu key, and Shift+F10, open the overflow menu of
            // the group the keyboard is on.
            Key::F10 if self.modifiers.shift => {
                if focus == HomeFocus::Cards && section == HomeSection::Media {
                    self.media_open_selected_menu();
                } else {
                    self.home_open_selected_menu();
                }
            }
            Key::ContextMenu => {
                if focus == HomeFocus::Cards && section == HomeSection::Media {
                    self.media_open_selected_menu();
                } else {
                    self.home_open_selected_menu();
                }
            }
            // The screen's actions, each with a key so none is mouse-only.
            Key::N => self.home_open_campaign_form(),
            // The Notes tab's layout: rows or preview cards.
            Key::V if section == HomeSection::Notes && !note_open => self.home_toggle_note_view(),
            Key::V if section == HomeSection::Media => self.media_toggle_view(),
            Key::O => {
                self.home_request_path(PathTarget::OpenMap);
            }
            Key::I => {
                let target = if campaign_open && section == HomeSection::Media {
                    PathTarget::ImportMedia
                } else if campaign_open {
                    PathTarget::ImportImageIntoOpened
                } else {
                    PathTarget::ImportImageNewCampaign
                };
                self.home_request_path(target);
            }
            _ => {}
        }
        false
    }

    // -----------------------------------------------------------------
    // The character document screen

    /// Open a character from the open campaign's list.
    pub fn home_open_character(&mut self, index: usize) -> Result<(), String> {
        self.home
            .as_mut()
            .ok_or_else(|| pw_i18n::t("home.error.open_campaign").to_string())?
            .open_character(index)
    }

    /// Create a character and open it.
    pub fn home_new_character(&mut self) -> Result<(), String> {
        self.home
            .as_mut()
            .ok_or_else(|| pw_i18n::t("home.error.open_campaign").to_string())?
            .new_character()
    }

    /// Close the character and return to its tab.
    pub fn home_close_character(&mut self) {
        if let Some(home) = self.home.as_mut() {
            home.close_character();
        }
    }

    /// Whether a character is open in the document screen.
    pub fn home_character_open(&self) -> bool {
        self.home.as_ref().is_some_and(HomeState::is_character_open)
    }

    /// Point the open character's rail at one block.
    pub fn home_set_character_block(&mut self, index: usize) {
        if let Some(home) = self.home.as_mut() {
            home.set_character_block(index);
        }
    }

    /// The tokens on the current map linked to the open character.
    pub fn home_character_tokens(&self) -> Vec<pw_core::token::Token> {
        let Some(character) = self
            .home
            .as_ref()
            .and_then(HomeState::character)
            .map(|open| open.character.id)
        else {
            return Vec::new();
        };
        self.document
            .tokens
            .iter()
            .filter(|token| token.character == Some(character))
            .cloned()
            .collect()
    }

    // -----------------------------------------------------------------
    // The note reader and editor

    /// Open a note from the open campaign's list.
    pub fn home_open_note(&mut self, index: usize) -> Result<(), String> {
        self.home
            .as_mut()
            .ok_or_else(|| pw_i18n::t("home.error.open_campaign").to_string())?
            .open_note(index)
    }

    /// Open a note by its id, for a `pw:note` link.
    pub fn home_open_note_id(&mut self, id: uuid::Uuid) -> Result<(), String> {
        let Some(home) = self.home.as_mut() else {
            return Err(pw_i18n::t("home.error.open_campaign").to_string());
        };
        let index = home
            .notes()
            .iter()
            .position(|entry| entry.note.id == id)
            .ok_or_else(|| pw_i18n::t("home.note.error.missing").to_string())?;
        home.open_note(index)
    }

    /// Create a note and open it in the editor.
    pub fn home_new_note(&mut self) -> Result<(), String> {
        self.home
            .as_mut()
            .ok_or_else(|| pw_i18n::t("home.error.open_campaign").to_string())?
            .new_note()
    }

    /// Create a note with a chosen title and open it.
    pub fn home_new_note_titled(&mut self, title: &str) -> Result<(), String> {
        self.home
            .as_mut()
            .ok_or_else(|| pw_i18n::t("home.error.open_campaign").to_string())?
            .new_note_titled(title)
    }

    /// Leave the note, flushing a pending save.
    pub fn home_close_note(&mut self) -> bool {
        self.home.as_mut().is_some_and(HomeState::close_note)
    }

    /// Escape while a note is in front.
    ///
    /// The editor returns to the reader (flushing what was typed), and the
    /// reader closes the note. A save the disk refused keeps the note open.
    pub fn home_escape_note(&mut self) {
        let editing = self
            .home
            .as_ref()
            .and_then(HomeState::note)
            .is_some_and(|note| note.mode == super::NoteMode::Editor);
        if editing {
            if let Some(home) = self.home.as_mut() {
                let _ = home.save_note();
                home.set_note_mode(super::NoteMode::Reader);
            }
        } else {
            let _ = self.home_close_note();
        }
    }

    /// Re-read the open campaign's notes after another window saved one.
    ///
    /// The list, the excerpt and the index a reader resolves links against
    /// are the start screen's; a note written in its own OS window must not
    /// leave them behind.
    pub fn refresh_note_index(&mut self) {
        if let Some(home) = self.home.as_mut() {
            home.refresh_note_index();
        }
        // The panel is a second surface on the same files; a note written in
        // its own window must not leave the panel's rows behind either.
        self.sync_notes_panel();
    }

    /// Switch the Notes tab between the list and the preview grid.
    pub fn home_toggle_note_view(&mut self) {
        if let Some(home) = self.home.as_mut() {
            home.toggle_note_view();
        }
    }

    /// Choose the list or the grid from the Settings screen.
    pub fn home_set_note_view(&mut self, view: crate::NoteView) {
        if let Some(home) = self.home.as_mut() {
            home.set_note_view(view);
        }
    }

    /// How many presses the Notes tab's rows take to open a note.
    ///
    /// The preference is read without a campaign too: the Settings screen is
    /// drawn over the start screen whether or not a campaign is open.
    pub fn note_open(&self) -> crate::NoteOpen {
        self.home
            .as_ref()
            .map(HomeState::note_open)
            .unwrap_or_default()
    }

    /// Choose one click or two for the Notes tab's rows, and remember it.
    pub fn set_note_open(&mut self, open: crate::NoteOpen) {
        if let Some(home) = self.home.as_mut() {
            home.set_note_open(open);
        }
    }
    /// Ask to delete one note, with the confirmation in front.
    pub fn home_open_delete_note_confirm(&mut self, index: usize) -> bool {
        self.home
            .as_mut()
            .is_some_and(|home| home.open_delete_note_confirm(index))
    }

    /// Put the Notes list highlight on a row.
    pub fn home_select_note_row(&mut self, row: usize) {
        if let Some(home) = self.home.as_mut() {
            home.select_note_row(row);
        }
    }

    /// Go to the parent of the Notes folder being shown.
    pub fn home_note_back(&mut self) {
        if let Some(home) = self.home.as_mut() {
            home.note_go_up();
        }
    }

    /// Show a Notes folder, or the top level for `None`.
    pub fn home_note_go_to(&mut self, folder: Option<&str>) {
        if let Some(home) = self.home.as_mut() {
            home.note_go_to(folder);
        }
    }

    /// Advance into a Notes folder.
    pub fn home_note_enter_folder(&mut self, folder: &str) {
        if let Some(home) = self.home.as_mut() {
            home.note_enter_folder(folder);
        }
    }

    /// The folder the Notes tab is showing.
    pub fn home_note_folder(&self) -> Option<String> {
        self.home
            .as_ref()
            .and_then(|home| home.note_folder().map(str::to_string))
    }

    /// Fold the folder the highlighted row belongs to.
    pub fn home_collapse_note_selection(&mut self) {
        self.home_note_back();
    }

    /// Unfold the folder the highlighted row belongs to.
    pub fn home_expand_note_selection(&mut self) {
        let folder = self.home.as_ref().and_then(|home| {
            match home.note_rows().get(home.note_selection).cloned() {
                Some(crate::NoteRow::Folder { path, .. }) => Some(path),
                _ => None,
            }
        });
        if let Some(folder) = folder {
            self.home_note_enter_folder(&folder);
        }
    }

    /// Fold or unfold a note folder (or the top level).
    pub fn home_toggle_note_folder(&mut self, folder: &str) {
        if let Some(home) = self.home.as_mut() {
            home.toggle_note_folder(folder);
        }
    }

    /// Fold a note folder explicitly, for the left arrow.
    pub fn home_collapse_note_folder(&mut self, folder: &str) {
        if let Some(home) = self.home.as_mut() {
            home.set_note_folder_collapsed(folder, true);
        }
    }

    /// Unfold a note folder explicitly, for the right arrow.
    pub fn home_expand_note_folder(&mut self, folder: &str) {
        if let Some(home) = self.home.as_mut() {
            home.set_note_folder_collapsed(folder, false);
        }
    }

    /// The folder the highlighted row belongs to.
    pub fn home_selected_note_folder(&self) -> String {
        self.home
            .as_ref()
            .map(HomeState::note_selected_folder)
            .unwrap_or_default()
    }

    /// Open the new-folder field.
    pub fn home_open_note_folder_field(&mut self) {
        if let Some(home) = self.home.as_mut() {
            home.open_note_folder_field();
        }
    }

    /// Close the new-folder field.
    pub fn home_close_note_folder_field(&mut self) {
        if let Some(home) = self.home.as_mut() {
            home.close_note_folder_field();
        }
    }

    /// Record what is typed in the new-folder field.
    pub fn home_set_note_folder_draft(&mut self, text: &str) {
        if let Some(home) = self.home.as_mut() {
            home.set_note_folder_draft(text);
        }
    }

    /// Create the folder the field names.
    pub fn home_create_note_folder(&mut self) -> Result<String, String> {
        self.home
            .as_mut()
            .ok_or_else(|| pw_i18n::t("home.error.open_campaign").to_string())?
            .create_note_folder()
    }

    /// Delete a folder: its notes move up.
    pub fn home_delete_note_folder(&mut self, folder: &str) -> Result<usize, String> {
        self.home
            .as_mut()
            .ok_or_else(|| pw_i18n::t("home.error.open_campaign").to_string())?
            .delete_note_folder(folder)
    }

    /// Rename a folder where it sits: its notes keep their names and order.
    pub fn home_rename_note_folder(&mut self, folder: &str, name: &str) -> Result<String, String> {
        self.home
            .as_mut()
            .ok_or_else(|| pw_i18n::t("home.error.open_campaign").to_string())?
            .rename_note_folder(folder, name)
    }

    /// Move a note into a folder, or the top level.
    pub fn home_move_note_to_folder(
        &mut self,
        relative_path: &str,
        folder: Option<&str>,
    ) -> Result<(), String> {
        self.home
            .as_mut()
            .ok_or_else(|| pw_i18n::t("home.error.open_campaign").to_string())?
            .move_note_to_folder(relative_path, folder)
    }

    /// Open the internal path picker for the highlighted note.
    pub fn home_begin_note_move(&mut self) {
        if let Some(home) = self.home.as_mut() {
            home.begin_note_move();
        }
    }

    /// Open the path picker for one note.
    pub fn home_begin_note_move_for(&mut self, index: usize) {
        if let Some(home) = self.home.as_mut() {
            home.begin_note_move_for(index);
        }
    }

    /// Close the path picker.
    pub fn home_cancel_note_move(&mut self) {
        if let Some(home) = self.home.as_mut() {
            home.cancel_note_move();
        }
    }

    /// Record the path typed in the picker.
    pub fn home_set_note_move_draft(&mut self, text: &str) {
        if let Some(home) = self.home.as_mut() {
            home.set_note_move_draft(text);
        }
    }

    /// Move the note to the path the picker holds.
    pub fn home_submit_note_move(&mut self) -> Result<(), String> {
        self.home
            .as_mut()
            .ok_or_else(|| pw_i18n::t("home.error.open_campaign").to_string())?
            .submit_note_move()
    }

    /// Switch the note between the reader and the editor.
    pub fn home_note_mode(&mut self, mode: super::NoteMode) {
        if let Some(home) = self.home.as_mut() {
            home.set_note_mode(mode);
        }
    }

    /// Save the open note.
    pub fn home_save_note(&mut self) -> bool {
        self.home.as_mut().is_some_and(HomeState::save_note)
    }

    /// Overwrite a note that changed on disk.
    pub fn home_overwrite_note(&mut self) -> bool {
        self.home.as_mut().is_some_and(HomeState::overwrite_note)
    }

    /// Reload the open note from disk.
    pub fn home_reload_note(&mut self) -> bool {
        self.home.as_mut().is_some_and(HomeState::reload_note)
    }

    /// Try a failed save again.
    pub fn home_retry_note(&mut self) -> bool {
        self.home.as_mut().is_some_and(HomeState::retry_note)
    }

    /// Update the note body from the editor.
    pub fn home_note_set_body(&mut self, body: &str) {
        if let Some(home) = self.home.as_mut() {
            home.note_set_body(body);
        }
    }

    /// Update the note title from the editor.
    pub fn home_note_set_title(&mut self, title: &str) {
        if let Some(home) = self.home.as_mut() {
            home.note_set_title(title);
        }
    }

    /// Update the note tags from the Details field.
    pub fn home_note_set_tags(&mut self, tags: &str) {
        if let Some(home) = self.home.as_mut() {
            home.note_set_tags(tags);
        }
    }

    /// Attach a map or a character to the note.
    pub fn home_note_add_map(&mut self, map: &str) {
        if let Some(home) = self.home.as_mut() {
            home.note_add_map(map);
        }
    }

    /// Attach a character to the note.
    pub fn home_note_add_character(&mut self, character: &str) {
        if let Some(home) = self.home.as_mut() {
            home.note_add_character(character);
        }
    }

    /// Remove a map attachment.
    pub fn home_note_remove_map(&mut self, map: &str) {
        if let Some(home) = self.home.as_mut() {
            home.note_remove_map(map);
        }
    }

    /// Remove a character attachment.
    pub fn home_note_remove_character(&mut self, character: &str) {
        if let Some(home) = self.home.as_mut() {
            home.note_remove_character(character);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pw_store::library::CampaignLibrary;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "planeweaver-screen-{}-{name}-{}",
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

    /// A start screen over one campaign with one map, so the menus have a row
    /// to belong to.
    fn home() -> (App, TempDir) {
        let temp = TempDir::new("home");
        let campaign = temp.path().join("Tomb");
        std::fs::create_dir_all(campaign.join("maps")).unwrap();
        std::fs::write(campaign.join("maps").join("crypt.png"), b"not decoded").unwrap();
        let mut app = App::new(crate::Args {
            image: None,
            grid: 70,
            maps: Vec::new(),
            player_view: false,
            player_window: false,
            token_image: None,
            list_displays: false,
            capture: None,
            dump: None,
            list_extensions: None,
        });
        app.open_home_with(CampaignLibrary::new(
            vec![temp.path().to_path_buf()],
            temp.path().join("thumbnails"),
        ));
        (app, temp)
    }

    #[test]
    fn the_top_bar_has_three_actions_and_they_wrap() {
        let (mut app, _temp) = home();
        app.home_set_focus(HomeFocus::Actions);
        assert_eq!(app.home().unwrap().action(), 0, "New campaign leads");
        app.home_move_action(1);
        assert_eq!(app.home().unwrap().action(), 1, "then Open map");
        app.home_move_action(1);
        assert_eq!(app.home().unwrap().action(), 2, "then Settings");
        app.home_move_action(1);
        assert_eq!(app.home().unwrap().action(), 0, "and wraps");
        app.home_move_action(-1);
        assert_eq!(app.home().unwrap().action(), 2);
    }

    #[test]
    fn enter_on_the_open_map_action_asks_for_a_map() {
        let (mut app, _temp) = home();
        app.home_set_focus(HomeFocus::Actions);
        app.home_move_action(1);
        app.handle_home_key(Key::Enter);
        let request = app.home_pending_path().expect("the picker was asked for");
        assert_eq!(request.target, PathTarget::OpenMap);
    }

    #[test]
    fn a_pointer_menu_keeps_the_pointer_and_a_keyboard_menu_does_not() {
        let (mut app, _temp) = home();
        assert!(app.home_open_campaign_menu_at(0, (321.0, 123.0)));
        let home = app.home().unwrap();
        assert_eq!(home.menu, Some(HomeMenu::Campaign { index: 0 }));
        assert_eq!(
            home.menu_at,
            Some((321.0, 123.0)),
            "the menu follows the press that opened it"
        );
        app.home_close_menu();
        assert_eq!(app.home().unwrap().menu_at, None);

        assert!(app.home_open_campaign_menu(0));
        assert_eq!(
            app.home().unwrap().menu_at,
            None,
            "a keyboard menu has no pointer to follow"
        );
    }

    #[test]
    fn opening_a_campaign_dismisses_the_menu_and_its_anchor() {
        let (mut app, _temp) = home();
        assert!(app.home_open_campaign_menu_at(0, (40.0, 50.0)));
        assert!(app.home_open_campaign(0));
        let home = app.home().unwrap();
        assert_eq!(home.menu, None, "the row's own press does not leave a menu");
        assert_eq!(home.menu_at, None);
        assert!(home.is_campaign_open());
    }

    #[test]
    fn the_refresh_control_counts_its_presses_and_a_plain_scan_does_not() {
        let (mut app, _temp) = home();
        assert_eq!(app.home().unwrap().refresh_count, 0);
        app.home_refresh_pressed();
        assert_eq!(
            app.home().unwrap().refresh_count,
            1,
            "the control's press starts one spin"
        );
        app.refresh_home();
        assert_eq!(
            app.home().unwrap().refresh_count,
            1,
            "a scan for another reason does not spin the control"
        );
    }

    #[test]
    fn settings_over_a_campaign_returns_to_the_same_campaign_and_row() {
        let (mut app, _temp) = home();
        assert!(app.home_open_campaign(0));
        let opened = app.home().unwrap().opened.clone();
        let selection = app.home().unwrap().selection;
        app.home_open_settings();
        assert!(app.settings_open);
        assert_eq!(app.settings_scope(), SettingsScope::Global);
        app.close_settings();
        assert!(!app.settings_open);
        assert!(app.is_home());
        assert_eq!(
            app.home().unwrap().opened,
            opened,
            "the campaign is still the open one"
        );
        assert_eq!(
            app.home().unwrap().selection,
            selection,
            "and the map the DM was on is still selected"
        );
    }

    #[test]
    fn categories_are_folders_and_a_move_moves_the_file() {
        let (mut app, _temp) = home();
        assert!(app.home_open_campaign(0));
        app.home_create_category("Ruins")
            .expect("create a category");
        let campaign = app.home().unwrap().opened_campaign().cloned().unwrap();
        assert!(campaign.maps_dir.join("Ruins").is_dir());
        assert_eq!(
            app.home().unwrap().ordered_folders(),
            vec!["Ruins"],
            "a new category is in the order"
        );

        let map = campaign.maps.first().unwrap().clone();
        app.home_move_map_to_category(&map.path, Some("Ruins"))
            .expect("move the map");
        assert!(campaign.maps_dir.join("Ruins/crypt.png").is_file());
        assert!(!map.path.exists());
        let campaign = app.home().unwrap().opened_campaign().cloned().unwrap();
        assert_eq!(
            campaign
                .maps
                .iter()
                .find(|candidate| candidate.name == "crypt")
                .unwrap()
                .folder
                .as_deref(),
            Some("Ruins")
        );

        app.home_reorder_categories(0, 0).expect("a no-op reorder");
        app.home_create_category("Caves").expect("second category");
        app.home_reorder_categories(1, 0).expect("move Caves first");
        assert_eq!(
            app.home().unwrap().ordered_folders(),
            vec!["Caves", "Ruins"]
        );

        let moved = app.home_delete_category("Ruins").expect("delete Ruins");
        assert_eq!(moved, 1);
        assert!(!campaign.maps_dir.join("Ruins").exists());
        assert!(
            campaign.maps_dir.join("crypt.png").is_file(),
            "the map is at the top"
        );
        assert_eq!(
            app.home().unwrap().ordered_folders(),
            vec!["Caves"],
            "the deleted category leaves the order"
        );
    }

    #[test]
    fn a_campaign_icon_is_written_and_cleared() {
        let (mut app, _temp) = home();
        let source_dir = TempDir::new("icon-source");
        let source = source_dir.path().join("crest.png");
        image::RgbaImage::from_raw(8, 8, vec![200; 8 * 8 * 4])
            .unwrap()
            .save(&source)
            .unwrap();
        app.home_set_campaign_icon(0, &source)
            .expect("set the icon");
        let campaign = app.home().unwrap().campaigns()[0].clone();
        assert!(crate::home::has_icon(&campaign));
        assert!(crate::home::icon_path(&campaign).is_file());
        assert!(app
            .home()
            .unwrap()
            .notice
            .as_deref()
            .is_some_and(|notice| notice.contains("Tomb")));

        app.home_clear_campaign_icon(0).expect("clear the icon");
        let campaign = app.home().unwrap().campaigns()[0].clone();
        assert!(!crate::home::has_icon(&campaign));
        assert!(!crate::home::icon_path(&campaign).exists());
        assert!(!crate::home::icon_svg_path(&campaign).exists());
    }

    #[test]
    fn settings_over_the_editor_returns_to_the_same_map_and_camera() {
        let mut app = App::new(crate::Args {
            image: None,
            grid: 70,
            maps: Vec::new(),
            player_view: false,
            player_window: false,
            token_image: None,
            list_displays: false,
            capture: None,
            dump: None,
            list_extensions: None,
        });
        app.set_tool(crate::Tool::Token);
        app.camera.center = pw_core::Point::new(120.0, 80.0);
        app.camera.zoom = 1.75;
        let before = (
            app.document.id,
            app.map_path.clone(),
            app.camera.center,
            app.camera.zoom,
            app.tool,
        );
        app.open_settings();
        assert!(app.settings_open);
        assert_eq!(app.settings_scope(), SettingsScope::Document);
        app.settings_grid_size = 90;
        let during = (
            app.document.id,
            app.map_path.clone(),
            app.camera.center,
            app.camera.zoom,
            app.tool,
        );
        assert_eq!(during, before, "the screen writes none of the editor");
        app.close_settings();
        let after = (
            app.document.id,
            app.map_path.clone(),
            app.camera.center,
            app.camera.zoom,
            app.tool,
        );
        assert_eq!(after, before, "Back returns to the same place");
        assert_eq!(
            app.document.grid.square_size, 70,
            "closing the sheet drops the unapplied draft"
        );
    }
}
