//! What a bigger brush costs, measured on the paths the window drives.
//!
//! This is a benchmark, not a test of behaviour: it is `#[ignore]`d so the
//! ordinary suite does not depend on a GPU or on an idle machine, and it
//! prints its numbers rather than asserting them. Run it with
//!
//! ```text
//! cargo test --release -p pw-desktop --test brush_scaling -- --ignored --nocapture
//! ```
//!
//! The app is a headless `App`, so `Renderer::render` is the only GPU work
//! and the compositor is left out. Three paths are timed, because they fail
//! in different ways:
//!
//! * **one pointer report per frame**, a 50 map-pixel segment — the shape
//!   the crate-level benchmark has always measured, where the brush's cost
//!   is the disc's area;
//! * **a burst of reports within one frame**, which is what a high-rate
//!   mouse produces: hundreds of positions per frame, each a fraction of a
//!   pixel from the last. Painting one dab per report stamps a whole disc
//!   for every one of them; painting once per frame stamps the line they
//!   trace. This is the table that shows the freeze;
//! * **`end_stroke`**, because a stall on release is a stall.
//!
//! `App::paint_to` is the per-report path the window used to drive and
//! `App::paint_later` + `App::paint_pending` are the per-frame path it
//! drives now, so the same harness measures both.

use std::time::Instant;

use pw_core::brush::{Brush, BrushMode, FogPlane};
use pw_core::grid::GridSpec;
use pw_core::hlc::Hlc;
use pw_core::map::{AssetRef, Layer, LayerKind, MapDocument};
use pw_core::projection::Camera;
use pw_core::Point;
use pw_desktop::App;
use pw_render::gpu::{AssetImage, AssetSource, Renderer};
use pw_viewer::{ViewOptions, Viewer};

const SCREEN: (u32, u32) = (1920, 1080);
const MAP: (u32, u32) = (1400, 1000);
const RADII: [f32; 5] = [10.0, 20.0, 30.0, 60.0, 120.0];
const EVENTS: usize = 20;

fn device() -> (wgpu::Device, wgpu::Queue) {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        force_fallback_adapter: false,
        compatible_surface: None,
        apply_limit_buckets: false,
    }))
    .expect("a GPU adapter");
    pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("brush-scaling"),
        required_features: wgpu::Features::empty(),
        required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
        memory_hints: wgpu::MemoryHints::Performance,
        trace: wgpu::Trace::Off,
        experimental_features: wgpu::ExperimentalFeatures::default(),
    }))
    .expect("a device")
}

struct Src {
    map: AssetImage,
}

impl AssetSource for Src {
    fn pixels(&mut self, asset: &AssetRef) -> Option<AssetImage> {
        if asset.as_str() == "map" {
            return Some(self.map.clone());
        }
        None
    }
}

/// The map the report is about: 1400x1000, fog at one texel per pixel.
fn document(width: u32, height: u32) -> MapDocument {
    let mut document = MapDocument::new("Bench", GridSpec::new(70, width, height));
    document.layers.push(Layer::new(
        uuid::Uuid::new_v4(),
        "map",
        LayerKind::MapImage {
            asset: AssetRef::new("map"),
        },
    ));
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

fn mean(samples: &[f64]) -> f64 {
    samples.iter().sum::<f64>() / samples.len().max(1) as f64
}

fn p95(samples: &[f64]) -> f64 {
    let mut sorted = samples.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    sorted[((sorted.len().saturating_sub(1)) as f64 * 0.95).round() as usize]
}

fn max(samples: &[f64]) -> f64 {
    samples.iter().cloned().fold(0.0, f64::max)
}

/// The frame path: the draw list, the render, the poll, and the dirty
/// rectangles cleared exactly as the window clears them.
fn frame(
    renderer: &mut Renderer,
    device: &wgpu::Device,
    app: &mut App,
    image: &AssetImage,
    view: &wgpu::TextureView,
) -> f64 {
    let projection = pw_core::projection::Projection::new(
        Camera {
            center: Point::new(MAP.0 as f32 / 2.0, MAP.1 as f32 / 2.0),
            zoom: 1.0,
        },
        pw_core::projection::Viewport {
            width: SCREEN.0 as f32,
            height: SCREEN.1 as f32,
            device_pixel_ratio: 1.0,
        },
    );
    let viewer = Viewer::new(ViewOptions::default());
    let list = viewer.build(&app.document, &projection);
    let mut src = Src { map: image.clone() };
    let started = Instant::now();
    renderer.render(&list, view, &mut src).expect("a frame");
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    app.document.fog.clear_dirty();
    elapsed
}

/// A burst of pointer reports inside one frame, painted the way `before`
/// (one dab per report) or `after` (one segment per frame) does.
///
/// The reports are spread along a straight line; at a realistic report rate
/// consecutive ones are a fraction of a pixel apart, so every dab after the
/// first covers almost exactly the same cells as the one before it.
#[allow(clippy::too_many_arguments)]
fn burst(
    radius: f32,
    reports: usize,
    frames: usize,
    path: f32,
    before: bool,
    renderer: &mut Renderer,
    device: &wgpu::Device,
    image: &AssetImage,
    view: &wgpu::TextureView,
) {
    let mut app = app(document(MAP.0, MAP.1));
    app.brush = Brush::circle(radius);
    frame(renderer, device, &mut app, image, view);

    let from = Point::new(MAP.0 as f32 * 0.2, MAP.1 as f32 * 0.8);
    let to = Point::new(from.x + path, from.y - path);
    app.cursor = Some(from);
    app.begin_stroke(BrushMode::Reveal);
    // The press's dab is not part of the burst.
    if before {
        app.paint_to(from);
    }

    let mut paint = 0.0f64;
    let mut frames_ms = Vec::new();
    let mut painted_events = 0usize;
    for f in 0..frames {
        for r in 0..reports {
            let t = (f * reports + r + 1) as f32 / (frames * reports) as f32;
            let point = Point::new(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
            let started = Instant::now();
            if before {
                app.paint_to(point);
                painted_events += 1;
            } else {
                app.paint_later(point);
            }
            paint += started.elapsed().as_secs_f64() * 1000.0;
        }
        if !before {
            let started = Instant::now();
            app.paint_pending();
            paint += started.elapsed().as_secs_f64() * 1000.0;
            painted_events += 1;
        }
        frames_ms.push(frame(renderer, device, &mut app, image, view));
    }
    let started = Instant::now();
    app.end_stroke();
    let end = started.elapsed().as_secs_f64() * 1000.0;

    let per_frame_budget = 1.0 / 60.0 * 1000.0;
    eprintln!(
        "  radius {radius:>5.0} {}: {reports} reports/frame x {frames} frames ({:.0} px): \
         paint {paint:>8.2} ms total, {:.2} ms per painted event ({painted_events}), \
         frame mean {:.2} ms worst {:.2} ms, end {:.2} ms | \
         {:.1}% of 60 fps for the drag",
        if before { "before" } else { "after " },
        path * 2.0f32.sqrt(),
        paint / painted_events as f64,
        mean(&frames_ms),
        max(&frames_ms),
        end,
        paint / (frames as f64 * per_frame_budget) * 100.0,
    );
}

/// The stamping alone, and the whole `fog_edit::stroke` around it: the
/// difference is the undo filter (the cells that did not change are dropped)
/// and the document's revision.
fn parts(radius: f32) {
    let plane = FogPlane::new(MAP.0, MAP.1, MAP.0 as f32, MAP.1 as f32);
    let brush = Brush::circle(radius);
    let at = Hlc::new(2, 0, [0; 16]);
    let from = Point::new(MAP.0 as f32 * 0.5, MAP.1 as f32 * 0.5);
    let to = Point::new(from.x + 50.0, from.y);

    let mut doc = document(MAP.0, MAP.1);
    let started = Instant::now();
    let mut before = Vec::new();
    let changed = plane.stroke_tracked(
        &mut doc.fog,
        &[from, to],
        &brush,
        BrushMode::Reveal,
        at,
        &mut before,
    );
    let tracked = started.elapsed().as_secs_f64() * 1000.0;
    let recorded = before.len();

    let mut doc = document(MAP.0, MAP.1);
    let started = Instant::now();
    let edit = pw_core::fog_edit::stroke(
        &mut doc,
        &[from, to],
        &brush,
        BrushMode::Reveal,
        Hlc::new(2, 0, [0; 16]),
    );
    let whole = started.elapsed().as_secs_f64() * 1000.0;

    eprintln!(
        "  radius {radius:>5.0}: stamping {tracked:>7.2} ms | fog_edit::stroke (stamping + \
         undo filter + revision) {whole:>7.2} ms | {changed} cells changed, {recorded} \
         recorded, region {} cells",
        edit.region.cell_count(),
    );
}

#[test]
#[ignore]
fn a_bigger_brush_on_a_large_map() {
    let (device, queue) = device();
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("brush-scaling-target"),
        size: wgpu::Extent3d {
            width: SCREEN.0,
            height: SCREEN.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    let image = AssetImage {
        width: MAP.0,
        height: MAP.1,
        rgba: vec![128u8; (MAP.0 * MAP.1 * 4) as usize],
    };
    let (columns, rows) = document(MAP.0, MAP.1).fog_resolution();
    eprintln!("map {}x{}: fog {columns}x{rows} cells", MAP.0, MAP.1);

    eprintln!("one pointer report per frame, a 50-pixel segment ({EVENTS} of them):");
    for radius in RADII {
        let mut renderer = Renderer::new(
            device.clone(),
            queue.clone(),
            wgpu::TextureFormat::Rgba8Unorm,
        )
        .expect("a renderer");
        let mut app = app(document(MAP.0, MAP.1));
        app.brush = Brush::circle(radius);
        frame(&mut renderer, &device, &mut app, &image, &view);
        app.cursor = Some(Point::new(MAP.0 as f32 * 0.3, MAP.1 as f32 * 0.5));
        app.begin_stroke(BrushMode::Reveal);
        let mut paint = Vec::new();
        let mut frames = Vec::new();
        for event in 0..EVENTS {
            let point = Point::new(
                MAP.0 as f32 * 0.3 + 50.0 * (event + 1) as f32,
                MAP.1 as f32 * 0.5,
            );
            let started = Instant::now();
            app.paint_to(point);
            paint.push(started.elapsed().as_secs_f64() * 1000.0);
            frames.push(frame(&mut renderer, &device, &mut app, &image, &view));
        }
        let started = Instant::now();
        app.end_stroke();
        let end = started.elapsed().as_secs_f64() * 1000.0;
        eprintln!(
            "  radius {radius:>5.0}: paint mean {:>7.2} ms p95 {:>7.2} worst {:>7.2} | \
             frame mean {:>7.2} ms p95 {:>7.2} worst {:>7.2} | end_stroke {:>7.2} ms",
            mean(&paint),
            p95(&paint),
            max(&paint),
            mean(&frames),
            p95(&frames),
            max(&frames),
            end,
        );
    }

    eprintln!("sub-parts of one 50-pixel segment:");
    for radius in RADII {
        parts(radius);
    }

    // 8 kHz mouse, 60 fps: 133 reports arrive between two frames. 40 here,
    // so the dry run stays quick; the per-report saving is what matters.
    eprintln!("40 pointer reports per frame, 20 frames, a 300-pixel drag:");
    for radius in [10.0f32, 22.0, 30.0, 60.0, 120.0] {
        for before in [true, false] {
            let mut renderer = Renderer::new(
                device.clone(),
                queue.clone(),
                wgpu::TextureFormat::Rgba8Unorm,
            )
            .expect("a renderer");
            burst(
                radius,
                40,
                20,
                300.0,
                before,
                &mut renderer,
                &device,
                &image,
                &view,
            );
        }
    }
}
