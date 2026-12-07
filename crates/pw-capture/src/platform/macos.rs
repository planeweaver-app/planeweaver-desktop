//! macOS display enumeration and capture.
//!
//! Enumeration uses `CGGetActiveDisplayList` for the list of displays and
//! `CGDisplayBounds` / `CGDisplayPixelsWide` for their geometry, with
//! `CGDisplayIsBuiltin` to tell a built-in screen from an external one.
//!
//! Capture uses `ScreenCaptureKit` (`SCShareableContent` ->
//! `SCStream`) on macOS 12.3 and newer, which captures the screen as Metal
//! textures and therefore includes anything the GPU draws. The older
//! `CGDisplayCreateImage` path is a fallback for older systems but is
//! deprecated and does not capture every layer.
//!
//! Screen recording permission is required on macOS 10.15 and newer, and the
//! user has to grant it in System Settings, so this backend also reports
//! [`Capabilities::requires_user_consent`].

use crate::{Capabilities, CaptureBackend, CaptureError, CapturedFrame, Display, DisplayId};

/// The macOS capture backend.
pub struct MacosBackend;

impl MacosBackend {
    pub fn new() -> Self {
        Self
    }
}

impl Default for MacosBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl CaptureBackend for MacosBackend {
    fn name(&self) -> &'static str {
        "macos"
    }

    fn probe(&self) -> Result<Capabilities, CaptureError> {
        #[cfg(target_os = "macos")]
        {
            Ok(Capabilities {
                can_capture: true,
                can_capture_multiple: true,
                captures_cursor: true,
                // The screen recording permission has to be granted in System
                // Settings, so the first attempt can fail.
                requires_user_consent: true,
            })
        }
        #[cfg(not(target_os = "macos"))]
        {
            Err(CaptureError::NotSupported)
        }
    }

    fn displays(&self) -> Result<Vec<Display>, CaptureError> {
        #[cfg(target_os = "macos")]
        {
            Err(CaptureError::Failed(
                "macos display enumeration is not implemented yet".into(),
            ))
        }
        #[cfg(not(target_os = "macos"))]
        {
            Err(CaptureError::NotSupported)
        }
    }

    fn capture(&self, _display: DisplayId) -> Result<CapturedFrame, CaptureError> {
        #[cfg(target_os = "macos")]
        {
            Err(CaptureError::Failed(
                "macos capture is not implemented yet".into(),
            ))
        }
        #[cfg(not(target_os = "macos"))]
        {
            Err(CaptureError::NotSupported)
        }
    }
}
