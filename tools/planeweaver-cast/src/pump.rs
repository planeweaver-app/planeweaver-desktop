//! The rule that keeps a map alive without rendering it at video rate.
//!
//! A Cast receiver is a live player, not a still-image viewer. When the
//! media stream goes silent its media clock stops, the screen goes black, and
//! the receiver tears the mirroring session down (the Smart Projector here
//! does it after about 20 s). A projection that only changes on a DM's stroke
//! therefore cannot send one frame and wait.
//!
//! The rule the pump enforces:
//!
//! 1. the first frame is always sent;
//! 2. a forced frame is sent (a receiver that reconnected has a blank screen);
//! 3. a real change in the **published** fog or in the player-visible tokens
//!    is sent at once;
//! 4. otherwise a keepalive frame is sent every [`DEFAULT_KEEPALIVE`], so the
//!    receiver's clock keeps moving and the session stays alive.
//!
//! The keepalive is deliberately slow (2 fps by default, against the 30 fps
//! the stream is allowed): it costs one render and one encode every 500 ms,
//! not a video. Changes still go out on the next poll, in the same tick.
//!
//! Everything else stays cheap: the session file's length and mtime are
//! checked, its bytes are compared before parsing, and the published snapshot
//! is applied with `FogGrid::apply_published`, which returns `None` when not a
//! cell differs. A save that only moved the DM's working fog - a stroke in
//! progress - therefore costs a parse and no extra frame beyond the cadence.

use std::time::{Duration, Instant};

use crate::frame::FrameProducer;
use crate::sink::{FrameSink, Push, SinkState};
use crate::source::{Change, Source};

/// How often a frame is sent when the picture has not changed.
///
/// A receiver whose stream stops advancing kills the session; 500 ms keeps a
/// live clock without turning a static map into a video.
pub const DEFAULT_KEEPALIVE: Duration = Duration::from_millis(500);

/// What one tick did.
#[derive(Debug)]
pub enum Tick {
    /// No change and no keepalive due; nothing was rendered and nothing sent.
    Idle,
    /// The session file was there but could not be used this time. Not fatal.
    Stale(String),
    /// A frame was rendered and handed to the sink.
    Sent {
        push: Push,
        render_ms: f64,
        change: Change,
        /// This frame went out only to keep the receiver's clock moving.
        keepalive: bool,
        notes: Vec<String>,
        frame: Vec<u8>,
    },
}

/// The pump: polls the source, sends changes at once and a keepalive on a
/// slow cadence so a live receiver never goes silent.
pub struct Pump {
    frames_sent: u64,
    renders: u64,
    keepalive_frames: u64,
    /// A frame is due: the first one, or one after a reconnect. The source
    /// does not have to have changed for it to be sent.
    pending: bool,
    /// The baseline cadence. `Duration::MAX` turns it off (tests that only
    /// care about changes), which the tool never does.
    keepalive: Duration,
    /// The media time of the last frame handed to the sink.
    last_sent: Option<Duration>,
}

impl Default for Pump {
    fn default() -> Self {
        Self::new()
    }
}

impl Pump {
    pub fn new() -> Self {
        Self::with_keepalive(DEFAULT_KEEPALIVE)
    }

    /// A pump with an explicit baseline cadence. `Duration::MAX` means "only
    /// a change or a forced frame is sent".
    pub fn with_keepalive(keepalive: Duration) -> Self {
        Self {
            frames_sent: 0,
            renders: 0,
            keepalive_frames: 0,
            pending: true,
            keepalive,
            last_sent: None,
        }
    }

    /// Whether a keepalive frame is due at `clock`.
    fn keepalive_due(&self, clock: Duration) -> bool {
        if self.keepalive == Duration::MAX {
            return false;
        }
        match self.last_sent {
            None => true,
            Some(last) => clock.saturating_sub(last) >= self.keepalive,
        }
    }

    /// One poll.
    ///
    /// `clock` is the session's media time, which becomes the frame's
    /// presentation timestamp. It is the stream's own elapsed time, not a
    /// counter of frames: a map that changes after a minute of silence must
    /// arrive with a timestamp after a minute, not one 33 ms after the last
    /// frame, or the receiver would schedule it in the past.
    pub fn tick<P: FrameProducer + ?Sized, S: FrameSink + ?Sized>(
        &mut self,
        clock: Duration,
        source: &mut Source,
        producer: &mut P,
        sink: &mut S,
    ) -> Result<Tick, String> {
        if sink.state() == SinkState::Ended {
            return Err("the cast session ended".to_string());
        }

        let refresh = match source.refresh() {
            Ok(refresh) => refresh,
            Err(note) => return Ok(Tick::Stale(note)),
        };
        let forced = std::mem::take(&mut self.pending);
        let changed = refresh.change.is_change();
        let keepalive = !forced && !changed && self.keepalive_due(clock);
        if !forced && !changed && !keepalive {
            return Ok(Tick::Idle);
        }

        let started = Instant::now();
        let frame = producer.frame(&mut source.document)?;
        let render_ms = started.elapsed().as_secs_f64() * 1000.0;
        let (width, height) = producer.dimensions();
        let expected = (width as usize) * (height as usize) * 4;
        if frame.len() != expected {
            return Err(format!(
                "the renderer returned {} bytes for a {width}x{height} frame, not {expected}",
                frame.len()
            ));
        }

        let push = sink.push(&frame, clock)?;
        self.frames_sent += 1;
        self.renders += 1;
        if keepalive {
            self.keepalive_frames += 1;
        }
        self.last_sent = Some(clock);
        Ok(Tick::Sent {
            push,
            render_ms,
            change: refresh.change,
            keepalive,
            notes: refresh.notes,
            frame,
        })
    }

    /// Ask for a frame even though nothing changed.
    ///
    /// This is what a receiver that dropped out and came back needs: its
    /// screen is blank, and the picture it had is no longer on it.
    pub fn force(&mut self) {
        self.pending = true;
    }

    pub fn frames_sent(&self) -> u64 {
        self.frames_sent
    }

    pub fn renders(&self) -> u64 {
        self.renders
    }

    /// How many of the sent frames were keepalives (the picture did not
    /// change).
    pub fn keepalive_frames(&self) -> u64 {
        self.keepalive_frames
    }

    /// The cadence in use, for the report.
    pub fn keepalive(&self) -> Duration {
        self.keepalive
    }
}

/// Describe a change in one line, without copying the world.
pub fn describe_change(change: &Change) -> String {
    let mut parts = Vec::new();
    if let Some(region) = change.fog {
        parts.push(format!(
            "fog {}..{} x {}..{}",
            region.min_x, region.max_x, region.min_y, region.max_y
        ));
    }
    if change.tokens_changed {
        parts.push("tokens".to_string());
    }
    if parts.is_empty() {
        "first frame".to_string()
    } else {
        parts.join(", ")
    }
}
