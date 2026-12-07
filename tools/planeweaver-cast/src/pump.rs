//! The rule that keeps a static map quiet.
//!
//! A projection that has not changed must not be rendered, encoded or sent.
//! The rule is simple and lives here, once:
//!
//! 1. the first frame is always sent;
//! 2. a forced frame is sent (a receiver that reconnected has a blank screen);
//! 3. after that, a poll that finds no change in the **published** fog or in
//!    the player-visible tokens sends nothing.
//!
//! Everything the rule needs is cheap: the session file's length and mtime are
//! checked, its bytes are compared before parsing, and the published snapshot
//! is applied with `FogGrid::apply_published`, which returns `None` when not a
//! cell differs. A save that only moved the DM's working fog - a stroke in
//! progress - therefore costs a parse and sends no frame.

use std::time::{Duration, Instant};

use crate::frame::FrameProducer;
use crate::sink::{FrameSink, Push, SinkState};
use crate::source::{Change, Source};

/// What one tick did.
#[derive(Debug)]
pub enum Tick {
    /// No change; nothing was rendered and nothing was sent.
    Idle,
    /// The session file was there but could not be used this time. Not fatal.
    Stale(String),
    /// A frame was rendered and handed to the sink.
    Sent {
        push: Push,
        render_ms: f64,
        change: Change,
        notes: Vec<String>,
        frame: Vec<u8>,
    },
}

/// The pump: polls the source and pushes a frame only when the picture moved.
pub struct Pump {
    frames_sent: u64,
    renders: u64,
    /// A frame is due: the first one, or one after a reconnect. The source
    /// does not have to have changed for it to be sent.
    pending: bool,
}

impl Default for Pump {
    fn default() -> Self {
        Self::new()
    }
}

impl Pump {
    pub fn new() -> Self {
        Self {
            frames_sent: 0,
            renders: 0,
            pending: true,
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
        if !forced && !refresh.change.is_change() {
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
        Ok(Tick::Sent {
            push,
            render_ms,
            change: refresh.change,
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
