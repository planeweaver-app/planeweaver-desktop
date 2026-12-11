//! The Measure tool: the distance it reports, its two modes, and its life.
//!
//! The number is the point of the tool, so these drive the same app methods
//! the pointer and the rail call and check the distance in both units. The
//! measurement is local view state, so the tests also pin that it moves no
//! document revision and dies with the tool.

use pw_core::Point;
use pw_desktop::{App, MeasureMode, MeasureUnit, Tool};
use pw_viewer::{DrawItem, ViewOptions, Viewer};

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
    app
}

/// Drag the Measure tool from one map point to another.
fn measure(app: &mut App, from: Point, to: Point) {
    app.set_tool(Tool::Measure);
    app.cursor = Some(from);
    app.begin_tool();
    app.update_measure(to);
    app.end_measure();
}

#[test]
fn a_grid_cell_is_five_feet_and_the_same_drag_is_1_524_metres() {
    let mut app = app();
    // The sample grid's squares are 70 map pixels, so this drag is exactly
    // one square: the map says 70 px, and the ruler says 5 ft.
    measure(&mut app, Point::new(350.0, 350.0), Point::new(420.0, 350.0));

    assert_eq!(app.measure_unit(), MeasureUnit::Feet, "feet is the default");
    let feet = app.measurement_distance().expect("a measurement");
    assert!(
        (feet - 5.0).abs() < 1e-4,
        "one grid cell is 5 ft, got {feet}"
    );
    assert_eq!(app.measurement_text().as_deref(), Some("5.0 ft"));

    app.set_measure_unit(MeasureUnit::Metres);
    let metres = app.measurement_distance().expect("a measurement");
    assert!(
        (metres - 1.524).abs() < 1e-4,
        "the same cell is 1.524 m, got {metres}"
    );
    assert_eq!(app.measurement_text().as_deref(), Some("1.52 m"));
}

#[test]
fn the_line_reports_its_length_and_the_circle_its_radius() {
    let mut app = app();

    // A 3-4-5 triangle in cells: 3 cells across, 4 down, 5 along the line.
    measure(&mut app, Point::new(350.0, 350.0), Point::new(560.0, 630.0));
    let line = app.measurement_distance().expect("a measurement");
    assert!(
        (line - 25.0).abs() < 1e-4,
        "five cells is 25 ft, got {line}"
    );

    // The same drag in circle mode is a radius, not a diameter.
    app.set_measure_mode(MeasureMode::Circle);
    let circle = app.measurement_distance().expect("a measurement");
    assert!((circle - 25.0).abs() < 1e-4, "the radius is 25 ft");
    assert_eq!(
        app.measurement().map(|measurement| measurement.mode),
        Some(MeasureMode::Circle),
        "the existing measurement is read in the new mode"
    );
}

#[test]
fn a_square_anchors_at_the_start_and_measures_its_longer_side() {
    let mut app = app();
    app.set_tool(Tool::Measure);
    app.set_measure_mode(MeasureMode::Square);
    app.cursor = Some(Point::new(350.0, 350.0));
    app.begin_tool();
    // Three 70-pixel cells right and two down: the side is the longer one.
    app.update_measure(Point::new(560.0, 490.0));
    app.end_measure();

    let square = app.measurement().expect("a square");
    assert_eq!(square.mode, MeasureMode::Square);
    assert_eq!(
        square.square_corners(),
        [
            Point::new(350.0, 350.0),
            Point::new(560.0, 350.0),
            Point::new(560.0, 560.0),
            Point::new(350.0, 560.0),
        ]
    );
    assert_eq!(
        app.measurement_text().as_deref(),
        Some("15.0 ft"),
        "the label is the side, like the line's length"
    );
    assert!(
        (app.measurement_distance().expect("a side") - 15.0).abs() < 1e-4,
        "three cells is 15 ft"
    );

    app.set_measure_unit(MeasureUnit::Metres);
    assert_eq!(app.measurement_text().as_deref(), Some("4.57 m"));

    // Switching to another mode re-reads the same drag and keeps the ends.
    app.set_measure_mode(MeasureMode::Line);
    assert_eq!(app.measurement_text().as_deref(), Some("5.49 m"));
    app.set_measure_mode(MeasureMode::Square);
    assert_eq!(
        app.measurement().map(|measurement| measurement.end),
        Some(Point::new(560.0, 490.0))
    );
}

#[test]
fn a_cone_starts_at_the_first_click_and_labels_feet_and_squares() {
    use pw_core::brush::BrushMode;

    let mut app = app();
    app.set_tool(Tool::Measure);
    app.set_measure_mode(MeasureMode::Cone);
    app.cursor = Some(Point::new(350.0, 350.0));
    app.begin_tool();
    // Three 70-pixel squares to the right.
    app.update_measure(Point::new(560.0, 350.0));
    app.end_measure();

    let cone = app.measurement().expect("a cone");
    assert_eq!(cone.mode, MeasureMode::Cone);
    assert_eq!(cone.apex(), Point::new(350.0, 350.0));
    assert_eq!(cone.text(MeasureUnit::Feet, 70.0), "15.0 ft \u{b7} 3.0 sq");
    assert_eq!(
        app.measurement_text().as_deref(),
        Some("15.0 ft \u{b7} 3.0 sq"),
        "the chrome reads the model's own label"
    );
    // The arc is 53 degrees wide at the drag's distance, and the hit test
    // is the shape, not its box.
    let (left, right) = cone.cone_arc();
    let opening = (right.y - cone.start.y).atan2(right.x - cone.start.x)
        - (left.y - cone.start.y).atan2(left.x - cone.start.x);
    assert!(
        (opening.to_degrees() - 53.0).abs() < 1e-3,
        "the cone opens 53 degrees, got {}",
        opening.to_degrees()
    );
    assert!(cone.cone_contains(Point::new(450.0, 370.0)));
    assert!(!cone.cone_contains(Point::new(450.0, 430.0)));

    // The three modes are one selection: switching re-reads the same ends,
    // and switching back keeps them. Nothing here is a document edit.
    let revision = app.document.revision.counter;
    let save_due = app.save_due;
    app.set_measure_mode(MeasureMode::Line);
    assert_eq!(
        app.measurement_text().as_deref(),
        Some("15.0 ft"),
        "the line reads the same drag without squares"
    );
    app.set_measure_mode(MeasureMode::Cone);
    assert_eq!(
        app.measurement().map(|measurement| measurement.end),
        Some(Point::new(560.0, 350.0))
    );
    assert_eq!(app.document.revision.counter, revision);
    assert_eq!(app.save_due, save_due);

    // A cone in hand does not become an undo step, and Ctrl+Z still takes
    // back the fog stroke that came before it.
    let depth = app.undo_depth();
    app.set_tool(Tool::Reveal);
    app.cursor = Some(Point::new(350.0, 500.0));
    app.begin_stroke(BrushMode::Reveal);
    app.paint_to(Point::new(350.0, 500.0));
    app.end_stroke();
    app.set_tool(Tool::Measure);
    app.set_measure_mode(MeasureMode::Cone);
    app.cursor = Some(Point::new(350.0, 350.0));
    app.begin_tool();
    app.update_measure(Point::new(560.0, 350.0));
    app.end_measure();
    assert_eq!(
        app.undo_depth(),
        depth + 1,
        "the stroke is the one new step"
    );
    app.modifiers = pw_desktop::Modifiers {
        control: true,
        ..pw_desktop::Modifiers::default()
    };
    app.handle_key(pw_desktop::Key::Z);
    app.modifiers = pw_desktop::Modifiers::default();
    assert_eq!(app.undo_depth(), depth, "the stroke was undone");
    assert!(
        app.measurement().is_some(),
        "the cone is view state and survives an undo"
    );
}

#[test]
fn the_measurement_is_not_a_document_edit_and_is_gone_when_the_tool_changes() {
    let mut app = app();
    let revision = app.document.revision.counter;
    let save_due = app.save_due;

    measure(&mut app, Point::new(350.0, 350.0), Point::new(490.0, 350.0));

    assert!(app.measurement().is_some());
    assert_eq!(
        app.document.revision.counter, revision,
        "measuring is not an edit"
    );
    assert_eq!(app.save_due, save_due, "measuring schedules no save");

    app.set_tool(Tool::Measure);
    assert!(
        app.measurement().is_some(),
        "picking Measure again is not a tool change"
    );
    app.set_tool(Tool::Select);
    assert!(
        app.measurement().is_none(),
        "changing the tool dropped the measurement"
    );
}

#[test]
fn the_measurement_is_the_dms_and_never_the_players() {
    let mut app = app();
    measure(&mut app, Point::new(350.0, 350.0), Point::new(420.0, 350.0));
    assert!(app.measurement_overlay().is_some(), "the DM sees it");

    app.player_view = true;
    assert!(
        app.measurement_overlay().is_none(),
        "the players' preview is the players' picture"
    );
    assert!(
        app.measurement().is_some(),
        "the measurement itself is unchanged; only its overlay is gone"
    );
}

#[test]
fn the_unit_is_part_of_the_maps_settings() {
    let mut app = app();
    assert_eq!(app.document.grid.measure_unit, MeasureUnit::Feet);
    assert!(app.set_measure_unit(MeasureUnit::Metres));
    assert_eq!(app.document.grid.measure_unit, MeasureUnit::Metres);
    assert!(
        !app.set_measure_unit(MeasureUnit::Metres),
        "setting the same unit again is not a change"
    );
}

#[test]
fn the_option_shows_the_same_measure_to_the_players_and_defaults_off() {
    let mut app = app();
    measure(&mut app, Point::new(350.0, 350.0), Point::new(420.0, 350.0));

    assert!(!app.measure_shared(), "the option starts off");
    assert!(
        app.shared_measurement().is_none(),
        "off: the players' picture has no measurement"
    );

    assert!(app.set_measure_shared(true));
    let shared = app.shared_measurement().expect("on: the players see it");
    assert_eq!(
        shared,
        app.measurement().expect("the DM still has it"),
        "both windows draw the same measurement"
    );
    assert!(
        app.measurement_overlay().is_some(),
        "the DM keeps seeing it while the option is on"
    );

    assert!(
        !app.set_measure_shared(true),
        "setting it again is no change"
    );
    assert!(
        app.set_measure_shared(false),
        "the option can be turned off"
    );
    assert!(
        app.shared_measurement().is_none(),
        "off again: the players see nothing"
    );
    assert!(app.measurement().is_some(), "the DM's own mark remains");
}

#[test]
fn a_shared_measurement_is_transient_like_the_dms_own() {
    let mut app = app();
    measure(&mut app, Point::new(350.0, 350.0), Point::new(420.0, 350.0));
    app.set_measure_shared(true);
    let revision = app.document.revision.counter;
    let save_due = app.save_due;
    let transient = app.transient_revision();

    // Dragging updates what the players see without editing the document.
    app.cursor = Some(Point::new(350.0, 350.0));
    app.begin_tool();
    assert!(app.update_measure(Point::new(490.0, 350.0)));
    app.end_measure();
    assert_eq!(app.document.revision.counter, revision, "not an edit");
    assert_eq!(app.save_due, save_due, "no save");
    assert!(app.transient_revision() > transient, "the players redraw");

    // Changing the tool clears the measurement, so it cannot linger on the
    // players' map under another tool.
    app.set_tool(Tool::Select);
    assert!(
        app.shared_measurement().is_none(),
        "the tool change cleared the shared measurement"
    );
}

#[test]
fn picking_measure_again_keeps_a_shared_measurement() {
    let mut app = app();
    measure(&mut app, Point::new(350.0, 350.0), Point::new(420.0, 350.0));
    app.set_measure_shared(true);
    app.set_tool(Tool::Measure);
    assert!(app.shared_measurement().is_some());
}

#[test]
fn the_players_draw_list_carries_the_number_only_when_the_option_is_on() {
    let mut app = app();
    measure(&mut app, Point::new(350.0, 350.0), Point::new(420.0, 350.0));
    let projection = pw_desktop::view_projection(&app.camera, 700, 700, 1.0);
    let number = |app: &App| {
        Viewer::new(ViewOptions {
            player_view: true,
            ..Default::default()
        })
        .with_measure(app.shared_measurement())
        .build(&app.document, &projection)
        .items
        .into_iter()
        .find_map(|item| match item {
            DrawItem::Text {
                text, color, size, ..
            } if color == pw_viewer::MEASURE_COLOR => Some((text, size)),
            _ => None,
        })
    };

    assert!(
        number(&app).is_none(),
        "off: the players' draw list has neither mark nor number"
    );

    app.set_measure_shared(true);
    let (text, size) = number(&app).expect("on: the players' draw list has the number");
    assert_eq!(
        Some(text),
        app.measurement_text(),
        "the players read the DM's own text"
    );
    assert_eq!(size, pw_viewer::MEASURE_LABEL_SIZE);

    app.set_measure_shared(false);
    assert!(
        number(&app).is_none(),
        "off again: the number is gone with the mark"
    );
}
