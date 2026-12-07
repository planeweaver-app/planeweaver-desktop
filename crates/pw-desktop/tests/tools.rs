//! The DM's tools, and the tokens they put on the map.
//!
//! The legacy application has a tool palette and the number keys pick
//! from it. These tests drive the same thing: a tool is a mode, and the
//! mouse button that acts is still the mouse button that acts.

use pw_core::brush::{BrushMode, BrushShape};
use pw_core::grid::Cell;
use pw_core::Point;
use pw_desktop::{App, Key, Tool};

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

/// Whether the fog at a cell is revealed.
fn revealed(app: &App, x: u32, y: u32) -> bool {
    app.document
        .fog
        .state(Cell::new(x, y))
        .is_some_and(|state| state.is_visible())
}

#[test]
fn the_number_keys_pick_the_tools() {
    // Select is first, and the rest follow in the rail's order. The list and
    // the numbers are one vocabulary: the number is the tool's position.
    for (number, tool) in [
        (1, Tool::Select),
        (2, Tool::Reveal),
        (3, Tool::Shroud),
        (4, Tool::Token),
        (5, Tool::Viewport),
        (6, Tool::Measure),
        (7, Tool::Ping),
    ] {
        assert_eq!(Tool::from_number(number), Some(tool));
        assert_eq!(tool.number(), number, "the tool knows its own key");
    }
    assert_eq!(Tool::ALL[0], Tool::Select, "Select is the first tool");
    assert_eq!(Tool::from_number(0), None);
    assert_eq!(Tool::from_number(8), None, "there is no eighth tool");

    // The rail order and the physical keys cannot drift apart either.
    let digits = [
        Key::Digit1,
        Key::Digit2,
        Key::Digit3,
        Key::Digit4,
        Key::Digit5,
        Key::Digit6,
        Key::Digit7,
    ];
    for (index, tool) in Tool::ALL.iter().enumerate() {
        assert_eq!(tool.number() as usize, index + 1);
        assert_eq!(tool.key(), digits[index]);
        assert_eq!(Tool::from_number(tool.number()), Some(*tool));
    }
}

#[test]
fn the_tools_act_differently() {
    let mut app = app();

    // The brush reveals.
    app.set_tool(Tool::Reveal);
    app.begin_tool();
    app.paint_to(Point::new(350.0, 500.0));
    app.end_stroke();
    assert!(revealed(&app, 350, 500), "the reveal tool revealed");

    // The token tool puts a token down instead.
    app.set_tool(Tool::Token);
    let before = app.document.tokens.len();
    app.begin_tool();
    assert_eq!(
        app.document.tokens.len(),
        before + 1,
        "the token tool put a token down"
    );
}

#[test]
fn a_token_lands_on_the_grid() {
    let mut app = app();
    app.set_tool(Tool::Token);

    // A point deliberately off the grid's centre.
    app.cursor = Some(Point::new(313.0, 247.0));
    app.begin_tool();

    let token = app.document.tokens.last().expect("a token");
    // The cell at (313, 247) with a 70-pixel square is (4, 3), whose
    // centre is (315, 245).
    assert_eq!(
        (token.position.x, token.position.y),
        (315.0, 245.0),
        "the token snapped to the cell's centre"
    );
}

#[test]
fn a_token_off_the_map_is_left_where_it_was_put() {
    let mut app = app();
    app.set_tool(Tool::Token);

    // Outside the map: there is no cell to snap to.
    app.cursor = Some(Point::new(-50.0, -50.0));
    app.begin_tool();

    let token = app.document.tokens.last().expect("a token");
    assert_eq!(
        (token.position.x, token.position.y),
        (-50.0, -50.0),
        "a token outside the grid keeps its position"
    );
}

#[test]
fn a_token_can_be_moved() {
    let mut app = app();
    app.set_tool(Tool::Token);
    app.cursor = Some(Point::new(350.0, 350.0));
    app.begin_tool();

    let id = app.document.tokens.last().expect("a token").id;

    // The Select tool grabs the token inside its footprint: the model's
    // hit test is the token's own rotated box, not a cell-sized guess.
    app.set_tool(Tool::Select);
    app.cursor = Some(Point::new(365.0, 365.0));
    app.begin_tool();
    assert!(
        app.dragging_selection(),
        "a press on the token started a Select gesture"
    );

    // Now the pointer drags it to the cell it is moving to.
    app.update_select_drag(Point::new(700.0, 350.0));
    app.end_select_drag();

    let token = app
        .document
        .tokens
        .iter()
        .find(|token| token.id == id)
        .expect("the token");
    // The token snaps to the cell it was dropped in, the same as when
    // it was placed: the pointer at (700, 350) is in the cell whose
    // centre is (735, 385).
    assert_eq!(
        (token.position.x, token.position.y),
        (735.0, 385.0),
        "the token moved to the cell under the pointer"
    );
}

#[test]
fn a_rotated_token_is_hit_where_it_is_drawn() {
    let mut app = app();
    app.set_tool(Tool::Token);
    app.cursor = Some(Point::new(350.0, 350.0));
    app.begin_tool();
    let id = app.document.tokens.last().expect("a token").id;

    // The token snapped to the cell whose centre is (385, 385). It is
    // 56 pixels across (80% of the sample's 70-pixel cell, the new-token
    // default), so a point 25 pixels diagonally from the centre is inside
    // its upright box and outside it once the token is turned 45 degrees.
    assert!(app.set_token_rotation(id, 45.0));
    app.set_tool(Tool::Select);
    app.cursor = Some(Point::new(410.0, 410.0));
    app.begin_tool();
    app.end_select_drag();

    assert_eq!(
        app.document.tokens[0].position,
        Point::new(385.0, 385.0),
        "the press did not move it"
    );
    assert_eq!(
        app.token_selection.primary(),
        None,
        "a press outside the turned footprint selects nothing"
    );

    // Along the turned token's own diagonal the same press finds it.
    app.cursor = Some(Point::new(385.0, 410.0));
    app.begin_tool();
    app.end_select_drag();
    assert_eq!(
        app.token_selection.primary(),
        Some(id),
        "the turned token is hit on its diagonal"
    );
    app.begin_tool();
    app.update_select_drag(Point::new(700.0, 350.0));
    app.end_select_drag();
    assert_eq!(
        app.document.tokens[0].position,
        Point::new(735.0, 385.0),
        "and can be dragged from there"
    );
}

#[test]
fn a_hidden_token_is_still_the_dms_to_select() {
    // The projector must not have the token, but the DM must be able to
    // take hold of it: hiding is not the same as taking it away.
    let mut app = app();
    app.set_tool(Tool::Token);
    app.cursor = Some(Point::new(350.0, 350.0));
    app.begin_tool();
    let id = app.document.tokens.last().expect("a token").id;
    assert!(
        !app.document.tokens.last().unwrap().visible_to_players,
        "a new token starts hidden"
    );

    app.set_tool(Tool::Select);
    app.cursor = Some(Point::new(385.0, 385.0));
    app.begin_tool();
    app.end_select_drag();

    assert_eq!(
        app.token_selection.primary(),
        Some(id),
        "a hidden token is still selectable by the DM"
    );

    // And it is still the DM's to move.
    app.begin_tool();
    app.update_select_drag(Point::new(700.0, 350.0));
    app.end_select_drag();
    assert_eq!(
        app.document.tokens[0].position,
        Point::new(735.0, 385.0),
        "the hidden token moved with the Select drag"
    );
}

#[test]
fn a_locked_token_is_selected_but_never_moved() {
    let mut app = app();
    app.set_tool(Tool::Token);
    app.cursor = Some(Point::new(350.0, 350.0));
    app.begin_tool();
    let id = app.document.tokens.last().expect("a token").id;
    assert!(app.set_token_locked(id, true));

    app.set_tool(Tool::Select);
    app.cursor = Some(Point::new(385.0, 385.0));
    app.begin_tool();
    app.update_select_drag(Point::new(700.0, 350.0));
    app.end_select_drag();

    assert_eq!(
        app.document.tokens[0].position,
        Point::new(385.0, 385.0),
        "the locked token did not move"
    );
    assert_eq!(
        app.token_selection.primary(),
        Some(id),
        "it is still selected, so its panel can unlock it"
    );
}

#[test]
fn a_token_can_be_removed() {
    let mut app = app();
    app.set_tool(Tool::Token);
    app.cursor = Some(Point::new(350.0, 350.0));
    app.begin_tool();
    assert_eq!(app.document.tokens.len(), 1);

    app.set_tool(Tool::Select);
    app.cursor = Some(Point::new(385.0, 385.0));
    app.begin_tool();
    app.end_select_drag();
    app.handle_key(Key::Delete);

    assert!(
        app.document.tokens.is_empty(),
        "the token under the pointer was removed"
    );
}

#[test]
fn removing_a_token_that_is_not_there_does_nothing() {
    let mut app = app();
    app.set_tool(Tool::Select);
    app.cursor = Some(Point::new(100.0, 100.0));
    app.begin_tool();
    app.end_select_drag();
    let before = app.document.revision.counter;

    app.handle_key(Key::Delete);

    assert_eq!(
        app.document.revision.counter, before,
        "nothing was removed, so nothing changed"
    );
}

#[test]
fn a_token_with_no_image_is_a_marker() {
    let mut app = app();
    app.set_tool(Tool::Token);
    app.begin_tool();

    let token = app.document.tokens.last().expect("a token");
    assert!(token.image.is_none(), "a token with no image has no image");
    assert_eq!(
        token.kind,
        pw_core::token::TokenKind::Marker,
        "a token with no image is a marker"
    );
}

#[test]
fn the_brush_tools_still_paint_the_fog() {
    let mut app = app();

    app.set_tool(Tool::Reveal);
    app.begin_tool();
    app.paint_to(Point::new(350.0, 500.0));
    app.end_stroke();
    assert!(revealed(&app, 350, 500), "the reveal tool painted");

    app.set_tool(Tool::Shroud);
    app.begin_tool();
    app.paint_to(Point::new(350.0, 500.0));
    app.end_stroke();
    assert!(!revealed(&app, 350, 500), "the shroud tool painted");
}

#[test]
fn the_brush_mode_still_works_for_a_direct_stroke() {
    // The brush modes are still reachable directly, which is what the
    // mouse uses when the tool is a brush.
    let mut app = app();
    app.begin_stroke(BrushMode::Reveal);
    app.paint_to(Point::new(350.0, 500.0));
    app.end_stroke();
    assert!(revealed(&app, 350, 500));
}

#[test]
fn shift_inverts_the_brush() {
    // With shift held, the reveal brush shrouds and the shroud brush
    // reveals: one brush does both without switching tools.
    let mut app = app();
    app.set_tool(Tool::Reveal);
    app.modifiers = pw_desktop::Modifiers {
        shift: true,
        ..Default::default()
    };
    app.begin_tool();
    app.paint_to(Point::new(350.0, 500.0));
    app.end_stroke();

    assert!(
        !revealed(&app, 350, 500),
        "the reveal brush shrouds when shift is held"
    );
}

#[test]
fn the_tool_palette_is_reachable_from_the_number_keys() {
    // The keys pick the tools, and the tool knows its own key, so a
    // palette and a shortcut cannot disagree.
    for tool in Tool::ALL {
        assert_eq!(Tool::from_number(tool.number()), Some(tool));
        assert!(!tool.name().is_empty(), "the tool has a name for the title");
        assert!(!tool.title().is_empty(), "the tool has a tile title");
    }
}

#[test]
fn show_all_is_one_undoable_edit() {
    let mut app = app();
    let before = app.document.fog.visible_count();
    let cells = app.document.fog.cell_count();
    assert!(before < cells, "the sample starts partly hidden");
    let revision = app.document.revision.counter;
    let undos = app.document.fog.undo_stack().len();

    app.set_tool(Tool::Reveal);
    app.whole_map();

    assert_eq!(app.document.fog.visible_count(), cells);
    assert_eq!(
        app.document.revision.counter,
        revision + 1,
        "show-all is one document edit"
    );
    assert_eq!(
        app.document.fog.undo_stack().len(),
        undos + 1,
        "show-all is one undo entry"
    );
    assert!(
        app.document.fog.can_undo(),
        "the existing fog undo can take it back"
    );

    app.undo();
    assert_eq!(
        app.document.fog.visible_count(),
        before,
        "Ctrl+Z put the hidden cells back"
    );
}

#[test]
fn hide_all_is_one_undoable_edit() {
    let mut app = app();
    let before = app.document.fog.visible_count();
    assert!(before > 0, "the sample starts with part of the map shown");
    let revision = app.document.revision.counter;
    let undos = app.document.fog.undo_stack().len();

    app.set_tool(Tool::Shroud);
    app.whole_map();

    assert_eq!(app.document.fog.visible_count(), 0);
    assert_eq!(
        app.document.revision.counter,
        revision + 1,
        "hide-all is one document edit"
    );
    assert_eq!(
        app.document.fog.undo_stack().len(),
        undos + 1,
        "hide-all is one undo entry"
    );

    app.undo();
    assert_eq!(
        app.document.fog.visible_count(),
        before,
        "Ctrl+Z showed the part that was visible before"
    );
}

#[test]
fn picking_show_or_hide_all_again_on_the_same_map_changes_nothing() {
    // The whole map is already in the asked-for state: no revision, no
    // publish, no save, and no second undo entry.
    let mut app = app();
    app.set_tool(Tool::Reveal);
    app.whole_map();
    let revision = app.document.revision.counter;
    let undos = app.document.fog.undo_stack().len();
    app.set_tool(Tool::Select);
    app.set_tool(Tool::Reveal);
    app.whole_map();
    assert_eq!(app.document.revision.counter, revision);
    assert_eq!(app.document.fog.undo_stack().len(), undos);

    app.set_tool(Tool::Shroud);
    app.whole_map();
    let revision = app.document.revision.counter;
    let undos = app.document.fog.undo_stack().len();
    app.set_tool(Tool::Select);
    app.set_tool(Tool::Shroud);
    app.whole_map();
    assert_eq!(app.document.revision.counter, revision);
    assert_eq!(app.document.fog.undo_stack().len(), undos);
}

#[test]
fn show_and_hide_all_are_tools_that_never_paint_on_a_press() {
    let mut app = app();

    // Reveal and Shroud own the whole-map action; it is a button, not a
    // fourth brush mode, so applying it starts no stroke.
    assert_eq!(Tool::Reveal.whole_map_label(), Some("Whole map"));
    assert_eq!(Tool::Shroud.whole_map_label(), Some("Whole map"));
    app.set_tool(Tool::Reveal);
    app.whole_map();
    assert!(
        app.painting.is_none(),
        "the whole-map action never starts a brush stroke"
    );

    // The label says whole map, so nobody mistakes it for the token layer.
    assert!(
        Tool::Reveal
            .whole_map_label()
            .is_some_and(|label| label.contains("Whole map")),
        "the label says the action is the whole map"
    );
}

#[test]
fn the_whole_map_action_belongs_only_to_the_brush_tools() {
    for tool in Tool::ALL {
        assert_eq!(
            tool.whole_map_label().is_some(),
            tool.uses_brush(),
            "{} owns the whole-map action only when it is a brush",
            tool.title()
        );
    }
    assert!(!Tool::Select.uses_brush());
    assert!(!Tool::Token.uses_brush());
    assert!(!Tool::Viewport.uses_brush());
    assert!(!Tool::Measure.uses_brush());
    assert!(!Tool::Ping.uses_brush());

    // Calling it under another tool is not an edit at all.
    let mut app = app();
    for tool in [
        Tool::Select,
        Tool::Token,
        Tool::Viewport,
        Tool::Measure,
        Tool::Ping,
    ] {
        app.set_tool(tool);
        let revision = app.document.revision.counter;
        let undos = app.document.fog.undo_stack().len();
        app.whole_map();
        assert_eq!(
            app.document.revision.counter,
            revision,
            "{} must not reveal or hide the map",
            tool.title()
        );
        assert_eq!(app.document.fog.undo_stack().len(), undos);
    }
}

#[test]
fn the_brush_shape_changes_what_the_brush_paints() {
    fn newly_revealed(shape: BrushShape) -> usize {
        let mut app = app();
        // A coarse fog lattice makes the square and the disc differ by
        // whole cells rather than by antialiasing.
        app.set_fog_resolution(70, 70);
        app.set_tool(Tool::Reveal);
        app.set_brush_shape(shape);
        app.set_brush_radius(5.0);
        let before = app.document.fog.visible_count();
        app.cursor = Some(Point::new(350.0, 350.0));
        app.begin_tool();
        app.paint_to(Point::new(350.0, 350.0));
        app.end_stroke();
        app.document.fog.visible_count() - before
    }

    let circle = newly_revealed(BrushShape::Circle);
    let square = newly_revealed(BrushShape::Square);
    assert!(circle > 0, "the circle brush revealed cells");
    assert!(
        square > circle,
        "the square brush covers the corners the disc misses: {square} vs {circle}"
    );

    let mut app = app();
    app.set_brush_shape(BrushShape::Square);
    assert_eq!(
        app.brush.shape,
        BrushShape::Square,
        "the shape is the brush's"
    );
    app.set_brush_shape(BrushShape::Circle);
    assert_eq!(app.brush.shape, BrushShape::Circle);
}

#[test]
fn the_brush_clamps_at_the_new_maximum_even_from_an_old_session_size() {
    let mut app = app();

    // Setting the size directly, as a loaded session or a driver step does,
    // lands on the new maximum.
    app.set_brush_radius(pw_desktop::MAX_BRUSH_RADIUS);
    assert_eq!(app.brush.radius, pw_desktop::MAX_BRUSH_RADIUS);

    // The `+` step cannot push past it either.
    app.brush_size(1.25);
    assert_eq!(
        app.brush.radius,
        pw_desktop::MAX_BRUSH_RADIUS,
        "the + step stops at the same maximum as set_brush_radius"
    );

    // A session saved while the old 2048-texel maximum was in force still
    // loads: the value is clamped, not rejected.
    app.set_brush_radius(2048.0);
    assert_eq!(
        app.brush.radius,
        pw_desktop::MAX_BRUSH_RADIUS,
        "an old maximum is accepted and clamped down"
    );

    // The floor is shared too.
    app.set_brush_radius(0.1);
    assert_eq!(app.brush.radius, pw_desktop::MIN_BRUSH_RADIUS);
}
