//! Where frames go.
//!
//! The production sender is `tvpipe`, through the same calls
//! `tools/cast-matrix` proved against a real Google TV: `Stream::start`, a
//! bounded wait for `SessionState::Streaming`, `write_video` with a media
//! timestamp, and `finish` for a teardown.
//!
//! `Lloyd` — sorry — the trait here is deliberately tiny so the pump's rule
//! ("send nothing when nothing changed") can be tested against a sink that
//! records calls instead of a television.

use std::time::{Duration, Instant};

use pw_cast::{FrameFormat, Receiver};
use tvpipe::{Options, PixelFormat, SessionState, Stream, Written};

/// What became of one frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Push {
    Queued,
    Dropped,
}

/// Where a session is, in the terms this tool cares about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SinkState {
    /// Still connecting; do not render yet.
    Connecting,
    /// Frames flow.
    Streaming,
    /// Over: the receivers left, or the reconnect window ran out.
    Ended,
}

/// One receiver's latest state, as a line a person can read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReceiverLine {
    pub name: String,
    pub state: String,
    pub code: Option<String>,
    pub error: Option<String>,
    pub delay_ms: Option<u32>,
}

/// A place frames can go.
pub trait FrameSink {
    fn state(&self) -> SinkState;
    /// Push one tightly packed RGBA frame at the given media time.
    fn push(&mut self, frame: &[u8], pts: Duration) -> Result<Push, String>;
    /// Every receiver's latest state; empty for a sink without receivers.
    fn receivers(&self) -> Vec<ReceiverLine>;
    /// What is being fed, for the report.
    fn describe(&self) -> String;
}

/// A failed connection, with the per-receiver reasons `tvpipe` reported.
#[derive(Debug)]
pub struct ConnectError {
    pub code: Option<String>,
    pub message: String,
    pub receivers: Vec<ReceiverLine>,
    pub elapsed: Duration,
}

impl std::fmt::Display for ConnectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.code {
            Some(code) => write!(f, "{} [{code}]", self.message),
            None => write!(f, "{}", self.message),
        }
    }
}

/// The real sender.
pub struct CastSink {
    stream: Option<Stream>,
    receiver: Receiver,
    width: u32,
    height: u32,
    fps: u32,
    connect_ms: u64,
    frames_written: u64,
    frames_queued: u64,
    frames_dropped: u64,
}

impl CastSink {
    /// Open a Cast Streaming session and wait (bounded) for it to connect.
    ///
    /// Waiting matters: a frame written before the receiver is connected is
    /// dropped by `tvpipe`. The pump's keepalive then covers a first frame
    /// lost to the startup race, instead of leaving a black screen.
    pub fn connect(
        receiver: &Receiver,
        format: FrameFormat,
        fps: u32,
        reconnect: Duration,
        timeout: Duration,
    ) -> Result<Self, ConnectError> {
        let started = Instant::now();
        // A zero reconnect window means "never reconnect"; tvpipe's default is
        // 120 s, so the window is always stated rather than left implicit.
        let options = Options::new()
            .to(receiver.address.as_str())
            .video(format.width, format.height, fps, PixelFormat::Rgba)
            .reconnect(reconnect);
        let stream = Stream::start(options).map_err(|error| ConnectError {
            code: error.code().map(str::to_owned),
            message: error.to_string(),
            receivers: Vec::new(),
            elapsed: started.elapsed(),
        })?;

        let deadline = Instant::now() + timeout;
        while stream.state() == SessionState::Connecting && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(25));
        }
        if stream.state() == SessionState::Streaming {
            let connect_ms = started.elapsed().as_millis() as u64;
            return Ok(Self {
                stream: Some(stream),
                receiver: receiver.clone(),
                width: format.width,
                height: format.height,
                fps,
                connect_ms,
                frames_written: 0,
                frames_queued: 0,
                frames_dropped: 0,
            });
        }

        let receivers: Vec<ReceiverLine> = stream.receivers().iter().map(receiver_line).collect();
        // The first receiver that failed carries the useful reason: a PIN the
        // television wants, a protocol it refuses, or a socket it never
        // accepted.
        let (code, message) = match receivers
            .iter()
            .find(|receiver| receiver.code.is_some() || receiver.error.is_some())
        {
            Some(failed) => (
                failed.code.clone(),
                failed
                    .error
                    .clone()
                    .unwrap_or_else(|| format!("receiver {} failed", failed.name)),
            ),
            None => (
                None,
                format!(
                    "the receiver did not start streaming within {} s",
                    timeout.as_secs()
                ),
            ),
        };
        drop(stream);
        Err(ConnectError {
            code,
            message,
            receivers,
            elapsed: started.elapsed(),
        })
    }

    /// How long the connect took, in milliseconds.
    pub fn connect_ms(&self) -> u64 {
        self.connect_ms
    }

    /// The counters `tvpipe` keeps, captured before teardown.
    pub fn stats(&self) -> Option<tvpipe::Stats> {
        self.stream.as_ref()?.stats()
    }

    /// The page a browser receiver serves, if this is one.
    pub fn player_url(&self) -> Option<String> {
        self.stream.as_ref()?.player_url()
    }

    pub fn frames_written(&self) -> u64 {
        self.frames_written
    }

    pub fn frames_queued(&self) -> u64 {
        self.frames_queued
    }

    pub fn frames_dropped(&self) -> u64 {
        self.frames_dropped
    }

    /// End the session and report how it ended.
    ///
    /// `finish` lets what is queued play out and then tears down; `wait` is
    /// for a session that already ended (the receiver left, or reconnecting
    /// ran out), where pushing an end into a closed pipe would be noise.
    pub fn end(mut self) -> EndReport {
        let Some(stream) = self.stream.take() else {
            return EndReport::empty(self.receiver);
        };
        let stats = stream.stats();
        let lines: Vec<ReceiverLine> = stream.receivers().iter().map(receiver_line).collect();
        let started = Instant::now();
        let ended = if stream.state() == SessionState::Ended {
            stream.wait()
        } else {
            stream.finish()
        };
        let teardown_ms = started.elapsed().as_millis() as u64;
        match ended {
            Ok(info) => EndReport {
                receiver: self.receiver.clone(),
                width: self.width,
                height: self.height,
                fps: self.fps,
                frames_written: self.frames_written,
                frames_queued: self.frames_queued,
                frames_dropped: self.frames_dropped,
                reason: info.reason.as_str().to_string(),
                error: None,
                stats,
                receivers: lines,
                teardown_ms,
            },
            Err(error) => EndReport {
                receiver: self.receiver.clone(),
                width: self.width,
                height: self.height,
                fps: self.fps,
                frames_written: self.frames_written,
                frames_queued: self.frames_queued,
                frames_dropped: self.frames_dropped,
                reason: "error".to_string(),
                error: Some(error.to_string()),
                stats,
                receivers: lines,
                teardown_ms,
            },
        }
    }
}

impl FrameSink for CastSink {
    fn state(&self) -> SinkState {
        match self.stream.as_ref().map(Stream::state) {
            Some(SessionState::Streaming) => SinkState::Streaming,
            Some(SessionState::Connecting) => SinkState::Connecting,
            _ => SinkState::Ended,
        }
    }

    fn push(&mut self, frame: &[u8], pts: Duration) -> Result<Push, String> {
        let expected = (self.width as usize) * (self.height as usize) * 4;
        if frame.len() != expected {
            return Err(format!(
                "a {}x{} frame is {expected} bytes, not {}",
                self.width,
                self.height,
                frame.len()
            ));
        }
        let stream = self
            .stream
            .as_mut()
            .ok_or_else(|| "the cast session has ended".to_string())?;
        let written = stream
            .write_video(frame, pts)
            .map_err(|error| format!("the frame was not written: {error}"))?;
        self.frames_written += 1;
        let push = match written {
            Written::Queued => {
                self.frames_queued += 1;
                Push::Queued
            }
            Written::Dropped => {
                self.frames_dropped += 1;
                Push::Dropped
            }
            _ => Push::Dropped,
        };
        Ok(push)
    }

    fn receivers(&self) -> Vec<ReceiverLine> {
        self.stream
            .as_ref()
            .map(|stream| stream.receivers().iter().map(receiver_line).collect())
            .unwrap_or_default()
    }

    fn describe(&self) -> String {
        format!(
            "{}, {}x{} at {} fps",
            crate::receiver::label(&self.receiver),
            self.width,
            self.height,
            self.fps
        )
    }
}

/// How a finished session ended.
#[derive(Debug)]
pub struct EndReport {
    pub receiver: Receiver,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub frames_written: u64,
    pub frames_queued: u64,
    pub frames_dropped: u64,
    pub reason: String,
    pub error: Option<String>,
    pub stats: Option<tvpipe::Stats>,
    pub receivers: Vec<ReceiverLine>,
    pub teardown_ms: u64,
}

impl EndReport {
    fn empty(receiver: Receiver) -> Self {
        Self {
            receiver,
            width: 0,
            height: 0,
            fps: 0,
            frames_written: 0,
            frames_queued: 0,
            frames_dropped: 0,
            reason: "not-started".to_string(),
            error: None,
            stats: None,
            receivers: Vec::new(),
            teardown_ms: 0,
        }
    }

    /// The receiver that gave up, if the session ended because one left.
    pub fn gave_up(&self) -> Option<&ReceiverLine> {
        self.receivers.iter().find(|receiver| {
            receiver.state == "gave-up" || (receiver.state == "failed" && receiver.error.is_some())
        })
    }

    /// The encoded bytes `tvpipe` reported, if it ever reported any.
    ///
    /// Its counters are sent once a second **while frames flow**. A run that
    /// ends before the first one-second report has no byte count at all;
    /// that is reported as absent rather than as zero.
    pub fn video_bytes(&self) -> Option<u64> {
        self.stats.as_ref().map(|stats| stats.video_bytes)
    }
}

fn receiver_line(info: &tvpipe::ReceiverInfo) -> ReceiverLine {
    ReceiverLine {
        name: info.name.clone(),
        state: info.state.as_str().to_string(),
        code: info.code.clone(),
        error: info.error.clone(),
        delay_ms: info.delay_ms,
    }
}

/// A sink that records frames instead of sending them.
///
/// The pipeline's rules - the first frame is sent, an unchanged map sends
/// only the keepalive cadence, a changed publish sends one at once - are
/// tested against this, so a CI machine without a television (or a GPU)
/// still checks them.
pub struct MemorySink {
    receiver: Receiver,
    pub frames: Vec<(Duration, Vec<u8>)>,
    pub state: SinkState,
}

impl MemorySink {
    pub fn new() -> Self {
        Self {
            receiver: Receiver::at_address("127.0.0.1").expect("a local address"),
            frames: Vec::new(),
            state: SinkState::Streaming,
        }
    }

    pub fn frames(&self) -> usize {
        self.frames.len()
    }
}

impl Default for MemorySink {
    fn default() -> Self {
        Self::new()
    }
}

impl FrameSink for MemorySink {
    fn state(&self) -> SinkState {
        self.state
    }

    fn push(&mut self, frame: &[u8], pts: Duration) -> Result<Push, String> {
        if self.state == SinkState::Ended {
            return Err("the sink ended".into());
        }
        self.frames.push((pts, frame.to_vec()));
        Ok(Push::Queued)
    }

    fn receivers(&self) -> Vec<ReceiverLine> {
        Vec::new()
    }

    fn describe(&self) -> String {
        format!("in memory (test, receiver {})", self.receiver.address)
    }
}
