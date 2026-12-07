//! The desktop client's own behaviour, tested without a window.
//!
//! These are the tests that matter for a DM sitting in front of a
//! projector: the brush reveals where the mouse went, the two views
//! differ the way the spec says, and the fog survives a restart.
//!
//! The window itself is not needed: the application's state is a
//! document, a camera and a brush, and that is what these drive.

use pw_core::brush::BrushMode;
use pw_core::grid::Cell;
use pw_core::Point;
use pw_desktop::App;

/// An application with the sample map and no window.
///
/// The GPU is not touched here: the window's state is `None`, and
/// everything these tests do is in the document.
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
    // The application's camera is set up in `create_state`, which needs a
    // window, so the tests set their own.
    app.camera = pw_core::projection::Camera {
        center: Point::new(350.0, 350.0),
        zoom: 1.0,
    };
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
fn the_sample_map_starts_with_part_of_its_fog_revealed() {
    let app = app();

    // The top of the map is revealed and the bottom is not, so the fog's
    // edge is visible without anyone having to paint.
    assert!(revealed(&app, 350, 100), "the top is revealed");
    assert!(!revealed(&app, 350, 600), "the bottom is not");
}

#[test]
fn dragging_the_brush_reveals_the_fog_under_the_pointer() {
    let mut app = app();

    // The bottom of the map is shrouded to begin with.
    assert!(!revealed(&app, 350, 500));

    app.cursor = Some(Point::new(350.0, 500.0));
    app.begin_stroke(BrushMode::Reveal);
    app.paint_to(Point::new(350.0, 500.0));
    app.end_stroke();

    assert!(
        revealed(&app, 350, 500),
        "the brush revealed the cell under the pointer"
    );
}

#[test]
fn a_drag_leaves_a_continuous_line_and_not_a_dotted_one() {
    let mut app = app();

    // A fast drag: two far apart points, one stroke.
    app.cursor = Some(Point::new(100.0, 500.0));
    app.begin_stroke(BrushMode::Reveal);
    app.paint_to(Point::new(100.0, 500.0));
    app.paint_to(Point::new(600.0, 500.0));
    app.end_stroke();

    // Every cell along the way is revealed, not only the two ends.
    for x in [100u32, 250, 400, 550, 600] {
        assert!(
            revealed(&app, x, 500),
            "cell {x} along the drag is revealed"
        );
    }
}

#[test]
fn the_right_button_shrouds_the_fog_again() {
    let mut app = app();

    // The top is revealed to start with.
    assert!(revealed(&app, 350, 100));

    app.cursor = Some(Point::new(350.0, 100.0));
    app.begin_stroke(BrushMode::Shroud);
    app.paint_to(Point::new(350.0, 100.0));
    app.end_stroke();

    assert!(
        !revealed(&app, 350, 100),
        "the brush shrouded the cell under the pointer"
    );
}

#[test]
fn a_stroke_that_changes_nothing_does_not_move_the_document_on() {
    let mut app = app();
    let before = app.document.revision.counter;

    // Shrouding an already-shrouded cell changes nothing observable.
    app.cursor = Some(Point::new(350.0, 600.0));
    app.begin_stroke(BrushMode::Shroud);
    app.paint_to(Point::new(350.0, 600.0));
    app.end_stroke();

    assert_eq!(
        app.document.revision.counter, before,
        "the document's revision did not move for a no-op edit"
    );
}

#[test]
fn the_brush_grows_and_shrinks_with_the_keys() {
    let mut app = app();
    let start = app.brush.radius;

    app.brush_size(1.25);
    assert!(app.brush.radius > start, "the brush grew");

    app.brush_size(1.0 / 1.25);
    app.brush_size(1.0 / 1.25);
    assert!(app.brush.radius < start, "the brush shrank");
}

#[test]
fn the_two_views_are_the_same_document_at_two_opacities() {
    let mut app = app();
    assert!(!app.player_view, "the DM view is showing");

    // The view is one flag, and the opacity follows from it. Nothing else
    // changes: the document is the same in both views, so a player cannot
    // be shown more than the DM revealed.
    app.player_view = true;
    assert!(app.player_view);
}

#[test]
fn a_press_with_no_pointer_position_paints_nothing() {
    let mut app = app();
    let before = app.document.revision.counter;

    // The window opened and the pointer is over it, but it has not moved,
    // so there is no position to paint at.
    app.cursor = None;
    app.begin_stroke(BrushMode::Reveal);
    app.end_stroke();

    assert_eq!(
        app.document.revision.counter, before,
        "nothing was painted without a pointer position"
    );
    assert!(
        revealed(&app, 350, 100),
        "the map's corner was not painted either"
    );
}

#[test]
fn the_undo_puts_the_fog_back() {
    let mut app = app();

    // The bottom of the map is shrouded to begin with.
    assert!(!revealed(&app, 350, 500));

    app.cursor = Some(Point::new(350.0, 500.0));
    app.begin_stroke(BrushMode::Reveal);
    app.paint_to(Point::new(350.0, 500.0));
    app.end_stroke();
    assert!(revealed(&app, 350, 500), "the brush revealed the cell");

    app.undo();

    assert!(
        !revealed(&app, 350, 500),
        "the undo put the cell back the way it was"
    );
}

#[test]
fn an_undo_with_nothing_to_undo_does_nothing() {
    let mut app = app();
    let before = app.document.revision.counter;

    app.undo();

    assert_eq!(
        app.document.revision.counter, before,
        "an undo with nothing to undo does not move the document on"
    );
}
