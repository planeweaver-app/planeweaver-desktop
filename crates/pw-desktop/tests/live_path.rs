//! The blocks on the live path: the players' first copy, a publish, a
//! whole-map fog edit, the deferred session write, and a player render.
//!
//! Benchmark, not a test: `#[ignore]`d, prints numbers, asserts nothing.
//!
//! ```text
//! cargo test --release -p pw-desktop --test live_path -- --ignored --nocapture
//! ```

use std::time::Instant;

use pw_core::brush::{Brush, BrushMode};
use pw_core::fog::{recommended_resolution, EdgeSmoothing, FogTexture};
use pw_core::grid::GridSpec;
use pw_core::hlc::Hlc;
use pw_core::map::{AssetRef, Layer, LayerKind, MapDocument};
use pw_core::Point;
use pw_desktop::{App, Args, Tool};
use pw_render::gpu::{AssetImage, AssetSource, Renderer};
use pw_viewer::{ViewOptions, Viewer};

const MAP: (u32, u32) = (7000, 7000);
const PLAYER_SIZE: (u32, u32) = (1080, 1920);

fn args() -> Args {
    Args {
        image: None,
        grid: 70,
        maps: Vec::new(),
        player_view: false,
        player_window: true,
        token_image: None,
        list_displays: false,
        capture: None,
        dump: None,
        list_extensions: None,
    }
}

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

fn app_with(document: MapDocument) -> App {
    let mut app = App::new(args());
    app.document = document;
    app.player_document = app.document.clone();
    app.publish_to_players();
    app
}

fn ms(started: Instant) -> f64 {
    started.elapsed().as_secs_f64() * 1000.0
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
        label: Some("live-path"),
        required_features: wgpu::Features::empty(),
        required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
        memory_hints: wgpu::MemoryHints::Performance,
        trace: wgpu::Trace::Off,
        experimental_features: wgpu::ExperimentalFeatures::default(),
    }))
    .expect("a device")
}

#[test]
#[ignore]
fn the_live_path_blocks() {
    let at = Hlc::new(1, 0, [0; 16]);
    let (columns, rows) = recommended_resolution(MAP.0, MAP.1);
    eprintln!("map {}x{}, fog {columns}x{rows}", MAP.0, MAP.1);

    // The first players' copy: the document clone, then from_published.
    {
        let mut document = document(MAP.0, MAP.1);
        // A painting session with an undo stack like a real one.
        let brush = Brush::circle(256.0);
        let from = Point::new(MAP.0 as f32 * 0.2, MAP.1 as f32 * 0.5);
        for i in 0..16 {
            let at = Hlc::new(i + 2, 0, [0; 16]);
            pw_core::fog_edit::stroke(
                &mut document,
                &[
                    Point::new(from.x + i as f32 * 40.0, from.y),
                    Point::new(from.x + i as f32 * 40.0 + 250.0, from.y),
                ],
                &brush,
                BrushMode::Reveal,
                at,
            );
        }
        document.publish_fog();
        document.publish_tokens();
        eprintln!(
            "  undo entries {}, undo cells {}",
            document.fog.undo_stack().len(),
            document
                .fog
                .undo_stack()
                .iter()
                .map(|edit| edit.cells.len())
                .sum::<usize>()
        );
        let started = Instant::now();
        std::hint::black_box(document.clone());
        eprintln!("  document.clone(): {:.1} ms", ms(started));

        let mut app = app_with(document);
        let started = Instant::now();
        app.prepare_player_document();
        eprintln!("  prepare_player_document: {:.1} ms", ms(started));
    }

    // The whole-map reveal and shroud.
    {
        let mut app = app_with(document(MAP.0, MAP.1));
        app.set_tool(Tool::Reveal);
        let started = Instant::now();
        app.whole_map();
        eprintln!(
            "  whole_map reveal ({columns}x{rows}): {:.1} ms",
            ms(started)
        );
        app.set_tool(Tool::Shroud);
        let started = Instant::now();
        app.whole_map();
        eprintln!(
            "  whole_map shroud ({columns}x{rows}): {:.1} ms",
            ms(started)
        );
    }

    // A small stroke end with the player window open.
    {
        let mut app = app_with(document(MAP.0, MAP.1));
        app.set_tool(Tool::Reveal);
        app.cursor = Some(Point::new(MAP.0 as f32 * 0.5, MAP.1 as f32 * 0.5));
        app.begin_stroke(BrushMode::Reveal);
        app.paint_to(Point::new(MAP.0 as f32 * 0.5 + 200.0, MAP.1 as f32 * 0.5));
        let started = Instant::now();
        app.end_stroke();
        eprintln!("  end_stroke + publish (small): {:.1} ms", ms(started));
    }

    // The deferred save.
    {
        let mut document = document(MAP.0, MAP.1);
        let (cols, rows) = document.fog_resolution();
        document.fog.reveal_all(at);
        document.touch(at);
        document.publish_fog();
        let mut app = App::new(args());
        app.document = document;
        app.session = Some(std::path::PathBuf::from(
            "/tmp/opencode/pw-live/bench-save.planeweaver.json",
        ));
        let started = Instant::now();
        app.save_session();
        eprintln!(
            "  save_session ({cols}x{rows}, {} chunks): {:.1} ms",
            app.document.fog.chunk_count(),
            ms(started)
        );
        let bytes = std::fs::metadata("/tmp/opencode/pw-live/bench-save.planeweaver.json")
            .map(|m| m.len())
            .unwrap_or(0);
        eprintln!(
            "  session bytes: {:.1} MiB",
            bytes as f64 / (1024.0 * 1024.0)
        );
    }

    // A player render at the second output's size, and again after a
    // viewport move with no fog change.
    let (device, queue) = device();
    let image = AssetImage {
        width: MAP.0,
        height: MAP.1,
        rgba: vec![128u8; (MAP.0 * MAP.1 * 4) as usize],
    };
    let mut doc = document(MAP.0, MAP.1);
    doc.fog.reveal_all(at);
    doc.publish_fog();
    doc.publish_tokens();
    let player_view = doc.player_view();
    for (width, height) in [PLAYER_SIZE, (3840, 2160)] {
        let mut renderer = Renderer::new(
            device.clone(),
            queue.clone(),
            wgpu::TextureFormat::Rgba8Unorm,
        )
        .expect("a renderer");
        let camera = pw_core::player_view::PlayerCamera::from_view(
            &player_view,
            doc.size(),
            width as f32 / height as f32,
        );
        let projection = pw_desktop::player_projection(&camera, width as f32, height as f32, 1.0);
        let mut src = Src { map: image.clone() };
        let viewer = Viewer::new(ViewOptions {
            player_view: true,
            ..Default::default()
        });
        let list = viewer.build(&doc, &projection);
        let started = Instant::now();
        renderer
            .render_to_pixels(&list, width, height, &mut src)
            .expect("a player frame");
        eprintln!(
            "  player first frame {width}x{height}: {:.1} ms",
            ms(started)
        );
        doc.fog.clear_dirty();
        let list = viewer.build(&doc, &projection);
        let started = Instant::now();
        renderer
            .render_to_pixels(&list, width, height, &mut src)
            .expect("a player frame");
        eprintln!(
            "  player viewport frame {width}x{height}: {:.1} ms",
            ms(started)
        );
    }

    // The raw texture rebuild a first frame or whole-map edit pays.
    let mut doc = document(MAP.0, MAP.1);
    doc.fog.reveal_all(at);
    doc.fog.mark_all_changed();
    let started = Instant::now();
    let _texture = FogTexture::new(&doc.fog, EdgeSmoothing::Full);
    eprintln!(
        "  FogTexture::new whole {columns}x{rows}: {:.1} ms",
        ms(started)
    );
}
