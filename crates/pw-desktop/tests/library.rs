//! The map library: a DM picks a map from the window, not from a path on
//! the command line.
//!
//! The rule is fixed and always the same: the directory of the map that is
//! open, a `maps` subdirectory beside it, and every `--maps DIR` given on
//! the command line. These tests drive that rule and the opening path
//! without a window, because the interesting part is the document that
//! comes out of it.

use std::path::{Path, PathBuf};

use pw_core::grid::Cell;
use pw_core::hlc::Hlc;
use pw_core::map::MapDocument;
use pw_core::token::Token;
use pw_desktop::{session_path, App, Args};

/// A directory that cleans itself up.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("planeweaver-library-{}-{name}", std::process::id()));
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

/// Write a small, valid map image.
fn write_map(path: &Path, width: u32, height: u32, tone: u8) {
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let wall = x % 70 < 2 || y % 70 < 2;
            let value = if wall { tone / 2 } else { tone };
            pixels.extend_from_slice(&[value, value.saturating_add(4), value, 255]);
        }
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("the map's directory");
    }
    image::RgbaImage::from_raw(width, height, pixels)
        .expect("a map image")
        .save(path)
        .expect("the map file");
}

/// The application's arguments for a map, with optional `--maps` directories.
fn args(image: Option<PathBuf>, maps: Vec<PathBuf>, player_window: bool) -> Args {
    Args {
        image,
        grid: 70,
        maps,
        player_view: false,
        player_window,
        token_image: None,
        list_displays: false,
        capture: None,
        dump: None,
        list_extensions: None,
    }
}

fn app_with_map(map: &Path) -> App {
    App::new(args(Some(map.to_path_buf()), Vec::new(), false))
}

/// Whether a document's fog cell is revealed.
fn revealed(document: &MapDocument, x: u32, y: u32) -> bool {
    document
        .fog
        .state(Cell::new(x, y))
        .is_some_and(|state| state.is_visible())
}

/// The index of a path in the library.
fn index_of(app: &App, path: &Path) -> usize {
    app.library_entries
        .iter()
        .position(|entry| entry.path == path)
        .unwrap_or_else(|| {
            panic!(
                "{} is in the library: {:?}",
                path.display(),
                app.library_entries
                    .iter()
                    .map(|entry| entry.path.display().to_string())
                    .collect::<Vec<_>>()
            )
        })
}

#[test]
fn the_library_lists_the_open_maps_folder_and_its_maps_subfolder() {
    let directory = TempDir::new("listing");
    let dungeon = directory.path().join("dungeon.png");
    let shrine = directory.path().join("shrine.png");
    let crypt = directory.path().join("maps/crypt.png");
    write_map(&dungeon, 140, 100, 120);
    write_map(&shrine, 140, 100, 140);
    write_map(&crypt, 70, 70, 90);
    // A directory is a directory: text files are not maps.
    std::fs::write(directory.path().join("maps/notes.txt"), b"level 4").unwrap();
    // A file that claims to be an image is listed, and fails when opened:
    // decoding forty maps just to draw a list would be a slow library.
    std::fs::write(directory.path().join("maps/broken.png"), b"not a png").unwrap();

    let mut app = app_with_map(&dungeon);
    app.open_library();

    let names: Vec<String> = app
        .library_entries
        .iter()
        .map(|entry| {
            entry
                .path
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(
        names,
        vec!["dungeon.png", "shrine.png", "broken.png", "crypt.png"],
        "the map's own folder first, then its maps/ subfolder"
    );
    assert_eq!(
        app.library_directories,
        vec![
            directory.path().to_path_buf(),
            directory.path().join("maps")
        ],
        "the panel can say which folders were scanned"
    );
    assert_eq!(
        app.library_selection,
        index_of(&app, &dungeon),
        "the library starts on the map the DM is already looking at"
    );
    assert!(app.library_open);
    assert_eq!(app.library_error, None);
}

#[test]
fn extra_map_directories_are_added_after_the_maps_own_folder() {
    let directory = TempDir::new("extra-maps");
    let dungeon = directory.path().join("dungeon.png");
    let shared = directory.path().join("shared");
    let shared_map = shared.join("keep.png");
    write_map(&dungeon, 140, 100, 120);
    write_map(&shared_map, 70, 70, 80);

    let mut app = App::new(args(
        Some(dungeon.clone()),
        vec![shared.clone(), directory.path().to_path_buf()],
        false,
    ));
    app.open_library();

    assert_eq!(
        app.library_directories,
        vec![directory.path().to_path_buf(), shared],
        "the map's folder, then --maps in order; a missing maps/ subfolder and a repeated folder are not listed"
    );
    assert!(app
        .library_entries
        .iter()
        .any(|entry| entry.path == shared_map));
}

#[test]
fn opening_a_map_from_the_library_changes_the_document_and_its_fog() {
    let directory = TempDir::new("open");
    let dungeon = directory.path().join("dungeon.png");
    let crypt = directory.path().join("maps/crypt.png");
    write_map(&dungeon, 140, 100, 120);
    write_map(&crypt, 70, 70, 90);

    // A session beside the crypt: its fog and a token were saved there.
    let (mut saved, _) = pw_desktop::load_map(&crypt, 70);
    saved.fog.reveal(Cell::new(10, 10), Hlc::new(1, 0, [0; 16]));
    saved.tokens.push(Token::new(
        uuid::Uuid::new_v4(),
        pw_core::Point::new(10.0, 10.0),
        pw_core::token::TokenSize::from_pixels(60.0, &saved.grid),
    ));
    std::fs::write(
        session_path(&crypt),
        pw_store::serialize_map(&saved).expect("the session"),
    )
    .expect("the session file");

    let mut app = App::new(args(
        Some(dungeon.clone()),
        Vec::new(),
        // The player window is on, so the test can prove the publish
        // reaches the players' copy as well.
        true,
    ));
    app.open_library();
    app.library_selection = index_of(&app, &crypt);

    app.open_selected_map()
        .expect("a map from a temporary directory opens");

    assert_eq!(app.document.name, "crypt", "the document is the chosen map");
    assert_eq!(app.document.size(), (70.0, 70.0), "its size is its own");
    assert_eq!(app.map.width, 70, "its pixels are its own");
    assert_eq!(
        app.session,
        Some(session_path(&crypt)),
        "the fog is saved beside the map that is now open"
    );
    assert_eq!(
        app.map_directory.as_deref(),
        Some(directory.path().join("maps").as_path()),
        "the token folder follows the map"
    );
    assert_eq!(app.map_path.as_deref(), Some(crypt.as_path()));
    assert!(!app.library_open, "opening a map closes the library");

    // The session beside the crypt came back with it.
    assert!(
        revealed(&app.document, 10, 10),
        "the fog saved beside the crypt is restored"
    );
    assert_eq!(
        app.document.tokens.len(),
        1,
        "the tokens saved beside the crypt are restored"
    );

    // The camera is reset to show the whole of the new map.
    assert_eq!(app.camera.center, pw_core::Point::new(35.0, 35.0));
    assert!(app.camera.zoom > 1.0, "the map fills the window");

    // The players' copy follows, and it has work for the renderer: a new
    // map is a new fog texture, not a patch of the old one.
    assert_eq!(app.player_document.size(), (70.0, 70.0));
    assert!(
        revealed(&app.player_document, 10, 10),
        "the publish reached the players' copy"
    );
    assert_eq!(
        app.player_document.tokens.len(),
        1,
        "the players' copy follows the new map's tokens"
    );
    assert!(
        app.player_document.fog.dirty_region().is_some(),
        "the player renderer was told to rebuild its fog texture"
    );
    assert_eq!(
        app.library_entries[index_of(&app, &crypt)].path,
        crypt,
        "the library came back around the new map"
    );
}

#[test]
fn opening_a_map_restores_the_players_published_state_and_not_the_working_one() {
    // Opening a map follows the same rule as starting the application:
    // the players' copy comes from the session's published snapshot. A
    // working edit saved after the last publish is the DM's alone.
    let directory = TempDir::new("open-published");
    let dungeon = directory.path().join("dungeon.png");
    let crypt = directory.path().join("maps/crypt.png");
    write_map(&dungeon, 140, 100, 120);
    write_map(&crypt, 70, 70, 90);

    let at = Hlc::new(1, 0, [0; 16]);
    let (mut saved, _) = pw_desktop::load_map(&crypt, 70);
    saved.fog.reveal(Cell::new(10, 10), at);
    saved.tokens.push(Token::new(
        uuid::Uuid::new_v4(),
        pw_core::Point::new(10.0, 10.0),
        pw_core::token::TokenSize::from_pixels(60.0, &saved.grid),
    ));
    saved.publish_fog();
    saved.publish_tokens();
    // After the publish: a fog cell and a token position the players were
    // never shown.
    saved.fog.reveal(Cell::new(20, 20), at);
    saved.tokens[0].position = pw_core::Point::new(60.0, 60.0);
    saved.touch(at);
    std::fs::write(
        session_path(&crypt),
        pw_store::serialize_map(&saved).expect("the session"),
    )
    .expect("the session file");

    let mut app = App::new(args(Some(dungeon), Vec::new(), true));
    app.open_map(&crypt).expect("the map opens");

    assert!(
        revealed(&app.document, 10, 10) && revealed(&app.document, 20, 20),
        "the DM's working fog is restored whole"
    );
    assert!(
        revealed(&app.player_document, 10, 10),
        "the players see the published fog"
    );
    assert!(
        !revealed(&app.player_document, 20, 20),
        "the players do not see fog the DM painted after the publish"
    );
    assert_eq!(
        app.document.tokens[0].position,
        pw_core::Point::new(60.0, 60.0),
        "the DM's working token is restored where it was moved"
    );
    assert_eq!(
        app.player_document.tokens[0].position,
        pw_core::Point::new(10.0, 10.0),
        "the players' token is where it was last published"
    );
}

#[test]
fn an_unreadable_map_is_reported_and_the_old_map_stays_open() {
    let directory = TempDir::new("unreadable");
    let dungeon = directory.path().join("dungeon.png");
    let broken = directory.path().join("broken.png");
    write_map(&dungeon, 140, 100, 120);
    std::fs::write(&broken, b"this is not an image").unwrap();

    let mut app = app_with_map(&dungeon);
    app.open_library();
    let before_name = app.document.name.clone();
    let before_size = app.document.size();
    let before_session = app.session.clone();
    app.library_selection = index_of(&app, &broken);

    let error = app
        .open_selected_map()
        .expect_err("a file that is not an image does not open");

    assert!(
        error.contains("broken.png"),
        "the report names the file: {error}"
    );
    assert!(
        error.len() > "broken.png".len(),
        "the report says why: {error}"
    );
    assert_eq!(
        app.library_error.as_deref(),
        Some(error.as_str()),
        "the panel shows the same report"
    );
    assert_eq!(app.document.name, before_name, "the old map is still open");
    assert_eq!(app.document.size(), before_size);
    assert_eq!(app.session, before_session);
    assert!(app.library_open, "the DM can pick another map");
}

#[test]
fn an_empty_directory_says_there_is_nothing_to_open() {
    let directory = TempDir::new("empty");
    let empty = directory.path().join("nothing-here");
    std::fs::create_dir_all(&empty).unwrap();

    // No map image: the library is the first screen because --maps was
    // given, and there is nothing else to show.
    let mut app = App::new(args(None, vec![empty.clone()], false));
    assert!(app.library_open, "--maps with no map opens the library");
    assert!(app.library_entries.is_empty());
    assert_eq!(app.library_directories, vec![empty]);
    assert_eq!(app.document.name, "Sample map");

    let error = app
        .open_selected_map()
        .expect_err("there is nothing to open");
    assert!(
        error.to_lowercase().contains("no maps"),
        "the report says why: {error}"
    );
    assert_eq!(app.document.name, "Sample map", "the old map still works");

    // Moving in an empty library is harmless.
    app.library_move(1);
    app.library_move(-1);
    assert_eq!(app.library_selection, 0);
}

#[test]
fn a_huge_path_is_reported_and_does_not_replace_the_map() {
    let directory = TempDir::new("huge-path");
    let dungeon = directory.path().join("dungeon.png");
    write_map(&dungeon, 140, 100, 120);
    let mut app = app_with_map(&dungeon);

    // Longer than any file name the platform accepts: the failure must be
    // an error, not a panic.
    let huge = directory.path().join(format!("{}.png", "x".repeat(4096)));
    let error = app.open_map(&huge).expect_err("the path cannot exist");

    assert!(!error.is_empty(), "the failure is reported");
    assert_eq!(app.document.name, "dungeon", "the old map is still open");
    assert_eq!(app.document.size(), (140.0, 100.0));
}

#[test]
fn the_selection_wraps_at_both_ends() {
    let directory = TempDir::new("wrap");
    let first = directory.path().join("a.png");
    let second = directory.path().join("b.png");
    let third = directory.path().join("c.png");
    write_map(&first, 70, 70, 100);
    write_map(&second, 70, 70, 110);
    write_map(&third, 70, 70, 120);

    let mut app = app_with_map(&first);
    app.open_library();
    assert_eq!(app.library_entries.len(), 3);
    app.library_selection = 0;

    app.library_move(-1);
    assert_eq!(
        app.library_selection, 2,
        "up from the first wraps to the last"
    );

    app.library_move(1);
    assert_eq!(
        app.library_selection, 0,
        "down from the last wraps to the first"
    );
}

#[test]
fn the_keys_open_navigate_and_close_the_library() {
    let directory = TempDir::new("keys");
    let first = directory.path().join("a.png");
    let second = directory.path().join("b.png");
    write_map(&first, 70, 70, 100);
    write_map(&second, 70, 70, 120);

    let mut app = App::new(args(Some(first.clone()), Vec::new(), false));
    app.library_selection = 0;

    // `m` opens the library and does not quit.
    assert!(!app.handle_key(pw_desktop::Key::M));
    assert!(app.library_open);
    assert_eq!(app.library_entries.len(), 2);

    // The arrows move the selection while the panel owns the keyboard.
    app.library_selection = 0;
    assert!(!app.handle_key(pw_desktop::Key::ArrowDown));
    assert_eq!(app.library_selection, 1);
    assert!(!app.handle_key(pw_desktop::Key::ArrowUp));
    assert_eq!(app.library_selection, 0);

    // Escape closes the panel; it must not also quit the application.
    assert!(!app.handle_key(pw_desktop::Key::Escape));
    assert!(!app.library_open);
    // Escape outside it is inert: it never ends the session.
    assert!(!app.handle_key(pw_desktop::Key::Escape));
    // Q is the one quit key.
    assert!(app.handle_key(pw_desktop::Key::Q));

    // Enter opens the selected map.
    app.handle_key(pw_desktop::Key::M);
    app.library_selection = index_of(&app, &second);
    assert!(!app.handle_key(pw_desktop::Key::Enter));
    assert_eq!(app.document.name, "b");
    assert!(!app.library_open);
}

#[test]
fn opening_a_map_reports_its_stages_in_order() {
    // The loading card names the stage it is in. The data behind that comes
    // straight from the loader, not from a timer guessing.
    let directory = TempDir::new("stages");
    let map = directory.path().join("dungeon.png");
    write_map(&map, 140, 100, 120);

    let mut stages = Vec::new();
    let _ = pw_desktop::load_map_for_open_with_progress(&map, 70, &mut |stage| {
        stages.push(stage);
    })
    .expect("the map loads");

    assert_eq!(stages.first(), Some(&pw_desktop::LoadStage::Decoding));
    assert!(
        stages.contains(&pw_desktop::LoadStage::BuildingFog),
        "the fog allocation is its own stage: {stages:?}"
    );
    assert!(
        stages.contains(&pw_desktop::LoadStage::ReadingSession),
        "the session read is a stage even when the file is absent: {stages:?}"
    );
    let positions: Vec<usize> = stages.iter().map(|stage| stage.index()).collect();
    assert!(
        positions.windows(2).all(|pair| pair[0] <= pair[1]),
        "stages never go backwards: {stages:?}"
    );
}
