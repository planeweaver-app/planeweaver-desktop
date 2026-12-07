//! The operating system's file dialog, opened off the UI thread.
//!
//! `rfd` is the cross-platform choice and, on this machine, its `xdg-portal`
//! backend is the real desktop chooser through D-Bus; the build does not need
//! GTK headers. The blocking call runs on GPUI's background executor, so no
//! frame waits on a person choosing a folder. The result is a plain message:
//! a chosen path, a cancellation, or why the dialog could not open at all.
//!
//! `rfd` itself falls back to `zenity` when the portal request fails, which
//! is why the preflight only refuses when neither a session bus nor a helper
//! exists: a machine with a helper still gets a working dialog.
//!
//! On Windows, rfd's `win_cid` backend uses `IFileOpenDialog` and initialises
//! COM on the calling thread with `CoInitializeEx(COINIT_APARTMENTTHREADED |
//! COINIT_DISABLE_OLE1DDE)`. The `common-controls-v6` feature only changes
//! message dialogs, so the app does not need it for file or folder pickers.

use std::path::PathBuf;
use std::process::Command;

use crate::{PathKind, PathRequest};

/// What the system dialog did.
pub(crate) enum DialogOutcome {
    /// A path was chosen.
    Chosen(PathBuf),
    /// The person dismissed the dialog.
    Cancelled,
    /// No dialog could be opened; the reason is shown in the UI.
    Unavailable(String),
}

/// Open the system dialog for `request` and wait for its answer.
///
/// This is blocking on purpose: the shell calls it inside
/// `background_executor().spawn`, never on the frame thread.
pub(crate) fn choose(request: &PathRequest) -> DialogOutcome {
    if let Err(reason) = preflight() {
        return DialogOutcome::Unavailable(reason);
    }

    let mut dialog = rfd::FileDialog::new()
        .set_title(request.title())
        .set_directory(&request.start);
    if request.kind == PathKind::MapFile {
        dialog = dialog.add_filter("Map images", pw_store::library::IMAGE_EXTENSIONS);
    }
    let picked = match request.kind {
        PathKind::Folder => dialog.pick_folder(),
        PathKind::MapFile => dialog.pick_file(),
    };
    match picked {
        Some(path) => DialogOutcome::Chosen(path),
        None => DialogOutcome::Cancelled,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DialogPolicy {
    Open,
    Unavailable(&'static str),
}

/// The platform's policy for opening the system dialog.
///
/// Windows and macOS have their own native dialogs and need no display
/// environment variables; those variables are a Wayland/X11 concept. Linux
/// still refuses before calling rfd when neither a display, a session bus nor
/// zenity/kdialog exists. Taking the platform and the environment answers as
/// arguments keeps the decision testable without touching process globals.
fn dialog_policy(
    target_os: &str,
    wayland: bool,
    x11: bool,
    session_bus: bool,
    helper: bool,
) -> DialogPolicy {
    let xdg_desktop = matches!(
        target_os,
        "linux" | "freebsd" | "dragonfly" | "netbsd" | "openbsd"
    );
    if !xdg_desktop {
        return DialogPolicy::Open;
    }
    if !wayland && !x11 {
        return DialogPolicy::Unavailable("there is no display to open a file dialog on");
    }
    if !session_bus && !helper {
        return DialogPolicy::Unavailable(
            "the desktop portal is not reachable (no session bus) and no zenity or kdialog \
             helper is installed",
        );
    }
    DialogPolicy::Open
}

/// Whether there is anything to open a dialog on.
///
/// rfd returns `None` both for a cancellation and for a portal that could not
/// be asked, so the cases that can be known before the call are checked here;
/// the rest is rfd's own zenity fallback.
fn preflight() -> Result<(), String> {
    #[cfg(target_os = "linux")]
    let helper = helper_in_path();
    #[cfg(not(target_os = "linux"))]
    let helper = false;

    match dialog_policy(
        std::env::consts::OS,
        std::env::var_os("WAYLAND_DISPLAY").is_some(),
        std::env::var_os("DISPLAY").is_some(),
        std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some(),
        helper,
    ) {
        DialogPolicy::Open => Ok(()),
        DialogPolicy::Unavailable(reason) => Err(reason.to_string()),
    }
}

/// Whether zenity or kdialog is in PATH, the two helpers rfd can drive.
#[cfg(target_os = "linux")]
fn helper_in_path() -> bool {
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path)
        .any(|directory| directory.join("zenity").is_file() || directory.join("kdialog").is_file())
}

/// Open the platform's file manager on a folder, or select a file in it.
///
/// This is the bridge that makes "delete this folder" honest: before a DM
/// deletes a directory of their maps, they can look at it in their own file
/// manager. It spawns the platform's program and reports only that it could
/// start; the file manager is a separate process the app does not own.
pub(crate) fn reveal_in_file_manager(path: &std::path::Path) -> Result<(), String> {
    let mut command = if cfg!(target_os = "windows") {
        let mut command = Command::new("explorer.exe");
        command.arg(format!("/select,{}", path.display()));
        command
    } else if cfg!(target_os = "macos") {
        let mut command = Command::new("open");
        command.arg("-R").arg(path);
        command
    } else {
        // xdg-open opens a directory as a window. A file is selected by
        // opening its parent, which every file manager treats as a folder
        // to show.
        let target = if path.is_dir() {
            path
        } else {
            path.parent().unwrap_or(path)
        };
        let mut command = Command::new("xdg-open");
        command.arg(target);
        command
    };
    match command.status() {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(format!(
            "the file manager exited with {}",
            status.code().unwrap_or(-1)
        )),
        Err(error) => Err(format!("could not start the file manager: {error}")),
    }
}

#[cfg(test)]
mod tests {
    use super::{dialog_policy, DialogPolicy};

    #[test]
    fn windows_and_macos_open_the_native_dialog_without_display_variables() {
        assert_eq!(
            dialog_policy("windows", false, false, false, false),
            DialogPolicy::Open,
            "Windows has its own dialog and no Wayland/X11 environment"
        );
        assert_eq!(
            dialog_policy("macos", false, false, false, false),
            DialogPolicy::Open,
            "macOS has its own dialog and no Wayland/X11 environment"
        );
    }

    #[test]
    fn linux_without_display_bus_or_helper_still_refuses() {
        assert_eq!(
            dialog_policy("linux", false, false, false, false),
            DialogPolicy::Unavailable("there is no display to open a file dialog on")
        );
        assert_eq!(
            dialog_policy("linux", true, false, false, false),
            DialogPolicy::Unavailable(
                "the desktop portal is not reachable (no session bus) and no zenity or kdialog \
                 helper is installed"
            )
        );
    }

    #[test]
    fn linux_with_a_display_or_helper_opens() {
        assert_eq!(
            dialog_policy("linux", true, false, false, true),
            DialogPolicy::Open
        );
        assert_eq!(
            dialog_policy("linux", false, true, true, false),
            DialogPolicy::Open
        );
        assert_eq!(
            dialog_policy("linux", true, false, true, false),
            DialogPolicy::Open
        );
    }
}
