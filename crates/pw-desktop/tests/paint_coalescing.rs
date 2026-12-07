//! Pointer motion is recorded per event and painted per frame.
//!
//! A brush stamp is a disc of cells: at radius 30 about two thousand eight
//! hundred, and a stamp costs the cells it writes. A high-rate mouse — the
//! Keychron 8K in this machine's USB tree, for one — reports thousands of
//! positions a second, each a fraction of a pixel from the last, so painting
//! one dab per report asks for a whole disc for every one of them. The
//! event loop cannot paint them faster than they arrive, the queue grows,
//! and the window stops presenting: the freeze that grows with the brush.
//!
//! These tests pin the shape of the fix — a motion only records where the
//! pointer got to, and the frame paints the line between the last painted
//! point and the newest one — without needing a window or a GPU.

use pw_core::brush::BrushMode;
use pw_core::grid::Cell;
use pw_core::Point;
use pw_desktop::App;

fn app() -> App {
    App::new(pw_desktop::Args {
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
    })
}

fn revealed(app: &App, x: u32, y: u32) -> bool {
    app.document
        .fog
        .state(Cell::new(x, y))
        .is_some_and(|state| state.is_visible())
}

#[test]
fn a_burst_of_motion_changes_nothing_until_a_frame_paints_it() {
    let mut app = app();
    let revision = app.document.revision.counter;

    app.cursor = Some(Point::new(100.0, 500.0));
    app.begin_stroke(BrushMode::Reveal);
    let after_press = app.document.revision.counter;
    assert!(app.document.fog.can_undo(), "the press painted its dab");

    // A thousand reports inside one frame: the pointer crosses the map at a
    // jitter no larger than an event's own worth.
    let mut last = Point::new(100.0, 500.0);
    for step in 1..=1_000 {
        let point = Point::new(100.0 + step as f32 * 0.5, 500.0);
        app.paint_later(point);
        last = point;
    }
    assert_eq!(
        app.document.revision.counter, after_press,
        "recorded motion must not paint: one disc per report is the freeze"
    );
    assert_ne!(
        revision, after_press,
        "the press itself is still a dab and does move the document"
    );

    // The frame paints them as one segment, from where the press ended.
    app.paint_pending();
    assert!(
        app.document.revision.counter > after_press,
        "the frame painted the recorded line"
    );
    for x in [101u32, 200, 400, 500, last.x as u32] {
        assert!(revealed(&app, x, 500), "cell {x} is on the painted line");
    }
}

#[test]
fn lifting_the_brush_paints_the_motion_since_the_last_frame() {
    let mut app = app();

    app.cursor = Some(Point::new(100.0, 500.0));
    app.begin_stroke(BrushMode::Reveal);
    // The pointer moved and the frame that would have painted it never
    // came: the release must not lose it.
    app.paint_later(Point::new(600.0, 500.0));
    assert!(!revealed(&app, 600, 500), "nothing painted it yet");

    app.end_stroke();
    assert!(
        revealed(&app, 600, 500),
        "the release painted the last motion"
    );
    // Continuous, not just the endpoint.
    for x in [150u32, 300, 450, 550] {
        assert!(revealed(&app, x, 500), "cell {x} is on the painted line");
    }
}

#[test]
fn a_frame_after_motion_joins_the_line_without_a_gap() {
    let mut app = app();

    app.cursor = Some(Point::new(100.0, 500.0));
    app.begin_stroke(BrushMode::Reveal);
    // Two frames, each with a burst of reports.
    for (from, to) in [(100.0f32, 300.0f32), (300.0, 500.0)] {
        for step in 0..=40 {
            let t = step as f32 / 40.0;
            app.paint_later(Point::new(from + (to - from) * t, 500.0));
        }
        app.paint_pending();
    }
    app.end_stroke();

    for x in (100..=500).step_by(10) {
        assert!(
            revealed(&app, x, 500),
            "cell {x} is on the line across both frames"
        );
    }
}

#[test]
fn the_same_position_twice_is_one_dab() {
    let mut app = app();

    app.cursor = Some(Point::new(350.0, 500.0));
    app.begin_stroke(BrushMode::Reveal);
    app.paint_later(Point::new(400.0, 500.0));
    app.paint_pending();
    let undo_len = app.document.fog.undo_stack().len();
    let revision = app.document.revision.counter;

    // The compositor repeats a position; the frame after it must not stamp
    // the same disc again.
    app.paint_later(Point::new(400.0, 500.0));
    app.paint_pending();

    assert_eq!(
        app.document.fog.undo_stack().len(),
        undo_len,
        "a repeated position recorded no second edit"
    );
    assert_eq!(app.document.revision.counter, revision);
}

#[test]
fn the_stroke_records_the_cells_it_changed_as_its_undo() {
    // The undo is still the cells the brush wrote, not the line's bounding
    // box: a coalesced segment is a whole line, and its box would be most
    // of the map on a diagonal.
    let mut app = app();
    app.cursor = Some(Point::new(100.0, 600.0));
    app.begin_stroke(BrushMode::Reveal);
    // The press records its own dab; measure what the segment adds.
    let before = app.document.fog.visible_count();
    for step in 0..=100 {
        let t = step as f32 / 100.0;
        app.paint_later(Point::new(100.0 + 500.0 * t, 600.0 - 400.0 * t));
    }
    app.paint_pending();
    let revealed = app.document.fog.visible_count() - before;
    let undo = app
        .document
        .fog
        .undo_stack()
        .last()
        .expect("the segment is undoable");
    assert_eq!(revealed, undo.len(), "the undo holds the cells revealed");
    assert!(
        (revealed as u64) < 500 * 400,
        "the undo is the diagonal, not its box"
    );
}
