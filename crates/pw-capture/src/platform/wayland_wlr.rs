//! Wayland capture through `zwlr_screencopy_manager_v1`.
//!
//! This is the **tier 2** Wayland path: it works on wlroots-based
//! compositors (Sway, Hyprland, river, niri) *without* a consent dialog,
//! because the protocol is implemented by the compositor itself rather than
//! by a desktop portal.
//!
//! It does not work on GNOME or KDE Plasma, which do not implement the
//! protocol at all. That is why the portal is the portable path: on a GNOME
//! or KDE session the portal path is the one that works, and on an wlroots
//! session both work but this one is quieter.
//!
//! The protocol is small:
//!
//! 1. `zwlr_screencopy_manager_v1.capture_output(output, overlay_cursor)`,
//!    or `capture_output_region` for a sub-rectangle.
//! 2. The compositor answers with a `zwlr_screencopy_frame`.
//! 3. The client creates a `wl_shm` buffer and asks the frame to copy into
//!    it with `copy()`.
//! 4. The frame signals `buffer_done` and `frame_done`.
//!
//! Constraints worth knowing before promising anything:
//!
//! * The protocol only captures *outputs*, so a window-level capture is not
//!   available through it.
//! * Some compositors refuse to capture an output that is not visible or
//!   that is fully occluded.
//! * A `wl_shm` buffer is limited by the maximum shared-memory segment size,
//!   so a 4K frame may need tiled or `dmabuf` buffers instead.
//!
//! Compositors that also ship a command-line equivalent of the same
//! capability are worth remembering as a fallback: **niri** has
//! `niri msg screencopy`, and **Hyprland** has a `hyprctl` screencopy
//! request. Those are compositor IPC rather than the standard protocol, so
//! they are a separate, lower-priority backend rather than part of this one.
//!
//! # Why this backend is what actually works on niri
//!
//! The portal path reaches the portal on niri (version 5), and `Start`
//! returns a real monitor geometry, but the PipeWire node behind it is
//! **DMA-BUF only**: its `NodeInfo` advertises `EnumFormat`/`Format` and no
//! `Buffers` parameter, so a client cannot ask for `MemFd` (the producer
//! answers `error alloc buffers: Argumento inválido`), and the DMA-BUF fd
//! cannot be mapped (`mmap` returns `EPERM`). A plain PipeWire consumer
//! therefore cannot turn that stream into pixels without a GPU downloader.
//!
//! niri also advertises `zwlr_screencopy_manager_v1` v3, which copies into a
//! client-owned `wl_shm` buffer. That is CPU-readable, so this backend is the
//! one that produces real frames on this machine. It is also the tier the
//! registry prefers, so the application reaches it without a portal dialog.

use std::collections::HashMap;
use std::fs::File;
use std::os::fd::AsFd;
use std::time::{Duration, Instant};

use memmap2::MmapMut;
use wayland_client::{
    delegate_noop,
    globals::{registry_queue_init, GlobalListContents},
    protocol::{wl_buffer, wl_output, wl_registry, wl_shm, wl_shm_pool},
    Connection, Dispatch, QueueHandle, WEnum,
};
use wayland_protocols_wlr::screencopy::v1::client::{
    zwlr_screencopy_frame_v1::{self, ZwlrScreencopyFrameV1},
    zwlr_screencopy_manager_v1::ZwlrScreencopyManagerV1,
};

use super::wayland_outputs;
use crate::{Capabilities, CaptureBackend, CaptureError, CapturedFrame, Display, DisplayId};

/// How long the compositor may take to hand back a copied frame.
const DEFAULT_FRAME_TIMEOUT: Duration = Duration::from_secs(5);
const CAPTURE_TIMEOUT_ENV: &str = "PLANEWEAVER_CAPTURE_TIMEOUT_MS";

/// The wlroots screencopy backend.
pub struct WaylandWlrBackend;

impl WaylandWlrBackend {
    pub fn new() -> Self {
        Self
    }
}

impl Default for WaylandWlrBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl CaptureBackend for WaylandWlrBackend {
    fn name(&self) -> &'static str {
        "wayland-wlr-screencopy"
    }

    fn probe(&self) -> Result<Capabilities, CaptureError> {
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            if std::env::var("WAYLAND_DISPLAY").is_err() {
                return Err(CaptureError::NotSupported);
            }
            // A compositor that does not implement the protocol does not
            // advertise the global. Binding it would be the stronger check,
            // but the registry's list is enough to skip an absent protocol
            // and does not create a manager object we would have to destroy.
            if !wayland_outputs::is_advertised("zwlr_screencopy_manager_v1")? {
                return Err(CaptureError::NotSupported);
            }
            Ok(Capabilities {
                can_capture: true,
                can_capture_multiple: true,
                captures_cursor: true,
                // No portal, therefore no consent dialog.
                requires_user_consent: false,
            })
        }
        #[cfg(not(all(unix, not(target_os = "macos"))))]
        {
            Err(CaptureError::NotSupported)
        }
    }

    fn displays(&self) -> Result<Vec<Display>, CaptureError> {
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            wayland_outputs::enumerate()
        }
        #[cfg(not(all(unix, not(target_os = "macos"))))]
        {
            Err(CaptureError::NotSupported)
        }
    }

    fn capture(&self, display: DisplayId) -> Result<CapturedFrame, CaptureError> {
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            capture_frame(display)
        }
        #[cfg(not(all(unix, not(target_os = "macos"))))]
        {
            let _ = display;
            Err(CaptureError::NotSupported)
        }
    }
}

#[derive(Default)]
struct OutputEntry {
    name: Option<String>,
}

struct State {
    outputs: HashMap<u32, OutputEntry>,
    output_proxies: HashMap<u32, wl_output::WlOutput>,
    manager: Option<ZwlrScreencopyManagerV1>,
    shm: Option<wl_shm::WlShm>,
    frame: Option<ZwlrScreencopyFrameV1>,
    pool: Option<wl_shm_pool::WlShmPool>,
    buffer: Option<wl_buffer::WlBuffer>,
    file: Option<File>,
    mapping: Option<MmapMut>,
    width: u32,
    height: u32,
    stride: u32,
    format: Option<wl_shm::Format>,
    y_invert: bool,
    ready: bool,
    /// A protocol-level failure that must end the capture, not a `Ready`.
    failure: Option<CaptureError>,
}

impl State {
    fn fail(&mut self, error: CaptureError) {
        if self.failure.is_none() {
            self.failure = Some(error);
        }
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _state: &mut Self,
        _proxy: &wl_registry::WlRegistry,
        _event: wl_registry::Event,
        _data: &GlobalListContents,
        _conn: &Connection,
        _qhandle: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_output::WlOutput, u32> for State {
    fn event(
        state: &mut Self,
        _proxy: &wl_output::WlOutput,
        event: wl_output::Event,
        data: &u32,
        _conn: &Connection,
        _qhandle: &QueueHandle<Self>,
    ) {
        if let wl_output::Event::Name { name } = event {
            state.outputs.entry(*data).or_default().name = Some(name);
        }
    }
}

impl Dispatch<ZwlrScreencopyFrameV1, ()> for State {
    fn event(
        state: &mut Self,
        frame: &ZwlrScreencopyFrameV1,
        event: zwlr_screencopy_frame_v1::Event,
        _data: &(),
        _conn: &Connection,
        qhandle: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_screencopy_frame_v1::Event::Buffer {
                format,
                width,
                height,
                stride,
            } => {
                let format = match format.into_result() {
                    Ok(format) => format,
                    Err(_) => {
                        state.fail(CaptureError::Failed(
                            "the compositor sent an unknown wl_shm format".into(),
                        ));
                        return;
                    }
                };
                if let Err(error) =
                    create_shm_buffer(state, qhandle, frame, format, width, height, stride)
                {
                    state.fail(error);
                }
            }
            zwlr_screencopy_frame_v1::Event::Flags { flags } => {
                state.y_invert = match flags {
                    WEnum::Value(flags) => flags.bits() & 1 != 0,
                    WEnum::Unknown(_) => false,
                };
            }
            zwlr_screencopy_frame_v1::Event::Ready { .. } => state.ready = true,
            zwlr_screencopy_frame_v1::Event::Failed => {
                state.fail(CaptureError::Refused);
            }
            _ => {}
        }
    }
}

delegate_noop!(State: ignore ZwlrScreencopyManagerV1);
delegate_noop!(State: ignore wl_shm::WlShm);
delegate_noop!(State: ignore wl_shm_pool::WlShmPool);
delegate_noop!(State: ignore wl_buffer::WlBuffer);

fn create_shm_buffer(
    state: &mut State,
    qhandle: &QueueHandle<State>,
    frame: &ZwlrScreencopyFrameV1,
    format: wl_shm::Format,
    width: u32,
    height: u32,
    stride: u32,
) -> Result<(), CaptureError> {
    if width == 0 || height == 0 || stride == 0 {
        return Err(CaptureError::Failed(
            "the compositor offered a zero-sized screencopy frame".into(),
        ));
    }

    let size = (stride as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| CaptureError::Failed("the screencopy frame is too large".into()))?;
    let size_i32 = i32::try_from(size)
        .map_err(|_| CaptureError::Failed("the screencopy frame exceeds i32 size".into()))?;
    let stride_i32 = i32::try_from(stride)
        .map_err(|_| CaptureError::Failed("the screencopy stride exceeds i32".into()))?;
    let width_i32 = i32::try_from(width)
        .map_err(|_| CaptureError::Failed("the screencopy width exceeds i32".into()))?;
    let height_i32 = i32::try_from(height)
        .map_err(|_| CaptureError::Failed("the screencopy height exceeds i32".into()))?;

    let fd = rustix::fs::memfd_create(
        "planeweaver-screencopy",
        rustix::fs::MemfdFlags::CLOEXEC | rustix::fs::MemfdFlags::ALLOW_SEALING,
    )
    .map_err(|error| {
        CaptureError::Failed(format!("cannot create the screencopy buffer: {error}"))
    })?;
    rustix::fs::ftruncate(&fd, size as u64).map_err(|error| {
        CaptureError::Failed(format!("cannot size the screencopy buffer: {error}"))
    })?;

    // `MmapMut` must be created before the compositor writes; the mapping is
    // the only way to read a wl_shm buffer back.
    let file = File::from(fd);
    let mapping = unsafe { MmapMut::map_mut(&file) }.map_err(|error| {
        CaptureError::Failed(format!("cannot map the screencopy buffer: {error}"))
    })?;

    let Some(shm) = state.shm.as_ref() else {
        return Err(CaptureError::Failed("the compositor has no wl_shm".into()));
    };
    let pool = shm.create_pool(file.as_fd(), size_i32, qhandle, ());
    let buffer = pool.create_buffer(0, width_i32, height_i32, stride_i32, format, qhandle, ());
    frame.copy(&buffer);

    state.pool = Some(pool);
    state.buffer = Some(buffer);
    state.file = Some(file);
    state.mapping = Some(mapping);
    state.width = width;
    state.height = height;
    state.stride = stride;
    state.format = Some(format);
    Ok(())
}

fn capture_frame(display: DisplayId) -> Result<CapturedFrame, CaptureError> {
    let connection = Connection::connect_to_env().map_err(|error| {
        CaptureError::Failed(format!("cannot connect to the Wayland compositor: {error}"))
    })?;
    let (globals, mut queue) = registry_queue_init::<State>(&connection).map_err(|error| {
        CaptureError::Failed(format!("cannot read the Wayland global list: {error}"))
    })?;
    let qhandle = queue.handle();

    let manager = globals
        .bind::<ZwlrScreencopyManagerV1, _, _>(&qhandle, 1..=3, ())
        .map_err(|_| CaptureError::NotSupported)?;
    let shm = globals
        .bind::<wl_shm::WlShm, _, _>(&qhandle, 1..=1, ())
        .map_err(|_| CaptureError::NotSupported)?;

    let mut state = State {
        outputs: HashMap::new(),
        output_proxies: HashMap::new(),
        manager: Some(manager),
        shm: Some(shm),
        frame: None,
        pool: None,
        buffer: None,
        file: None,
        mapping: None,
        width: 0,
        height: 0,
        stride: 0,
        format: None,
        y_invert: false,
        ready: false,
        failure: None,
    };

    for global in globals.contents().clone_list() {
        if global.interface != "wl_output" {
            continue;
        }
        let version = global.version.min(4);
        let output = globals.registry().bind::<wl_output::WlOutput, u32, State>(
            global.name,
            version,
            &qhandle,
            global.name,
        );
        state.outputs.insert(global.name, OutputEntry::default());
        state.output_proxies.insert(global.name, output);
    }

    queue.roundtrip(&mut state).map_err(|error| {
        CaptureError::Failed(format!("cannot read the Wayland outputs: {error}"))
    })?;

    let target_global = state
        .outputs
        .iter()
        .find(|(_, output)| {
            output
                .name
                .as_deref()
                .map(wayland_outputs::display_id_for_name)
                == Some(display)
        })
        .map(|(global, _)| *global)
        .ok_or_else(|| {
            CaptureError::Failed(format!(
                "the compositor no longer lists display {display:?}; it may have been unplugged"
            ))
        })?;

    let output = state
        .output_proxies
        .get(&target_global)
        .ok_or_else(|| CaptureError::Failed("the output proxy disappeared".into()))?;

    let frame = state
        .manager
        .as_ref()
        .ok_or(CaptureError::NotSupported)?
        // `overlay_cursor = true` matches `captures_cursor`.
        .capture_output(1, output, &qhandle, ());
    state.frame = Some(frame);
    connection.flush().map_err(|error| {
        CaptureError::Failed(format!("cannot send the screencopy request: {error}"))
    })?;

    let timeout = timeout_from_env(CAPTURE_TIMEOUT_ENV, DEFAULT_FRAME_TIMEOUT);
    let deadline = Instant::now() + timeout;
    while !state.ready && state.failure.is_none() {
        if Instant::now() >= deadline {
            return Err(CaptureError::Failed(format!(
                "the compositor did not deliver a screencopy frame within {:.1}s; \
                 the output may be turned off or the compositor may refuse this capture",
                timeout.as_secs_f64()
            )));
        }

        // Poll the Wayland socket with a short slice, then dispatch. This is
        // what turns the otherwise blocking read into a bounded wait.
        if let Some(guard) = connection.prepare_read() {
            let readable = {
                let fd = guard.connection_fd();
                let mut pollfd = [rustix::event::PollFd::new(
                    &fd,
                    rustix::event::PollFlags::IN,
                )];
                let ticks = rustix::event::Timespec {
                    tv_sec: 0,
                    tv_nsec: 100_000_000,
                };
                rustix::event::poll(&mut pollfd, Some(&ticks))
                    .map(|count| count > 0)
                    .unwrap_or(false)
            };
            if readable {
                let _ = guard.read();
            }
        }
        queue
            .dispatch_pending(&mut state)
            .map_err(|error| CaptureError::Failed(format!("Wayland dispatch failed: {error}")))?;
        connection.flush().map_err(|error| {
            CaptureError::Failed(format!("cannot flush the Wayland connection: {error}"))
        })?;
    }

    if let Some(error) = state.failure.take() {
        return Err(error);
    }
    if !state.ready {
        return Err(CaptureError::TemporarilyUnavailable);
    }

    let mapping = state
        .mapping
        .take()
        .ok_or_else(|| CaptureError::Failed("the compositor copied no buffer".into()))?;
    let format = state
        .format
        .ok_or_else(|| CaptureError::Failed("the screencopy format is missing".into()))?;
    let width = state.width;
    let height = state.height;
    let stride = state.stride as usize;
    let pixels = shm_to_rgba(&mapping, format, width, height, stride, state.y_invert)?;

    Ok(CapturedFrame {
        display,
        pixels,
        width,
        height,
    })
}

/// Convert a wl_shm `ARGB8888`/`XRGB8888` buffer to tightly packed RGBA.
fn shm_to_rgba(
    bytes: &[u8],
    format: wl_shm::Format,
    width: u32,
    height: u32,
    stride: usize,
    y_invert: bool,
) -> Result<Vec<u8>, CaptureError> {
    let bytes_per_pixel = 4usize;
    let row_bytes = width as usize * bytes_per_pixel;
    if stride < row_bytes {
        return Err(CaptureError::Failed(format!(
            "the screencopy stride {stride} is shorter than a {width}-pixel row"
        )));
    }
    let required = stride
        .checked_mul(height.saturating_sub(1) as usize)
        .and_then(|rows| rows.checked_add(row_bytes))
        .ok_or_else(|| CaptureError::Failed("the screencopy frame is too large".into()))?;
    if bytes.len() < required {
        return Err(CaptureError::Failed(format!(
            "the screencopy buffer is truncated: {} bytes, {required} required",
            bytes.len()
        )));
    }
    if !matches!(format, wl_shm::Format::Argb8888 | wl_shm::Format::Xrgb8888) {
        return Err(CaptureError::Failed(format!(
            "the compositor offered an unsupported wl_shm format {format:?}"
        )));
    }

    let mut rgba = vec![0u8; row_bytes * height as usize];
    for y in 0..height as usize {
        let source_y = if y_invert { height as usize - 1 - y } else { y };
        let row = &bytes[source_y * stride..source_y * stride + row_bytes];
        let out = &mut rgba[y * row_bytes..(y + 1) * row_bytes];
        for (index, pixel) in row.as_chunks::<4>().0.iter().enumerate() {
            // Wayland ARGB8888 is B, G, R, A in memory on little-endian.
            out[index * 4] = pixel[2];
            out[index * 4 + 1] = pixel[1];
            out[index * 4 + 2] = pixel[0];
            out[index * 4 + 3] = 0xff;
        }
    }
    Ok(rgba)
}

fn timeout_from_env(name: &str, default: Duration) -> Duration {
    std::env::var(name)
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|millis| *millis > 0)
        .map(Duration::from_millis)
        .unwrap_or(default)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn argb8888_becomes_tightly_packed_rgba() {
        // Two pixels, with a stride wider than the row.
        let bytes = vec![
            0x10, 0x20, 0x30, 0x40, 0x50, 0x60, 0x70, 0x80, 0xaa, 0xbb, 0xcc, 0xdd,
        ];
        let rgba = shm_to_rgba(&bytes, wl_shm::Format::Argb8888, 2, 1, 12, false).unwrap();
        assert_eq!(rgba, vec![0x30, 0x20, 0x10, 0xff, 0x70, 0x60, 0x50, 0xff]);
    }

    #[test]
    fn xrgb8888_becomes_opaque_rgba() {
        let bytes = vec![1, 2, 3, 0, 4, 5, 6, 0];
        let rgba = shm_to_rgba(&bytes, wl_shm::Format::Xrgb8888, 2, 1, 8, false).unwrap();
        assert_eq!(rgba, vec![3, 2, 1, 0xff, 6, 5, 4, 0xff]);
    }

    #[test]
    fn a_y_inverted_frame_is_flipped() {
        // Two rows of one pixel; the buffer is bottom-up, so the top of the
        // upright image is the second row.
        let bytes = vec![1, 1, 1, 0, 2, 2, 2, 0];
        let rgba = shm_to_rgba(&bytes, wl_shm::Format::Argb8888, 1, 2, 4, true).unwrap();
        assert_eq!(rgba[0..4], [2, 2, 2, 0xff]);
        assert_eq!(rgba[4..8], [1, 1, 1, 0xff]);
    }

    #[test]
    fn a_truncated_shm_buffer_is_an_error() {
        let bytes = vec![0; 4];
        assert!(matches!(
            shm_to_rgba(&bytes, wl_shm::Format::Argb8888, 4, 4, 16, false),
            Err(CaptureError::Failed(_))
        ));
    }
}
