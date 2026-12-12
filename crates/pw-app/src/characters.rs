//! The Characters panel: the campaign's people, placed on the open map.
//!
//! The panel is the map's way into a campaign's characters. It lists them
//! with their portraits, filters them by name when the list is long, and
//! places the selected one as a token: the model's own character link, the
//! character's name as the label, the avatar copied beside the map, hidden
//! from the players, one undo step.
//!
//! # Where the portrait lands
//!
//! The token renderer reads a token's image from the map's own folder
//! (`<map folder>/tokens/`). A character's avatar lives in the campaign at
//! `<campaign>/characters/avatars/<id>.<ext>`, which is not beside the map,
//! so placing copies it to
//!
//! ```text
//! <map folder>/tokens/characters/<character id>.<ext>
//! ```
//!
//! and the token's `AssetRef` is the campaign-relative tail
//! `characters/<character id>.<ext>`. The name is the character's id, so it
//! is stable across renames, and placing the same character again reuses that
//! one file instead of adding a copy. Every path is relative to the campaign:
//! moving the campaign folder moves the maps, the characters and this copy
//! together, and the token still resolves. The original avatar is copied,
//! never moved, because the character sheet keeps pointing at it.

use crate::*;

use pw_core::character::Character;
use pw_core::grid::Cell;
use pw_core::hlc::Hlc;
use pw_core::map::AssetRef;
use pw_core::token::{Token, TokenSize};
use pw_core::Point;
use pw_store::characters::CharacterStore;
use uuid::Uuid;

impl App {
    /// What the Characters panel's search field holds.
    pub fn set_character_search(&mut self, query: impl Into<String>) {
        self.character_search = query.into();
    }

    /// The characters the panel shows: the campaign's list, filtered by the
    /// search field.
    ///
    /// A filter matches the name case-insensitively, any part of it. An empty
    /// filter shows the whole list, and having no campaign shows none.
    pub fn visible_characters(&self) -> Vec<pw_store::characters::CharacterEntry> {
        let query = self.character_search.trim().to_lowercase();
        let Some(home) = self.home.as_ref() else {
            return Vec::new();
        };
        home.characters()
            .iter()
            .filter(|entry| {
                query.is_empty() || entry.character.name().to_lowercase().contains(&query)
            })
            .cloned()
            .collect()
    }

    /// Point the panel at one character.
    pub fn select_character(&mut self, id: Uuid) -> bool {
        let exists = self.home.as_ref().is_some_and(|home| {
            home.characters()
                .iter()
                .any(|entry| entry.character.id == id)
        });
        if !exists {
            return false;
        }
        self.character_selection = Some(id);
        self.character_notice = None;
        self.character_error = None;
        true
    }

    /// The character the panel's Place on map would use.
    pub fn selected_character(&self) -> Option<Uuid> {
        self.character_selection
    }

    /// Place a character on the open map as a token.
    ///
    /// The token takes the character's link, its name and its portrait; it
    /// starts hidden from the players, snaps to a cell's centre, and the
    /// placement is one undo step. The cell is the map's centre, or the free
    /// cell nearest to it when the centre already holds a token.
    pub fn place_character(&mut self, id: Uuid) -> Result<Uuid, String> {
        let campaign = self
            .home
            .as_ref()
            .and_then(HomeState::opened_campaign)
            .cloned()
            .ok_or_else(|| pw_i18n::t("characters.error.no_campaign").to_string())?;
        let store = CharacterStore::from_campaign(&campaign);
        let character = store.load(id).map_err(|error| error.to_string())?;

        let size = TokenSize::from_pixels(self.default_token_size, &self.document.grid);
        let cell = self.free_placement_cell();
        let position = self.document.grid.cell_center(cell);
        let token_id = Uuid::new_v4();
        let mut token: Token = character.token_at(token_id, position, size);
        // A character token starts as the DM's own, like every other token;
        // it is the DM who publishes it to the players.
        token.visible_to_players = false;
        // `token_at` carries the sheet's campaign-relative avatar path. The
        // renderer reads token art beside the map, so the copy is what the
        // token points at; without a copy (or without an avatar) the token
        // falls back to its colour.
        let avatar_error = match self.import_character_avatar(&campaign, &character) {
            Ok(image) => {
                token.image = image;
                None
            }
            Err(error) => {
                token.image = None;
                Some(error)
            }
        };

        self.document.tokens.push(token);
        let at = Hlc::new(self.next_stamp(), 0, [0; 16]);
        self.document.touch(at);
        self.record_token_step(crate::history::TokenStep::Added {
            ids: vec![token_id],
        });
        self.request_publish();
        self.schedule_save();
        self.select_token(token_id);
        self.character_notice = Some(pw_i18n::t_args(
            "characters.notice.placed",
            &[("name", character.name())],
        ));
        self.character_error = avatar_error;
        Ok(token_id)
    }

    /// Copy the character's avatar to the open map's token folder.
    ///
    /// `None` when the character has no avatar. The destination name is the
    /// character's id and the avatar's own extension, so placing twice reuses
    /// one file; a changed avatar replaces that one file instead of leaving a
    /// stale copy beside it.
    fn import_character_avatar(
        &self,
        campaign: &pw_store::library::Campaign,
        character: &Character,
    ) -> Result<Option<AssetRef>, String> {
        let Some(avatar) = character.avatar() else {
            return Ok(None);
        };
        let directory = self
            .map_directory
            .as_ref()
            .ok_or_else(|| pw_i18n::t("tokens.error.no_map").to_string())?
            .join("tokens")
            .join("characters");
        let source = campaign.path.join(avatar);
        let bytes = std::fs::read(&source).map_err(|error| {
            pw_i18n::t_args(
                "characters.error.avatar",
                &[
                    ("path", &source.display().to_string()),
                    ("reason", &error.to_string()),
                ],
            )
        })?;
        let extension = source
            .extension()
            .map(|extension| extension.to_string_lossy().to_lowercase())
            .filter(|extension| !extension.is_empty())
            .unwrap_or_else(|| "png".to_string());
        let file_name = format!("{}.{extension}", character.id);
        let destination = directory.join(&file_name);
        let unchanged = std::fs::read(&destination)
            .map(|existing| existing == bytes)
            .unwrap_or(false);
        if !unchanged {
            std::fs::create_dir_all(&directory).map_err(|error| {
                pw_i18n::t_args(
                    "characters.error.avatar_write",
                    &[
                        ("path", &directory.display().to_string()),
                        ("reason", &error.to_string()),
                    ],
                )
            })?;
            std::fs::write(&destination, &bytes).map_err(|error| {
                pw_i18n::t_args(
                    "characters.error.avatar_write",
                    &[
                        ("path", &destination.display().to_string()),
                        ("reason", &error.to_string()),
                    ],
                )
            })?;
        }
        Ok(Some(AssetRef::new(format!("characters/{file_name}"))))
    }

    /// The cell a placed character lands on.
    ///
    /// The map's centre cell, unless a token's own cell is already there;
    /// then the free cell nearest to the centre, ties going to the smaller
    /// row and then the smaller column, so the choice is the same on every
    /// run. Only tokens carry cells: a character is placed by its anchor.
    fn free_placement_cell(&self) -> Cell {
        let grid = &self.document.grid;
        let (width, height) = self.document.size();
        let centre = grid
            .cell_at(Point::new(width / 2.0, height / 2.0))
            .unwrap_or(Cell::new(0, 0));
        let taken: Vec<Cell> = self
            .document
            .tokens
            .iter()
            .filter_map(|token| grid.cell_at(token.position))
            .collect();
        if !taken.contains(&centre) {
            return centre;
        }
        let mut best: Option<(u64, Cell)> = None;
        for y in 0..grid.rows() {
            for x in 0..grid.columns() {
                let cell = Cell::new(x, y);
                if taken.contains(&cell) {
                    continue;
                }
                let dx = (x as i64 - centre.x as i64).unsigned_abs();
                let dy = (y as i64 - centre.y as i64).unsigned_abs();
                let distance = dx * dx + dy * dy;
                if best.is_none_or(|(closest, _)| distance < closest) {
                    best = Some((distance, cell));
                }
            }
        }
        best.map(|(_, cell)| cell).unwrap_or(centre)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Args;
    use pw_core::character::Character;
    use pw_store::library::CampaignLibrary;
    use std::path::{Path, PathBuf};

    /// A scratch campaign folder, removed when the test ends.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "planeweaver-characters-panel-{}-{name}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|duration| duration.as_nanos())
                    .unwrap_or(0)
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(path.join("Tomb/maps")).unwrap();
            std::fs::create_dir_all(path.join("Tomb/characters")).unwrap();
            Self(path)
        }

        fn campaign(&self) -> PathBuf {
            self.0.join("Tomb")
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn args() -> Args {
        Args::parse(std::iter::empty()).unwrap().unwrap()
    }

    /// A small valid picture, written where a character avatar lives.
    fn write_avatar(path: &Path) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        image::RgbaImage::from_raw(4, 4, vec![70; 64])
            .unwrap()
            .save(path)
            .unwrap();
    }

    /// A campaign with one character on disk, opened in the start screen,
    /// with the map folder the panel would copy art into.
    fn app_with_character(name: &str, avatar: bool) -> (crate::App, TempDir, Character) {
        let temp = TempDir::new(name);
        let campaign = temp.campaign();
        let character = Character::new(Uuid::new_v4(), "Rowan");
        let mut character = character;
        if avatar {
            let relative = format!("characters/avatars/{}.png", character.id);
            write_avatar(&campaign.join(&relative));
            character.set_avatar(Some(relative));
        }
        std::fs::write(
            campaign
                .join("characters")
                .join(format!("{}.json", character.id)),
            character.to_json(),
        )
        .unwrap();
        let library = CampaignLibrary::new(vec![temp.0.clone()], temp.0.join("thumbnails"));
        let mut app = crate::App::new_with_library(args(), library);
        assert!(app.home_open_campaign(0));
        app.map_directory = Some(campaign.join("maps"));
        (app, temp, character)
    }

    #[test]
    fn placing_a_character_links_the_sheet_names_it_and_is_one_undo_step() {
        let (mut app, _temp, character) = app_with_character("place", true);
        let before = app.document.tokens.len();
        let id = app.place_character(character.id).unwrap();
        assert_eq!(app.document.tokens.len(), before + 1);
        let token = app
            .document
            .tokens
            .iter()
            .find(|token| token.id == id)
            .expect("the placed token");

        assert_eq!(token.character, Some(character.id));
        assert_eq!(token.label, "Rowan");
        assert!(!token.visible_to_players, "a new token is the DM's own");
        // The sample map is 700 x 700 on a 70 px grid: its centre cell is
        // (5, 5) and that cell's centre is (385, 385).
        assert_eq!(token.position, Point::new(385.0, 385.0));
        assert_eq!(app.undo_depth(), 1, "placing is one step");
        assert_eq!(app.token_selection.primary(), Some(id));

        app.undo();
        assert_eq!(app.document.tokens.len(), before);
        assert!(
            app.document.tokens.iter().all(|token| token.id != id),
            "one undo takes the placement back"
        );
    }

    #[test]
    fn the_avatar_is_copied_once_beside_the_map_under_the_character_id() {
        let (mut app, temp, character) = app_with_character("avatar", true);
        let id = app.place_character(character.id).unwrap();
        let token_directory = temp.campaign().join("maps/tokens/characters");
        let copied = token_directory.join(format!("{}.png", character.id));
        assert!(copied.is_file(), "the avatar is copied beside the map");
        assert_eq!(
            std::fs::read(&copied).unwrap(),
            std::fs::read(
                temp.campaign()
                    .join(format!("characters/avatars/{}.png", character.id))
            )
            .unwrap(),
            "the copy is the avatar's own bytes"
        );
        let token = app
            .document
            .tokens
            .iter()
            .find(|token| token.id == id)
            .unwrap();
        assert_eq!(
            token.image.as_ref().map(|image| image.as_str().to_string()),
            Some(format!("characters/{}.png", character.id)),
            "the token points at the campaign-relative copy, not the sheet's path"
        );

        // Placing again reuses that one file instead of piling copies.
        app.place_character(character.id).unwrap();
        let files: Vec<_> = std::fs::read_dir(&token_directory)
            .unwrap()
            .filter_map(|entry| entry.ok())
            .collect();
        assert_eq!(files.len(), 1, "one avatar, not one copy per placement");
        assert!(app.character_error.is_none());
    }

    #[test]
    fn a_character_without_an_avatar_places_a_colour_only_token() {
        let (mut app, _temp, character) = app_with_character("no-avatar", false);
        let id = app.place_character(character.id).unwrap();
        let token = app
            .document
            .tokens
            .iter()
            .find(|token| token.id == id)
            .unwrap();
        assert_eq!(token.image, None);
        assert!(app.character_error.is_none());
    }

    #[test]
    fn an_occupied_centre_places_on_the_nearest_free_cell() {
        let (mut app, _temp, character) = app_with_character("occupied", false);
        let grid = app.document.grid.clone();
        let centre = grid.cell_center(Cell::new(5, 5));
        let blocking = Character::new(Uuid::new_v4(), "Blocker").token_at(
            Uuid::new_v4(),
            centre,
            TokenSize::ONE,
        );
        app.document.tokens.push(blocking);

        let id = app.place_character(character.id).unwrap();
        let token = app
            .document
            .tokens
            .iter()
            .find(|token| token.id == id)
            .unwrap();
        // The four neighbours are equally near; the smaller row wins, then
        // the smaller column, so the choice is the same on every run.
        assert_eq!(token.position, grid.cell_center(Cell::new(5, 4)));
    }

    #[test]
    fn the_search_filters_by_name_case_insensitively() {
        let (mut app, temp, character) = app_with_character("search", false);
        let other = Character::new(Uuid::new_v4(), "Bramble");
        std::fs::write(
            temp.campaign()
                .join("characters")
                .join(format!("{}.json", other.id)),
            other.to_json(),
        )
        .unwrap();
        app.open_characters();
        assert_eq!(app.visible_characters().len(), 2);

        app.set_character_search("ROW");
        let names: Vec<String> = app
            .visible_characters()
            .iter()
            .map(|entry| entry.character.name().to_string())
            .collect();
        assert_eq!(names, vec![character.name().to_string()]);

        app.set_character_search("nothing here");
        assert!(app.visible_characters().is_empty());
        app.set_character_search("");
        assert_eq!(app.visible_characters().len(), 2);
    }

    #[test]
    fn a_stale_selection_is_dropped_when_the_panel_opens() {
        let (mut app, _temp, character) = app_with_character("selection", false);
        app.character_selection = Some(character.id);
        app.open_characters();
        assert_eq!(app.character_selection, Some(character.id));
        app.character_selection = Some(Uuid::new_v4());
        app.open_characters();
        assert_eq!(
            app.character_selection,
            Some(character.id),
            "the panel points at the first character instead of a missing one"
        );
    }
}
