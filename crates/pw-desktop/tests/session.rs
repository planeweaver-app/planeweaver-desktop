//! The fog survives a restart.
//!
//! A DM paints for an evening and expects the fog to still be there
//! tomorrow. That is a promise about the file on disk, so it is tested
//! against the file, not against a value in memory.

use std::path::{Path, PathBuf};

use pw_core::brush::BrushMode;
use pw_core::grid::Cell;
use pw_core::map::MapDocument;
use pw_core::Point;
use pw_desktop::{load_session, session_path, App, Args, MeasureUnit, Tool};

/// A directory that cleans itself up.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("planeweaver-test-{name}"));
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

/// Write a map image the application can open.
fn write_map(path: &Path) {
    write_map_sized(path, 140, 100);
}

/// Write a map image of a given size.
fn write_map_sized(path: &Path, width: u32, height: u32) {
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let wall = x % 70 < 2 || y % 70 < 2;
            let value = if wall { 40 } else { 120 };
            pixels.extend_from_slice(&[value, value + 4, value, 255]);
        }
    }
    image::RgbaImage::from_raw(width, height, pixels)
        .expect("a map image")
        .save(path)
        .expect("the map file");
}

/// An application over a map file, with the session beside it.
fn app_with_map(map: &Path) -> App {
    App::new(Args {
        image: Some(map.to_path_buf()),
        grid: 70,
        maps: Vec::new(),
        player_view: false,
        player_window: false,
        dump: None,
        list_extensions: None,
        token_image: None,
        list_displays: false,
        capture: None,
    })
}

/// An application over a map file with the player window open, so the
/// players' published copy is materialised beside the DM's working one.
fn app_with_player_map(map: &Path) -> App {
    App::new(Args {
        image: Some(map.to_path_buf()),
        grid: 70,
        maps: Vec::new(),
        player_view: false,
        player_window: true,
        dump: None,
        list_extensions: None,
        token_image: None,
        list_displays: false,
        capture: None,
    })
}

/// Whether the fog at a cell is revealed.
fn revealed(app: &App, x: u32, y: u32) -> bool {
    document_revealed(&app.document, x, y)
}

/// Whether the fog at a cell is revealed, in a document.
fn document_revealed(document: &MapDocument, x: u32, y: u32) -> bool {
    document
        .fog
        .state(Cell::new(x, y))
        .is_some_and(|state| state.is_visible())
}

#[test]
fn the_fog_is_saved_next_to_the_map_and_comes_back() {
    let directory = TempDir::new("session");
    let map = directory.path().join("dungeon.png");
    write_map(&map);

    // The session file sits beside the map, so moving the map takes its
    // fog with it.
    let session = session_path(&map);
    assert_eq!(
        session,
        directory.path().join("dungeon.png.planeweaver.json"),
        "the fog is saved beside the map it belongs to"
    );

    // First run: paint, and save.
    {
        let mut app = app_with_map(&map);
        // A map the DM has just opened is fully shrouded.
        assert!(
            !revealed(&app, 70, 50),
            "a freshly opened map is fully shrouded"
        );

        app.cursor = Some(Point::new(70.0, 50.0));
        app.begin_stroke(BrushMode::Reveal);
        app.paint_to(Point::new(70.0, 50.0));
        app.end_stroke();

        assert!(revealed(&app, 70, 50), "the brush revealed the cell");
        app.save_session();
    }

    assert!(
        session.exists(),
        "the fog was written to {}",
        session.display()
    );

    // Second run: the fog comes back.
    {
        let mut app = app_with_map(&map);
        load_session(&mut app.document, &session);
        assert!(
            revealed(&app, 70, 50),
            "the fog came back: the cell is still revealed"
        );
    }
}

#[test]
fn a_saved_fog_does_not_leak_the_map_it_was_painted_on() {
    let directory = TempDir::new("isolation");
    let map = directory.path().join("dungeon.png");
    write_map(&map);

    let mut app = app_with_map(&map);
    app.cursor = Some(Point::new(70.0, 50.0));
    app.begin_stroke(BrushMode::Reveal);
    app.paint_to(Point::new(70.0, 50.0));
    app.end_stroke();
    app.save_session();

    // The saved document is the fog and the map's own layers, not the
    // map's pixels: the pixels are the file on disk, and the file is
    // still there.
    let body = std::fs::read_to_string(session_path(&map)).expect("the session");
    assert!(
        !body.contains("rgba"),
        "the saved document does not carry the map's pixels"
    );
}

#[test]
fn the_tokens_come_back_too() {
    // A token is as much a part of the session as the fog is: a DM who
    // put a token on the map expects it to still be there tomorrow.
    let directory = TempDir::new("tokens");
    let map = directory.path().join("dungeon.png");
    write_map(&map);

    {
        let mut app = app_with_map(&map);
        app.cursor = Some(pw_core::Point::new(70.0, 50.0));
        app.set_tool(pw_desktop::Tool::Token);
        app.begin_tool();
        assert_eq!(app.document.tokens.len(), 1);
        app.save_session();
    }

    {
        let mut app = app_with_map(&map);
        load_session(&mut app.document, &session_path(&map));
        assert_eq!(
            app.document.tokens.len(),
            1,
            "the token came back with the fog"
        );
    }
}

#[test]
fn the_players_view_comes_back_too() {
    // The players' framing is document state, like the fog's resolution:
    // a view the DM set survives a restart, and a session from before the
    // view existed opens at fit and upright instead of failing.
    let directory = TempDir::new("players-view");
    let map = directory.path().join("dungeon.png");
    write_map(&map);
    let view = pw_core::player_view::PlayerView::new(Point::new(120.0, 40.0), 4.0, 90.0);

    {
        let mut app = app_with_map(&map);
        app.document.set_player_view(view);
        app.save_session();
    }

    {
        let mut app = app_with_map(&map);
        load_session(&mut app.document, &session_path(&map));
        assert_eq!(
            app.document.player_view(),
            view,
            "the players' framing came back with the map"
        );
    }

    // A session without the field keeps the old picture: fit, upright. The
    // app loads a session when it opens, so removing the file is how a map
    // whose view was never set starts; it writes no `player_view` at all,
    // which is exactly the file a session from before the model looks like.
    std::fs::remove_file(session_path(&map)).expect("the saved view");
    {
        let mut app = app_with_map(&map);
        app.save_session();
        let body = std::fs::read_to_string(session_path(&map)).expect("the session");
        assert!(
            !body.contains("\"player_view\""),
            "a view that was never set leaves no field behind"
        );
    }

    let mut app = app_with_map(&map);
    load_session(&mut app.document, &session_path(&map));
    let view = app.document.player_view();
    assert_eq!(view.center, Point::new(70.0, 50.0), "the map's middle");
    assert_eq!(view.scale, 1.0);
    assert_eq!(view.rotation, 0.0);
}

#[test]
fn a_players_view_at_a_non_quarter_turn_comes_back_unchanged() {
    let directory = TempDir::new("players-view-37");
    let map = directory.path().join("dungeon.png");
    write_map(&map);
    let view = pw_core::player_view::PlayerView::new(Point::new(120.0, 40.0), 4.0, 37.0);

    {
        let mut app = app_with_map(&map);
        app.document.set_player_view(view);
        app.save_session();
    }

    {
        let mut app = app_with_map(&map);
        load_session(&mut app.document, &session_path(&map));
        assert_eq!(
            app.document.player_view().rotation,
            37.0,
            "a saved angle that is not a multiple of 90 is read as stored"
        );
    }
}

#[test]
fn a_session_from_before_the_token_model_comes_back_the_same_size() {
    // The file in `fixtures/` was written by the release before tokens
    // carried a size in cells: `size` is a pixel number and the token has
    // none of the properties the model gained. It has to open, and the
    // token has to be the same size on screen as it was.
    let directory = TempDir::new("old-token-session");
    let map = directory.path().join("dungeon.png");
    write_map_sized(&map, 140, 140);
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/session-before-token-model.json"),
        session_path(&map),
    )
    .expect("the fixture session");

    let app = app_with_map(&map);
    assert_eq!(
        app.document.tokens.len(),
        1,
        "the old session's token came back"
    );
    let token = &app.document.tokens[0];
    assert_eq!(token.label, "Goblin");
    assert!(
        token.visible_to_players,
        "an old session's visibility flag is kept"
    );
    // The fixture stores 56 pixels on a 70-pixel grid. The new model
    // measures in cells, so this is the assertion that matters: the
    // token still measures 56 pixels on this map's grid.
    let diameter = token.diameter(&app.document.grid);
    assert!(
        (diameter - 56.0).abs() < 1e-4,
        "the token is the size it was saved at: {diameter}"
    );
    assert_eq!(token.rotation, 0.0, "an old token was drawn upright");
    assert!(!token.locked, "nothing locked it before the model had one");
}

#[test]
fn an_unpublished_fog_stroke_does_not_reach_the_players_after_a_restart() {
    // The players' fog is a separate published copy. A save in the middle
    // of a stroke - the set of cells the DM painted but has not published -
    // must come back as the DM's working fog, while the players still see
    // the fog from the last publish.
    let directory = TempDir::new("unpublished-fog");
    let map = directory.path().join("dungeon.png");
    write_map(&map);

    {
        let mut app = app_with_player_map(&map);
        app.cursor = Some(Point::new(70.0, 50.0));
        app.begin_stroke(BrushMode::Reveal);
        app.paint_to(Point::new(70.0, 50.0));
        assert!(revealed(&app, 70, 50), "the DM painted the cell");
        assert!(
            !document_revealed(&app.player_document, 70, 50),
            "the stroke is not published yet"
        );
        // Save mid-stroke: the working fog goes to disk, the published one
        // is still the empty snapshot from startup.
        app.save_session();
    }

    {
        let app = app_with_player_map(&map);
        assert!(
            revealed(&app, 70, 50),
            "the DM's working fog comes back as it was painted"
        );
        assert!(
            !document_revealed(&app.player_document, 70, 50),
            "the players still see the fog from before the unpublished stroke"
        );
    }
}

#[test]
fn the_measure_unit_survives_a_session_round_trip() {
    let directory = TempDir::new("measure-unit");
    let map = directory.path().join("dungeon.png");
    write_map(&map);

    {
        let mut app = app_with_player_map(&map);
        assert_eq!(app.measure_unit(), MeasureUnit::Feet, "feet is the default");
        assert!(app.set_measure_unit(MeasureUnit::Metres));
        app.save_session();
    }

    let app = app_with_player_map(&map);
    assert_eq!(
        app.measure_unit(),
        MeasureUnit::Metres,
        "the settings panel's choice came back with the map"
    );
}

#[test]
fn an_unpublished_token_move_stays_behind_after_a_restart() {
    // A token is part of what the players see, so it has a published copy
    // too. A dragged token that was not published must not jump on the
    // projector after a restart.
    let directory = TempDir::new("unpublished-token");
    let map = directory.path().join("dungeon.png");
    write_map(&map);
    let placed = Point::new(35.0, 35.0);
    let dragged = Point::new(105.0, 35.0);

    {
        let mut app = app_with_player_map(&map);
        app.cursor = Some(placed);
        app.set_tool(Tool::Token);
        app.begin_tool();
        assert_eq!(app.document.tokens.len(), 1, "the token was placed");
        app.publish_to_players();
        assert_eq!(
            app.player_document.tokens[0].position, placed,
            "the players were shown the token where it was placed"
        );

        // Drag the token to the next cell with the Select tool, while the
        // drag is still down. A **finished** drag publishes now; the state
        // that has not been published is the one in flight, and a save
        // while the pointer is down must not leak it to the players.
        app.cursor = Some(placed);
        app.set_tool(Tool::Select);
        app.begin_tool();
        app.update_select_drag(dragged);
        assert_eq!(
            app.document.tokens[0].position, dragged,
            "the DM's working token moved"
        );
        assert_eq!(
            app.player_document.tokens[0].position, placed,
            "the players' token did not move before a publish"
        );
        app.save_session();
    }

    {
        let app = app_with_player_map(&map);
        assert_eq!(app.document.tokens.len(), 1);
        assert_eq!(
            app.document.tokens[0].position, dragged,
            "the DM's token comes back where it was dragged"
        );
        assert_eq!(
            app.player_document.tokens.len(),
            1,
            "the players keep the token they were shown"
        );
        assert_eq!(
            app.player_document.tokens[0].position, placed,
            "the players' token comes back where it was last published"
        );
    }
}

#[test]
fn a_published_change_survives_a_restart() {
    let directory = TempDir::new("published-restart");
    let map = directory.path().join("dungeon.png");
    write_map(&map);

    {
        let mut app = app_with_player_map(&map);
        app.cursor = Some(Point::new(70.0, 50.0));
        app.begin_stroke(BrushMode::Reveal);
        app.paint_to(Point::new(70.0, 50.0));
        app.end_stroke();
        assert!(
            document_revealed(&app.player_document, 70, 50),
            "the finished stroke reached the players"
        );
        app.save_session();
    }

    {
        let app = app_with_player_map(&map);
        assert!(revealed(&app, 70, 50), "the working fog comes back");
        assert!(
            document_revealed(&app.player_document, 70, 50),
            "the players see the published change after a restart"
        );
    }
}

#[test]
fn a_session_without_a_published_snapshot_still_publishes_its_working_state() {
    // Sessions written before the published snapshot existed have only the
    // working document. The startup rule is the same as before: publish the
    // working fog and tokens once, so those files keep opening as they did.
    let directory = TempDir::new("legacy-session");
    let map = directory.path().join("dungeon.png");
    write_map(&map);

    {
        let mut app = app_with_player_map(&map);
        app.cursor = Some(Point::new(70.0, 50.0));
        app.begin_stroke(BrushMode::Reveal);
        app.paint_to(Point::new(70.0, 50.0));
        // A legacy file carries no published snapshot at all.
        app.document.published_fog = None;
        app.document.published_tokens = None;
        app.save_session();
    }

    let body = std::fs::read_to_string(session_path(&map)).expect("the session");
    assert!(
        !body.contains("published_"),
        "the fixture is a session from before the published snapshot"
    );

    {
        let app = app_with_player_map(&map);
        assert!(revealed(&app, 70, 50), "the working fog comes back");
        assert!(
            document_revealed(&app.player_document, 70, 50),
            "a session with no snapshot still publishes its working fog"
        );
        assert!(
            app.document.published_fog.is_some(),
            "the startup publish recorded the snapshot the next save writes"
        );
    }
}
