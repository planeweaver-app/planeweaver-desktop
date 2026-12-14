//! What this session is, and which screens it can honestly list.
//!
//! Only the shell may do this: it is the layer that asks a compositor IPC,
//! reads GPUI's displays and writes a config. The answer is handed to
//! `pw_app`'s Share panel as one policy value and a list of targets.

use super::*;

#[cfg(all(unix, not(target_os = "macos")))]
use pw_app::share::Compositor;
use pw_app::share::{share_policy, Placement, Platform, ScreenTarget};

/// The session's sharing facts, gathered once at startup.
pub(crate) struct PlatformInfo {
    pub(crate) platform: Platform,
    pub(crate) screens: Vec<ScreenTarget>,
    pub(crate) note: Option<String>,
}

/// Detect the session and list what it can list.
pub(crate) fn detect(app: &App) -> PlatformInfo {
    let platform = detect_platform();
    let policy = share_policy(&platform);
    let (screens, note) = if policy.lists_screens {
        match policy.placement {
            Placement::DisplayId => display_id_screens(app),
            Placement::LiveIpc => match niri_output_names() {
                Some(names) if !names.is_empty() => (
                    names
                        .into_iter()
                        .map(|name| ScreenTarget::new(name.clone(), name))
                        .collect(),
                    None,
                ),
                Some(_) => (Vec::new(), Some("niri reported no outputs.".to_string())),
                None => (
                    Vec::new(),
                    Some("niri is running but `niri msg outputs` did not answer.".to_string()),
                ),
            },
            // Hyprland answered with its monitors, but this build has no live
            // move and writes no rule: the window opens where Hyprland puts
            // it. The list is honest; the picker says the choice cannot pin
            // the window.
            Placement::CompositorDecides => match hyprland_roots() {
                Some(names) if !names.is_empty() => (
                    names
                        .into_iter()
                        .map(|name| ScreenTarget::new(name.clone(), name))
                        .collect(),
                    None,
                ),
                _ => (
                    Vec::new(),
                    Some("Hyprland is running but `hyprctl monitors` did not answer.".to_string()),
                ),
            },
        }
    } else if matches!(
        platform,
        Platform::Wayland(pw_app::share::Compositor::Hyprland { outputs: false })
    ) {
        (
            Vec::new(),
            Some(
                "Hyprland did not answer `hyprctl monitors`, so its outputs cannot be listed \
                 honestly. The players' window opens where Hyprland puts it."
                    .to_string(),
            ),
        )
    } else {
        (Vec::new(), None)
    };
    PlatformInfo {
        platform,
        screens,
        note,
    }
}

/// Detect the session from the environment and the compositor's IPC.
pub(crate) fn detect_platform() -> Platform {
    #[cfg(windows)]
    {
        Platform::Windows
    }
    #[cfg(target_os = "macos")]
    {
        Platform::MacOs
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            if niri_available() {
                return Platform::Wayland(Compositor::Niri);
            }
            if hyprland_roots().is_some() {
                return Platform::Wayland(Compositor::Hyprland { outputs: true });
            }
            let name = desktop_name();
            if name.to_ascii_lowercase().contains("hyprland") {
                return Platform::Wayland(Compositor::Hyprland { outputs: false });
            }
            return Platform::Wayland(Compositor::Other(name));
        }
        if std::env::var_os("DISPLAY").is_some() {
            return Platform::X11;
        }
        Platform::Other("no display server".to_string())
    }
    #[cfg(not(any(windows, unix)))]
    {
        Platform::Other("unknown session".to_string())
    }
}

/// The desktop's own name, for the explanation when there is no IPC.
#[cfg(all(unix, not(target_os = "macos")))]
fn desktop_name() -> String {
    for variable in [
        "XDG_CURRENT_DESKTOP",
        "XDG_SESSION_DESKTOP",
        "DESKTOP_SESSION",
    ] {
        if let Ok(value) = std::env::var(variable) {
            let value = value.trim();
            if !value.is_empty() {
                return value.to_string();
            }
        }
    }
    "this compositor".to_string()
}

/// The displays for a platform whose window manager honours `display_id`.
///
/// Windows enumerates its monitors directly so the picker labels them with
/// the display numbers and physical geometry Windows itself shows. Every
/// other such platform falls back to GPUI's own list.
fn display_id_screens(app: &App) -> (Vec<ScreenTarget>, Option<String>) {
    #[cfg(windows)]
    if let Some(monitors) = windows_monitors().filter(|monitors| !monitors.is_empty()) {
        return (windows_screen_targets(monitors), None);
    }
    gpui_screens(app)
}

/// One monitor as Windows reports it: its `HMONITOR` (the id GPUI uses as
/// `DisplayId`), the device name (`\\.\DISPLAY1`), the physical
/// virtual-desktop rectangle and whether it is the primary display.
#[cfg(any(windows, test))]
#[derive(Debug, Clone, PartialEq, Eq)]
struct WindowsMonitor {
    id: u64,
    device: String,
    left: i32,
    top: i32,
    width: u32,
    height: u32,
    primary: bool,
}

/// The display number in `\\.\DISPLAY<N>`, which is the one Windows
/// Settings shows.
#[cfg(any(windows, test))]
fn windows_display_number(device: &str) -> Option<u32> {
    let (_, suffix) = device.rsplit_once("DISPLAY")?;
    suffix.parse::<u32>().ok().filter(|number| *number > 0)
}

/// Turn Windows' monitor list into picker rows.
///
/// The id is the `HMONITOR` value GPUI uses as `DisplayId`; the label names
/// the same display number Windows Settings shows, with the physical
/// resolution and virtual-desktop position, and marks the primary. Sorting
/// by the Windows display number makes Display 1, Display 2, ... match the
/// system's numbering instead of whatever order `EnumDisplayMonitors`
/// returned.
#[cfg(any(windows, test))]
fn windows_screen_targets(mut monitors: Vec<WindowsMonitor>) -> Vec<ScreenTarget> {
    monitors.sort_by_key(|monitor| {
        (
            windows_display_number(&monitor.device).unwrap_or(u32::MAX),
            monitor.left,
            monitor.top,
            monitor.id,
        )
    });
    monitors
        .into_iter()
        .map(|monitor| {
            let name = match windows_display_number(&monitor.device) {
                Some(number) => format!("Display {number}"),
                None => "Display".to_string(),
            };
            let mut label = format!(
                "{name} · {}×{} at {},{}",
                monitor.width, monitor.height, monitor.left, monitor.top
            );
            if monitor.primary {
                label.push_str(" · primary");
            }
            ScreenTarget::new(monitor.id.to_string(), label)
        })
        .collect()
}

#[cfg(windows)]
fn windows_monitors() -> Option<Vec<WindowsMonitor>> {
    use std::cell::RefCell;
    use windows_sys::Win32::Foundation::{LPARAM, RECT};
    use windows_sys::Win32::Graphics::Gdi::{
        EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;

    unsafe extern "system" fn collect(
        monitor: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        data: LPARAM,
    ) -> windows_sys::core::BOOL {
        let out = unsafe { &*(data as *const RefCell<Vec<WindowsMonitor>>) };
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        let ok = unsafe { GetMonitorInfoW(monitor, &mut info.monitorInfo) };
        if ok != 0 {
            let end = info
                .szDevice
                .iter()
                .position(|&unit| unit == 0)
                .unwrap_or(info.szDevice.len());
            let device = String::from_utf16_lossy(&info.szDevice[..end]);
            let rect = info.monitorInfo.rcMonitor;
            if let Ok(mut monitors) = out.try_borrow_mut() {
                monitors.push(WindowsMonitor {
                    id: monitor as usize as u64,
                    device,
                    left: rect.left,
                    top: rect.top,
                    width: (rect.right - rect.left).max(0) as u32,
                    height: (rect.bottom - rect.top).max(0) as u32,
                    primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
                });
            }
        }
        1
    }

    let monitors = RefCell::new(Vec::new());
    let enumerated = unsafe {
        EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null(),
            Some(collect),
            &monitors as *const _ as LPARAM,
        )
    };
    (enumerated != 0).then(|| monitors.into_inner())
}

/// The displays GPUI knows, for a platform whose window manager honours
/// `display_id`.
///
/// The id is what the window call needs; the label is what a person can
/// recognise, because an X11 or Windows setup has no connector name here.
fn gpui_screens(app: &App) -> (Vec<ScreenTarget>, Option<String>) {
    let displays = app.displays();
    if displays.is_empty() {
        return (
            Vec::new(),
            Some("this session reports no displays.".to_string()),
        );
    }
    let screens = displays
        .iter()
        .enumerate()
        .map(|(index, display)| {
            let bounds = display.bounds();
            ScreenTarget::new(
                u64::from(display.id()).to_string(),
                format!(
                    "Display {} · {}×{} at {},{}",
                    index + 1,
                    bounds.size.width,
                    bounds.size.height,
                    bounds.origin.x,
                    bounds.origin.y
                ),
            )
        })
        .collect();
    (screens, None)
}

/// The monitor names `hyprctl` answers with, or `None` when it did not
/// answer. `Some` with an empty list is also possible and is treated by the
/// caller as an unusable answer.
fn hyprland_roots() -> Option<Vec<String>> {
    let output = Command::new("hyprctl")
        .args(["monitors", "-j"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).ok()?;
    let array = value.as_array()?;
    let mut names: Vec<String> = array
        .iter()
        .filter_map(|monitor| monitor["name"].as_str())
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .collect();
    names.sort();
    Some(names)
}

#[cfg(test)]
mod tests {
    use super::{windows_screen_targets, ScreenTarget, WindowsMonitor};

    fn monitor(
        id: u64,
        device: &str,
        left: i32,
        top: i32,
        width: u32,
        height: u32,
        primary: bool,
    ) -> WindowsMonitor {
        WindowsMonitor {
            id,
            device: device.to_string(),
            left,
            top,
            width,
            height,
            primary,
        }
    }

    #[test]
    fn an_explicit_display_is_a_usable_target() {
        // The id is what the window call uses; the label is what a person
        // reads. Both are carried, so the shell never has to parse a label.
        let target = ScreenTarget::new("42", "Display 1 · 2560×1440");
        assert_eq!(target.id, "42");
        assert!(target.label.contains("2560×1440"));
    }

    #[test]
    fn windows_displays_keep_their_system_numbers_and_physical_geometry() {
        // EnumDisplayMonitors returned Display 2 first. The picker must still
        // call it Display 2, label it with its physical pixels even when its
        // DPI differs from Display 1, and keep the HMONITOR as the id.
        let targets = windows_screen_targets(vec![
            monitor(22, r"\\.\DISPLAY2", 1920, 0, 2560, 1440, false),
            monitor(11, r"\\.\DISPLAY1", 0, 0, 1920, 1080, true),
        ]);
        assert_eq!(targets.len(), 2);
        assert_eq!(targets[0].id, "11");
        assert_eq!(targets[0].label, "Display 1 · 1920×1080 at 0,0 · primary");
        assert_eq!(targets[1].id, "22");
        assert_eq!(targets[1].label, "Display 2 · 2560×1440 at 1920,0");
    }

    #[test]
    fn a_monitor_without_a_device_number_is_still_listed() {
        let targets = windows_screen_targets(vec![monitor(7, "", -1280, 0, 1280, 720, false)]);
        assert_eq!(targets[0].id, "7");
        assert_eq!(targets[0].label, "Display · 1280×720 at -1280,0");
    }

    #[cfg(windows)]
    #[test]
    fn the_windows_enumeration_returns_usable_monitors() {
        // Compiles and runs on Windows only; here it is the cross-target
        // compile check for the Win32 enumeration behind the picker.
        let monitors = super::windows_monitors().expect("EnumDisplayMonitors");
        assert!(!monitors.is_empty());
        let targets = windows_screen_targets(monitors);
        assert!(targets
            .iter()
            .all(|target| target.id.parse::<u64>().is_ok()));
    }
}
