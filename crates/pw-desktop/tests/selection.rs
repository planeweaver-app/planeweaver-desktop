//! The Select tool: click, Ctrl+click, drag, delete, copy, paste and the menu.
//!
//! These drive the same `App` methods the GPUI shell's pointer and keyboard
//! handlers call, without a window.

use pw_core::grid::Cell;
use pw_core::token::TokenSnap;
use pw_core::Point;
use pw_desktop::{App, Key, Tool};
use uuid::Uuid;

/// An application with the sample map and the pointer somewhere.
fn app() -> App {
    let mut app = App::new(pw_desktop::Args {
        image: None,
        grid: 70,
        maps: Vec::new(),
        player_view: false,
        dump: None,
        list_extensions: None,
        token_image: None,
        list_displays: false,
        capture: None,
        player_window: false,
    });
    app.camera = pw_core::projection::Camera {
        center: Point::new(350.0, 350.0),
        zoom: 1.0,
    };
    app.cursor = Some(Point::new(350.0, 350.0));
    app
}

/// Put a token down through the Token tool, as a click does.
fn place(app: &mut App, point: Point) -> Uuid {
    app.set_tool(Tool::Token);
    app.cursor = Some(point);
    app.begin_tool();
    app.document.tokens.last().expect("a token").id
}

/// A click with the Select tool: the press and release with no movement.
fn click(app: &mut App, point: Point, control: bool) {
    app.set_tool(Tool::Select);
    app.modifiers.control = control;
    app.cursor = Some(point);
    app.begin_tool();
    assert!(!app.end_select_drag(), "a click must not pan the map");
    app.modifiers.control = false;
}

/// A Select-tool drag from one point to another.
fn drag(app: &mut App, from: Point, to: Point) {
    app.set_tool(Tool::Select);
    app.cursor = Some(from);
    app.begin_tool();
    app.update_select_drag(to);
    app.end_select_drag();
}

fn revealed(app: &App, x: u32, y: u32) -> bool {
    app.document
        .fog
        .state(Cell::new(x, y))
        .is_some_and(|state| state.is_visible())
}

#[test]
fn empty_drag_pans_the_map() {
    // The test is in **screen** terms, because the bug this pins was a
    // camera that moved with the pointer while the map moved against it:
    // a test that only said "the camera changed" passed throughout.
    let mut app = app();
    let view = pw_desktop::view_projection(&app.camera, app.view_width, app.view_height, 1.0);
    let content = Point::new(350.0, 350.0);
    let before = view.map_to_screen(content);

    // A press on empty map, then the pointer 100 screen pixels right and
    // 60 down. The map point grabbed at the press must end under the
    // pointer, so the map's content moves with it by the same 100 and 60.
    let press = Point::new(500.0, 300.0);
    app.set_tool(Tool::Select);
    app.cursor = Some(view.screen_to_map(press));
    app.begin_tool();
    app.update_select_drag(view.screen_to_map(Point::new(600.0, 360.0)));
    app.end_select_drag();

    let after_view = pw_desktop::view_projection(&app.camera, app.view_width, app.view_height, 1.0);
    let after = after_view.map_to_screen(content);
    assert!(
        (after.x - before.x - 100.0).abs() < 0.01,
        "the map's content moved 100 px right with the pointer: before {before:?}, after {after:?}"
    );
    assert!(
        (after.y - before.y - 60.0).abs() < 0.01,
        "the map's content moved 60 px down with the pointer: before {before:?}, after {after:?}"
    );
    assert!(
        app.token_selection.is_empty(),
        "a pan is not a click, so it did not clear a selection"
    );
}

#[test]
fn token_drag_moves_the_token_not_the_map() {
    let mut app = app();
    let id = place(&mut app, Point::new(350.0, 350.0));
    let camera_before = app.camera.center;

    drag(&mut app, Point::new(385.0, 385.0), Point::new(700.0, 350.0));

    let token = app
        .document
        .tokens
        .iter()
        .find(|token| token.id == id)
        .expect("the token");
    assert_eq!(
        (token.position.x, token.position.y),
        (735.0, 385.0),
        "the token moved to the cell under the pointer, snapped to its centre"
    );
    assert_eq!(
        app.camera.center, camera_before,
        "a drag that starts on a token never pans the map"
    );
    assert_eq!(
        app.token_selection.primary(),
        Some(id),
        "the dragged token is selected"
    );
}

#[test]
fn a_vertex_mode_drag_lands_on_a_grid_crossing() {
    let mut app = app();
    let id = place(&mut app, Point::new(350.0, 350.0));
    assert!(app.set_token_snap(TokenSnap::GridVertex));

    // The press is inside the token's rotated footprint; the release is on
    // the crossing at 700,350, which is also the cell's corner.
    drag(&mut app, Point::new(385.0, 385.0), Point::new(700.0, 350.0));

    let token = app
        .document
        .tokens
        .iter()
        .find(|token| token.id == id)
        .expect("the token");
    assert_eq!((token.position.x, token.position.y), (700.0, 350.0));
}

#[test]
fn click_selects_one_token_and_clears_the_rest() {
    let mut app = app();
    let first = place(&mut app, Point::new(100.0, 100.0));
    let second = place(&mut app, Point::new(400.0, 400.0));

    click(&mut app, Point::new(105.0, 105.0), false);
    assert_eq!(app.token_selection.primary(), Some(first));
    assert_eq!(app.token_selection.len(), 1);

    click(&mut app, Point::new(385.0, 385.0), false);
    assert_eq!(
        app.token_selection.primary(),
        Some(second),
        "a plain click replaces the selection"
    );
    assert_eq!(
        app.token_selection.len(),
        1,
        "the first did not stay selected"
    );

    click(&mut app, Point::new(650.0, 650.0), false);
    assert!(
        app.token_selection.is_empty(),
        "a click on empty map clears the selection"
    );
}

#[test]
fn ctrl_click_toggles_a_token_in_the_selection() {
    let mut app = app();
    let first = place(&mut app, Point::new(100.0, 100.0));
    let _second = place(&mut app, Point::new(400.0, 400.0));

    click(&mut app, Point::new(105.0, 105.0), false);
    click(&mut app, Point::new(385.0, 385.0), true);
    assert_eq!(app.token_selection.len(), 2, "Ctrl+click added the second");
    assert_eq!(
        app.token_selection.primary(),
        Some(first),
        "the first selected stays the primary"
    );

    click(&mut app, Point::new(385.0, 385.0), true);
    assert_eq!(
        app.token_selection.len(),
        1,
        "Ctrl+click on a selected token removed it"
    );
    assert_eq!(app.token_selection.primary(), Some(first));

    click(&mut app, Point::new(105.0, 105.0), true);
    assert!(
        app.token_selection.is_empty(),
        "the last token can be toggled out"
    );
}

#[test]
fn deleting_removes_the_whole_selection_in_one_document_change() {
    let mut app = app();
    let first = place(&mut app, Point::new(100.0, 100.0));
    let second = place(&mut app, Point::new(400.0, 400.0));
    click(&mut app, Point::new(105.0, 105.0), false);
    click(&mut app, Point::new(385.0, 385.0), true);
    let revision = app.document.revision.counter;

    app.handle_key(Key::Delete);

    assert!(
        app.document.tokens.is_empty(),
        "both selected tokens are gone"
    );
    assert!(
        app.document
            .tokens
            .iter()
            .all(|token| token.id != first && token.id != second),
        "neither selected token survived"
    );
    assert_eq!(
        app.document.revision.counter,
        revision + 1,
        "the whole deletion is one document change"
    );
    assert!(
        app.token_selection.is_empty(),
        "the selection is gone with it"
    );
}

#[test]
fn paste_makes_new_ids_offset_and_repeated_pastes_do_not_pile_up() {
    let mut app = app();
    let id = place(&mut app, Point::new(350.0, 350.0));
    click(&mut app, Point::new(385.0, 385.0), false);

    app.modifiers.control = true;
    app.handle_key(Key::C);
    app.handle_key(Key::V);
    app.handle_key(Key::V);
    app.modifiers.control = false;

    assert_eq!(app.document.tokens.len(), 3, "two pastes made two copies");
    let ids: Vec<Uuid> = app.document.tokens.iter().map(|token| token.id).collect();
    assert_eq!(ids[0], id, "the original is still there");
    assert_ne!(ids[0], ids[1], "the first copy has a new id");
    assert_ne!(ids[0], ids[2], "the second copy has a new id");
    assert_ne!(ids[1], ids[2], "the two copies have different ids");

    let first_paste = app
        .document
        .tokens
        .iter()
        .find(|token| token.id == ids[1])
        .expect("the first copy");
    let second_paste = app
        .document
        .tokens
        .iter()
        .find(|token| token.id == ids[2])
        .expect("the second copy");
    assert_eq!(
        (first_paste.position.x, first_paste.position.y),
        (455.0, 455.0),
        "the first paste is one cell down and right, snapped"
    );
    assert_eq!(
        (second_paste.position.x, second_paste.position.y),
        (525.0, 525.0),
        "the second paste is a further cell away, not on top of the first"
    );
}

#[test]
fn duplicate_places_one_copy_per_selected_token() {
    let mut app = app();
    let first = place(&mut app, Point::new(100.0, 100.0));
    let second = place(&mut app, Point::new(400.0, 400.0));
    click(&mut app, Point::new(105.0, 105.0), false);
    click(&mut app, Point::new(385.0, 385.0), true);

    assert!(app.duplicate_selected_tokens());
    assert_eq!(
        app.document.tokens.len(),
        4,
        "each selected token got one copy"
    );
    let copies: Vec<_> = app
        .document
        .tokens
        .iter()
        .filter(|token| token.id != first && token.id != second)
        .collect();
    assert_eq!(copies.len(), 2);
    for copy in &copies {
        assert!(
            app.token_selection.contains(copy.id),
            "the copies become the selection"
        );
    }
    assert_eq!(
        (copies[0].position.x, copies[0].position.y),
        (175.0, 175.0),
        "the first original's copy is one cell away"
    );
    assert_eq!(
        (copies[1].position.x, copies[1].position.y),
        (455.0, 455.0),
        "the second original's copy keeps the same offset"
    );
}

#[test]
fn the_selection_menu_enables_only_what_applies() {
    let mut app = app();
    let menu = app.selection_menu();
    assert!(
        !menu.copy && !menu.paste && !menu.duplicate && !menu.delete,
        "nothing is enabled with no selection and an empty clipboard"
    );

    let first = place(&mut app, Point::new(100.0, 100.0));
    let second = place(&mut app, Point::new(400.0, 400.0));
    click(&mut app, Point::new(105.0, 105.0), false);
    let menu = app.selection_menu();
    assert!(menu.copy && menu.duplicate && menu.delete);
    assert!(!menu.paste, "nothing has been copied yet");

    assert!(app.copy_selected_tokens());
    let menu = app.selection_menu();
    assert!(menu.paste, "the clipboard now has something to paste");

    // A right-click on a token makes it the target; a right-click on empty
    // map leaves the selection alone.
    let menu = app.prepare_selection_menu(Point::new(385.0, 385.0));
    assert!(menu.delete);
    assert_eq!(
        app.token_selection.primary(),
        Some(second),
        "right-clicking a token selects it when it was not in the selection"
    );
    app.prepare_selection_menu(Point::new(650.0, 650.0));
    assert_eq!(
        app.token_selection.primary(),
        Some(second),
        "right-clicking empty map keeps the selection"
    );

    assert!(app.delete_selected_tokens());
    let menu = app.selection_menu();
    assert!(
        !menu.copy && !menu.duplicate && !menu.delete,
        "delete disabled itself with the selection"
    );
    assert!(menu.paste, "the clipboard survives the delete");
    assert!(app.document.tokens.iter().any(|token| token.id == first));
}

#[test]
fn selecting_never_paints_the_fog() {
    // The Select tool is a mode: a press, a drag and a release on a shrouded
    // cell must leave the fog alone, and no stroke may be in progress.
    let mut app = app();
    assert!(!revealed(&app, 350, 500), "the cell starts shrouded");

    app.set_tool(Tool::Select);
    app.cursor = Some(Point::new(350.0, 500.0));
    app.begin_tool();
    assert!(app.painting.is_none(), "the Select tool began no stroke");
    app.update_select_drag(Point::new(420.0, 500.0));
    app.end_select_drag();

    assert!(
        !revealed(&app, 350, 500),
        "selecting and panning painted no fog"
    );
}
