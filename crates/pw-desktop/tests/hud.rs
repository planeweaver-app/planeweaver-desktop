//! The DM chrome: the glance indicator, the tool dock and the brush preview.
//!
//! These are the rules that a screenshot cannot check: the indicator reads the
//! application's own state, a status is a word first, the brush preview is
//! true scale, and no chrome dims below what the DM can read.

use std::path::{Path, PathBuf};

use pw_core::brush::BrushMode;
use pw_core::Point;
use pw_desktop::{brush_disc_diameter, App, Args, GlanceState, Tool};

/// A directory that cleans itself up.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("planeweaver-hud-{}-{name}", std::process::id()));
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

fn args(image: Option<PathBuf>) -> Args {
    Args {
        image,
        grid: 70,
        maps: Vec::new(),
        player_view: false,
        player_window: false,
        token_image: None,
        list_displays: false,
        capture: None,
        dump: None,
        list_extensions: None,
    }
}

/// Write a small, valid map image.
fn write_map(path: &Path, width: u32, height: u32, tone: u8) {
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for _ in 0..width * height {
        pixels.extend_from_slice(&[tone, tone.saturating_add(4), tone, 255]);
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("the map's directory");
    }
    image::RgbaImage::from_raw(width, height, pixels)
        .expect("a map image")
        .save(path)
        .expect("the map file");
}

fn real_map(name: &str) -> (TempDir, PathBuf) {
    let directory = TempDir::new(name);
    let map = directory.path().join("dungeon.png");
    write_map(&map, 700, 700, 120);
    (directory, map)
}

#[test]
fn the_indicator_tracks_saved_and_published_state() {
    let (_directory, map) = real_map("glance");
    let mut app = App::new(args(Some(map)));

    // A real map with a session starts clean on disk and published to the
    // players: the indicator's two facts agree with the fields they read.
    assert_eq!(app.save_state(), GlanceState::Saved);
    assert_eq!(app.publish_state(), GlanceState::Live);

    // A finished stroke reaches the players and schedules the write: they
    // are current, the disk is not.
    app.set_tool(Tool::Reveal);
    app.cursor = Some(Point::new(350.0, 500.0));
    app.begin_stroke(BrushMode::Reveal);
    app.paint_to(Point::new(350.0, 500.0));
    app.end_stroke();
    assert_eq!(
        app.publish_state(),
        GlanceState::Live,
        "the stroke was published when it ended"
    );
    assert_eq!(
        app.save_state(),
        GlanceState::Unsaved,
        "the write is still pending"
    );

    // An explicit save catches the disk up.
    app.save_session();
    assert_eq!(app.save_state(), GlanceState::Saved);

    // A stroke still down has moved the working fog but not the players'
    // copy: the indicator must say so.
    app.cursor = Some(Point::new(100.0, 600.0));
    app.begin_stroke(BrushMode::Reveal);
    app.paint_to(Point::new(100.0, 600.0));
    assert_eq!(app.publish_state(), GlanceState::Stale);
    app.end_stroke();
    assert_eq!(app.publish_state(), GlanceState::Live);

    // A document that has never published says so instead of pretending.
    app.document.published_fog = None;
    assert_eq!(app.publish_state(), GlanceState::Off);
}

#[test]
fn the_brush_disc_is_true_scale_in_the_preview() {
    // Thirty texels is a radius in fog texels, so the brush paints a disc
    // sixty texels across. On seventy-point squares in the 49 point preview
    // the direction draws that is 42 points - 0.857 of a square, the size
    // it actually covers on the map, not the radius drawn as a diameter.
    let diameter = brush_disc_diameter(30.0, 70.0, 49.0);
    assert!(
        (diameter - 42.0).abs() < 1e-4,
        "30 on 70 is 42 points in a 49 point preview: {diameter}"
    );

    // A brush that reaches or passes the preview's edge is clamped to it;
    // the numeral below the tile still carries the true radius.
    assert!((brush_disc_diameter(35.0, 70.0, 49.0) - 49.0).abs() < 1e-4);
    assert!((brush_disc_diameter(70.0, 70.0, 49.0) - 49.0).abs() < 1e-4);
}
