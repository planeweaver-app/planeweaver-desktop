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
            Placement::DisplayId => gpui_screens(app),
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
    use super::ScreenTarget;

    #[test]
    fn an_explicit_display_is_a_usable_target() {
        // The id is what the window call uses; the label is what a person
        // reads. Both are carried, so the shell never has to parse a label.
        let target = ScreenTarget::new("42", "Display 1 · 2560×1440");
        assert_eq!(target.id, "42");
        assert!(target.label.contains("2560×1440"));
    }
}
