//! What this session is, and which screens it can honestly list.
//!
//! Only the shell may do this: it is the layer that asks a compositor IPC,
//! reads GPUI's displays and the platform's own monitor list, and writes a
//! config. The answer is handed to `pw_app`'s Share panel as one policy value
//! and a list of targets.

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
            Placement::DisplayId => display_id_screens(&platform, app),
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
                // `hyprctl monitors -j` answered with an empty array: that is
                // an answer, not a failed probe, and the note must say so.
                Some(_) => (
                    Vec::new(),
                    Some(
                        "Hyprland reported no monitors; the players' window opens where \
                         Hyprland puts it."
                            .to_string(),
                    ),
                ),
                None => (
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
/// the display numbers and physical geometry Windows itself shows. X11
/// enumerates RandR monitors, the same list `--list-displays` uses, because
/// GPUI's X11 displays are X screens and a normal desktop has one X screen
/// spanning every monitor. macOS enumerates CoreGraphics displays because
/// GPUI's macOS display bounds always report the origin as `(0, 0)`. Every
/// other case falls back to GPUI's own list.
fn display_id_screens(platform: &Platform, app: &App) -> (Vec<ScreenTarget>, Option<String>) {
    #[cfg(windows)]
    {
        let _ = (platform, app);
        if let Some(monitors) = windows_monitors().filter(|monitors| !monitors.is_empty()) {
            (windows_screen_targets(monitors), None)
        } else {
            gpui_screens(app)
        }
    }
    #[cfg(target_os = "macos")]
    {
        let _ = platform;
        macos_screens(app)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if matches!(platform, Platform::X11) {
            x11_screens()
        } else {
            let _ = platform;
            gpui_screens(app)
        }
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = platform;
        gpui_screens(app)
    }
}

/// One X11 RandR monitor, as `pw-capture` enumerates it: the stable id, the
/// connector name, the root-window rectangle and whether it is primary.
///
/// GPUI's X11 `DisplayId` is an X screen index, not a monitor, so this value
/// is what the picker lists and what the players' window opens on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct X11Monitor {
    pub(crate) id: u64,
    pub(crate) name: String,
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) primary: bool,
}

impl X11Monitor {
    /// The row's label: connector name, size, position and primary mark.
    pub(crate) fn label(&self) -> String {
        let mut label = format!(
            "{} · {}×{} at {},{}",
            self.name, self.width, self.height, self.x, self.y
        );
        if self.primary {
            label.push_str(" · primary");
        }
        label
    }

    /// Whether a point in root-window coordinates lies inside this monitor.
    pub(crate) fn contains(&self, x: f32, y: f32) -> bool {
        let left = self.x as f64;
        let top = self.y as f64;
        let right = left + f64::from(self.width);
        let bottom = top + f64::from(self.height);
        let x = f64::from(x);
        let y = f64::from(y);
        x >= left && x < right && y >= top && y < bottom
    }

    /// The monitor's rectangle in the units GPUI's `WindowBounds` uses.
    pub(crate) fn gpui_bounds(&self) -> Bounds<Pixels> {
        Bounds::new(
            point(px(self.x as f32), px(self.y as f32)),
            size(px(self.width as f32), px(self.height as f32)),
        )
    }
}

/// Convert `pw-capture`'s X11 display list into the picker's monitor model.
///
/// The order is `pw-capture`'s own (sorted by connector name, exactly as
/// `--list-displays` prints it), so the picker and the CLI agree.
#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) fn x11_monitors_from_displays(displays: &[pw_capture::Display]) -> Vec<X11Monitor> {
    displays
        .iter()
        .map(|display| X11Monitor {
            id: display.id.0,
            name: display.name.clone(),
            x: display.bounds.x,
            y: display.bounds.y,
            width: display.bounds.width,
            height: display.bounds.height,
            primary: display.primary,
        })
        .collect()
}

/// The X11 RandR monitors through the capture crate's enumeration.
///
/// `pw-capture::x11::X11Backend::displays()` is the same code path
/// `--list-displays` uses, so this reuses it rather than duplicating the
/// RandR traversal and naming in the desktop crate.
#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) fn x11_monitors() -> Result<Vec<X11Monitor>, String> {
    use pw_capture::CaptureBackend as _;
    let displays = pw_capture::platform::x11::X11Backend::new()
        .displays()
        .map_err(|error| error.to_string())?;
    Ok(x11_monitors_from_displays(&displays))
}

#[cfg(not(all(unix, not(target_os = "macos"))))]
pub(crate) fn x11_monitors() -> Result<Vec<X11Monitor>, String> {
    Err("X11 is not available on this platform".to_string())
}

/// Turn X11 RandR monitors into picker rows.
#[cfg(any(all(unix, not(target_os = "macos")), test))]
pub(crate) fn x11_monitor_targets(monitors: &[X11Monitor]) -> Vec<ScreenTarget> {
    monitors
        .iter()
        .map(|monitor| ScreenTarget::new(monitor.id.to_string(), monitor.label()))
        .collect()
}

#[cfg(all(unix, not(target_os = "macos")))]
fn x11_screens() -> (Vec<ScreenTarget>, Option<String>) {
    match x11_monitors() {
        Ok(monitors) if !monitors.is_empty() => (x11_monitor_targets(&monitors), None),
        Ok(_) => (
            Vec::new(),
            Some("the X11 server reports no monitors.".to_string()),
        ),
        Err(error) => (
            Vec::new(),
            Some(format!("the X11 monitors could not be listed: {error}")),
        ),
    }
}

/// The result of selecting one monitor from a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct MonitorChoice {
    pub(crate) index: usize,
    /// The chosen id was requested but is no longer in the list.
    pub(crate) requested_missing: bool,
}

/// Choose a monitor: an explicit request when it is still present, otherwise
/// a monitor that is not the DM's, otherwise the first one.
///
/// Kept pure and shared by the GPUI-display platforms and X11. The fallback
/// deliberately excludes the DM's display so the players' window lands on a
/// different monitor whenever there is one.
pub(crate) fn choose_monitor(
    ids: &[u64],
    requested: Option<u64>,
    dm: Option<u64>,
) -> Option<MonitorChoice> {
    if let Some(requested) = requested {
        if let Some(index) = ids.iter().position(|id| *id == requested) {
            return Some(MonitorChoice {
                index,
                requested_missing: false,
            });
        }
    }
    let fallback = ids
        .iter()
        .enumerate()
        .find(|(_, id)| Some(**id) != dm)
        .or_else(|| ids.iter().enumerate().next())?;
    Some(MonitorChoice {
        index: fallback.0,
        requested_missing: requested.is_some(),
    })
}

/// Choose one of the X11 monitors, using the DM window's centre to identify
/// the DM's monitor (root coordinates on X11).
pub(crate) fn choose_x11_monitor(
    monitors: &[X11Monitor],
    requested: Option<u64>,
    dm_center: Option<(f32, f32)>,
) -> Option<(X11Monitor, bool)> {
    let ids: Vec<u64> = monitors.iter().map(|monitor| monitor.id).collect();
    let dm = dm_center.and_then(|(x, y)| {
        monitors
            .iter()
            .find(|monitor| monitor.contains(x, y))
            .map(|monitor| monitor.id)
    });
    let choice = choose_monitor(&ids, requested, dm)?;
    Some((monitors[choice.index].clone(), choice.requested_missing))
}

/// Turn macOS displays into picker rows with their real origins.
///
/// GPUI's `MacDisplay::bounds()` always returns origin `(0, 0)`; the
/// CoreGraphics enumeration carries the true global rectangle and primary
/// flag, so every label names the position a person sees in System Settings
/// and the id remains the `CGDirectDisplayID` GPUI uses.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn mac_screen_targets(monitors: &[pw_capture::Display]) -> Vec<ScreenTarget> {
    monitors
        .iter()
        .map(|monitor| {
            let mut label = format!(
                "{} · {}×{} at {},{}",
                monitor.name,
                monitor.bounds.width,
                monitor.bounds.height,
                monitor.bounds.x,
                monitor.bounds.y
            );
            if monitor.primary {
                label.push_str(" · primary");
            }
            ScreenTarget::new(monitor.id.0.to_string(), label)
        })
        .collect()
}

/// macOS display rows from CoreGraphics, with GPUI's bounds as a headerless
/// last resort if CoreGraphics cannot enumerate.
#[cfg(target_os = "macos")]
fn macos_screens(app: &App) -> (Vec<ScreenTarget>, Option<String>) {
    use pw_capture::CaptureBackend as _;
    match pw_capture::platform::macos::MacosBackend::new().displays() {
        Ok(monitors) if !monitors.is_empty() => (mac_screen_targets(&monitors), None),
        _ => {
            let displays = app.displays();
            if displays.is_empty() {
                return (
                    Vec::new(),
                    Some("this Mac reports no displays.".to_string()),
                );
            }
            // No trustworthy origins here: omit the position rather than
            // claim every display is at 0,0.
            let screens = displays
                .iter()
                .enumerate()
                .map(|(index, display)| {
                    let bounds = display.bounds();
                    ScreenTarget::new(
                        u64::from(display.id()).to_string(),
                        format!(
                            "Display {} · {}×{}",
                            index + 1,
                            bounds.size.width,
                            bounds.size.height
                        ),
                    )
                })
                .collect();
            (screens, None)
        }
    }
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
    hyprland_monitor_names(&output.stdout)
}

/// Parse `hyprctl monitors -j`: `Some` when it answered with a JSON array
/// (possibly empty, which is an answer with no monitors), `None` when the
/// output is not that array.
fn hyprland_monitor_names(stdout: &[u8]) -> Option<Vec<String>> {
    let value: serde_json::Value = serde_json::from_slice(stdout).ok()?;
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
    use super::{
        choose_monitor, choose_x11_monitor, mac_screen_targets, windows_screen_targets,
        x11_monitor_targets, ScreenTarget, WindowsMonitor, X11Monitor,
    };
    use pw_capture::{Bounds as CaptureBounds, Display, DisplayId};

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

    fn x11_monitor(
        id: u64,
        name: &str,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
        primary: bool,
    ) -> X11Monitor {
        X11Monitor {
            id,
            name: name.to_string(),
            x,
            y,
            width,
            height,
            primary,
        }
    }

    fn mac_display(
        id: u64,
        name: &str,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
        primary: bool,
    ) -> Display {
        Display {
            id: DisplayId(id),
            name: name.to_string(),
            bounds: CaptureBounds {
                x,
                y,
                width,
                height,
            },
            scale_factor: 2.0,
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

    #[test]
    fn x11_monitors_are_listed_like_list_displays_and_carry_their_own_id() {
        // Two RandR monitors behind one GPUI X screen: the picker must show
        // both, keep pw-capture's connector-derived ids and name the primary.
        let monitors = vec![
            x11_monitor(0xaa, "DP-3", 0, 0, 2560, 1440, true),
            x11_monitor(0xbb, "HDMI-1", 2560, 0, 1920, 1080, false),
        ];
        let targets = x11_monitor_targets(&monitors);
        assert_eq!(targets.len(), 2);
        assert_eq!(targets[0].id, "170");
        assert_eq!(targets[0].label, "DP-3 · 2560×1440 at 0,0 · primary");
        assert_eq!(targets[1].id, "187");
        assert_eq!(targets[1].label, "HDMI-1 · 1920×1080 at 2560,0");
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn x11_capture_displays_convert_to_picker_monitors() {
        let displays = vec![Display {
            id: DisplayId(0xaa),
            name: "DP-3".to_string(),
            bounds: CaptureBounds {
                x: 0,
                y: 0,
                width: 2560,
                height: 1440,
            },
            scale_factor: 1.0,
            primary: true,
        }];
        let monitors = super::x11_monitors_from_displays(&displays);
        assert_eq!(
            monitors,
            vec![x11_monitor(0xaa, "DP-3", 0, 0, 2560, 1440, true)]
        );
    }

    #[test]
    fn x11_monitor_selection_opens_where_asked_and_otherwise_not_on_the_dm_s() {
        let monitors = vec![
            x11_monitor(1, "DP-3", 0, 0, 2560, 1440, true),
            x11_monitor(2, "HDMI-1", 2560, 0, 1920, 1080, false),
        ];
        // DM window centre on HDMI-1 (root coordinates): the fallback picks DP-3.
        let (chosen, missing) = choose_x11_monitor(&monitors, None, Some((3000.0, 500.0)))
            .expect("a monitor not equal to the DM's");
        assert_eq!(chosen.name, "DP-3");
        assert!(!missing, "an automatic choice did not request a missing id");

        // An explicit connected monitor wins even when it is the DM's.
        let (chosen, missing) = choose_x11_monitor(&monitors, Some(2), Some((3000.0, 500.0)))
            .expect("the requested monitor");
        assert_eq!(chosen.name, "HDMI-1");
        assert!(!missing);

        // A remembered id that was unplugged falls back to another monitor and
        // reports that the request was missing, so the picker can say so.
        let (chosen, missing) =
            choose_x11_monitor(&monitors, Some(99), Some((100.0, 100.0))).expect("a fallback");
        assert_eq!(chosen.name, "HDMI-1");
        assert!(missing);
    }

    #[test]
    fn generic_monitor_selection_excludes_the_dm_display_when_it_can() {
        assert_eq!(
            choose_monitor(&[11, 22], Some(22), Some(11)),
            Some(super::MonitorChoice {
                index: 1,
                requested_missing: false
            })
        );
        assert_eq!(
            choose_monitor(&[11, 22], None, Some(11)),
            Some(super::MonitorChoice {
                index: 1,
                requested_missing: false
            })
        );
        // A single display falls back to itself.
        assert_eq!(
            choose_monitor(&[11], None, Some(11)),
            Some(super::MonitorChoice {
                index: 0,
                requested_missing: false
            })
        );
        assert_eq!(choose_monitor(&[], None, None), None);
    }

    #[test]
    fn mac_displays_are_labeled_with_their_real_origins_and_primary_mark() {
        // GPUI reports (0,0) for every Mac display; the labels here come from
        // CoreGraphics' rectangles, so the second monitor is visibly at 2560,0.
        let targets = mac_screen_targets(&[
            mac_display(1, "Display 1", 0, 0, 2560, 1440, true),
            mac_display(2, "Display 2", 2560, -180, 1920, 1080, false),
        ]);
        assert_eq!(targets.len(), 2);
        assert_eq!(targets[0].id, "1");
        assert_eq!(targets[0].label, "Display 1 · 2560×1440 at 0,0 · primary");
        assert_eq!(targets[1].id, "2");
        assert_eq!(targets[1].label, "Display 2 · 1920×1080 at 2560,-180");
    }

    #[test]
    fn hyprland_an_empty_answer_is_not_a_failed_probe() {
        assert_eq!(super::hyprland_monitor_names(b"[]"), Some(Vec::new()));
        assert_eq!(
            super::hyprland_monitor_names(b"[{\"name\":\"DP-1\"},{\"name\":\"HDMI-A-1\"}]"),
            Some(vec!["DP-1".to_string(), "HDMI-A-1".to_string()])
        );
        assert_eq!(super::hyprland_monitor_names(b"not json"), None);
        assert_eq!(super::hyprland_monitor_names(b"{}"), None);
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
