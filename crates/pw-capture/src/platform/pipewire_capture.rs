//! Reading screen-cast frames out of the PipeWire remote the portal hands back.
//!
//! The portal's `OpenPipeWireRemote` returns a file descriptor; connecting to
//! it yields the compositor's screen-cast nodes. This module owns the thread
//! that runs the PipeWire loop and the small shared slot the synchronous
//! [`super::wayland_portal::WaylandPortalBackend::capture`] waits on.
//!
//! Two properties drive the design:
//!
//! * **A frame wait must have a timeout.** An output with DPMS off never
//!   produces a buffer, so a wait with no deadline is a hang.
//! * **The application thread must not own the PipeWire loop.** The loop is
//!   blocking and its objects are `Rc`-based; it lives on a thread of its own
//!   and publishes frames into a `Mutex`/`Condvar` slot.
//!
//! The conversion to [`crate::CapturedFrame`] happens on the caller's side so
//! this module can be tested without a PipeWire daemon.

use std::collections::HashMap;
use std::io::Read;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use pipewire as pw;
use pw::spa;

use crate::CaptureError;

/// How long the PipeWire side may take to build and connect its streams.
const STARTUP_TIMEOUT: Duration = Duration::from_secs(5);

/// One buffer as PipeWire delivered it, before the format conversion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RawFrame {
    pub width: u32,
    pub height: u32,
    pub stride: i32,
    pub format: spa::param::video::VideoFormat,
    pub bytes: Vec<u8>,
}

/// What a stream has told us so far, so a timeout can explain itself.
///
/// Three failures look identical from the outside (no pixels arrive) but have
/// different causes: the output is off, the stream never negotiated a format,
/// or the stream is delivering buffers this consumer cannot read. Recording
/// these makes the error message actionable instead of a guess.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct StreamDiagnostics {
    /// Whether a video format was negotiated on the stream.
    pub format_negotiated: bool,
    /// How many buffers the stream delivered, whatever their memory type.
    pub buffers_seen: u64,
    /// Whether any delivered buffer was a DMA-BUF this process cannot map.
    pub dmabuf_seen: bool,
}

/// The latest frame per PipeWire node.
///
/// A capture waits for *a* frame, not for the next one: a static desktop
/// produces no damage and therefore no new buffers, and treating that as a
/// failure would make the preview flicker on an idle screen. An output that
/// never produced any frame at all still times out.
#[derive(Default)]
pub(crate) struct FrameStore {
    slots: Mutex<HashMap<u32, Arc<RawFrame>>>,
    published: Condvar,
    diagnostics: Mutex<HashMap<u32, StreamDiagnostics>>,
}

impl FrameStore {
    fn publish(&self, node: u32, frame: RawFrame) {
        let Ok(mut slots) = self.slots.lock() else {
            return;
        };
        slots.insert(node, Arc::new(frame));
        self.published.notify_all();
    }

    fn with_diagnostics(&self, node: u32, update: impl FnOnce(&mut StreamDiagnostics)) {
        let Ok(mut diagnostics) = self.diagnostics.lock() else {
            return;
        };
        update(diagnostics.entry(node).or_default());
    }

    fn note_format(&self, node: u32) {
        self.with_diagnostics(node, |entry| entry.format_negotiated = true);
    }

    fn note_buffer(&self, node: u32, dmabuf: bool) {
        self.with_diagnostics(node, |entry| {
            entry.buffers_seen = entry.buffers_seen.saturating_add(1);
            entry.dmabuf_seen |= dmabuf;
        });
    }

    fn diagnostics_of(&self, node: u32) -> StreamDiagnostics {
        self.diagnostics
            .lock()
            .ok()
            .and_then(|diagnostics| diagnostics.get(&node).cloned())
            .unwrap_or_default()
    }

    /// Wait up to `timeout` for a frame from `node`.
    pub(crate) fn wait_for_frame(&self, node: u32, timeout: Duration) -> Option<Arc<RawFrame>> {
        let deadline = Instant::now() + timeout;
        let mut slots = self.slots.lock().ok()?;
        loop {
            if let Some(frame) = slots.get(&node) {
                return Some(Arc::clone(frame));
            }
            let now = Instant::now();
            if now >= deadline {
                return None;
            }
            let (next, _) = self.published.wait_timeout(slots, deadline - now).ok()?;
            slots = next;
        }
    }

    /// Explain why a wait timed out, from what the stream did.
    pub(crate) fn explain_timeout(&self, node: u32, timeout: Duration) -> String {
        let diagnostics = self.diagnostics_of(node);
        if diagnostics.dmabuf_seen {
            format!(
                "the screen-cast stream is delivering DMA-BUF frames that this process cannot map \
                 ({} buffer(s) in {:.1}s); only a GPU importer can read them, so use the \
                 compositor's capture protocol instead",
                diagnostics.buffers_seen,
                timeout.as_secs_f64()
            )
        } else if !diagnostics.format_negotiated {
            format!(
                "the screen-cast stream never negotiated a video format in {:.1}s; the portal \
                 accepted the session but the compositor did not offer a usable format",
                timeout.as_secs_f64()
            )
        } else if diagnostics.buffers_seen == 0 {
            format!(
                "no frame arrived from the screen-cast stream within {:.1}s; an output that is \
                 turned off or a compositor that refuses the capture never produces one",
                timeout.as_secs_f64()
            )
        } else {
            format!(
                "the screen-cast stream delivered {} buffer(s) but none carried readable pixels \
                 within {:.1}s",
                diagnostics.buffers_seen,
                timeout.as_secs_f64()
            )
        }
    }
}

/// The running PipeWire side of one portal session.
pub(crate) struct PipewireCapture {
    store: Arc<FrameStore>,
    quit: Option<UnixStream>,
    thread: Option<JoinHandle<()>>,
}

impl PipewireCapture {
    /// Connect to the portal's PipeWire remote and start one stream per node.
    pub(crate) fn open(fd: OwnedFd, nodes: Vec<u32>) -> Result<Self, CaptureError> {
        if nodes.is_empty() {
            return Err(CaptureError::Failed(
                "the portal returned a PipeWire remote with no streams".into(),
            ));
        }

        let (quit_tx, quit_rx) = UnixStream::pair().map_err(|error| {
            CaptureError::Failed(format!("cannot create the PipeWire shutdown pipe: {error}"))
        })?;
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let store = Arc::new(FrameStore::default());
        let thread_store = Arc::clone(&store);

        let thread = thread::Builder::new()
            .name("pw-capture-pipewire".into())
            .spawn(move || run_loop(fd, nodes, thread_store, quit_rx, ready_tx))
            .map_err(|error| {
                CaptureError::Failed(format!("cannot start the PipeWire capture thread: {error}"))
            })?;

        match ready_rx.recv_timeout(STARTUP_TIMEOUT) {
            Ok(Ok(())) => Ok(Self {
                store,
                quit: Some(quit_tx),
                thread: Some(thread),
            }),
            Ok(Err(message)) => {
                let _ = quit_tx.shutdown(std::net::Shutdown::Both);
                Err(CaptureError::Failed(message))
            }
            Err(_) => {
                let _ = quit_tx.shutdown(std::net::Shutdown::Both);
                Err(CaptureError::Failed(format!(
                    "the PipeWire stream did not start within {}s",
                    STARTUP_TIMEOUT.as_secs()
                )))
            }
        }
    }

    pub(crate) fn wait_for_frame(
        &self,
        node: u32,
        timeout: Duration,
    ) -> Result<Arc<RawFrame>, CaptureError> {
        self.store
            .wait_for_frame(node, timeout)
            .ok_or_else(|| CaptureError::Failed(self.store.explain_timeout(node, timeout)))
    }
}

impl Drop for PipewireCapture {
    fn drop(&mut self) {
        // Closing the write end makes the loop's IO source readable; the
        // callback quits the loop. The handle is not joined: the capture
        // path must never block on teardown.
        self.quit.take();
        self.thread.take();
    }
}

fn run_loop(
    fd: OwnedFd,
    nodes: Vec<u32>,
    store: Arc<FrameStore>,
    quit: UnixStream,
    ready: SyncSender<Result<(), String>>,
) {
    let setup = build_streams(fd, nodes, store);
    let (mainloop, _streams, _listeners, _format_bytes) = match setup {
        Ok(value) => value,
        Err(message) => {
            let _ = ready.send(Err(message));
            return;
        }
    };

    let quit_loop = mainloop.clone();
    let _quit_source =
        mainloop
            .loop_()
            .add_io(quit, spa::support::system::IoFlags::IN, move |quit| {
                let mut byte = [0u8; 1];
                let _ = quit.read(&mut byte);
                quit_loop.quit();
            });

    if ready.send(Ok(())).is_err() {
        return;
    }
    mainloop.run();
}

type StreamObjects = (
    pw::main_loop::MainLoopRc,
    Vec<pw::stream::StreamRc>,
    Vec<pw::stream::StreamListener<spa::param::video::VideoInfoRaw>>,
    // The stream may keep a pointer into this parameter block while it
    // negotiates, so it has to outlive the main loop.
    Vec<u8>,
);

fn build_streams(
    fd: OwnedFd,
    nodes: Vec<u32>,
    store: Arc<FrameStore>,
) -> Result<StreamObjects, String> {
    let mainloop = pw::main_loop::MainLoopRc::new(None)
        .map_err(|error| format!("cannot create the PipeWire main loop: {error}"))?;
    let context = pw::context::ContextRc::new(&mainloop, None)
        .map_err(|error| format!("cannot create the PipeWire context: {error}"))?;
    let core = context
        .connect_fd_rc(fd, None)
        .map_err(|error| format!("cannot connect to the portal's PipeWire remote: {error}"))?;

    let format_bytes = video_format_params()?;
    let format = spa::pod::Pod::from_bytes(&format_bytes)
        .ok_or_else(|| "cannot parse the PipeWire format parameter".to_owned())?;

    let mut streams = Vec::with_capacity(nodes.len());
    let mut listeners = Vec::with_capacity(nodes.len());

    for node in nodes {
        let node_store = Arc::clone(&store);
        let format_store = Arc::clone(&store);
        let stream = pw::stream::StreamRc::new(
            core.clone(),
            &format!("planeweaver-capture-{node}"),
            pw::properties::properties! {
                *pw::keys::MEDIA_TYPE => "Video",
                *pw::keys::MEDIA_CATEGORY => "Capture",
                *pw::keys::MEDIA_ROLE => "Screen",
            },
        )
        .map_err(|error| format!("cannot create a PipeWire stream for node {node}: {error}"))?;

        let listener = stream
            .add_local_listener_with_user_data(spa::param::video::VideoInfoRaw::new())
            .state_changed(|_, _, old, new| match new {
                pw::stream::StreamState::Error(message) => tracing::warn!(
                    target: "pw_capture::pipewire",
                    %message,
                    ?old,
                    "PipeWire stream error"
                ),
                _ => tracing::debug!(
                    target: "pw_capture::pipewire",
                    ?old,
                    ?new,
                    "PipeWire stream state"
                ),
            })
            .param_changed(move |_, user_data, id, param| {
                tracing::debug!(
                    target: "pw_capture::pipewire",
                    id,
                    present = param.is_some(),
                    "PipeWire param changed"
                );
                if id != spa::param::ParamType::Format.as_raw() {
                    return;
                }
                if let Some(param) = param {
                    match user_data.parse(param) {
                        Ok(_) => {
                            format_store.note_format(node);
                            tracing::debug!(
                                target: "pw_capture::pipewire",
                                format = ?user_data.format(),
                                size = ?user_data.size(),
                                "PipeWire negotiated video format"
                            )
                        }
                        Err(error) => tracing::warn!(
                            target: "pw_capture::pipewire",
                            %error,
                            "PipeWire video format could not be parsed"
                        ),
                    }
                }
            })
            .process(move |stream, user_data| {
                let Some(mut buffer) = stream.dequeue_buffer() else {
                    return;
                };
                let Some(data) = buffer.datas_mut().first_mut() else {
                    return;
                };
                let (offset, chunk_size, stride) = {
                    let chunk = data.chunk();
                    (chunk.offset(), chunk.size(), chunk.stride())
                };
                // Record every buffer, readable or not: a DMA-BUF that cannot
                // be mapped is a different failure from no frame at all, and
                // the timeout message says which one happened.
                let is_dmabuf = data.type_() == spa::buffer::DataType::DmaBuf;
                node_store.note_buffer(node, is_dmabuf);
                let Some(bytes) = data.data() else {
                    return;
                };
                let offset = (offset as usize).min(bytes.len());
                let chunk_size = (chunk_size as usize).min(bytes.len() - offset);
                if chunk_size == 0 {
                    return;
                }

                let extent = user_data.size();
                if extent.width == 0 || extent.height == 0 {
                    return;
                }

                node_store.publish(
                    node,
                    RawFrame {
                        width: extent.width,
                        height: extent.height,
                        stride,
                        format: user_data.format(),
                        bytes: bytes[offset..offset + chunk_size].to_vec(),
                    },
                );
            })
            .register()
            .map_err(|error| format!("cannot register the PipeWire stream listener: {error}"))?;

        let mut params = [format];
        stream
            .connect(
                spa::utils::Direction::Input,
                Some(node),
                pw::stream::StreamFlags::AUTOCONNECT | pw::stream::StreamFlags::MAP_BUFFERS,
                &mut params,
            )
            .map_err(|error| format!("cannot connect to PipeWire node {node}: {error}"))?;

        streams.push(stream);
        listeners.push(listener);
    }

    Ok((mainloop, streams, listeners, format_bytes))
}

/// The formats we accept.
///
/// Only packed RGB variants: converting YUV would add a pile of code the
/// portal does not need, since every portal implementation can deliver
/// packed RGB. The alpha byte of the `x` variants is undefined and is
/// replaced with opaque white during conversion.
fn video_format_params() -> Result<Vec<u8>, String> {
    let object = spa::pod::object!(
        spa::utils::SpaTypes::ObjectParamFormat,
        spa::param::ParamType::EnumFormat,
        spa::pod::property!(
            spa::param::format::FormatProperties::MediaType,
            Id,
            spa::param::format::MediaType::Video
        ),
        spa::pod::property!(
            spa::param::format::FormatProperties::MediaSubtype,
            Id,
            spa::param::format::MediaSubtype::Raw
        ),
        spa::pod::property!(
            spa::param::format::FormatProperties::VideoFormat,
            Choice,
            Enum,
            Id,
            spa::param::video::VideoFormat::RGB,
            spa::param::video::VideoFormat::RGB,
            spa::param::video::VideoFormat::RGBA,
            spa::param::video::VideoFormat::RGBx,
            spa::param::video::VideoFormat::BGRx,
        ),
        spa::pod::property!(
            spa::param::format::FormatProperties::VideoSize,
            Choice,
            Range,
            Rectangle,
            spa::utils::Rectangle {
                width: 320,
                height: 240
            },
            spa::utils::Rectangle {
                width: 1,
                height: 1
            },
            spa::utils::Rectangle {
                width: 4096,
                height: 4096
            }
        ),
        spa::pod::property!(
            spa::param::format::FormatProperties::VideoFramerate,
            Choice,
            Range,
            Fraction,
            spa::utils::Fraction { num: 25, denom: 1 },
            spa::utils::Fraction { num: 0, denom: 1 },
            spa::utils::Fraction {
                num: 1000,
                denom: 1
            }
        ),
    );
    let values: Vec<u8> = spa::pod::serialize::PodSerializer::serialize(
        std::io::Cursor::new(Vec::new()),
        &spa::pod::Value::Object(object),
    )
    .map_err(|error| format!("cannot serialise the PipeWire format: {error}"))?
    .0
    .into_inner();

    Ok(values)
}

/// Convert one `RawFrame` into tightly packed RGBA, as [`crate::CapturedFrame`] promises.
pub(crate) fn to_rgba(frame: &RawFrame) -> Result<Vec<u8>, CaptureError> {
    use spa::param::video::VideoFormat;

    let width = frame.width as usize;
    let height = frame.height as usize;
    if width == 0 || height == 0 {
        return Err(CaptureError::Failed(
            "the screen-cast stream reported a zero-sized frame".into(),
        ));
    }

    let bytes_per_pixel = match frame.format {
        VideoFormat::RGBA | VideoFormat::RGBx | VideoFormat::BGRx => 4,
        VideoFormat::RGB | VideoFormat::BGR => 3,
        other => {
            return Err(CaptureError::Failed(format!(
                "the screen-cast stream negotiated an unsupported video format {other:?}"
            )))
        }
    };

    let row_stride = if frame.stride > 0 {
        frame.stride as usize
    } else {
        width * bytes_per_pixel
    };
    let required = row_stride
        .checked_mul(height.saturating_sub(1))
        .and_then(|rows| rows.checked_add(width * bytes_per_pixel))
        .ok_or_else(|| CaptureError::Failed("the screen-cast frame is too large".into()))?;
    if row_stride < width * bytes_per_pixel || frame.bytes.len() < required {
        return Err(CaptureError::Failed(format!(
            "the screen-cast frame is truncated: {} bytes for {width}x{height} at stride {}",
            frame.bytes.len(),
            frame.stride
        )));
    }

    let mut rgba = vec![0u8; width * height * 4];
    for y in 0..height {
        let row = &frame.bytes[y * row_stride..y * row_stride + width * bytes_per_pixel];
        let out = &mut rgba[y * width * 4..(y + 1) * width * 4];
        for (index, source) in row.chunks_exact(bytes_per_pixel).enumerate() {
            let target = &mut out[index * 4..index * 4 + 4];
            match frame.format {
                VideoFormat::RGBA => {
                    target.copy_from_slice(source);
                }
                VideoFormat::RGBx | VideoFormat::BGRx => {
                    if frame.format == VideoFormat::BGRx {
                        target[0] = source[2];
                        target[1] = source[1];
                        target[2] = source[0];
                    } else {
                        target[0] = source[0];
                        target[1] = source[1];
                        target[2] = source[2];
                    }
                    target[3] = 0xff;
                }
                VideoFormat::RGB | VideoFormat::BGR => {
                    if frame.format == VideoFormat::BGR {
                        target[0] = source[2];
                        target[1] = source[1];
                        target[2] = source[0];
                    } else {
                        target[0] = source[0];
                        target[1] = source[1];
                        target[2] = source[2];
                    }
                    target[3] = 0xff;
                }
                _ => unreachable!("filtered above"),
            }
        }
    }
    Ok(rgba)
}

#[cfg(test)]
mod tests {
    use super::*;
    use spa::param::video::VideoFormat;
    use std::time::Duration;

    fn raw(format: VideoFormat, width: u32, height: u32, stride: i32, bytes: Vec<u8>) -> RawFrame {
        RawFrame {
            width,
            height,
            stride,
            format,
            bytes,
        }
    }

    #[test]
    fn bgrx_becomes_rgba_with_opaque_alpha() {
        // Two pixels, with a stride wider than the row to prove padding is
        // skipped rather than copied.
        let bytes = vec![
            0x10, 0x20, 0x30, 0x00, 0x40, 0x50, 0x60, 0xff, 0xaa, 0xbb, 0xcc, 0xdd,
        ];
        let frame = raw(VideoFormat::BGRx, 2, 1, 12, bytes);
        assert_eq!(
            to_rgba(&frame).unwrap(),
            vec![0x30, 0x20, 0x10, 0xff, 0x60, 0x50, 0x40, 0xff]
        );
    }

    #[test]
    fn rgba_is_copied_verbatim() {
        let bytes = vec![1, 2, 3, 4, 5, 6, 7, 8];
        let frame = raw(VideoFormat::RGBA, 2, 1, 8, bytes.clone());
        assert_eq!(to_rgba(&frame).unwrap(), bytes);
    }

    #[test]
    fn a_truncated_frame_is_an_error_not_a_panic() {
        let frame = raw(VideoFormat::RGBA, 4, 4, 16, vec![0; 4]);
        assert!(matches!(to_rgba(&frame), Err(CaptureError::Failed(_))));
    }

    #[test]
    fn an_unsupported_format_is_a_clear_error() {
        let frame = raw(VideoFormat::I420, 2, 2, 0, vec![0; 12]);
        let error = to_rgba(&frame).unwrap_err();
        assert!(error.to_string().contains("unsupported video format"));
    }

    #[test]
    fn waiting_for_a_frame_times_out_instead_of_hanging() {
        let store = FrameStore::default();
        let started = Instant::now();
        assert!(store.wait_for_frame(7, Duration::from_millis(40)).is_none());
        assert!(started.elapsed() >= Duration::from_millis(30));
    }

    #[test]
    fn a_published_frame_is_returned_at_once() {
        let store = FrameStore::default();
        store.publish(7, raw(VideoFormat::RGBA, 1, 1, 4, vec![1, 2, 3, 4]));
        let frame = store
            .wait_for_frame(7, Duration::from_millis(10))
            .expect("a published frame");
        assert_eq!(frame.width, 1);
        assert_eq!(frame.bytes, vec![1, 2, 3, 4]);
    }

    #[test]
    fn frames_are_kept_per_node() {
        let store = FrameStore::default();
        store.publish(1, raw(VideoFormat::RGBA, 1, 1, 4, vec![1, 1, 1, 1]));
        store.publish(2, raw(VideoFormat::RGBA, 1, 1, 4, vec![2, 2, 2, 2]));
        assert_eq!(
            store
                .wait_for_frame(1, Duration::from_millis(1))
                .unwrap()
                .bytes,
            vec![1, 1, 1, 1]
        );
        assert_eq!(
            store
                .wait_for_frame(2, Duration::from_millis(1))
                .unwrap()
                .bytes,
            vec![2, 2, 2, 2]
        );
    }

    #[test]
    fn a_timeout_on_an_unnegotiated_stream_says_so() {
        let store = FrameStore::default();
        let message = store.explain_timeout(3, Duration::from_secs(1));
        assert!(
            message.contains("never negotiated a video format"),
            "{message}"
        );
    }

    #[test]
    fn a_timeout_with_only_dmabuf_says_it_cannot_map_them() {
        let store = FrameStore::default();
        store.note_format(3);
        store.note_buffer(3, true);
        let message = store.explain_timeout(3, Duration::from_secs(1));
        assert!(message.contains("DMA-BUF"), "{message}");
        assert!(!message.contains("turned off"), "{message}");
    }

    #[test]
    fn a_timeout_with_no_buffers_points_at_an_off_output() {
        let store = FrameStore::default();
        store.note_format(3);
        let message = store.explain_timeout(3, Duration::from_secs(1));
        assert!(message.contains("turned off"), "{message}");
    }
}
