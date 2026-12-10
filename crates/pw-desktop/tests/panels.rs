//! The token gallery, token labels and the settings panel.
//!
//! These drive the shared document paths behind the panels. The panels'
//! widgets are the GPUI shell's, so what a click does is proven there; what
//! the control changes is proven here, without a window.

use std::path::{Path, PathBuf};

use pw_core::grid::Cell;
use pw_core::Point;
use pw_desktop::{App, Args, FogPreset, Key, Tool};

/// A directory that cleans itself up.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("planeweaver-panels-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("a temporary directory");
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

fn args(image: Option<PathBuf>) -> Args {
    Args {
        image,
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

/// Write a small valid map or token image.
fn write_image(path: &Path, width: u32, height: u32, tone: u8) {
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for _ in 0..width * height {
        pixels.extend_from_slice(&[tone, tone.saturating_add(20), tone.saturating_sub(20), 255]);
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("the image's directory");
    }
    image::RgbaImage::from_raw(width, height, pixels)
        .expect("an image")
        .save(path)
        .expect("the image file");
}

/// A map with a tokens/ directory holding two images.
fn map_with_tokens(name: &str) -> (TempDir, PathBuf) {
    let directory = TempDir::new(name);
    let map = directory.path().join("map.png");
    write_image(&map, 700, 700, 120);
    write_image(&directory.path().join("tokens/goblin.png"), 40, 40, 180);
    write_image(&directory.path().join("tokens/orc.png"), 40, 40, 90);
    (directory, map)
}

fn revealed(app: &App, x: u32, y: u32) -> bool {
    app.document
        .fog
        .state(Cell::new(x, y))
        .is_some_and(|state| state.is_visible())
}

#[test]
fn selecting_a_token_image_is_the_t_key() {
    let (_directory, map) = map_with_tokens("select-image");

    let mut app = App::new(args(Some(map.clone())));
    assert_eq!(app.token_image_index, 0, "the marker is the start");
    app.open_tokens();
    app.select_token_image(1);
    assert_eq!(app.token_image_index, 1);
    assert_eq!(
        app.token_asset.as_ref().map(|asset| asset.as_str()),
        Some("goblin.png"),
        "the selection picked the image the gallery shows"
    );

    // The key and the panel are two inputs to the same selection.
    let mut keyed = App::new(args(Some(map)));
    keyed.handle_key(Key::T);
    assert_eq!(keyed.token_image_index, app.token_image_index);
    assert_eq!(keyed.token_asset, app.token_asset, "t and the panel agree");

    app.select_token_image(0);
    assert_eq!(app.token_image_index, 0, "the marker is one step away");
}

#[test]
fn a_token_image_that_will_not_load_is_still_a_selectable_entry() {
    let (_directory, map) = map_with_tokens("broken-image");
    let broken = map.parent().unwrap().join("tokens/broken.png");
    std::fs::write(&broken, b"not an image").unwrap();

    let mut app = App::new(args(Some(map)));
    app.open_tokens();
    // The directory is sorted: broken.png is first, before goblin.png.
    app.select_token_image(1);
    assert_eq!(
        app.token_asset.as_ref().map(|asset| asset.as_str()),
        Some("broken.png"),
        "a file that will not decode is still listed and selectable"
    );
}

#[test]
fn a_label_edit_is_document_state_and_waits_for_a_publish() {
    let mut app = App::new(args(None));
    app.cursor = Some(Point::new(350.0, 350.0));
    app.set_tool(Tool::Token);
    app.begin_tool();
    let id = app.document.tokens.last().expect("a token").id;
    let document_revision = app.document.revision.counter;
    let token_revision = app.document.tokens.last().unwrap().revision.counter;

    assert!(app.set_token_label(id, "Goblin".to_string()));
    let token = app
        .document
        .tokens
        .iter()
        .find(|token| token.id == id)
        .unwrap();
    assert_eq!(token.label, "Goblin");
    assert!(
        token.revision.counter > token_revision,
        "the token's own revision moved"
    );
    assert!(
        app.document.revision.counter > document_revision,
        "the document's revision moved"
    );

    assert!(
        app.player_document
            .tokens
            .iter()
            .all(|token| token.id != id),
        "the players have not been shown the new token at all"
    );
    app.publish_to_players();
    let published = app
        .player_document
        .tokens
        .iter()
        .find(|token| token.id == id)
        .expect("the publish carried the token");
    assert_eq!(
        published.label, "Goblin",
        "the label reached the players with the publish"
    );
}

#[test]
fn a_fog_preset_migrates_once_and_keeps_the_fog() {
    let mut app = App::new(args(None));
    assert!(revealed(&app, 350, 100), "the sample's top is revealed");
    assert_eq!(app.fog_preset(), Some(FogPreset::Sharp));
    let revision = app.document.revision.counter;

    assert!(app.apply_fog_preset(FogPreset::Balanced));
    assert_eq!(app.document.fog_resolution(), (350, 350));
    assert_eq!(app.fog_preset(), Some(FogPreset::Balanced));
    assert_eq!(
        app.document.revision.counter,
        revision + 1,
        "one migration, one revision"
    );
    assert!(revealed(&app, 175, 50), "the revealed top survived");
    assert!(
        !revealed(&app, 175, 300),
        "the shrouded bottom stayed shrouded"
    );

    let after = app.document.revision.counter;
    assert!(
        !app.apply_fog_preset(FogPreset::Balanced),
        "choosing the current preset is not a second migration"
    );
    assert_eq!(app.document.revision.counter, after);
}

#[test]
fn a_fog_resolution_change_is_a_migration_that_keeps_the_fog() {
    let mut app = App::new(args(None));
    assert!(revealed(&app, 350, 100), "the sample's top is revealed");
    assert!(!revealed(&app, 350, 600), "the sample's bottom is shrouded");
    let revision = app.document.revision.counter;

    app.settings_fog_columns = 350;
    app.settings_fog_rows = 350;
    assert!(app.apply_settings(), "the settings changed");
    assert_eq!(app.document.fog_resolution(), (350, 350));
    assert_eq!(app.document.fog.columns(), 350);
    assert!(
        revealed(&app, 175, 50),
        "the revealed top survived the migration"
    );
    assert!(
        !revealed(&app, 175, 300),
        "the shrouded bottom did not become revealed"
    );
    assert!(
        app.document.revision.counter > revision,
        "the migration moved the document's revision"
    );

    app.settings_fog_columns = 700;
    app.settings_fog_rows = 700;
    assert!(app.apply_settings());
    assert_eq!(app.document.fog_resolution(), (700, 700));
    assert!(revealed(&app, 350, 100));
    assert!(!revealed(&app, 350, 600));
}

#[test]
fn a_grid_change_goes_through_the_documents_grid_and_revision() {
    let mut app = App::new(args(None));
    let revision = app.document.revision.counter;

    app.settings_grid_size = 35;
    assert!(app.apply_settings());
    assert_eq!(app.document.grid.square_size, 35);
    assert_eq!(app.document.grid.row_size, 35);
    assert_eq!(app.player_document.grid.square_size, 35);
    assert!(app.document.revision.counter > revision);
}

#[test]
fn resetting_the_settings_drafts_changes_nothing_saved() {
    // The panel's Reset throws the drafts away and re-reads the map; it is
    // not a second Apply and it must not touch the document's revision.
    let mut app = App::new(args(None));
    let saved_grid = app.document.grid.square_size;
    let saved_metres = app.settings_measure_metres;
    let revision = app.document.revision.counter;

    app.settings_grid_size = 35;
    app.settings_measure_metres = !saved_metres;
    app.settings_token_size = 99.0;
    app.reset_settings_drafts();

    assert_eq!(app.settings_grid_size, saved_grid);
    assert_eq!(app.settings_measure_metres, saved_metres);
    assert_ne!(
        app.settings_token_size, 99.0,
        "the default token size came back from the session's own value"
    );
    assert_eq!(
        app.document.grid.square_size, saved_grid,
        "a reset wrote nothing to the document"
    );
    assert_eq!(app.document.revision.counter, revision);
}

#[test]
fn ping_appearance_survives_a_restart_and_a_ping_itself_does_not() {
    use pw_core::ping::PingStyle;
    use pw_core::token::TokenColor;

    let directory = TempDir::new("ping-settings-restart");
    let map = directory.path().join("map.png");
    write_image(&map, 700, 700, 120);

    let mut app = App::new(args(Some(map.clone())));
    assert_eq!(
        app.document.ping,
        PingStyle::default(),
        "a map starts on the tuned ring in the original red"
    );
    assert_eq!(app.ping_style().thickness(), 38.0);
    assert_eq!(
        app.ping_color(TokenColor::new(9, 8, 7)),
        TokenColor::RED,
        "the original red is the default"
    );

    app.settings_ping_thickness = 60.0;
    app.settings_ping_color = Some(TokenColor::new(10, 20, 30));
    assert!(app.apply_settings());
    assert_eq!(app.document.ping.thickness(), 60.0);
    assert_eq!(app.document.ping.color, Some(TokenColor::new(10, 20, 30)));
    assert_eq!(
        app.ping_color(TokenColor::WHITE),
        TokenColor::new(10, 20, 30)
    );

    // The theme accent is a choice, not the default.
    app.settings_ping_color = None;
    assert!(app.apply_settings());
    assert_eq!(app.ping_color(TokenColor::WHITE), TokenColor::WHITE);
    app.settings_ping_color = Some(TokenColor::new(10, 20, 30));
    assert!(app.apply_settings());

    let ping = app.ping(Point::new(350.0, 350.0));
    assert!(ping);
    let ping_id = app.pings(std::time::Instant::now())[0].id.to_string();
    app.save_session();
    drop(app);

    let reopened = App::new(args(Some(map)));
    assert_eq!(
        reopened.document.ping.thickness(),
        60.0,
        "the chosen thickness came back with the session"
    );
    assert_eq!(
        reopened.document.ping.color,
        Some(TokenColor::new(10, 20, 30)),
        "the chosen colour came back with the session"
    );
    assert!(
        reopened.pings(std::time::Instant::now()).is_empty(),
        "the ping itself did not"
    );
    let text = serde_json::to_string(&reopened.document).expect("the document serialises");
    assert!(
        !text.contains(&ping_id),
        "the saved document carries no ping id"
    );
}

#[test]
fn a_grid_and_fog_migration_survive_a_restart() {
    let directory = TempDir::new("settings-restart");
    let map = directory.path().join("map.png");
    write_image(&map, 700, 700, 120);

    let mut app = App::new(args(Some(map.clone())));
    app.settings_grid_size = 35;
    app.settings_fog_columns = 350;
    app.settings_fog_rows = 350;
    app.apply_settings();
    app.save_session();
    drop(app);

    let reopened = App::new(args(Some(map)));
    assert_eq!(
        reopened.document.grid.square_size, 35,
        "the grid setting came back with the session"
    );
    assert_eq!(
        reopened.document.fog_resolution(),
        (350, 350),
        "the fog migration came back with the session"
    );
}

#[test]
fn the_token_panel_edits_are_document_state_and_wait_for_a_publish() {
    use pw_core::token::{TokenColor, TokenSize};

    let mut app = App::new(args(None));
    app.cursor = Some(Point::new(385.0, 385.0));
    app.set_tool(Tool::Token);
    app.begin_tool();
    let id = app.document.tokens.last().expect("a token").id;
    let token = app.document.tokens.last().unwrap();
    assert!(!token.visible_to_players, "a new token is the DM's own");
    let token_revision = token.revision.counter;
    let document_revision = app.document.revision.counter;

    // Every property the panel owns goes through the same path.
    assert!(app.set_token_size(id, TokenSize::TWO));
    assert!(app.set_token_rotation(id, 30.0));
    assert!(app.set_token_color(id, TokenColor::new(10, 20, 30)));
    assert!(app.set_token_label_color(id, TokenColor::new(200, 100, 50)));
    assert!(app.set_token_locked(id, true));
    assert!(app.set_token_visible_to_players(id, true));
    assert!(app.set_token_movable_by_players(id, true));

    let token = app
        .document
        .tokens
        .iter()
        .find(|token| token.id == id)
        .unwrap();
    assert_eq!(token.size, TokenSize::TWO);
    assert_eq!(token.rotation, 30.0);
    assert_eq!(token.color, TokenColor::new(10, 20, 30));
    assert_eq!(token.label_color, TokenColor::new(200, 100, 50));
    assert!(token.locked);
    assert!(token.visible_to_players);
    assert!(token.movable_by_players);
    assert!(
        token.revision.counter > token_revision,
        "the token's own revision moved"
    );
    assert!(
        app.document.revision.counter > document_revision,
        "the document's revision moved"
    );

    // Nothing reaches the players' copy before a publish.
    assert!(
        app.player_document
            .tokens
            .iter()
            .all(|token| token.id != id),
        "the players have not been shown the token at all"
    );
    app.publish_to_players();
    let published = app
        .player_document
        .tokens
        .iter()
        .find(|token| token.id == id)
        .expect("the publish carried the token");
    assert_eq!(published.rotation, 30.0);

    // Setting the same value again is not an edit.
    let revision = app.document.revision.counter;
    assert!(!app.set_token_rotation(id, 30.0));
    assert!(!app.set_token_locked(id, true));
    assert_eq!(
        app.document.revision.counter, revision,
        "an unchanged property is not a change"
    );
}
