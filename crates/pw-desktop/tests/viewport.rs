//! The players' viewport: the DM's tool, the players' camera, and the
//! difference between the two cameras.
//!
//! The data is `PlayerView` on the map, and these tests drive it the way the
//! DM's tool does: a press on the rectangle, a drag, a release. They also
//! prove the property the whole feature exists for: moving the DM's camera
//! does not move the players' picture.

use pw_core::player_view::{OrientedRect, PlayerCamera, PlayerView};
use pw_core::Point;
use pw_desktop::{App, Tool};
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
    app.player_aspect = 16.0 / 9.0;
    app
}

#[test]
fn the_dm_camera_cannot_move_the_apps_players_camera() {
    let mut app = app();
    app.commit_player_view(PlayerView::new(Point::new(170.0, 260.0), 3.5, 90.0));
    let before = app.player_camera(1280.0, 720.0);

    app.camera = pw_core::projection::Camera {
        center: Point::new(10.0, 20.0),
        zoom: 6.0,
    };
    app.zoom(1.7);

    assert_eq!(app.player_camera(1280.0, 720.0), before);
    assert_eq!(app.document.player_view().rotation, 90.0);
}

#[test]
fn a_frame_resize_keeps_the_view_and_shows_more() {
    let mut app = app();
    app.commit_player_view(PlayerView::new(Point::new(260.0, 310.0), 2.0, 0.0));
    let saved = app.document.player_view();
    let wide = app.player_camera(1920.0, 1080.0);
    let tall = app.player_camera(1080.0, 1280.0);

    assert_eq!(app.document.player_view(), saved, "the view did not change");
    assert!((wide.center.x - tall.center.x).abs() < 1e-4);
    assert!((wide.center.y - tall.center.y).abs() < 1e-4);
    assert!(
        tall.height > wide.height,
        "a taller frame sees a taller span at the same zoom"
    );
    assert_eq!(
        app.document.player_view().scale,
        saved.scale,
        "the stored zoom is the same zoom, not a screen-pixel zoom"
    );
}

#[test]
fn the_viewport_tool_moves_resizes_and_turns_the_rectangle() {
    let mut app = app();
    app.set_tool(Tool::Viewport);

    // Move: press inside, drag, release.
    let rect = app.player_view_rect();
    let start = app.document.player_view();
    app.cursor = Some(rect.center);
    app.begin_tool();
    assert!(app.dragging_viewport());
    app.update_viewport_drag(Point::new(rect.center.x + 50.0, rect.center.y + 20.0));
    app.end_stroke();
    let moved = app.document.player_view();
    assert!((moved.center.x - start.center.x - 50.0).abs() < 1e-3);
    assert!((moved.center.y - start.center.y - 20.0).abs() < 1e-3);
    assert!(
        (moved.scale - start.scale).abs() < 1e-4,
        "moving does not zoom"
    );

    // Resize: press a corner and pull it in. The opposite corner stays.
    let rect = app.player_view_rect();
    let corner = rect.corners()[1];
    let opposite = rect.corners()[3];
    let zoom_before = app.document.player_view().scale;
    app.cursor = Some(corner);
    app.begin_tool();
    assert!(app.dragging_viewport());
    app.update_viewport_drag(Point::new(
        opposite.x + (corner.x - opposite.x) * 0.5,
        opposite.y + (corner.y - opposite.y) * 0.5,
    ));
    app.end_stroke();
    let resized = app.player_view_rect();
    assert!(
        app.document.player_view().scale > zoom_before,
        "pulling the corner in zooms the players in"
    );
    assert!(
        (resized.corners()[3].x - opposite.x).abs() < 1.0
            && (resized.corners()[3].y - opposite.y).abs() < 1.0,
        "the opposite corner is the anchor"
    );

    // Rotate: press the grip and drag it around the centre.
    let rect = app.player_view_rect();
    let handle = app.viewport_rotation_handle();
    app.cursor = Some(handle);
    app.begin_tool();
    // A 60 degree drag turns the rectangle clockwise; the stored view
    // turns the other way, so it lands at 300. That is far from a quarter,
    // so no detent touches it.
    let angle = 60.0_f32.to_radians();
    let dx = handle.x - rect.center.x;
    let dy = handle.y - rect.center.y;
    let turned = Point::new(
        rect.center.x + angle.cos() * dx - angle.sin() * dy,
        rect.center.y + angle.sin() * dx + angle.cos() * dy,
    );
    app.update_viewport_drag(turned);
    app.end_stroke();
    let after = app.document.player_view().rotation;
    assert!(
        (after - 300.0).abs() < 1e-3,
        "a free 60 degree drag lands at 300 degrees: {after}"
    );
}

#[test]
fn the_players_draw_list_uses_the_player_camera_and_published_fog() {
    let mut app = app();
    app.commit_player_view(PlayerView::new(Point::new(280.0, 300.0), 4.0, 90.0));
    let published = app
        .document
        .published_fog()
        .cloned()
        .expect("the startup publish exists");

    // A working-fog edit that has not been published: the players' copy
    // must stay on the published snapshot.
    app.cursor = Some(Point::new(120.0, 120.0));
    app.begin_stroke(pw_core::brush::BrushMode::Reveal);
    app.paint_to(Point::new(180.0, 180.0));
    assert_eq!(
        app.player_document.published_fog.as_ref(),
        Some(&published),
        "the working stroke did not reach the players' snapshot"
    );

    let camera = app.player_camera(1600.0, 900.0);
    let projection = pw_desktop::player_projection(&camera, 1600.0, 900.0, 1.0);
    let viewer = Viewer::new(ViewOptions {
        player_view: true,
        ..Default::default()
    });
    let list = viewer.build(&app.player_document, &projection);

    let fog = list
        .items
        .iter()
        .find_map(|item| match item {
            DrawItem::Fog {
                grid,
                dest,
                rotation,
                ..
            } => Some((*grid as *const _, *dest, *rotation)),
            _ => None,
        })
        .expect("the players' list has fog");
    assert_eq!(
        fog.0, &app.player_document.fog as *const _,
        "the players draw the published fog"
    );
    assert!(
        (fog.2 - camera.rotation).abs() < 1e-4,
        "the fog turns with the view"
    );
    let map_center = projection.map_to_screen(Point::new(350.0, 350.0));
    assert!(
        (fog.1.x + fog.1.width / 2.0 - map_center.x).abs() < 0.01
            && (fog.1.y + fog.1.height / 2.0 - map_center.y).abs() < 0.01,
        "the map rectangle is centred where the map's centre projects"
    );
    assert!(
        fog.1.width >= 1600.0 && fog.1.height >= 900.0,
        "the map covers the frame at this zoom"
    );

    // The map image and its fog share a rotation and a centre.
    let image = list
        .items
        .iter()
        .find_map(|item| match item {
            DrawItem::Image { dest, rotation, .. } => Some((*dest, *rotation)),
            _ => None,
        })
        .expect("the map image");
    assert!((image.1 - camera.rotation).abs() < 1e-4);
    assert!(
        (image.0.x - fog.1.x).abs() < 0.01 && (image.0.y - fog.1.y).abs() < 0.01,
        "the map and the fog are drawn into the same rectangle"
    );
}

fn turn_grip(app: &mut App, degrees: f32) -> f32 {
    app.set_tool(Tool::Viewport);
    let rect = app.player_view_rect();
    let handle = app.viewport_rotation_handle();
    app.cursor = Some(handle);
    app.begin_tool();
    let angle = degrees.to_radians();
    let dx = handle.x - rect.center.x;
    let dy = handle.y - rect.center.y;
    let turned = Point::new(
        rect.center.x + angle.cos() * dx - angle.sin() * dy,
        rect.center.y + angle.sin() * dx + angle.cos() * dy,
    );
    app.update_viewport_drag(turned);
    app.end_stroke();
    app.document.player_view().rotation
}

#[test]
fn a_grip_drag_is_free_except_for_a_detent_near_each_quarter() {
    let center = Point::new(350.0, 350.0);

    // A drag that lands 45 degrees out is not pulled onto a quarter.
    let mut app = app();
    assert_eq!(turn_grip(&mut app, -45.0), 45.0);

    // A drag that lands 3 degrees from a quarter snaps onto it.
    app.commit_player_view(PlayerView::new(center, 1.0, 0.0));
    assert_eq!(turn_grip(&mut app, -87.0), 90.0);

    app.commit_player_view(PlayerView::new(center, 1.0, 0.0));
    assert_eq!(turn_grip(&mut app, -93.0), 90.0);
}

#[test]
fn the_players_view_rotation_is_kept_free() {
    let mut app = app();
    let center = Point::new(350.0, 350.0);
    for requested in [37.0, 46.0, 134.0, 136.0, 225.0, 315.0] {
        app.commit_player_view(PlayerView::new(center, 1.0, requested));
        assert!(
            (app.document.player_view().rotation - requested).abs() < 1e-4,
            "{requested} degrees is kept as asked, not pulled onto a quarter: {}",
            app.document.player_view().rotation
        );
    }
}

#[test]
fn a_turned_rectangle_round_trips_through_the_view() {
    let map = (700.0, 700.0);
    let aspect = 16.0 / 9.0;
    let (width, height) = pw_core::player_view::player_fit_size(map, aspect);
    let rect = OrientedRect {
        center: Point::new(280.0, 310.0),
        width: width / 3.0,
        height: height / 3.0,
        rotation: 90.0,
    };
    let view = PlayerView::for_rect(&rect, map, aspect);
    let shown = PlayerCamera::from_view(&view, map, aspect).visible_rect();
    assert!((shown.center.x - rect.center.x).abs() < 1e-3);
    assert!((shown.center.y - rect.center.y).abs() < 1e-3);
    assert!((shown.width - rect.width).abs() < 1e-3);
    assert!((shown.height - rect.height).abs() < 1e-3);
    assert!((shown.rotation - rect.rotation).abs() < 1e-3);
}
