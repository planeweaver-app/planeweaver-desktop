//! Undo: one Ctrl+Z, the last thing the DM did, fog or tokens.
//!
//! These drive the same `App` methods the GPUI shell's pointer and keys
//! call, without a window. The fog's own undo tests live beside the fog;
//! these pin the unified behaviour: a token delete comes back whole, a drag
//! is one step, and fog and tokens undo in the order they happened.

use pw_core::brush::BrushMode;
use pw_core::grid::Cell;
use pw_core::token::{Token, TokenColor, TokenSize, TokenViewer};
use pw_core::Point;
use pw_desktop::{App, Key, Modifiers, Tool, UNDO_DEPTH};
use uuid::Uuid;

/// An application with the sample map, no window and the camera at 1:1.
fn app() -> App {
    let mut app = App::new(pw_desktop::Args {
        image: None,
        grid: 70,
        maps: Vec::new(),
        player_view: false,
        player_window: false,
        dump: None,
        list_extensions: None,
        token_image: None,
        list_displays: false,
        capture: None,
    });
    app.camera = pw_core::projection::Camera {
        center: Point::new(350.0, 350.0),
        zoom: 1.0,
    };
    app.cursor = Some(Point::new(350.0, 350.0));
    app
}

fn place(app: &mut App, point: Point) -> Uuid {
    app.set_tool(Tool::Token);
    app.cursor = Some(point);
    app.begin_tool();
    app.document.tokens.last().expect("a token").id
}

fn token(app: &App, id: Uuid) -> &Token {
    app.document
        .tokens
        .iter()
        .find(|token| token.id == id)
        .expect("the token")
}

fn revealed(app: &App, x: u32, y: u32) -> bool {
    app.document
        .fog
        .state(Cell::new(x, y))
        .is_some_and(|state| state.is_visible())
}

fn drag(app: &mut App, from: Point, to: Point, reports: usize) {
    app.set_tool(Tool::Select);
    app.cursor = Some(from);
    app.begin_tool();
    for step in 1..=reports {
        let t = step as f32 / reports as f32;
        app.update_select_drag(Point::new(
            from.x + (to.x - from.x) * t,
            from.y + (to.y - from.y) * t,
        ));
    }
    app.end_select_drag();
}

fn press_ctrl_z(app: &mut App) {
    app.modifiers = Modifiers {
        control: true,
        ..Modifiers::default()
    };
    app.handle_key(Key::Z);
    app.modifiers = Modifiers::default();
}

/// Every field of a token except its revision, which an undo deliberately
/// moves forward so the restored value is a newer edit than the one it
/// undoes.
fn assert_every_field(a: &Token, b: &Token) {
    assert_eq!(a.id, b.id, "id");
    assert_eq!(a.kind, b.kind, "kind");
    assert_eq!(a.position, b.position, "position");
    assert_eq!(a.size, b.size, "size");
    assert_eq!(a.rotation, b.rotation, "rotation");
    assert_eq!(a.color, b.color, "colour");
    assert_eq!(a.image, b.image, "image");
    assert_eq!(a.label, b.label, "label");
    assert_eq!(a.label_color, b.label_color, "label colour");
    assert_eq!(a.locked, b.locked, "locked");
    assert_eq!(
        a.visible_to_players, b.visible_to_players,
        "visible to players"
    );
    assert_eq!(
        a.movable_by_players, b.movable_by_players,
        "movable by players"
    );
    assert_eq!(a.note, b.note, "note link");
    assert_eq!(a.character, b.character, "character link");
}

#[test]
fn ctrl_z_restores_a_deleted_token_at_its_index_with_every_field() {
    let mut app = app();
    let id = place(&mut app, Point::new(350.0, 350.0));

    // Every property the panel owns, plus the note link the document holds
    // but has no editor for yet.
    assert!(app.set_token_label(id, "Goblin".to_string()));
    assert!(app.set_token_size(id, TokenSize::TWO));
    assert!(app.set_token_rotation(id, 37.0));
    assert!(app.set_token_color(id, TokenColor::new(10, 20, 30)));
    assert!(app.set_token_label_color(id, TokenColor::new(200, 100, 50)));
    assert!(app.set_token_locked(id, true));
    assert!(app.set_token_visible_to_players(id, true));
    assert!(app.set_token_movable_by_players(id, true));
    let note = Uuid::new_v4();
    {
        let index = app
            .document
            .tokens
            .iter()
            .position(|token| token.id == id)
            .unwrap();
        app.document.tokens[index].note = Some(note);
    }
    let expected = token(&app, id).clone();
    let index = app
        .document
        .tokens
        .iter()
        .position(|token| token.id == id)
        .unwrap();
    // A second token after it, so the restored index is not trivially the
    // end of the list.
    place(&mut app, Point::new(600.0, 600.0));

    app.select_token(id);
    assert!(app.delete_selected_tokens(), "the token was deleted");
    assert!(app.document.tokens.iter().all(|token| token.id != id));

    press_ctrl_z(&mut app);

    let restored = token(&app, id);
    assert_every_field(restored, &expected);
    assert_eq!(
        app.document.tokens.iter().position(|token| token.id == id),
        Some(index),
        "the token is back at its old index, so the draw order is restored"
    );
    assert_eq!(restored.note, Some(note), "the note link came back");
    assert!(
        app.token_selection.contains(id),
        "the token the DM got back is selected, so it is visible as the undo's result"
    );
}

#[test]
fn a_200_pixel_drag_is_one_undo_step() {
    let mut app = app();
    let id = place(&mut app, Point::new(350.0, 350.0));
    let start = token(&app, id).position;
    let depth = app.undo_depth();

    // Sixteen pointer reports, as a real drag sends; the step is the drag,
    // not a report.
    drag(&mut app, start, Point::new(start.x + 200.0, start.y), 16);

    assert_ne!(token(&app, id).position, start, "the drag moved the token");
    assert_eq!(
        app.undo_depth(),
        depth + 1,
        "the whole drag is exactly one step"
    );

    press_ctrl_z(&mut app);

    assert_eq!(
        token(&app, id).position,
        start,
        "one Ctrl+Z put the token back where the drag started"
    );
    assert_eq!(app.undo_depth(), depth, "and it consumed the one step");
}

#[test]
fn a_fog_stroke_and_a_token_move_undo_in_the_order_they_happened() {
    let mut app = app();
    let id = place(&mut app, Point::new(350.0, 350.0));
    let start = token(&app, id).position;

    // A stroke over a shrouded part of the sample map, painted in two
    // pointer segments, the way a drag across frames is.
    assert!(!revealed(&app, 100, 600), "the start is shrouded");
    app.set_tool(Tool::Reveal);
    app.cursor = Some(Point::new(100.0, 600.0));
    app.begin_stroke(BrushMode::Reveal);
    app.paint_to(Point::new(220.0, 600.0));
    app.paint_to(Point::new(340.0, 600.0));
    app.end_stroke();
    assert!(revealed(&app, 100, 600), "the stroke revealed the fog");
    let after_stroke = app.undo_depth();

    drag(&mut app, start, Point::new(start.x + 140.0, start.y), 8);
    assert_ne!(token(&app, id).position, start);
    assert_eq!(
        app.undo_depth(),
        after_stroke + 1,
        "a stroke is one step and the drag is the next one"
    );

    // The later edit first: the drag.
    press_ctrl_z(&mut app);
    assert_eq!(
        token(&app, id).position,
        start,
        "the token came back before the fog did"
    );
    assert!(
        revealed(&app, 100, 600),
        "the earlier stroke is still painted"
    );

    // Then the earlier one: the whole stroke, one step.
    press_ctrl_z(&mut app);
    assert!(
        !revealed(&app, 100, 600),
        "the second Ctrl+Z took the stroke back"
    );
    assert_eq!(token(&app, id).position, start);
    assert_eq!(
        app.undo_depth(),
        1,
        "only the token placement is older than the stroke"
    );

    // And the placement itself is the last thing left.
    press_ctrl_z(&mut app);
    assert!(
        app.document.tokens.is_empty(),
        "the third Ctrl+Z takes the placement back"
    );
    assert_eq!(app.undo_depth(), 0, "nothing is left to undo");
}

#[test]
fn an_undo_after_a_save_is_saved_and_reloads_the_same_document() {
    let directory =
        std::env::temp_dir().join(format!("planeweaver-undo-save-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).expect("a temporary directory");
    let path = directory.join("map.planeweaver.json");

    let mut app = app();
    app.session = Some(path.clone());
    let id = place(&mut app, Point::new(350.0, 350.0));
    assert!(app.set_token_label(id, "Goblin".to_string()));
    app.seal_token_edit();
    app.save_session();
    let saved_before = pw_store::parse_map(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let expected = saved_before
        .tokens
        .iter()
        .find(|token| token.id == id)
        .expect("the saved token")
        .clone();

    // Delete and take it back; the undo must leave the disk the same way
    // the original edit did.
    app.select_token(id);
    assert!(app.delete_selected_tokens());
    press_ctrl_z(&mut app);
    assert!(
        app.save_due.is_some(),
        "the undo is an edit and asked for the same deferred save"
    );
    app.save_session();

    let reloaded = pw_store::parse_map(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let saved = reloaded
        .tokens
        .iter()
        .find(|token| token.id == id)
        .expect("the token is in the reloaded document");
    assert_every_field(saved, &expected);
    assert_every_field(saved, token(&app, id));
    assert_eq!(
        app.document.tokens.len(),
        reloaded.tokens.len(),
        "the reloaded list is the live one"
    );

    // History is per open document and is not written to the session.
    let mut reopened = App::new(pw_desktop::Args {
        image: None,
        grid: 70,
        maps: Vec::new(),
        player_view: false,
        player_window: false,
        dump: None,
        list_extensions: None,
        token_image: None,
        list_displays: false,
        capture: None,
    });
    pw_desktop::load_session(&mut reopened.document, &path);
    assert_eq!(reopened.undo_depth(), 0, "a reload starts a new history");
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn a_hidden_token_is_still_hidden_when_the_undo_restores_it() {
    let mut app = app();
    let id = place(&mut app, Point::new(350.0, 350.0));
    // A placed token is the DM's until it is shown; keep it hidden on
    // purpose and give it a label so the restored value can be checked.
    assert!(!token(&app, id).visible_to_players);
    assert!(app.set_token_label(id, "Lurker".to_string()));
    assert!(app.set_token_rotation(id, 90.0));

    app.select_token(id);
    assert!(app.delete_selected_tokens());
    press_ctrl_z(&mut app);

    let restored = token(&app, id);
    assert!(
        !restored.visible_to_players,
        "it was hidden and stays hidden"
    );
    assert!(
        !restored.is_visible_to(TokenViewer::Player),
        "the players' view does not get a token the DM kept hidden"
    );
    assert_eq!(restored.label, "Lurker");
}

#[test]
fn a_paste_is_one_step_however_many_tokens_it_pastes() {
    let mut app = app();
    let first = place(&mut app, Point::new(200.0, 200.0));
    let _second = place(&mut app, Point::new(500.0, 500.0));
    app.token_selection.select_many([first]);
    assert!(app.copy_selected_tokens());
    let before_paste = app.document.tokens.len();
    let depth = app.undo_depth();

    assert!(app.paste_tokens());
    assert_eq!(app.document.tokens.len(), before_paste + 1);
    assert_eq!(app.undo_depth(), depth + 1, "one paste, one step");

    press_ctrl_z(&mut app);
    assert_eq!(
        app.document.tokens.len(),
        before_paste,
        "one undo took the pasted copy back"
    );
    assert_eq!(app.undo_depth(), depth);
}

#[test]
fn a_typed_label_is_one_step_and_undo_takes_the_word_back() {
    let mut app = app();
    let id = place(&mut app, Point::new(350.0, 350.0));
    let depth = app.undo_depth();

    // A field reports every keystroke, the way the panel's input does.
    for text in ["G", "Go", "Gob", "Gobl", "Gobli", "Goblin"] {
        assert!(app.set_token_label(id, text.to_string()));
    }
    assert_eq!(token(&app, id).label, "Goblin");
    assert_eq!(
        app.undo_depth(),
        depth,
        "the stream is still one pending step, not six"
    );

    press_ctrl_z(&mut app);

    assert_eq!(
        token(&app, id).label,
        "",
        "one Ctrl+Z took the whole word back"
    );
    assert_eq!(app.undo_depth(), depth, "and left the placement step alone");
}

#[test]
fn selection_camera_and_tool_changes_are_not_undo_steps() {
    let mut app = app();
    let id = place(&mut app, Point::new(350.0, 350.0));
    let placed = token(&app, id).position;
    let depth = app.undo_depth();
    let camera = app.camera.center;

    app.select_token(id);
    app.pan_by_screen(120.0, -40.0);
    app.set_tool(Tool::Shroud);
    app.zoom(1.25);

    assert_eq!(
        app.undo_depth(),
        depth,
        "a selection, a pan and a tool are not edits"
    );
    assert_ne!(app.camera.center, camera);
    assert_eq!(token(&app, id).position, placed);
}

#[test]
fn ctrl_shift_z_does_nothing_because_there_is_no_redo() {
    let mut app = app();
    let id = place(&mut app, Point::new(350.0, 350.0));
    app.select_token(id);
    assert!(app.delete_selected_tokens());
    press_ctrl_z(&mut app);
    let depth = app.undo_depth();
    let tokens = app.document.tokens.len();

    app.modifiers = Modifiers {
        control: true,
        shift: true,
        ..Modifiers::default()
    };
    app.handle_key(Key::Z);
    app.modifiers = Modifiers::default();

    assert_eq!(
        app.document.tokens.len(),
        tokens,
        "Ctrl+Shift+Z neither redoes nor undoes"
    );
    assert_eq!(app.undo_depth(), depth);
}

#[test]
fn the_history_is_bounded_and_a_new_edit_after_an_undo_is_a_new_step() {
    let mut app = app();
    for step in 0..(UNDO_DEPTH + 20) {
        let x = 100.0 + (step % 8) as f32 * 70.0;
        let y = 100.0 + (step / 8) as f32 * 70.0;
        place(&mut app, Point::new(x, y));
    }
    assert_eq!(
        app.undo_depth(),
        UNDO_DEPTH,
        "the stack keeps the newest {UNDO_DEPTH} steps"
    );

    press_ctrl_z(&mut app);
    let after_undo = app.document.tokens.len();
    assert_eq!(app.undo_depth(), UNDO_DEPTH - 1);

    // A new edit after an undo is a new step; there is no future to clear
    // because there is no redo.
    place(&mut app, Point::new(600.0, 600.0));
    assert_eq!(app.undo_depth(), UNDO_DEPTH);
    assert_eq!(app.document.tokens.len(), after_undo + 1);
}

#[test]
fn an_undo_in_the_middle_of_a_drag_waits_for_the_release() {
    // Ctrl+Z while the button is down is not a step yet. It must not take an
    // older step and leave the drag uncounted; the release commits the drag
    // and the next Ctrl+Z takes it.
    let mut app = app();
    let id = place(&mut app, Point::new(350.0, 350.0));
    let start = token(&app, id).position;
    let depth = app.undo_depth();

    app.set_tool(Tool::Select);
    app.cursor = Some(start);
    app.begin_tool();
    app.update_select_drag(Point::new(start.x + 100.0, start.y));
    let moved_to = token(&app, id).position;
    press_ctrl_z(&mut app);
    assert_eq!(
        token(&app, id).position,
        moved_to,
        "the mid-drag undo did nothing"
    );
    assert_eq!(app.undo_depth(), depth, "and consumed no step");
    app.update_select_drag(Point::new(start.x + 200.0, start.y));
    app.end_select_drag();

    assert_eq!(
        app.undo_depth(),
        depth + 1,
        "the release committed the drag"
    );
    press_ctrl_z(&mut app);
    assert_eq!(token(&app, id).position, start);
}

#[test]
fn two_quick_checkbox_clicks_are_two_steps() {
    // A checkbox is a decision per click, not a stream. Two clicks a moment
    // apart must not merge into one undo step the way six keystrokes do.
    let mut app = app();
    let id = place(&mut app, Point::new(350.0, 350.0));

    assert!(app.set_token_locked(id, true));
    assert!(app.set_token_locked(id, false));

    press_ctrl_z(&mut app);
    assert!(
        token(&app, id).locked,
        "the first undo took the unlock back"
    );
    press_ctrl_z(&mut app);
    assert!(!token(&app, id).locked, "the second took the lock back");
    press_ctrl_z(&mut app);
    assert!(
        app.document.tokens.is_empty(),
        "and the placement was still its own step"
    );
}
