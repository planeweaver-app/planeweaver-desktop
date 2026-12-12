//! The panel flags a shell reads, and the settings drafts it edits.

use crate::*;

use pw_core::hlc::Hlc;
use std::path::Path;

/// Which sections the Settings sheet shows.
///
/// The editor's panel is about the open map, so it shows the document's
/// grid, measurement, fog resolution and tokens. The start screen has no
/// document; its sheet shows only what is global: the theme and the folders
/// campaigns live in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SettingsScope {
    /// The map's own settings, with the editor open.
    #[default]
    Document,
    /// Appearance and library roots, over the start screen.
    Global,
}

impl SettingsScope {
    /// The sheet's one-line purpose.
    pub fn description(self) -> &'static str {
        match self {
            Self::Document => pw_i18n::t("settings.scope.document"),
            Self::Global => pw_i18n::t("settings.scope.global"),
        }
    }
}

/// The fog-resolution presets Settings offers.
///
/// A preset is relative to the map's pixels, so it means the same thing on
/// every map: Fast is a quarter of the map's resolution on each axis,
/// Balanced a half, and Sharp the map itself (capped at the fog's 4096
/// cells). The fog is a mask, not the picture: a coarser mask is cheaper to
/// store, paint and publish, with softer edges.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FogPreset {
    Fast,
    Balanced,
    Sharp,
}

impl FogPreset {
    /// Every preset, in the order Settings shows them.
    pub const ALL: [Self; 3] = [Self::Fast, Self::Balanced, Self::Sharp];

    /// The preset's name on its button.
    pub fn label(self) -> &'static str {
        match self {
            Self::Fast => pw_i18n::t("fog.fast.label"),
            Self::Balanced => pw_i18n::t("fog.balanced.label"),
            Self::Sharp => pw_i18n::t("fog.sharp.label"),
        }
    }

    /// One line on what the choice costs and keeps.
    pub fn description(self) -> &'static str {
        match self {
            Self::Fast => pw_i18n::t("fog.fast.description"),
            Self::Balanced => pw_i18n::t("fog.balanced.description"),
            Self::Sharp => pw_i18n::t("fog.sharp.description"),
        }
    }

    /// The `(columns, rows)` this preset gives a map of `size` pixels.
    ///
    /// The division rounds to nearest, and each axis keeps the fog's
    /// existing minimum of 8 and maximum of 4096 cells.
    pub fn resolution(self, size: (u32, u32)) -> (u32, u32) {
        let divisor = match self {
            Self::Fast => 4,
            Self::Balanced => 2,
            Self::Sharp => 1,
        };
        let scale = |value: u32| {
            ((value as u64 + divisor as u64 / 2) / divisor as u64).clamp(8, 4096) as u32
        };
        (scale(size.0), scale(size.1))
    }
}

impl App {
    /// The preset the current fog resolution matches, if any.
    ///
    /// A fog migrated by an older build (or typed into the removed fields)
    /// can be between presets; it then reports `None` and Settings says so.
    pub fn fog_preset(&self) -> Option<FogPreset> {
        let size = (self.document.grid.map_width, self.document.grid.map_height);
        FogPreset::ALL
            .into_iter()
            .find(|preset| preset.resolution(size) == self.document.fog_resolution())
    }

    /// Move the fog to `preset`'s resolution, in one migration.
    ///
    /// The single call goes through [`App::set_fog_resolution`]: the existing
    /// fog is resampled once, the document revision moves once, and the
    /// players get one published snapshot. The drafts follow the selection.
    pub fn apply_fog_preset(&mut self, preset: FogPreset) -> bool {
        let size = (self.document.grid.map_width, self.document.grid.map_height);
        let (columns, rows) = preset.resolution(size);
        self.settings_fog_columns = columns;
        self.settings_fog_rows = rows;
        self.set_fog_resolution(columns, rows)
    }

    /// Change the gameplay grid's square size.
    ///
    /// There is no `MapDocument` setter for this, so this is the
    /// application's domain adapter: it builds a coherent grid (a square grid
    /// keeps `row_size == square_size`; a hex grid keeps its old height
    /// ratio), touches the document, and updates the players' drawing copy.
    /// A grid is not hidden information, so it does not wait for a publish.
    pub fn set_grid_size(&mut self, square_size: u32) -> bool {
        let dm = self.document.grid.show_to_dm;
        let players = self.document.grid.show_to_players;
        self.apply_grid(square_size, dm, players)
    }

    /// Whether each view draws the grid.
    ///
    /// These are the existing `GridSpec` flags, not new state. The players'
    /// copy is updated immediately because the grid is not hidden
    /// information; only the fog and the tokens have a published snapshot.
    pub fn set_grid_visibility(&mut self, dm: bool, players: bool) -> bool {
        let square = self.document.grid.square_size;
        self.apply_grid(square, dm, players)
    }

    /// The one grid edit path: square size and the two visibility flags.
    fn apply_grid(&mut self, square: u32, dm: bool, players: bool) -> bool {
        let square = square.clamp(2, 4096);
        if self.document.grid.square_size == square
            && self.document.grid.show_to_dm == dm
            && self.document.grid.show_to_players == players
        {
            return false;
        }
        let old_square = self.document.grid.square_size.max(1);
        let old_row = self.document.grid.row_size.max(1);
        let new_row = ((old_row as u64 * square as u64 + old_square as u64 / 2) / old_square as u64)
            .max(1) as u32;
        let at = Hlc::new(self.next_stamp(), 0, [0; 16]);
        self.document.grid.square_size = square;
        self.document.grid.row_size = new_row;
        self.document.grid.show_to_dm = dm;
        self.document.grid.show_to_players = players;
        self.document.touch(at);
        self.player_document.grid = self.document.grid.clone();
        // A grid change is one decision, not a stream: publish it now so
        // the players' window and the pill follow without Ctrl+S.
        self.publish_to_players();
        self.schedule_save();
        true
    }

    /// Change the fog resolution through [`MapDocument::set_fog_resolution`].
    ///
    /// That method is the migration: the existing fog is resampled, not
    /// dropped or re-imported. The document's revision moves, and the
    /// published snapshot stays at its old shape until the next publish,
    /// where `apply_published` rebuilds the players' grid whole.
    pub fn set_fog_resolution(&mut self, columns: u32, rows: u32) -> bool {
        let columns = columns.clamp(8, 4096);
        let rows = rows.clamp(8, 4096);
        if self.document.fog_resolution() == (columns, rows) {
            return false;
        }
        let at = Hlc::new(self.next_stamp(), 0, [0; 16]);
        self.document.set_fog_resolution(columns, rows);
        self.document.touch(at);
        // The migration changes the fog's shape; the players need the new
        // snapshot, and the pill must stop saying Stale on its own.
        self.publish_to_players();
        self.schedule_save();
        true
    }

    /// Throw the settings panel's drafts away and read the map again.
    ///
    /// The panel's Reset: nothing is applied, nothing is written, and the
    /// fields go back to the values the map's own document and this session's
    /// default token size already hold.
    pub fn reset_settings_drafts(&mut self) {
        self.sync_settings_drafts();
    }

    /// Commit the settings panel's drafts.
    ///
    /// Grid size and visibility, the fog resolution migration and the default
    /// token size are applied here, in that order. The default token size is
    /// a preference: it changes only tokens placed afterwards.
    pub fn apply_settings(&mut self) -> bool {
        let mut changed = false;
        let square = self.settings_grid_size;
        let dm = self.settings_grid_to_dm;
        let players = self.settings_grid_to_players;
        if self.apply_grid(square, dm, players) {
            changed = true;
        }
        if self.set_fog_resolution(self.settings_fog_columns, self.settings_fog_rows) {
            changed = true;
        }
        let unit = if self.settings_measure_metres {
            MeasureUnit::Metres
        } else {
            MeasureUnit::Feet
        };
        if self.set_measure_unit(unit) {
            changed = true;
        }
        let token_size = self.settings_token_size.clamp(4.0, 4096.0);
        if (self.default_token_size - token_size).abs() > f32::EPSILON {
            self.default_token_size = token_size;
            changed = true;
        }
        // The ping's appearance is document state; the ping itself is not.
        // A change repaints a ring that is alive right now, in both
        // windows, without touching what the players were published. The
        // number is the ring's final radius, the reach it grows to.
        let thickness = self.settings_ping_thickness.clamp(
            pw_core::ping::PING_MIN_RADIUS,
            pw_core::ping::PING_MAX_RADIUS,
        );
        if (self.document.ping.thickness - thickness).abs() > f32::EPSILON
            || self.document.ping.color != self.settings_ping_color
        {
            let at = Hlc::new(self.next_stamp(), 0, [0; 16]);
            self.document.ping.thickness = thickness;
            self.document.ping.color = self.settings_ping_color;
            self.document.touch(at);
            self.player_document.ping = self.document.ping;
            self.transient_changed();
            self.schedule_save();
            changed = true;
        }
        self.sync_settings_drafts();
        changed
    }
}

impl App {
    /// Open the panel, rescanning the directories first.
    ///
    /// The scan happens now rather than at startup because a DM copies a
    /// map in while the application is running, and a library that does
    /// not see it is not a library.
    pub fn open_library(&mut self) {
        self.library_open = true;
        self.library_menu = None;
        self.library_delete = None;
        self.library_rename = None;
        self.library_error = None;
        self.tokens_open = false;
        self.characters_open = false;
        self.settings_open = false;
        self.media_open = false;
        self.notes_open = false;
        self.stop_presentation();
        self.media_close_viewer();
        self.media_delete = None;
        self.refresh_library();
        // Start where the DM already is: the map they are looking at is
        // the one most likely to be next. A campaign owns its own list and
        // `refresh_library` has already placed the selection in it.
        if self.library_campaign.is_none() {
            if let Some(path) = self.map_path.as_ref() {
                if let Some(index) = self
                    .library_entries
                    .iter()
                    .position(|entry| same_path(&entry.path, path))
                {
                    self.library_selection = index;
                }
            }
        }
    }

    /// Close the panel and keep the map underneath exactly as it was.
    pub fn close_library(&mut self) {
        self.library_open = false;
        self.library_error = None;
        self.library_menu = None;
        self.library_delete = None;
        self.library_rename = None;
    }

    /// Open the token panel, rescanning the tokens directory first.
    ///
    /// A DM copies token art in while the application is running, and a
    /// gallery that does not see it is not a gallery. Rescanning also clears
    /// the thumbnail cache, so a file replaced on disk is decoded again.
    pub fn open_tokens(&mut self) {
        self.tokens_open = true;
        self.library_open = false;
        self.characters_open = false;
        self.settings_open = false;
        self.media_open = false;
        self.notes_open = false;
        self.token_image_notice = None;
        self.token_image_error = None;
        self.token_image_picker = false;
        self.stop_presentation();
        self.media_close_viewer();
        self.media_delete = None;
        self.scan_token_images();
        self.ensure_selected_token();
        if self.token_selection.is_empty() {
            if let Some(token) = self.document.tokens.first() {
                self.token_selection.select_only(token.id);
                self.token_label_draft = token.label.clone();
            }
        }
    }

    /// Close the token panel.
    pub fn close_tokens(&mut self) {
        self.tokens_open = false;
        self.token_image_picker = false;
    }

    /// Open the Characters panel.
    ///
    /// The campaign's character list is read again: a character added or
    /// renamed while the map was open is the one most likely to be placed
    /// next. A selection that no longer exists is dropped rather than
    /// pointing at a file that is gone.
    pub fn open_characters(&mut self) {
        self.characters_open = true;
        self.library_open = false;
        self.tokens_open = false;
        self.settings_open = false;
        self.media_open = false;
        self.notes_open = false;
        self.stop_presentation();
        self.media_close_viewer();
        self.media_delete = None;
        self.character_notice = None;
        self.character_error = None;
        if let Some(home) = self.home.as_mut() {
            home.refresh_characters();
        }
        let existing = self
            .home
            .as_ref()
            .map(|home| {
                home.characters()
                    .iter()
                    .any(|entry| Some(entry.character.id) == self.character_selection)
            })
            .unwrap_or(false);
        if !existing {
            self.character_selection = None;
        }
        if self.character_selection.is_none() {
            self.character_selection = self
                .home
                .as_ref()
                .and_then(|home| home.characters().first())
                .map(|entry| entry.character.id);
        }
    }

    /// Close the Characters panel.
    pub fn close_characters(&mut self) {
        self.characters_open = false;
        self.character_notice = None;
        self.character_error = None;
    }

    /// Open the settings panel with the document's current values in its
    /// drafts.
    pub fn open_settings(&mut self) {
        self.settings_open = true;
        self.settings_scope = SettingsScope::Document;
        self.library_open = false;
        self.tokens_open = false;
        self.characters_open = false;
        self.media_open = false;
        self.notes_open = false;
        self.stop_presentation();
        self.media_close_viewer();
        self.media_delete = None;
        // Settings is a right-hand sheet on the map, so the Share popover
        // stays open beside it. Tokens is another side sheet and is closed
        // above; the two sheets never share the column.
        // (The global Settings screen still closes Share because it covers
        // the whole window.)
        self.settings_notice = None;
        self.settings_error = None;
        self.sync_settings_drafts();
    }

    /// Open the settings sheet over the start screen.
    ///
    /// It is the same panel, scoped to what exists without a document:
    /// Appearance and the library roots. The drafts start from the screen's
    /// own library, so the folders shown are the folders being scanned.
    pub fn open_home_settings(&mut self) {
        self.settings_open = true;
        self.settings_scope = SettingsScope::Global;
        self.library_open = false;
        self.tokens_open = false;
        self.characters_open = false;
        self.media_open = false;
        self.notes_open = false;
        self.stop_presentation();
        self.media_close_viewer();
        self.media_delete = None;
        self.share.open = false;
        self.settings_notice = None;
        self.settings_error = None;
        self.settings_roots = self
            .home
            .as_ref()
            .map(|home| home.roots().to_vec())
            .or_else(|| {
                self.campaign_library
                    .as_ref()
                    .map(|library| library.roots().to_vec())
            })
            .unwrap_or_default();
    }

    /// Add one folder to the global sheet's draft roots.
    pub fn settings_add_root(&mut self, path: &Path) -> bool {
        if !path.is_dir() {
            self.settings_error = Some(pw_i18n::t_args(
                "settings.error.not_folder",
                &[("path", &path.display().to_string())],
            ));
            return false;
        }
        let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if self
            .settings_roots
            .iter()
            .any(|root| std::fs::canonicalize(root).unwrap_or_else(|_| root.clone()) == canonical)
        {
            return false;
        }
        self.settings_roots.push(canonical);
        self.settings_notice = Some(pw_i18n::t_args(
            "settings.notice.added",
            &[("path", &path.display().to_string())],
        ));
        self.settings_error = None;
        true
    }

    /// Take one folder out of the global sheet's draft roots.
    pub fn settings_remove_root(&mut self, index: usize) {
        if index < self.settings_roots.len() {
            let removed = self.settings_roots.remove(index);
            self.settings_notice = Some(pw_i18n::t_args(
                "settings.notice.removed",
                &[("path", &removed.display().to_string())],
            ));
            self.settings_error = None;
        }
    }

    /// Throw away the draft roots and read the screen's own again.
    pub fn reset_settings_roots(&mut self) {
        self.settings_roots = self
            .home
            .as_ref()
            .map(|home| home.roots().to_vec())
            .unwrap_or_default();
        self.settings_notice = None;
        self.settings_error = None;
    }

    /// Write the global sheet's roots and rescan the screen.
    ///
    /// This is the one write the global sheet makes: `library.json`, then a
    /// scan with the new roots. The configuration's thumbnail cache stays
    /// where it was; changing the roots is not a reason to lose the cache.
    pub fn apply_library_roots(&mut self) -> Result<(), String> {
        if self.settings_roots.is_empty() {
            let message = pw_i18n::t("settings.error.keep_one").to_string();
            self.settings_error = Some(message.clone());
            return Err(message);
        }
        let thumbnails = self
            .home
            .as_ref()
            .map(|home| home.thumbnail_dir().to_path_buf())
            .or_else(|| {
                self.campaign_library
                    .as_ref()
                    .map(|library| library.thumbnail_dir().to_path_buf())
            })
            .unwrap_or_else(pw_store::library::default_thumbnail_dir);
        let config = pw_store::library::LibraryConfig {
            roots: self.settings_roots.clone(),
            thumbnails,
        };
        let path = pw_store::library::library_config_path();
        if let Err(error) = config.save_to(&path) {
            let message = error.to_string();
            self.settings_error = Some(message.clone());
            return Err(message);
        }
        let library = pw_store::library::CampaignLibrary::from_config(&config);
        self.campaign_library = Some(library.clone());
        if let Some(home) = self.home.as_mut() {
            home.library = library;
            home.refresh();
        }
        let message = pw_i18n::t_args(
            "settings.notice.looking_in",
            &[("path", &path.display().to_string())],
        );
        self.settings_notice = Some(message);
        self.settings_error = None;
        Ok(())
    }

    /// Open the Share picker, leaving the map and any sheet as they were.
    ///
    /// Share is a popover under its own control, not a right-hand sheet: it
    /// can be open beside Maps, Tokens or Settings, and each closes on its
    /// own without taking the other down.
    pub fn open_share(&mut self) {
        self.share.open = true;
    }

    /// Close the Share picker, leaving any sheet as it was.
    pub fn close_share(&mut self) {
        self.share.open = false;
    }

    /// Close the settings panel, dropping unapplied drafts.
    pub fn close_settings(&mut self) {
        self.settings_open = false;
    }

    /// Close every side sheet, keeping the map and the Share picker as they
    /// were. Share is not a sheet, so this is not the key that closes it.
    pub fn close_panels(&mut self) {
        self.library_open = false;
        self.tokens_open = false;
        self.characters_open = false;
        self.character_notice = None;
        self.character_error = None;
        self.token_image_picker = false;
        self.settings_open = false;
        self.media_open = false;
        self.media.menu = None;
        self.media.new_folder = None;
        self.media.moving = None;
        self.notes_open = false;
        self.notes_panel.error = None;
        self.notes_panel.folder_error = None;
        self.notes_panel.moving = None;
        self.notes_panel.new_folder = None;
        self.stop_presentation();
        self.media_close_viewer();
        self.media_delete = None;
        self.library_error = None;
        self.library_menu = None;
        self.library_delete = None;
        self.library_rename = None;
    }

    /// Whether a right-hand sheet is open.
    ///
    /// Share is deliberately absent: it is a dropdown under its own control
    /// and does not take the right-hand column the sheets live in.
    pub fn panel_open(&self) -> bool {
        self.library_open
            || self.tokens_open
            || self.characters_open
            || self.settings_open
            || self.media_open
    }

    /// Nothing has to be selected, but keeping the selection across an
    /// unrelated edit is useful and leaving it on a deleted token is not.
    fn ensure_selected_token(&mut self) {
        let before = self.token_selection.len();
        self.token_selection.retain_existing(&self.document);
        if self.token_selection.len() != before && self.token_selection.is_empty() {
            self.token_label_draft.clear();
        }
    }

    pub(crate) fn sync_settings_drafts(&mut self) {
        self.settings_grid_size = self.document.grid.square_size;
        self.settings_token_size = self.default_token_size;
        let (columns, rows) = self.document.fog_resolution();
        self.settings_fog_columns = columns;
        self.settings_fog_rows = rows;
        self.settings_grid_to_dm = self.document.grid.show_to_dm;
        self.settings_grid_to_players = self.document.grid.show_to_players;
        self.settings_measure_metres = self.document.grid.measure_unit == MeasureUnit::Metres;
        self.settings_ping_thickness = self.document.ping.thickness();
        self.settings_ping_color = self.document.ping.color;
    }
}

impl App {
    /// Remember the destination a share went to, so the next open can put it
    /// first and preselect it.
    pub fn share_remember_destination(&mut self, destination: ShareDestination) {
        if self.share.remember_destination(destination) {
            self.save_share_preferences();
        }
    }

    /// Write the last destination to the preferences file.
    ///
    /// This is a per-user convenience, not document state: nothing here
    /// touches the map or its session. A failure is a line in the log, not
    /// a dialog, because the choice is still remembered for this run.
    pub fn save_share_preferences(&mut self) {
        let Some(path) = self.preferences.clone() else {
            return;
        };
        let preferences = SharePreferences {
            last_destination: self.share.last_destination.clone(),
        };
        if let Err(error) = crate::share::preferences::save_preferences(&path, &preferences) {
            eprintln!(
                "planeweaver: could not save the share preferences to {}: {error}",
                path.display()
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fog_presets_are_fractions_of_the_map_with_the_existing_caps() {
        let map = (2100, 1400);
        assert_eq!(FogPreset::Fast.resolution(map), (525, 350));
        assert_eq!(FogPreset::Balanced.resolution(map), (1050, 700));
        assert_eq!(FogPreset::Sharp.resolution(map), (2100, 1400));

        // The fog's existing 4096-cell cap still holds at the sharp end.
        assert_eq!(FogPreset::Fast.resolution((7000, 7000)), (1750, 1750));
        assert_eq!(FogPreset::Balanced.resolution((7000, 7000)), (3500, 3500));
        assert_eq!(FogPreset::Sharp.resolution((7000, 7000)), (4096, 4096));

        // A tiny map keeps the fog's existing eight-cell minimum per axis.
        assert_eq!(FogPreset::Fast.resolution((20, 10)), (8, 8));
        assert_eq!(FogPreset::Balanced.resolution((20, 10)), (10, 8));
        assert_eq!(FogPreset::Sharp.resolution((20, 10)), (20, 10));
    }
}
