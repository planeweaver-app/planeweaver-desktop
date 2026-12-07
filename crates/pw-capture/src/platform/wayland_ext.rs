//! Wayland capture through `ext-image-copy-capture-v1`.
//!
//! This is the **successor** to `zwlr_screencopy_manager_v1`, which upstream
//! wlroots now marks deprecated: *"Note! This protocol is deprecated and not
//! intended for production use. The ext-image-copy-capture-v1 protocol
//! should be used instead."*
//!
//! It is implemented by the wlroots-based compositors: Sway (1.11+),
//! Hyprland, river and, on `main`, niri. It is **not** implemented by
//! Mutter (GNOME) or KWin (KDE) — neither exposes any capture protocol of
//! its own, which is why the portal remains the portable path.
//!
//! Why prefer it over the deprecated protocol:
//!
//! * it is the one the ecosystem is moving to,
//! * it has no consent dialog, because the compositor implements it directly
//!   rather than delegating to a portal,
//! * it has a `stopped` event, so a session that ends is reported rather
//!   than inferred from a missing frame.
//!
//! Why it is not the only path:
//!
//! * the protocol is still in **staging**,
//! * the capture-source managers are not yet in the `wayland-protocols`
//!   crate, so the bindings have to be generated with `wayland-scanner`,
//! * and several compositors implement only the deprecated version.
//!
//! The mechanism, in outline:
//!
//! 1. Bind `ext_image_copy_capture_manager_v1` and the relevant
//!    `ext_image_capture_source_manager_v1`.
//! 2. Create a capture session for an output (or a region of one).
//! 3. The session sends frames; the client copies them into a `wl_shm` or
//!    `dmabuf` buffer.
//! 4. The session reports `stopped` when it ends.
//!
//! Two failure modes to handle:
//!
//! * **A DPMS-off output never produces a frame.** The request simply never
//!   completes. Every frame wait needs a timeout.
//! * **Hyprland gates this path behind a permission.** Its `screencopy`
//!   permission defaults to `ASK` and covers *"Access to your screen
//!   without going through xdg-desktop-portal-hyprland"*. If it is refused,
//!   the frames come back black with a "permission denied" message.

use crate::{Capabilities, CaptureBackend, CaptureError, CapturedFrame, Display, DisplayId};

/// The `ext-image-copy-capture-v1` backend.
pub struct WaylandExtImageCopyBackend;

impl WaylandExtImageCopyBackend {
    pub fn new() -> Self {
        Self
    }
}

impl Default for WaylandExtImageCopyBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl CaptureBackend for WaylandExtImageCopyBackend {
    fn name(&self) -> &'static str {
        "wayland-ext-image-copy-capture"
    }

    fn probe(&self) -> Result<Capabilities, CaptureError> {
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            if std::env::var("WAYLAND_DISPLAY").is_err() {
                return Err(CaptureError::NotSupported);
            }
            // A compositor implements this protocol only by advertising the
            // global. Checking the registry is the honest test: a compositor
            // without `ext_image_capture_source_manager_v1` cannot be
            // captured this way, whatever else it supports.
            if !super::wayland_outputs::is_advertised("ext_image_capture_source_manager_v1")? {
                return Err(CaptureError::NotSupported);
            }
            // Even where the protocol is advertised, this build has not
            // implemented the copy path (the bindings have to be generated
            // with `wayland-scanner` first; see the module note). Reporting a
            // capability here would let the registry pick a backend that
            // fails on the first frame, so the honest answer is still
            // `NotSupported` and the registry moves on to one that works.
            Err(CaptureError::NotSupported)
        }
        #[cfg(not(all(unix, not(target_os = "macos"))))]
        {
            Err(CaptureError::NotSupported)
        }
    }

    fn displays(&self) -> Result<Vec<Display>, CaptureError> {
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            // Listing outputs does not need the copy path: it is the same
            // `wl_output`/xdg-output enumeration every Wayland backend uses.
            super::wayland_outputs::enumerate()
        }
        #[cfg(not(all(unix, not(target_os = "macos"))))]
        {
            Err(CaptureError::NotSupported)
        }
    }

    fn capture(&self, _display: DisplayId) -> Result<CapturedFrame, CaptureError> {
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            Err(CaptureError::Failed(
                "ext-image-copy-capture is not implemented yet".into(),
            ))
        }
        #[cfg(not(all(unix, not(target_os = "macos"))))]
        {
            Err(CaptureError::NotSupported)
        }
    }
}
