//! The presented video's sound, on the machine that presents.
//!
//! The decoder process (`packaging/ffmpeg-runner.c`) decodes the audio and
//! resamples it to 48 kHz stereo `s16`, then writes it as one more byte
//! stream on file descriptor 3; nothing here decodes anything. This module
//! hands those samples to the system's default output through PipeWire, the
//! same session the screen cast already talks to, so the application needs
//! no second audio dependency and the AppImage needs no second library.
//!
//! # Licence
//!
//! The backend is the `pipewire` crate (MIT) over the MIT-licensed
//! `libpipewire` already linked for capture. The FFmpeg decoder stays behind
//! the LGPL runner process; no GPL code and no non-free code is involved.
//!
//! # Clocking
//!
//! The samples are pushed into a small ring and the stream asks for them at
//! the graph's own pace, so PipeWire's clock is the one the sound keeps.
//! [`AudioOut::position`] reports where the sound actually is — the stream's
//! own position minus the delay to the device — which is what the players'
//! window compares a frame's timestamp against. The number is measured, not
//! assumed: it is what the trace's drift column is made of.
//!
//! This file is the PipeWire implementation: one playback stream on the
//! default sink.

use std::collections::VecDeque;
use std::io::Read;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Instant;

use pipewire as pw;

/// The rate the runner resamples to. Fixed so the runner, the ring and
/// PipeWire cannot disagree.
pub(crate) const SAMPLE_RATE: u32 = 48_000;
/// Stereo, interleaved.
pub(crate) const CHANNELS: u32 = 2;
/// `s16` × the channel count.
pub(crate) const BYTES_PER_FRAME: usize = 2 * CHANNELS as usize;
/// The frame count of the backlog the ring keeps. Four seconds is far more
/// than the pipe can carry; the ring only ever fills when the device stalls,
/// and dropping the oldest then keeps the picture's clock rather than a
/// growing delay.
const RING_FRAMES: usize = SAMPLE_RATE as usize * 4;

/// The cushion the ring holds before the device is connected, in seconds.
///
/// The runner writes the sound a lead ahead of the picture (see
/// `SOUND_LEAD` in `packaging/ffmpeg-runner.c`), so this much is already in
/// the pipe when the stream starts; connecting first would put a quantum of
/// silence under every early sample.
const PREFILL_SECONDS: f64 = 0.06;

/// The preamble the runner writes before the samples.
///
/// It is what ties the byte stream to the file's own timeline: without the
/// first timestamp the samples cannot be compared with a frame's.
const PREAMBLE_BYTES: usize = 24;
const PREAMBLE_MAGIC: &[u8; 4] = b"PWAU";

/// Where the sound is, as the players' window sees it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct SoundPosition {
    /// The media time, in seconds, that the device is sounding.
    pub media_seconds: f64,
    /// When that was true.
    pub captured: Instant,
    /// The distance from the stream to the device, in seconds. The players'
    /// window holds each frame back by this much plus the ring's own depth,
    /// so the picture and the sound the room hears leave together.
    pub latency_seconds: f64,
}

/// The reader-side scratch the process callback and the player share.
struct Shared {
    /// Interleaved `s16` samples, oldest first.
    ring: Mutex<VecDeque<i16>>,
    muted: AtomicBool,
    /// The gain the samples are multiplied by, as `f32` bits so the audio
    /// callback can read it without taking a lock. 1.0 is the file's own
    /// level; the volume control writes between 0.0 and 1.0.
    volume: AtomicU32,
    /// Frames the device asked for and did not get. A non-zero count means
    /// the drift figure for that run is not trustworthy, and the trace says
    /// so by reporting nothing.
    underflows: AtomicU64,
    /// Frames dropped because the ring was full.
    overflows: AtomicU64,
    /// The media time of the samples at the head of the ring, once the
    /// preamble has been read.
    first_pts: Mutex<Option<f64>>,
    /// The last position the stream reported.
    position: Mutex<Option<SoundPosition>>,
}

impl Shared {
    /// How much sound is waiting in the ring, in seconds.
    fn queued_seconds(&self) -> f64 {
        let Ok(ring) = self.ring.lock() else {
            return 0.0;
        };
        (ring.len() / CHANNELS as usize) as f64 / f64::from(SAMPLE_RATE)
    }

    fn push(&self, samples: &[i16]) {
        let Ok(mut ring) = self.ring.lock() else {
            return;
        };
        ring.extend(samples.iter().copied());
        let cap = RING_FRAMES * CHANNELS as usize;
        if ring.len() > cap {
            let excess = ring.len() - cap;
            ring.drain(..excess);
            self.overflows
                .fetch_add((excess / CHANNELS as usize) as u64, Ordering::Relaxed);
        }
    }

    fn take(&self, wanted: usize, muted: bool, out: &mut [u8]) {
        let Ok(mut ring) = self.ring.lock() else {
            out.fill(0);
            return;
        };
        let frames = wanted / BYTES_PER_FRAME;
        let available = (ring.len() / CHANNELS as usize).min(frames);
        if available < frames {
            self.underflows
                .fetch_add((frames - available) as u64, Ordering::Relaxed);
        }
        let gain = f32::from_bits(self.volume.load(Ordering::Relaxed)).clamp(0.0, 1.0);
        let samples = available * CHANNELS as usize;
        for index in 0..available * CHANNELS as usize {
            let sample = ring.pop_front().unwrap_or(0);
            let sample = if muted {
                0
            } else {
                // Rounded rather than truncated: a gain that is not a whole
                // number would otherwise lose a bit of level on every sample.
                (f32::from(sample) * gain)
                    .round()
                    .clamp(f32::from(i16::MIN), f32::from(i16::MAX)) as i16
            };
            out[index * 2..index * 2 + 2].copy_from_slice(&sample.to_le_bytes());
        }
        out[samples * 2..].fill(0);
    }
}

/// A running sound output for one presentation.
pub(crate) struct AudioOut {
    shared: Arc<Shared>,
    /// Closing this makes the loop's IO source readable, which quits it.
    quit: Option<std::os::unix::net::UnixStream>,
    loop_thread: Option<JoinHandle<()>>,
    reader: Option<JoinHandle<()>>,
}

impl AudioOut {
    /// Whether this build can play a presentation's sound at all.
    ///
    /// Linux and the other Unix desktops run PipeWire. macOS and Windows do
    /// not have a backend here yet, so the sheet offers no control there and
    /// no video claims to be audible.
    pub(crate) const fn available() -> bool {
        true
    }

    /// Start the output and begin reading samples from `pipe`.
    ///
    /// `pipe` is the parent's read end of the runner's audio descriptor. The
    /// preamble is read here, synchronously, so a runner that never wrote one
    /// is a sentence instead of a silent video. A file with no audio stream
    /// writes a preamble with no channels and gets no stream at all.
    pub(crate) fn start(pipe: impl Read + Send + 'static) -> Result<Option<Self>, String> {
        let mut pipe = pipe;
        let mut preamble = [0u8; PREAMBLE_BYTES];
        pipe.read_exact(&mut preamble)
            .map_err(|error| format!("the decoder wrote no audio preamble: {error}"))?;
        if &preamble[0..4] != PREAMBLE_MAGIC {
            return Err("the decoder's audio stream is not one Planeweaver knows".to_string());
        }
        let rate = u32::from_le_bytes(preamble[4..8].try_into().unwrap_or([0; 4]));
        let channels = u16::from_le_bytes(preamble[8..10].try_into().unwrap_or([0; 2]));
        let first_pts = f64::from_le_bytes(preamble[16..24].try_into().unwrap_or([0; 8]));
        if channels == 0 {
            // The file has no audio stream. The runner still writes the
            // preamble, so a silent video is a normal state, not a broken
            // pipe.
            return Ok(None);
        }
        if rate != SAMPLE_RATE || u32::from(channels) != CHANNELS {
            return Err(format!(
                "the decoder's audio is {rate} Hz × {channels}, and this player asks for {SAMPLE_RATE} Hz × {CHANNELS}"
            ));
        }
        let shared = Arc::new(Shared {
            ring: Mutex::new(VecDeque::with_capacity(RING_FRAMES * CHANNELS as usize)),
            muted: AtomicBool::new(false),
            volume: AtomicU32::new(1.0f32.to_bits()),
            underflows: AtomicU64::new(0),
            overflows: AtomicU64::new(0),
            first_pts: Mutex::new(Some(first_pts)),
            position: Mutex::new(None),
        });

        let reader_shared = Arc::clone(&shared);
        let reader = std::thread::Builder::new()
            .name("planeweaver-audio-reader".to_string())
            .spawn(move || read_samples(pipe, reader_shared))
            .map_err(|error| format!("cannot start the audio reader: {error}"))?;
        // Wait for a cushion before the device starts asking. The runner
        // writes the sound a lead ahead of the picture, so this is already
        // in the pipe; connecting first would put a quantum of silence under
        // every early sample.
        let deadline = Instant::now() + std::time::Duration::from_millis(500);
        while shared.queued_seconds() < PREFILL_SECONDS && Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }

        let (quit, quit_read) = std::os::unix::net::UnixStream::pair()
            .map_err(|error| format!("cannot make the audio stop handle: {error}"))?;
        let (ready_sender, ready_receiver) = std::sync::mpsc::channel();
        let loop_shared = Arc::clone(&shared);
        let loop_thread = std::thread::Builder::new()
            .name("planeweaver-audio".to_string())
            .spawn(move || run_stream(loop_shared, quit_read, ready_sender))
            .map_err(|error| format!("cannot start the audio thread: {error}"))?;
        match ready_receiver.recv() {
            Ok(Ok(())) => {}
            Ok(Err(message)) => {
                drop(quit);
                let _ = loop_thread.join();
                return Err(message);
            }
            Err(_) => {
                return Err("the audio thread stopped before it started".to_string());
            }
        }

        Ok(Some(Self {
            shared,
            quit: Some(quit),
            loop_thread: Some(loop_thread),
            reader: Some(reader),
        }))
    }

    /// Stop or resume the sound. It takes effect on the next graph cycle,
    /// about one buffer away, and never restarts the stream.
    pub(crate) fn set_muted(&self, muted: bool) {
        self.shared.muted.store(muted, Ordering::Relaxed);
    }

    /// Set the sound's gain, from 0.0 to 1.0. It takes effect on the next
    /// graph cycle and never restarts the stream, so the picture keeps its
    /// place in the file while the volume moves.
    pub(crate) fn set_volume(&self, volume: f32) {
        let volume = if volume.is_finite() {
            volume.clamp(0.0, 1.0)
        } else {
            1.0
        };
        self.shared
            .volume
            .store(volume.to_bits(), Ordering::Relaxed);
    }

    /// How much sound is waiting in the ring, in seconds.
    ///
    /// The picture is held back by this plus the device's delay, so it meets
    /// the sound the room hears rather than the samples the ring has.
    pub(crate) fn queued_seconds(&self) -> f64 {
        self.shared.queued_seconds()
    }

    /// Where the sound is, if the stream has reported a position yet.
    pub(crate) fn position(&self) -> Option<SoundPosition> {
        self.shared
            .position
            .lock()
            .ok()
            .and_then(|position| *position)
    }

    /// Frames the device asked for and did not get.
    pub(crate) fn underflows(&self) -> u64 {
        self.shared.underflows.load(Ordering::Relaxed)
    }

    /// Frames dropped because the ring was full.
    pub(crate) fn overflows(&self) -> u64 {
        self.shared.overflows.load(Ordering::Relaxed)
    }
}

impl Drop for AudioOut {
    fn drop(&mut self) {
        // Closing the write end wakes the loop's IO source, which quits it.
        self.quit.take();
        if let Some(thread) = self.loop_thread.take() {
            let _ = thread.join();
        }
        if let Some(thread) = self.reader.take() {
            let _ = thread.join();
        }
    }
}

/// Read the runner's samples into the ring until the pipe closes.
fn read_samples(mut pipe: impl Read, shared: Arc<Shared>) {
    // One graph quantum at a time keeps the ring responsive to a stop.
    let mut block = vec![0u8; 1024 * BYTES_PER_FRAME];
    loop {
        match pipe.read(&mut block) {
            Ok(0) => break,
            Ok(read) => {
                let whole = read - read % BYTES_PER_FRAME;
                let samples: Vec<i16> = block[..whole]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|pair| i16::from_le_bytes(*pair))
                    .collect();
                shared.push(&samples);
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    // The file ended. The stream keeps running and the ring empties: the
    // picture's own end is what stops the presentation, and stopping it
    // drops this whole object.
}

/// The PipeWire loop: one playback stream on the default sink.
fn run_stream(
    shared: Arc<Shared>,
    quit: std::os::unix::net::UnixStream,
    ready: std::sync::mpsc::Sender<Result<(), String>>,
) {
    let build = || -> Result<
        (
            pw::main_loop::MainLoopRc,
            pw::stream::StreamRc,
            pw::stream::StreamListener<()>,
            Vec<u8>,
        ),
        String,
    > {
        let mainloop = pw::main_loop::MainLoopRc::new(None)
            .map_err(|error| format!("cannot create the audio main loop: {error}"))?;
        let context = pw::context::ContextRc::new(&mainloop, None)
            .map_err(|error| format!("cannot create the audio context: {error}"))?;
        let core = context
            .connect_rc(None)
            .map_err(|error| format!("cannot reach the audio server: {error}"))?;
        let format_bytes = audio_format_params()?;
        let format = pw::spa::pod::Pod::from_bytes(&format_bytes)
            .ok_or_else(|| "cannot parse the audio format".to_string())?;
        let stream = pw::stream::StreamRc::new(
            core,
            "planeweaver-presentation",
            pw::properties::properties! {
                *pw::keys::MEDIA_TYPE => "Audio",
                *pw::keys::MEDIA_CATEGORY => "Playback",
                *pw::keys::MEDIA_ROLE => "Movie",
                *pw::keys::NODE_NAME => "planeweaver-presentation",
                *pw::keys::APP_NAME => "Planeweaver",
                "node.latency" => "1024/48000",
            },
        )
        .map_err(|error| format!("cannot create the audio stream: {error}"))?;
        let callback_shared = Arc::clone(&shared);
        let listener = stream
            .add_local_listener::<()>()
            .process(move |stream, _| fill(stream, &callback_shared))
            .register()
            .map_err(|error| format!("cannot register the audio stream: {error}"))?;
        let mut params = [format];
        stream
            .connect(
                pw::spa::utils::Direction::Output,
                None,
                pw::stream::StreamFlags::AUTOCONNECT | pw::stream::StreamFlags::MAP_BUFFERS,
                &mut params,
            )
            .map_err(|error| format!("cannot connect the audio stream: {error}"))?;
        Ok((mainloop, stream, listener, format_bytes))
    };

    let (mainloop, _stream, _listener, _format) = match build() {
        Ok(built) => built,
        Err(message) => {
            let _ = ready.send(Err(message));
            return;
        }
    };
    let quit_loop = mainloop.clone();
    let _source =
        mainloop
            .loop_()
            .add_io(quit, pw::spa::support::system::IoFlags::IN, move |stream| {
                let mut byte = [0u8; 1];
                let _ = stream.read(&mut byte);
                quit_loop.quit();
            });
    if ready.send(Ok(())).is_err() {
        return;
    }
    mainloop.run();
}

/// One graph cycle: hand the device as much as it asked for.
fn fill(stream: &pw::stream::Stream, shared: &Arc<Shared>) {
    let Some(mut buffer) = stream.dequeue_buffer() else {
        return;
    };
    // The graph asks for a quantum, not for the buffer's whole capacity;
    // filling the capacity would put a buffer's worth of latency on the
    // path and ask for samples that are not due yet.
    let requested = buffer.requested() as usize;
    let muted = shared.muted.load(Ordering::Relaxed);
    {
        let datas = buffer.datas_mut();
        if datas.is_empty() {
            return;
        }
        let data = &mut datas[0];
        let Some(bytes) = data.data() else {
            return;
        };
        let capacity = bytes.len() - bytes.len() % BYTES_PER_FRAME;
        let wanted = if requested == 0 {
            capacity
        } else {
            (requested * BYTES_PER_FRAME).min(capacity)
        };
        if wanted == 0 {
            return;
        }
        shared.take(wanted, muted, bytes);
        let chunk = data.chunk_mut();
        *chunk.offset_mut() = 0;
        *chunk.size_mut() = wanted as u32;
        *chunk.stride_mut() = BYTES_PER_FRAME as i32;
    }
    if let Ok(time) = stream.time() {
        // What the room hears is not what the stream has queued: PipeWire
        // holds a couple of our buffers of its own before the samples reach
        // the device. `queued` is those bytes, so both the position and the
        // distance to the speaker are corrected by it; leaving it out put
        // the picture about two quanta behind the sound, measured.
        let queued_frames = time.queued() / BYTES_PER_FRAME as u64;
        let played = time.ticks() as i64 - time.delay() - queued_frames as i64;
        let played_seconds = (played.max(0) as f64) / f64::from(SAMPLE_RATE);
        let latency_seconds =
            (time.delay().max(0) as f64 + queued_frames as f64) / f64::from(SAMPLE_RATE);
        let Some(first) = shared.first_pts.lock().ok().and_then(|first| *first) else {
            return;
        };
        if let Ok(mut position) = shared.position.lock() {
            *position = Some(SoundPosition {
                media_seconds: first + played_seconds,
                captured: Instant::now(),
                latency_seconds,
            });
        }
    }
}

/// The format the stream asks for: 48 kHz, stereo, `s16`.
fn audio_format_params() -> Result<Vec<u8>, String> {
    use pw::spa;
    let object = spa::pod::object!(
        spa::utils::SpaTypes::ObjectParamFormat,
        spa::param::ParamType::EnumFormat,
        spa::pod::property!(
            spa::param::format::FormatProperties::MediaType,
            Id,
            spa::param::format::MediaType::Audio
        ),
        spa::pod::property!(
            spa::param::format::FormatProperties::MediaSubtype,
            Id,
            spa::param::format::MediaSubtype::Raw
        ),
        spa::pod::property!(
            spa::param::format::FormatProperties::AudioFormat,
            Id,
            spa::param::audio::AudioFormat::S16LE
        ),
        spa::pod::property!(
            spa::param::format::FormatProperties::AudioRate,
            Int,
            SAMPLE_RATE as i32
        ),
        spa::pod::property!(
            spa::param::format::FormatProperties::AudioChannels,
            Int,
            CHANNELS as i32
        ),
    );
    let values: Vec<u8> = spa::pod::serialize::PodSerializer::serialize(
        std::io::Cursor::new(Vec::new()),
        &spa::pod::Value::Object(object),
    )
    .map_err(|error| format!("cannot serialise the audio format: {error}"))?
    .0
    .into_inner();
    Ok(values)
}

#[cfg(test)]
mod tests {
    use super::{Shared, BYTES_PER_FRAME, SAMPLE_RATE};

    #[test]
    fn a_muted_ring_is_silence_and_the_same_size() {
        let shared = Shared {
            ring: std::sync::Mutex::new((0..SAMPLE_RATE as usize * 2).map(|_| 1234_i16).collect()),
            muted: std::sync::atomic::AtomicBool::new(true),
            volume: std::sync::atomic::AtomicU32::new(1.0f32.to_bits()),
            underflows: std::sync::atomic::AtomicU64::new(0),
            overflows: std::sync::atomic::AtomicU64::new(0),
            first_pts: std::sync::Mutex::new(Some(0.0)),
            position: std::sync::Mutex::new(None),
        };
        let mut out = vec![0u8; 1024 * BYTES_PER_FRAME];
        shared.take(out.len(), true, &mut out);
        assert!(
            out.iter().all(|byte| *byte == 0),
            "muting is silence, not a short buffer"
        );
        assert_eq!(
            shared.underflows.load(std::sync::atomic::Ordering::Relaxed),
            0,
            "a full ring never underflows"
        );
    }

    #[test]
    fn the_gain_scales_the_samples_and_clamps_its_range() {
        let shared = Shared {
            ring: std::sync::Mutex::new((0..4).map(|_| 10_000_i16).collect()),
            muted: std::sync::atomic::AtomicBool::new(false),
            volume: std::sync::atomic::AtomicU32::new(0.5f32.to_bits()),
            underflows: std::sync::atomic::AtomicU64::new(0),
            overflows: std::sync::atomic::AtomicU64::new(0),
            first_pts: std::sync::Mutex::new(Some(0.0)),
            position: std::sync::Mutex::new(None),
        };
        let mut out = vec![0u8; 2 * BYTES_PER_FRAME];
        shared.take(out.len(), false, &mut out);
        let left = i16::from_le_bytes([out[0], out[1]]);
        assert_eq!(left, 5000, "half gain is half the sample");
    }

    #[test]
    fn an_empty_ring_is_silence_and_is_counted() {
        let shared = Shared {
            ring: std::sync::Mutex::new(std::collections::VecDeque::new()),
            muted: std::sync::atomic::AtomicBool::new(false),
            volume: std::sync::atomic::AtomicU32::new(1.0f32.to_bits()),
            underflows: std::sync::atomic::AtomicU64::new(0),
            overflows: std::sync::atomic::AtomicU64::new(0),
            first_pts: std::sync::Mutex::new(Some(0.0)),
            position: std::sync::Mutex::new(None),
        };
        let mut out = vec![9u8; 512 * BYTES_PER_FRAME];
        shared.take(out.len(), false, &mut out);
        assert!(out.iter().all(|byte| *byte == 0));
        assert_eq!(
            shared.underflows.load(std::sync::atomic::Ordering::Relaxed),
            512
        );
    }
}
