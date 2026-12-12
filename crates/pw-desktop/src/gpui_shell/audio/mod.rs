//! The presented video's sound, on the machine that presents.
//!
//! # Where the sound goes
//!
//! To the default sink of the machine running Planeweaver — the projector's
//! HDMI output when that is what the system's default output is. A cast to a
//! Chromecast is a separate, video-only path (`tvpipe`); nothing here sends
//! sound to it, and no surface may say that it does.
//!
//! # Two backends, one interface
//!
//! Linux and the other Unix desktops talk to PipeWire ([`pipewire`]), the
//! session the screen cast already uses, which is why the application needs
//! no second audio dependency and the AppImage no second library. macOS and
//! Windows have no backend yet: they get [`none`], which reports that the
//! platform has no sound output so the sheet offers no control and no video
//! claims to be audible.
//!
//! # Decoding is not here
//!
//! The decoder process (`packaging/ffmpeg-runner.c`, LGPL) decodes the audio
//! and resamples it to 48 kHz stereo `s16`; this module moves the bytes to
//! the device and applies the presentation's gain, which is why a volume
//! change never restarts the stream or loses the picture's place in the file.
//! The licence of the backend is the PipeWire crate's (MIT) over the MIT
//! `libpipewire` already linked for capture.
//!
//! # Clocking
//!
//! The samples are pushed into a small ring and the stream asks for them at
//! the graph's own pace, so the sound keeps PipeWire's clock.
//! [`AudioOut::position`] reports where the sound actually is — the stream's
//! position minus the delay to the device — which is what the players'
//! window compares a frame's timestamp against. That comparison is measured,
//! never assumed: it is what the player trace's drift column is made of.

#[cfg(all(unix, not(target_os = "macos")))]
mod pipewire;
#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) use pipewire::{AudioOut, SoundPosition};

#[cfg(not(all(unix, not(target_os = "macos"))))]
mod none;
#[cfg(not(all(unix, not(target_os = "macos"))))]
pub(crate) use none::{AudioOut, SoundPosition};
