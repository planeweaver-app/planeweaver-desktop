//! Rendering the players' view without a window.
//!
//! The desktop client creates its device from a window's surface. A cast has
//! no window at all, so the device is created without one - the same
//! `InstanceDescriptor::new_without_display_handle` path the renderer's tests
//! use. The rest is the production renderer: `pw_viewer` builds the draw list,
//! `pw_render` executes it, and `render_to_pixels` reads the frame back.
//!
//! The readback is the slow path on purpose. The tool does not animate: it
//! renders when the players' picture changes, so a 1280x720 readback every few
//! seconds costs nothing, and a frame that does not change is never rendered at
//! all.

use std::path::PathBuf;

use pw_core::map::MapDocument;
use pw_core::projection::{Camera, Projection, Viewport};
use pw_core::Point;
use pw_render::gpu::{AssetImage, Renderer};
use pw_viewer::{ViewOptions, Viewer};

use crate::source::Assets;

/// Something that turns a document into a tightly packed RGBA frame.
///
/// This is a trait so the decision "render or not" can be tested without a
/// GPU, and so the tool can be run on a machine with no adapter just far
/// enough to prove the pipeline's logic.
pub trait FrameProducer {
    /// The frame's size, in pixels.
    fn dimensions(&self) -> (u32, u32);

    /// Draw the players' view and return `width * height * 4` bytes.
    ///
    /// The document is mutable because the fog's dirty region is the
    /// renderer's to-do list: once a frame that drew the fog has been read
    /// back, the region is cleared. Leaving it set would rebuild the same
    /// texture region on every later frame.
    fn frame(&mut self, document: &mut MapDocument) -> Result<Vec<u8>, String>;
}

/// A [`FrameProducer`] on this machine's GPU.
pub struct GpuProducer {
    renderer: Renderer,
    width: u32,
    height: u32,
    assets: Assets,
    description: String,
}

impl GpuProducer {
    /// Create a headless device and a renderer for frames of this size.
    pub fn new(
        width: u32,
        height: u32,
        map: AssetImage,
        directory: Option<PathBuf>,
    ) -> Result<Self, String> {
        let (device, queue, description) = device()?;
        let renderer = Renderer::new(device, queue, wgpu::TextureFormat::Rgba8Unorm)
            .map_err(|error| format!("the renderer: {error}"))?;
        Ok(Self {
            renderer,
            width,
            height,
            assets: Assets::new(map, directory),
            description,
        })
    }

    /// Which adapter is drawing, so a report says whether that was a GPU.
    pub fn description(&self) -> &str {
        &self.description
    }
}

impl FrameProducer for GpuProducer {
    fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    fn frame(&mut self, document: &mut MapDocument) -> Result<Vec<u8>, String> {
        let (width, height) = (self.width, self.height);
        let (map_width, map_height) = document.size();
        // Show the whole map, as the projector's first job is to show the map
        // rather than a crop of its middle. The 0.98 is the desktop client's
        // own margin, so the two pictures frame the map the same way.
        let zoom =
            ((width as f32 / map_width).min(height as f32 / map_height) * 0.98).clamp(0.02, 16.0);
        let projection = Projection::new(
            Camera {
                center: Point::new(map_width / 2.0, map_height / 2.0),
                zoom,
            },
            Viewport {
                width: width as f32,
                height: height as f32,
                device_pixel_ratio: 1.0,
            },
        );
        // The player view, by name: it is the only view this tool may build.
        let viewer = Viewer::new(ViewOptions {
            player_view: true,
            ..Default::default()
        });
        let list = viewer.build(document, &projection);
        let pixels = self
            .renderer
            .render_to_pixels(&list, width, height, &mut self.assets)
            .map_err(|error| format!("the frame: {error}"))?;
        if list
            .items
            .iter()
            .any(|item| matches!(item, pw_viewer::DrawItem::Fog { .. }))
        {
            document.fog.clear_dirty();
        }
        Ok(pixels)
    }
}

/// Create a device with no surface. The adapter is reported because who draws
/// matters: a software rasteriser at 1280x720 is a different tool.
fn device() -> Result<(wgpu::Device, wgpu::Queue, String), String> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        force_fallback_adapter: false,
        compatible_surface: None,
        apply_limit_buckets: false,
    }))
    .map_err(|error| format!("no GPU adapter for a headless render: {error}"))?;
    let info = adapter.get_info();
    let description = format!("{} ({:?}, {:?})", info.name, info.backend, info.device_type);
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("planeweaver-cast"),
        required_features: wgpu::Features::empty(),
        required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
        memory_hints: wgpu::MemoryHints::Performance,
        trace: wgpu::Trace::Off,
        experimental_features: wgpu::ExperimentalFeatures::default(),
    }))
    .map_err(|error| format!("a device: {error}"))?;
    Ok((device, queue, description))
}

/// Write a frame to a PNG.
///
/// This is how the picture is proved without a person in front of the
/// television: the PNG is the same pixels the receiver is sent.
pub fn write_png(
    path: &std::path::Path,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<(), String> {
    let expected = (width as usize) * (height as usize) * 4;
    if rgba.len() != expected {
        return Err(format!(
            "a {width}x{height} frame is {expected} bytes, not {}",
            rgba.len()
        ));
    }
    let image = image::RgbaImage::from_raw(width, height, rgba.to_vec())
        .ok_or_else(|| "the frame does not fit the image".to_string())?;
    image
        .save(path)
        .map_err(|error| format!("{}: {error}", path.display()))
}

/// A frame of solid colour, for tests and for the no-adapter path.
pub struct SolidProducer {
    width: u32,
    height: u32,
    color: [u8; 4],
    renders: u64,
}

impl SolidProducer {
    pub fn new(width: u32, height: u32, color: [u8; 4]) -> Self {
        Self {
            width,
            height,
            color,
            renders: 0,
        }
    }

    pub fn renders(&self) -> u64 {
        self.renders
    }
}

impl FrameProducer for SolidProducer {
    fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    fn frame(&mut self, _document: &mut MapDocument) -> Result<Vec<u8>, String> {
        self.renders += 1;
        let mut pixels = vec![0u8; (self.width * self.height * 4) as usize];
        for pixel in pixels.chunks_mut(4) {
            pixel.copy_from_slice(&self.color);
        }
        Ok(pixels)
    }
}
