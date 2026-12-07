//! The cost of painting the fog on a large map, measured on the real path.
//!
//! This is a benchmark, not a test of behaviour: it is `#[ignore]`d so the
//! ordinary suite does not depend on a GPU or on the machine being idle, and
//! it prints its numbers rather than asserting them. Run it with
//!
//! ```text
//! cargo test --release -p pw-desktop --test painting_performance -- --ignored --nocapture
//! ```
//!
//! It drives the same functions the window drives — `fog_edit::stroke` for
//! an event, `Viewer::build` for the draw list, and `Renderer::render` into
//! a 1920x1080 target — so the only thing it leaves out is the compositor's
//! presentation. The window's own host must clear the fog's dirty
//! rectangles after a frame that uploaded them; this does the same, which
//! is what keeps a stroke's cost proportional to the brush instead of to
//! its bounding box.
//!
//! # What it found
//!
//! Measured on an AMD RX 6700 XT (Vulkan):
//!
//! * before this benchmark existed: a diagonal stroke's dirty region was
//!   never cleared, so every frame rebuilt and uploaded the whole stroke's
//!   bounding box — 238.8 ms during the drag and 235.4 ms on every frame
//!   afterwards. The 2100x1400 map copied into the frame cost another
//!   0.7-0.8 ms, and publishing to the player window rebuilt sixteen
//!   million cells one at a time (755.7 ms at each stroke end).
//! * after the caller started clearing the region: the same drag averages
//!   0.4 ms a frame (worst under 1 ms), the map is shared instead of
//!   copied, and a publish materialises the snapshot in about 2 ms and
//!   updates only the changed region.
//! * after the fog started reporting **disjoint rectangles**: one coalesced
//!   pointer event spanning 5%..95% of a 4096x4096 fog changes 40,227 cells,
//!   touches a 1,144,648-cell band and reports 30 rectangles. Rebuilding
//!   and uploading it as the old single union rectangle (14,546,596 cells)
//!   costs 213 ms; the regional path costs 18 ms, and the real
//!   `Renderer::render` frame is 20.5 ms. On a 2100x1400 fog the same event
//!   is 39 ms as one rectangle against 4.0 ms regionally (real frame
//!   4.9 ms). The cost now follows the brush's band across the map instead
//!   of the map's bounding box.
//!
//! The before number is measured by rebuilding the union with the same
//! `FogTexture::update` and uploading it with the same `write_texture` the
//! old `prepare_fog` used. The after number repeats that, step for step,
//! with one rebuild and one upload per band; the line after it goes through
//! `Renderer::render` itself.

use std::time::Instant;

use pw_core::brush::{Brush, BrushMode};
use pw_core::fog::{recommended_resolution, CellRegion, EdgeSmoothing, FogTexture};
use pw_core::grid::GridSpec;
use pw_core::hlc::Hlc;
use pw_core::map::{AssetRef, Layer, LayerKind, MapDocument};
use pw_core::projection::{Camera, Projection, Viewport};
use pw_core::Point;
use pw_render::gpu::{AssetImage, AssetSource, Renderer};
use pw_viewer::{ViewOptions, Viewer};

const SCREEN: (u32, u32) = (1920, 1080);

/// How many times the coalesced flick's fog rebuild is timed.
///
/// The update is deterministic and recomputes every cell of a region whether
/// or not it changed, so repeating it measures the same work on the same
/// grid. One sample of a millisecond-scale number is noise.
const FLICK_SAMPLES: usize = 5;

/// A device with no surface: the renderer and the uploads are the same.
fn device() -> (wgpu::Device, wgpu::Queue) {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        force_fallback_adapter: false,
        compatible_surface: None,
        apply_limit_buckets: false,
    }))
    .expect("a GPU adapter");
    eprintln!("adapter: {:?}", adapter.get_info());
    pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("painting-performance"),
        required_features: wgpu::Features::empty(),
        required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
        memory_hints: wgpu::MemoryHints::Performance,
        trace: wgpu::Trace::Off,
        experimental_features: wgpu::ExperimentalFeatures::default(),
    }))
    .expect("a device")
}

/// The assets: the map is handed over once, when the texture is uploaded.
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

fn document(width: u32, height: u32) -> MapDocument {
    let mut document = MapDocument::new("Bench", GridSpec::new(70, width, height));
    document.layers.push(Layer::new(
        uuid::Uuid::new_v4(),
        "map",
        LayerKind::MapImage {
            asset: AssetRef::new("map"),
        },
    ));
    // A quarter explored, so the fog is not all-default.
    let (columns, rows) = document.fog_resolution();
    let at = Hlc::new(1, 0, [0; 16]);
    for y in 0..rows / 2 {
        for x in 0..columns / 2 {
            document.fog.reveal(pw_core::grid::Cell::new(x, y), at);
        }
    }
    document.fog.clear_dirty();
    document
}

fn mean(samples: &[f64]) -> f64 {
    samples.iter().sum::<f64>() / samples.len() as f64
}

fn percentile(samples: &mut [f64], p: f64) -> f64 {
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap());
    samples[((samples.len() - 1) as f64 * p).round() as usize]
}

fn projection(width: u32, height: u32, zoom: f32) -> Projection {
    Projection::new(
        Camera {
            center: Point::new(width as f32 / 2.0, height as f32 / 2.0),
            zoom,
        },
        Viewport {
            width: SCREEN.0 as f32,
            height: SCREEN.1 as f32,
            device_pixel_ratio: 1.0,
        },
    )
}

/// Upload one rectangle of a smoothed fog texture, as the renderer does.
///
/// `scratch` is reused between uploads, like the renderer's patch buffer.
fn upload_region(
    queue: &wgpu::Queue,
    target: &wgpu::Texture,
    scratch: &mut Vec<u8>,
    bytes: &[u8],
    columns: u32,
    region: CellRegion,
) {
    let width = region.max_x - region.min_x + 1;
    let height = region.max_y - region.min_y + 1;
    scratch.clear();
    scratch.reserve((width * height) as usize);
    for y in region.min_y..=region.max_y {
        let start = (y * columns + region.min_x) as usize;
        scratch.extend_from_slice(&bytes[start..start + width as usize]);
    }
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: target,
            mip_level: 0,
            origin: wgpu::Origin3d {
                x: region.min_x,
                y: region.min_y,
                z: 0,
            },
            aspect: wgpu::TextureAspect::All,
        },
        scratch,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
}

#[test]
#[ignore]
fn painting_a_large_map() {
    let (device, queue) = device();
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("painting-performance-target"),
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

    // The map asset: 2100x1400, the size the user's map has. It is handed
    // over once, when the texture is uploaded.
    let image = AssetImage {
        width: 2100,
        height: 1400,
        rgba: vec![128u8; (2100 * 1400 * 4) as usize],
    };
    let copy_started = Instant::now();
    std::hint::black_box(image.clone());
    eprintln!(
        "map asset 2100x1400 ({} bytes): a full copy costs {:.3} ms; the app now shares it",
        image.rgba.len(),
        copy_started.elapsed().as_secs_f64() * 1000.0
    );

    for (width, height) in [(2100u32, 1400u32), (7000u32, 7000u32)] {
        let mut document = document(width, height);
        let (columns, rows) = recommended_resolution(width, height);
        eprintln!(
            "map {width}x{height}: fog {columns}x{rows} = {} cells",
            columns as u64 * rows as u64
        );

        let mut renderer = Renderer::new(
            device.clone(),
            queue.clone(),
            wgpu::TextureFormat::Rgba8Unorm,
        )
        .expect("a renderer");
        let brush = Brush::circle(columns as f32 / 64.0);
        let projection = projection(width, height, 1.0);

        // The first frame builds the whole smoothed texture.
        let started = Instant::now();
        {
            let viewer = Viewer::new(ViewOptions::default());
            let list = viewer.build(&document, &projection);
            let mut src = Src { map: image.clone() };
            renderer.render(&list, &view, &mut src).expect("a frame");
            device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        }
        eprintln!(
            "  first frame (full texture build and upload): {:.1} ms",
            started.elapsed().as_secs_f64() * 1000.0
        );
        document.fog.clear_dirty();

        // A diagonal drag across the map, one pointer event per frame.
        let events = 200usize;
        let mut edit_ms = Vec::new();
        let mut render_ms = Vec::new();
        let mut previous = Point::new(width as f32 * 0.1, height as f32 * 0.1);
        for event in 0..events {
            let point = Point::new(
                width as f32 * (0.1 + 0.8 * event as f32 / events as f32),
                height as f32 * (0.1 + 0.8 * event as f32 / events as f32),
            );
            let started = Instant::now();
            pw_core::fog_edit::stroke(
                &mut document,
                &[previous, point],
                &brush,
                BrushMode::Reveal,
                Hlc::new(event as u64 + 2, 0, [0; 16]),
            );
            edit_ms.push(started.elapsed().as_secs_f64() * 1000.0);
            previous = point;

            let viewer = Viewer::new(ViewOptions::default());
            let list = viewer.build(&document, &projection);
            let mut src = Src { map: image.clone() };
            let started = Instant::now();
            renderer.render(&list, &view, &mut src).expect("a frame");
            render_ms.push(started.elapsed().as_secs_f64() * 1000.0);
            device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            document.fog.clear_dirty();
        }
        let mut worst = render_ms.clone();
        eprintln!(
            "  diagonal drag, {events} events:\n    edit mean {:.2} ms p95 {:.2}\n    \
             frame mean {:.2} ms p95 {:.2}, worst {:.2}",
            mean(&edit_ms),
            percentile(&mut edit_ms.clone(), 0.95),
            mean(&render_ms),
            percentile(&mut worst, 0.95),
            render_ms.iter().cloned().fold(0.0, f64::max)
        );

        // What the old host paid forever: the union of the whole stroke's
        // cells, rebuilt and uploaded again on every frame because it was
        // never cleared.
        let whole = pw_core::fog::CellRegion {
            min_x: 0,
            min_y: 0,
            max_x: columns - 1,
            max_y: rows - 1,
        };
        let mut texture = FogTexture::new(&document.fog, EdgeSmoothing::Full);
        let started = Instant::now();
        texture.update(&document.fog, whole);
        eprintln!(
            "  one frame rebuilding a whole-map dirty region: {:.1} ms",
            started.elapsed().as_secs_f64() * 1000.0
        );

        // One coalesced pointer event spanning most of the map. The
        // compositor delivers a fast flick as one motion, and the stroke
        // stamps continuously along it, so the cells touched are a
        // diagonal band while their bounding box is nearly the map.
        //
        // The grid now reports the banded rectangles; the renderer
        // uploads each. The number to compare against is the old single
        // union rectangle, rebuilt and uploaded in one piece.
        let fog_target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("painting-performance-fog"),
            size: wgpu::Extent3d {
                width: columns,
                height: rows,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });

        document.fog.clear_dirty();
        let started = Instant::now();
        let flick = pw_core::fog_edit::stroke(
            &mut document,
            &[
                Point::new(width as f32 * 0.05, height as f32 * 0.05),
                Point::new(width as f32 * 0.95, height as f32 * 0.95),
            ],
            &brush,
            BrushMode::Reveal,
            Hlc::new(events as u64 + 2, 0, [0; 16]),
        );
        let flick_edit_ms = started.elapsed().as_secs_f64() * 1000.0;
        let regions: Vec<CellRegion> = document.fog.dirty_regions().collect();
        let union = document
            .fog
            .dirty_region()
            .expect("the flick changed cells");
        let covered: u64 = regions.iter().map(CellRegion::cell_count).sum();
        eprintln!(
            "  coalesced flick 5%..95% ({} cells changed): edit {:.1} ms, {} rectangles \
             covering {covered} cells of {} (the single union rect is {} cells)",
            flick.changed,
            flick_edit_ms,
            regions.len(),
            document.fog.cell_count(),
            union.cell_count()
        );

        // Before: one rectangle for the whole event, rebuilt and uploaded
        // in one piece. This is the old `prepare_fog` step for step.
        let mut old_texture = texture.clone();
        let mut old_samples = Vec::new();
        let mut scratch = Vec::new();
        let (old_columns, _) = old_texture.size();
        for _ in 0..FLICK_SAMPLES {
            let started = Instant::now();
            old_texture.update(&document.fog, union);
            upload_region(
                &queue,
                &fog_target,
                &mut scratch,
                old_texture.bytes(),
                old_columns,
                union,
            );
            device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            old_samples.push(started.elapsed().as_secs_f64() * 1000.0);
        }

        // After: the disjoint banded rectangles, each rebuilt and uploaded
        // on its own.
        let mut new_texture = texture;
        let mut new_samples = Vec::new();
        let (new_columns, _) = new_texture.size();
        for _ in 0..FLICK_SAMPLES {
            let started = Instant::now();
            new_texture.update_regions(&document.fog, regions.iter().copied());
            for region in &regions {
                upload_region(
                    &queue,
                    &fog_target,
                    &mut scratch,
                    new_texture.bytes(),
                    new_columns,
                    new_texture.affected_region(*region),
                );
            }
            device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            new_samples.push(started.elapsed().as_secs_f64() * 1000.0);
        }
        eprintln!(
            "    fog rebuild+upload, single union rect (before): {:.1} ms",
            mean(&old_samples)
        );
        eprintln!(
            "    fog rebuild+upload, {} regional uploads (after): {:.2} ms",
            regions.len(),
            mean(&new_samples)
        );

        // And the real shipping path: the same event through the same
        // Viewer::build and Renderer::render the window calls.
        {
            let viewer = Viewer::new(ViewOptions::default());
            let list = viewer.build(&document, &projection);
            let mut src = Src { map: image.clone() };
            let started = Instant::now();
            renderer.render(&list, &view, &mut src).expect("a frame");
            device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            eprintln!(
                "    Renderer::render, same event, real path: {:.1} ms",
                started.elapsed().as_secs_f64() * 1000.0
            );
            document.fog.clear_dirty();
        }

        // The player's publish path at this size.
        document.publish_fog();
        let snapshot = document.published_fog().expect("published").clone();
        let started = Instant::now();
        let mut player = pw_core::fog::FogGrid::from_published(&snapshot);
        eprintln!(
            "  publish materialise: {:.2} ms",
            started.elapsed().as_secs_f64() * 1000.0
        );
        let started = Instant::now();
        let region = player.apply_published(&snapshot, &snapshot);
        eprintln!(
            "  publish with no change: {:.3} ms (region {region:?})",
            started.elapsed().as_secs_f64() * 1000.0
        );
    }
}
