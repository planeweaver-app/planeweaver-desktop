//! macOS display enumeration and capture.
//!
//! Enumeration uses `CGGetActiveDisplayList` for the list of displays and
//! `CGDisplayBounds` / `CGDisplayPixelsWide` for their geometry and scale,
//! with the main display (`CGMainDisplayID`) marked primary. The display id is
//! the `CGDirectDisplayID`, the same value GPUI uses as its `DisplayId`, so
//! the picker and `--list-displays` agree. Capture is still unimplemented.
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
            graphics::displays()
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

#[cfg(target_os = "macos")]
mod graphics {
    use super::{CaptureError, Display, DisplayId};

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGPoint {
        x: f64,
        y: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGSize {
        width: f64,
        height: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGRect {
        origin: CGPoint,
        size: CGSize,
    }

    type CGDirectDisplayID = u32;

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGGetActiveDisplayList(
            max_displays: u32,
            active_displays: *mut CGDirectDisplayID,
            display_count: *mut u32,
        ) -> i32;
        fn CGDisplayBounds(display: CGDirectDisplayID) -> CGRect;
        fn CGDisplayPixelsWide(display: CGDirectDisplayID) -> usize;
        fn CGDisplayPixelsHigh(display: CGDirectDisplayID) -> usize;
        fn CGMainDisplayID() -> CGDirectDisplayID;
    }

    pub(super) fn displays() -> Result<Vec<Display>, CaptureError> {
        let mut ids = vec![0 as CGDirectDisplayID; 64];
        let mut count = 0u32;
        let result =
            unsafe { CGGetActiveDisplayList(ids.len() as u32, ids.as_mut_ptr(), &mut count) };
        if result != 0 {
            return Err(CaptureError::Failed(format!(
                "CoreGraphics could not list the active displays (error {result})"
            )));
        }
        ids.truncate((count as usize).min(ids.len()));
        let main = unsafe { CGMainDisplayID() };

        // Sort in the same order the picker shows: primary first, then left
        // to right, top to bottom, then the stable display id.
        let mut monitors: Vec<(CGDirectDisplayID, CGRect, f32, bool)> = ids
            .into_iter()
            .map(|id| {
                let bounds = unsafe { CGDisplayBounds(id) };
                let logical_width = bounds.size.width.max(1.0);
                let pixels_wide = unsafe { CGDisplayPixelsWide(id) } as f32;
                let pixels_high = unsafe { CGDisplayPixelsHigh(id) } as f32;
                // A display with no pixel readback still has its logical size.
                let scale_factor = if pixels_wide > 0.0 && pixels_high > 0.0 {
                    (pixels_wide / logical_width).max(1.0)
                } else {
                    1.0
                };
                (id, bounds, scale_factor, id == main)
            })
            .collect();
        monitors.sort_by(|left, right| {
            right
                .3
                .cmp(&left.3)
                .then(left.1.origin.x.total_cmp(&right.1.origin.x))
                .then(left.1.origin.y.total_cmp(&right.1.origin.y))
                .then(left.0.cmp(&right.0))
        });

        Ok(monitors
            .into_iter()
            .enumerate()
            .map(|(index, (id, bounds, scale_factor, primary))| Display {
                id: DisplayId(u64::from(id)),
                name: format!("Display {}", index + 1),
                bounds: crate::Bounds {
                    x: bounds.origin.x.round() as i32,
                    y: bounds.origin.y.round() as i32,
                    width: bounds.size.width.round().max(1.0) as u32,
                    height: bounds.size.height.round().max(1.0) as u32,
                },
                scale_factor,
                primary,
            })
            .collect())
    }
}
