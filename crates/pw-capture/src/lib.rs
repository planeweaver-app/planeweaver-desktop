//! Screen enumeration and capture, behind one trait.
//!
//! The rule this crate exists to enforce: **a capture backend that fails
//! must never take the application down.** Every platform difference lives
//! behind [`CaptureBackend`]; the application only ever sees the trait, so a
//! missing Wayland portal, a denied permission or a compositor that refuses
//! to hand out a buffer degrades to "no preview" and nothing else.
//!
//! The backends, in the order the registry prefers them:
//!
//! | Order | Backend | Platform | Mechanism |
//! |---|---|---|---|
//! | 1 | [`windows::WindowsBackend`] | Windows | `QueryDisplayConfig` / DXGI output enumeration |
//! | 1 | [`x11::X11Backend`] | Linux/X11 | `x11rb` RandR monitor enumeration |
//! | 2 | [`wayland_ext::WaylandExtImageCopyBackend`] | Linux/Wayland | `ext-image-copy-capture-v1`; no consent dialog |
//! | 3 | [`wayland_wlr::WaylandWlrBackend`] | Linux/Wayland | `zwlr_screencopy_manager_v1`; deprecated upstream, still implemented |
//! | 4 | [`wayland_portal::WaylandPortalBackend`] | Linux/Wayland | `org.freedesktop.portal.ScreenCast` + PipeWire; the portable path |
//!
//! The registry probes them in order and keeps the first that reports itself
//! usable. If a backend later fails at runtime, the registry demotes it and
//! tries the next one; it never panics and never retries a backend that
//! reported itself unusable.

use std::fmt;
use std::sync::{Arc, Mutex};

/// A display identifier, opaque to the application.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DisplayId(pub u64);

/// Where a display sits in the desktop's coordinate space, in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// A display the application can show something on.
#[derive(Debug, Clone, PartialEq)]
pub struct Display {
    pub id: DisplayId,
    /// A human-readable name, e.g. `"DP-2"` or `"HDMI-1"`.
    pub name: String,
    pub bounds: Bounds,
    /// Device pixels per logical pixel.
    pub scale_factor: f32,
    /// Whether this is the desktop's main display.
    pub primary: bool,
}

/// What a backend can and cannot do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capabilities {
    /// Whether frames can be captured at all.
    pub can_capture: bool,
    /// Whether several displays can be captured at once.
    pub can_capture_multiple: bool,
    /// Whether the captured frame includes the mouse cursor.
    pub captures_cursor: bool,
    /// Whether the user has to confirm the capture in a system dialog.
    ///
    /// This is the important one on Wayland: the XDG portal shows a dialog,
    /// so a capture cannot start unattended. The application surfaces this
    /// to the user instead of hanging.
    pub requires_user_consent: bool,
}

impl Default for Capabilities {
    fn default() -> Self {
        Self {
            can_capture: false,
            can_capture_multiple: false,
            captures_cursor: false,
            requires_user_consent: true,
        }
    }
}

/// A captured frame.
#[derive(Debug, Clone, PartialEq)]
pub struct CapturedFrame {
    pub display: DisplayId,
    /// Tightly packed RGBA, 8 bits per channel.
    pub pixels: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// Why a capture operation failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptureError {
    /// The backend does not exist on this platform.
    NotSupported,
    /// The user denied the capture, or the portal refused.
    PermissionDenied,
    /// The compositor refused to hand out a buffer for this display.
    Refused,
    /// The backend is temporarily unusable; another one may work.
    TemporarilyUnavailable,
    /// Something else went wrong.
    Failed(String),
}

impl fmt::Display for CaptureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CaptureError::NotSupported => write!(f, "capture is not supported on this platform"),
            CaptureError::PermissionDenied => write!(f, "capture permission was denied"),
            CaptureError::Refused => write!(f, "the display server refused the capture"),
            CaptureError::TemporarilyUnavailable => write!(f, "capture is temporarily unavailable"),
            CaptureError::Failed(message) => write!(f, "capture failed: {message}"),
        }
    }
}

impl std::error::Error for CaptureError {}

/// A platform-specific way to enumerate displays and grab frames.
///
/// Implementations must be *total*: they return errors, they never panic and
/// they never abort the process. A backend that cannot work on the current
/// machine returns [`CaptureError::NotSupported`] from
/// [`CaptureBackend::probe`] and the registry moves on.
pub trait CaptureBackend: Send + Sync {
    /// A stable name, used in diagnostics and in the settings UI.
    fn name(&self) -> &'static str;

    /// Whether this backend can work here and now.
    fn probe(&self) -> Result<Capabilities, CaptureError>;

    /// List the displays.
    fn displays(&self) -> Result<Vec<Display>, CaptureError>;

    /// Grab one frame from a display.
    fn capture(&self, display: DisplayId) -> Result<CapturedFrame, CaptureError>;
}

/// A backend that has been probed and found usable.
pub struct ActiveBackend {
    backend: Arc<dyn CaptureBackend>,
    capabilities: Capabilities,
    /// The index of this backend in the candidate list, so it can be demoted.
    index: usize,
}

/// The result of probing: the backend in use and, if there is one, why the
/// others were skipped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackendChoice {
    pub name: &'static str,
    /// Why each lower-priority backend was not chosen.
    pub skipped: Vec<(&'static str, CaptureError)>,
}

impl ActiveBackend {
    pub fn name(&self) -> &'static str {
        self.backend.name()
    }

    pub fn capabilities(&self) -> Capabilities {
        self.capabilities
    }

    pub fn displays(&self) -> Result<Vec<Display>, CaptureError> {
        self.backend.displays()
    }

    pub fn capture(&self, display: DisplayId) -> Result<CapturedFrame, CaptureError> {
        self.backend.capture(display)
    }
}

/// Picks a capture backend and keeps working when one fails.
pub struct CaptureRegistry {
    candidates: Vec<Arc<dyn CaptureBackend>>,
    chosen: Mutex<Option<ActiveBackend>>,
    /// Candidates that failed at runtime and are not tried again.
    demoted: Mutex<Vec<usize>>,
}

impl CaptureRegistry {
    /// Build a registry from the backends for the current platform, in
    /// priority order.
    pub fn for_current_platform() -> Self {
        Self::new(platform_candidates())
    }

    /// Build a registry from an explicit list, in priority order.
    pub fn new(candidates: Vec<Arc<dyn CaptureBackend>>) -> Self {
        Self {
            candidates,
            chosen: Mutex::new(None),
            demoted: Mutex::new(Vec::new()),
        }
    }

    /// Probe the candidates in order and keep the first usable one.
    ///
    /// The chosen backend is remembered, so this is cheap to call again.
    pub fn resolve(&self) -> Result<BackendChoice, CaptureError> {
        let mut guard = self.chosen.lock().expect("capture registry poisoned");
        if let Some(active) = guard.as_ref() {
            return Ok(BackendChoice {
                name: active.name(),
                skipped: Vec::new(),
            });
        }

        let demoted = self.demoted.lock().expect("capture registry poisoned");
        let mut skipped = Vec::new();
        for (index, candidate) in self.candidates.iter().enumerate() {
            if demoted.contains(&index) {
                skipped.push((candidate.name(), CaptureError::TemporarilyUnavailable));
                continue;
            }
            match candidate.probe() {
                Ok(capabilities) => {
                    let name = candidate.name();
                    *guard = Some(ActiveBackend {
                        backend: Arc::clone(candidate),
                        capabilities,
                        index,
                    });
                    return Ok(BackendChoice { name, skipped });
                }
                Err(error) => skipped.push((candidate.name(), error)),
            }
        }

        Err(CaptureError::Failed(format!(
            "no capture backend available: {}",
            skipped
                .iter()
                .map(|(name, error)| format!("{name}: {error}"))
                .collect::<Vec<_>>()
                .join(", ")
        )))
    }

    /// The active backend, if one has been resolved.
    pub fn active(&self) -> Option<ActiveBackend> {
        let guard = self.chosen.lock().expect("capture registry poisoned");
        guard.as_ref().map(|active| ActiveBackend {
            backend: Arc::clone(&active.backend),
            capabilities: active.capabilities,
            index: active.index,
        })
    }

    /// Capture a frame, demoting the current backend if it fails.
    ///
    /// This is the "failing backends do not crash the application" rule made
    /// concrete: a backend that returns an error is removed from the
    /// candidate list for the rest of this session and the next one is tried.
    pub fn capture(&self, display: DisplayId) -> Result<CapturedFrame, CaptureError> {
        // Resolve on demand, so a caller never has to remember to probe first.
        if self.active().is_none() {
            self.resolve()?;
        }
        let active = self.active().ok_or(CaptureError::TemporarilyUnavailable)?;
        match active.capture(display) {
            Ok(frame) => Ok(frame),
            Err(error) => {
                // Demote the failing backend and try the next one.
                {
                    let mut demoted = self.demoted.lock().expect("capture registry poisoned");
                    if !demoted.contains(&active.index) {
                        demoted.push(active.index);
                    }
                }
                {
                    let mut guard = self.chosen.lock().expect("capture registry poisoned");
                    *guard = None;
                }
                if self.resolve().is_ok() {
                    if let Some(next) = self.active() {
                        if let Ok(frame) = next.capture(display) {
                            return Ok(frame);
                        }
                    }
                }
                Err(error)
            }
        }
    }
}

/// The backend candidates for the current platform, in priority order.
fn platform_candidates() -> Vec<Arc<dyn CaptureBackend>> {
    #[cfg(target_os = "windows")]
    {
        vec![Arc::new(platform::windows::WindowsBackend::new())]
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let mut candidates: Vec<Arc<dyn CaptureBackend>> = Vec::new();
        // A Wayland session may also expose XWayland, so the Wayland tiers
        // are registered first and X11 is the last-resort fallback. An X11
        // session has no Wayland display and registers only X11.
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            // On Wayland the order is by *capability*, not by preference:
            // a compositor that implements a capture protocol directly is
            // used before the portal, because it needs no consent dialog.
            // The portal is the portable fallback and the only path on
            // GNOME and KDE, which implement no capture protocol.
            candidates.push(Arc::new(
                platform::wayland_ext::WaylandExtImageCopyBackend::new(),
            ));
            candidates.push(Arc::new(platform::wayland_wlr::WaylandWlrBackend::new()));
            candidates.push(Arc::new(
                platform::wayland_portal::WaylandPortalBackend::new(),
            ));
        }
        // Always a candidate: its own probe refuses when DISPLAY is absent
        // or when the server will not hand out pixels. It is last so that a
        // Wayland session never picks XWayland over a working Wayland path.
        candidates.push(Arc::new(platform::x11::X11Backend::new()));
        candidates
    }
    #[cfg(target_os = "macos")]
    {
        vec![Arc::new(platform::macos::MacosBackend::new())]
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", unix)))]
    {
        Vec::new()
    }
}

pub mod platform;

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeBackend {
        name: &'static str,
        probe_result: Result<Capabilities, CaptureError>,
        displays: Vec<Display>,
        capture_result: Result<CapturedFrame, CaptureError>,
    }

    impl FakeBackend {
        fn new(name: &'static str, probe_result: Result<Capabilities, CaptureError>) -> Self {
            Self {
                name,
                probe_result,
                displays: Vec::new(),
                capture_result: Ok(CapturedFrame {
                    display: DisplayId(0),
                    pixels: Vec::new(),
                    width: 0,
                    height: 0,
                }),
            }
        }
    }

    impl CaptureBackend for FakeBackend {
        fn name(&self) -> &'static str {
            self.name
        }
        fn probe(&self) -> Result<Capabilities, CaptureError> {
            self.probe_result.clone()
        }
        fn displays(&self) -> Result<Vec<Display>, CaptureError> {
            Ok(self.displays.clone())
        }
        fn capture(&self, _display: DisplayId) -> Result<CapturedFrame, CaptureError> {
            self.capture_result.clone()
        }
    }

    #[test]
    fn the_first_usable_backend_wins() {
        let registry = CaptureRegistry::new(vec![
            Arc::new(FakeBackend::new("broken", Err(CaptureError::NotSupported))),
            Arc::new(FakeBackend::new(
                "good",
                Ok(Capabilities {
                    can_capture: true,
                    ..Default::default()
                }),
            )),
        ]);
        let choice = registry.resolve().unwrap();
        assert_eq!(choice.name, "good");
        assert_eq!(choice.skipped.len(), 1);
        assert_eq!(choice.skipped[0].0, "broken");
    }

    #[test]
    fn a_backend_that_fails_at_runtime_is_demoted_not_fatal() {
        let failing = Arc::new(FakeBackend {
            name: "failing",
            probe_result: Ok(Capabilities {
                can_capture: true,
                ..Default::default()
            }),
            displays: Vec::new(),
            capture_result: Err(CaptureError::Refused),
        });
        let working = Arc::new(FakeBackend {
            name: "working",
            probe_result: Ok(Capabilities {
                can_capture: true,
                ..Default::default()
            }),
            displays: Vec::new(),
            capture_result: Ok(CapturedFrame {
                display: DisplayId(7),
                pixels: vec![1, 2, 3],
                width: 1,
                height: 1,
            }),
        });
        let registry = CaptureRegistry::new(vec![failing, working]);
        let frame = registry.capture(DisplayId(7)).unwrap();
        assert_eq!(frame.display, DisplayId(7));
        assert_eq!(registry.active().unwrap().name(), "working");
    }

    #[test]
    fn no_usable_backend_is_an_error_not_a_panic() {
        let registry = CaptureRegistry::new(vec![Arc::new(FakeBackend::new(
            "broken",
            Err(CaptureError::NotSupported),
        ))]);
        assert!(registry.resolve().is_err());
    }

    #[test]
    fn a_demoted_backend_is_not_probed_again() {
        struct CountingBackend {
            probes: Arc<std::sync::atomic::AtomicUsize>,
            capture_result: Result<CapturedFrame, CaptureError>,
        }

        impl CaptureBackend for CountingBackend {
            fn name(&self) -> &'static str {
                "counting"
            }
            fn probe(&self) -> Result<Capabilities, CaptureError> {
                self.probes
                    .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Ok(Capabilities {
                    can_capture: true,
                    ..Default::default()
                })
            }
            fn displays(&self) -> Result<Vec<Display>, CaptureError> {
                Ok(Vec::new())
            }
            fn capture(&self, _display: DisplayId) -> Result<CapturedFrame, CaptureError> {
                self.capture_result.clone()
            }
        }

        let probes = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let failing = Arc::new(CountingBackend {
            probes: Arc::clone(&probes),
            capture_result: Err(CaptureError::Refused),
        });
        let working = Arc::new(FakeBackend {
            name: "working",
            probe_result: Ok(Capabilities {
                can_capture: true,
                ..Default::default()
            }),
            displays: Vec::new(),
            capture_result: Ok(CapturedFrame {
                display: DisplayId(1),
                pixels: vec![0; 4],
                width: 1,
                height: 1,
            }),
        });

        let registry = CaptureRegistry::new(vec![failing, working]);
        assert!(registry.capture(DisplayId(1)).is_ok());
        assert_eq!(probes.load(std::sync::atomic::Ordering::SeqCst), 1);

        // The demoted backend must not be probed again on a later capture.
        assert!(registry.capture(DisplayId(1)).is_ok());
        assert_eq!(probes.load(std::sync::atomic::Ordering::SeqCst), 1);
    }
}
