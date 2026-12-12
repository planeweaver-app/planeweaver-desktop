//! No sound backend on this platform, yet.
//!
//! macOS keeps its audio outside PipeWire and Windows outside it too; each
//! needs its own backend (CoreAudio, WASAPI) and neither is built here. The
//! shape is the same as [`super::pipewire`]'s so the rest of the application
//! does not branch: [`AudioOut::available`] is `false`, the sheet draws no
//! sound control, and a presented video is silent exactly as it was before
//! audio existed.

use std::time::Instant;

/// The rate a backend would resample to. Fixed here too so the runner, the
/// caller and a future backend cannot disagree.
pub(crate) const SAMPLE_RATE: u32 = 48_000;
/// Stereo.
pub(crate) const CHANNELS: u32 = 2;

/// Where a backend would say the sound is. Never produced here.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct SoundPosition {
    pub media_seconds: f64,
    pub captured: Instant,
    pub latency_seconds: f64,
}

/// A platform with no backend.
pub(crate) struct AudioOut {
    _private: (),
}

impl AudioOut {
    /// Always false: this platform has no sound output for a presentation.
    pub(crate) const fn available() -> bool {
        false
    }

    /// Always a refusal, so a caller can say why a video stays silent.
    pub(crate) fn start(
        _pipe: impl std::io::Read + Send + 'static,
    ) -> Result<Option<Self>, String> {
        Err("this platform has no sound output for a presentation yet".to_string())
    }

    pub(crate) fn set_muted(&self, _muted: bool) {}

    pub(crate) fn set_volume(&self, _volume: f32) {}

    pub(crate) fn position(&self) -> Option<SoundPosition> {
        None
    }

    /// Always zero: there is no ring here, so the picture has nothing to wait
    /// for and the players' window holds its frames on the model alone.
    pub(crate) fn queued_seconds(&self) -> f64 {
        0.0
    }

    pub(crate) fn underflows(&self) -> u64 {
        0
    }

    pub(crate) fn overflows(&self) -> u64 {
        0
    }
}
