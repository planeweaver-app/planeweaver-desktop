//! The Ping tool: a transient mark on a point, like the original's Mark tool.
//!
//! A ping is view state, not a document edit: these drive the same app
//! methods the pointer and the palette call, and pin that it reaches both
//! audiences, expires under a second and never touches the document.

use pw_core::Point;
use pw_desktop::{App, Tool};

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
    app.cursor = Some(Point::new(350.0, 350.0));
    app
}

#[test]
fn a_click_on_the_map_pings_the_spot_without_editing_the_document() {
    let mut app = app();
    app.set_tool(Tool::Ping);
    let revision = app.document.revision.counter;
    let save_due = app.save_due;
    let transient = app.transient_revision();

    app.begin_tool();

    let now = std::time::Instant::now();
    let pings = app.pings(now);
    assert_eq!(pings.len(), 1, "the click placed one ping");
    assert_eq!(pings[0].point, Point::new(350.0, 350.0));
    assert_eq!(
        app.document.revision.counter, revision,
        "a ping is not a document edit"
    );
    assert_eq!(app.save_due, save_due, "a ping schedules no save");
    assert!(
        app.transient_revision() > transient,
        "the players' window is asked to redraw"
    );
}

#[test]
fn a_ping_expires_under_a_second() {
    let mut app = app();
    app.set_tool(Tool::Ping);
    app.begin_tool();
    let now = std::time::Instant::now();
    assert!(app.pings_active(now));
    let later = now + pw_core::ping::PING_LIFETIME;
    assert!(
        !app.pings_active(later),
        "the ring has expired and stopped being drawn"
    );
    assert!(app.pings(later).is_empty());
}

#[test]
fn a_ping_never_reaches_the_saved_document() {
    let mut app = app();
    app.set_tool(Tool::Ping);
    app.begin_tool();
    let ping = app.pings(std::time::Instant::now())[0];

    // The document is what a session writes. A ping's id and point are not
    // in it, and there is no field to carry them.
    let text = serde_json::to_string(&app.document).expect("the document serialises");
    assert!(!text.contains(&ping.id.to_string()));
}

#[test]
fn clearing_the_pings_leaves_none() {
    let mut app = app();
    app.set_tool(Tool::Ping);
    app.begin_tool();
    assert!(app.pings_active(std::time::Instant::now()));
    app.clear_pings();
    assert!(!app.pings_active(std::time::Instant::now()));
}

#[test]
fn the_ping_tool_is_in_the_palette_and_has_its_own_key() {
    assert_eq!(Tool::from_name("ping"), Some(Tool::Ping));
    assert_eq!(Tool::Ping.title(), "Ping");
    assert_eq!(Tool::Ping.number(), 7);
    assert_eq!(Tool::from_number(7), Some(Tool::Ping));
}
