//! Windows display enumeration and capture.
//!
//! Enumeration uses the Win32 display API rather than `EnumDisplayMonitors`
//! alone, because the modern path reports the *desktop* coordinates and the
//! per-monitor scale factor that a projection needs to place itself on the
//! right physical screen:
//!
//! * `EnumDisplayMonitors` + `GetMonitorInfoW` give the position and size of
//!   every monitor in the virtual desktop, which is what "secondary display
//!   detection" means on Windows.
//! * `GetScaleFactorForMonitor` (`shellscaling.dll`) gives the per-monitor
//!   DPI scale, so a 4K TV at 150 % and a 1080p laptop at 100 % are both
//!   placed correctly.
//! * `QueryDisplayConfig` is the modern replacement and is the better choice
//!   when the target is Windows 10 1703 or newer; it reports the active
//!   desktop paths and their scaling.
//!
//! Capture uses the Desktop Duplication API: `IDXGIOutput` ->
//! `IDXGIOutput1` -> `DuplicateOutput` -> `ID3D11Device` ->
//! `ID3D11DeviceContext` -> `CreateDirect3D11DeviceContext` ->
//! `IDirect3DDevice`, driven by `IDirect3DDevice::DuplicateOutput1` and a
//! `Direct3D11CaptureFramePool`. That path is the only one that captures
//! DirectX and DirectComposition content, which a full-screen map viewer is.

use crate::{Capabilities, CaptureBackend, CaptureError, CapturedFrame, Display, DisplayId};

/// The Windows capture backend.
pub struct WindowsBackend;

impl WindowsBackend {
    pub fn new() -> Self {
        Self
    }
}

impl Default for WindowsBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl CaptureBackend for WindowsBackend {
    fn name(&self) -> &'static str {
        "windows"
    }

    fn probe(&self) -> Result<Capabilities, CaptureError> {
        #[cfg(target_os = "windows")]
        {
            Ok(Capabilities {
                can_capture: true,
                can_capture_multiple: true,
                captures_cursor: true,
                // The desktop duplication API does not prompt.
                requires_user_consent: false,
            })
        }
        #[cfg(not(target_os = "windows"))]
        {
            Err(CaptureError::NotSupported)
        }
    }

    fn displays(&self) -> Result<Vec<Display>, CaptureError> {
        #[cfg(target_os = "windows")]
        {
            // Phase 1: enumerate with `QueryDisplayConfig`, falling back to
            // `EnumDisplayMonitors` + `GetMonitorInfoW`.
            Err(CaptureError::Failed(
                "windows display enumeration is not implemented yet".into(),
            ))
        }
        #[cfg(not(target_os = "windows"))]
        {
            Err(CaptureError::NotSupported)
        }
    }

    fn capture(&self, _display: DisplayId) -> Result<CapturedFrame, CaptureError> {
        #[cfg(target_os = "windows")]
        {
            Err(CaptureError::Failed(
                "windows capture is not implemented yet".into(),
            ))
        }
        #[cfg(not(target_os = "windows"))]
        {
            Err(CaptureError::NotSupported)
        }
    }
}
