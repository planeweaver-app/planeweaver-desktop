//! What the largest brushes cost on the paths a drag drives, with no window.
//!
//! This is a benchmark, not a behaviour test: it is `#[ignore]`d and prints
//! numbers instead of asserting them. Run it with
//!
//! ```text
//! cargo test --release -p pw-desktop --test large_brush -- --ignored --nocapture
//! ```
//!
//! The map is the 2100x1400 proof map, the fog is at its recommended
//! 2100x1400, and the drag is a 5-pixel segment per frame at 125 reports a
//! second, which is the coalesced path `App::paint_later`/`paint_pending`
//! takes. The same document and camera are used for every radius, so the
//! only variable is the brush.

use std::time::Instant;

use pw_core::brush::{Brush, BrushMode};
use pw_core::grid::GridSpec;
use pw_core::hlc::Hlc;
use pw_core::map::{AssetRef, Layer, LayerKind, MapDocument};
use pw_core::projection::Camera;
use pw_core::Point;
use pw_desktop::App;

const MAP: (u32, u32) = (2100, 1400);
const RADII: [f32; 3] = [32.0, 128.0, 512.0];
const FRAMES: usize = 180;
const STEP: f32 = 5.0;

fn document(width: u32, height: u32) -> MapDocument {
    let mut document = MapDocument::new("Bench", GridSpec::new(70, width, height));
    document.layers.push(Layer::new(
        uuid::Uuid::new_v4(),
        "map",
        LayerKind::MapImage {
            asset: AssetRef::new("map"),
        },
    ));
    let (columns, rows) = document.fog_resolution();
    let at = Hlc::new(1, 0, [0; 16]);
    // A quarter explored, so the brush also crosses fog that is already in
    // the target state.
    for y in 0..rows / 2 {
        for x in 0..columns / 2 {
            document.fog.reveal(pw_core::grid::Cell::new(x, y), at);
        }
    }
    document.fog.clear_dirty();
    document
}

fn app(document: MapDocument) -> App {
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
    app.camera = Camera {
        center: Point::new(MAP.0 as f32 / 2.0, MAP.1 as f32 / 2.0),
        zoom: 1.0,
    };
    app.document = document;
    app
}

fn percentile(samples: &mut [f64], p: f64) -> f64 {
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap());
    samples[((samples.len() - 1) as f64 * p).round() as usize]
}

#[test]
#[ignore]
fn a_cap_sized_brush_on_the_proof_map() {
    eprintln!(
        "map {}x{}, fog {:?}, {} frames of a {} px segment at 125 reports/s",
        MAP.0,
        MAP.1,
        document(MAP.0, MAP.1).fog_resolution(),
        FRAMES,
        STEP
    );
    for radius in RADII {
        let mut app = app(document(MAP.0, MAP.1));
        app.brush = Brush::circle(radius);
        let from = Point::new(MAP.0 as f32 * 0.2, MAP.1 as f32 * 0.75);
        app.cursor = Some(from);
        app.begin_stroke(BrushMode::Reveal);

        let mut edits = Vec::with_capacity(FRAMES);
        for frame in 0..FRAMES {
            // A slow diagonal, so the stroke stays on the map and every
            // frame advances by one 5-pixel report.
            let t = frame as f32;
            let point = Point::new(from.x + STEP * t * 0.7, from.y - STEP * t * 0.7);
            app.paint_later(point);
            let started = Instant::now();
            app.paint_pending();
            edits.push(started.elapsed().as_secs_f64() * 1000.0);
        }
        let started = Instant::now();
        app.end_stroke();
        let end = started.elapsed().as_secs_f64() * 1000.0;

        eprintln!(
            "  radius {radius:>5.0}: edit p50 {:>8.2} ms p95 {:>8.2} mean {:>8.2} | \
             end_stroke {:>7.2} ms",
            percentile(&mut edits.clone(), 0.5),
            percentile(&mut edits.clone(), 0.95),
            edits.iter().sum::<f64>() / edits.len() as f64,
            end
        );
    }
}
