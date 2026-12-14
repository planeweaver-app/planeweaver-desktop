//! Where the players' window lands, and the compositor's answer.

use super::*;

use std::sync::{Mutex, MutexGuard};

/// One compositor placement, for the proof and for the log.
#[derive(Debug, Clone)]
pub(crate) struct Placement {
    pub(crate) player_id: i64,
    pub(crate) dm_output: Option<String>,
    pub(crate) target: String,
    pub(crate) landed: String,
    pub(crate) window_title: String,
    /// niri's own fullscreen reading when it reports one; niri 26.04 does
    /// not, so this is `None` and [`FullscreenMirror`] supplies the state.
    pub(crate) player_fullscreen: Option<bool>,
}

/// The state niri does not report back.
///
/// `niri msg -j windows` (niri 26.04 / niri-ipc 26.4) has no fullscreen
/// field: its Window is id, title, app_id, pid, workspace_id, is_focused,
/// is_floating, is_urgent, layout and focus_timestamp. `fullscreen-window`
/// is a toggle, so the shell remembers the state it last set for the window
/// it is showing; a new niri window id starts windowed. If a future niri
/// reports `is_fullscreen` in the window JSON, that reading wins.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FullscreenMirror {
    window_id: Option<i64>,
    fullscreen: bool,
}

impl FullscreenMirror {
    /// The known state of `window_id`; a different window is a new, windowed
    /// window until something says otherwise.
    pub(crate) fn state(&mut self, window_id: i64) -> bool {
        if self.window_id != Some(window_id) {
            self.window_id = Some(window_id);
            self.fullscreen = false;
        }
        self.fullscreen
    }

    /// Prefer the compositor's own reading when it has one; otherwise use
    /// the mirror.
    pub(crate) fn resolve(&mut self, window_id: i64, reported: Option<bool>) -> bool {
        let state = reported.unwrap_or_else(|| self.state(window_id));
        self.record(window_id, state);
        state
    }

    pub(crate) fn record(&mut self, window_id: i64, fullscreen: bool) {
        self.window_id = Some(window_id);
        self.fullscreen = fullscreen;
    }
}

/// Whether an idempotent fullscreen request has to send niri's toggle.
///
/// niri 26.04's CLI only has `fullscreen-window`, a toggle. With the current
/// state known, asking for the state it is already in sends nothing: a
/// second open of a fullscreen window is a no-op, while F11 flips it once
/// per press.
pub(crate) fn niri_fullscreen_needs_toggle(current: bool, want_fullscreen: bool) -> bool {
    current != want_fullscreen
}

fn lock_fullscreen_mirror(mirror: &Mutex<FullscreenMirror>) -> MutexGuard<'_, FullscreenMirror> {
    mirror
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn niri_json(command: &str) -> Option<serde_json::Value> {
    let output = Command::new("niri")
        .args(["msg", "-j", command])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    serde_json::from_slice(&output.stdout).ok()
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct NiriWindow {
    id: i64,
    workspace_id: i64,
    /// `is_fullscreen` when the compositor reports it; niri 26.04 does not.
    fullscreen: Option<bool>,
}

fn niri_window(value: &serde_json::Value, pid: u64, title: &str) -> Option<NiriWindow> {
    value.as_array()?.iter().find_map(|window| {
        if window["pid"].as_u64() != Some(pid) {
            return None;
        }
        if window["title"].as_str() != Some(title) {
            return None;
        }
        Some(NiriWindow {
            id: window["id"].as_i64()?,
            workspace_id: window["workspace_id"].as_i64()?,
            fullscreen: window
                .get("is_fullscreen")
                .and_then(serde_json::Value::as_bool),
        })
    })
}

fn niri_output_of_workspace(value: &serde_json::Value, workspace: i64) -> Option<String> {
    value.as_array()?.iter().find_map(|entry| {
        (entry["id"].as_i64() == Some(workspace))
            .then(|| entry["output"].as_str().map(str::to_string))
            .flatten()
    })
}

fn niri_outputs(value: &serde_json::Value) -> Vec<String> {
    let mut names: Vec<String> = value
        .as_object()
        .map(|outputs| outputs.keys().cloned().collect())
        .unwrap_or_default();
    // The picker and startup `Auto` must pick the same first output.
    names.sort();
    names
}

/// The connected niri outputs, as the Screen tab lists them.
///
/// `None` when niri did not answer at all; an empty vector when it answered
/// with no outputs. The two are different, and the panel says which.
pub(crate) fn niri_output_names() -> Option<Vec<String>> {
    Some(niri_outputs(&niri_json("outputs")?))
}

/// Pick the output the players' window should land on.
///
/// An explicit name wins when it is connected. Otherwise the first output
/// that is not the DM's; on a single-output machine the DM's own output is
/// the only answer.
pub(crate) fn choose_player_output(
    outputs: &[String],
    dm_output: Option<&str>,
    preferred: Option<&str>,
) -> Option<String> {
    if let Some(preferred) = preferred {
        if outputs.iter().any(|output| output == preferred) {
            return Some(preferred.to_string());
        }
    }
    outputs
        .iter()
        .find(|output| Some(output.as_str()) != dm_output)
        .or_else(|| outputs.first())
        .cloned()
}

/// Ask niri where the players' window is, without moving it.
///
/// Wayland gives a client no say in where a compositor puts its window, and
/// niri ignores [`WindowOptions::display_id`]. The only honest check is the
/// compositor's own answer: its window list says which workspace the window
/// is on, and its workspace list says which output that is.
pub(crate) fn query_placement(
    pid: u64,
    player_title: &str,
    dm_title: &str,
    preferred: Option<&str>,
) -> Result<Placement, String> {
    let windows = niri_json("windows").ok_or("niri did not answer `windows`")?;
    let workspaces = niri_json("workspaces").ok_or("niri did not answer `workspaces`")?;
    let outputs_json = niri_json("outputs").ok_or("niri did not answer `outputs`")?;
    let player = niri_window(&windows, pid, player_title)
        .ok_or_else(|| format!("niri does not list `{player_title}`"))?;
    let dm_output = niri_window(&windows, pid, dm_title)
        .and_then(|window| niri_output_of_workspace(&workspaces, window.workspace_id));
    let outputs = niri_outputs(&outputs_json);
    let target = choose_player_output(&outputs, dm_output.as_deref(), preferred)
        .ok_or("the compositor reports no outputs")?;
    let landed = niri_output_of_workspace(&workspaces, player.workspace_id)
        .ok_or("the players' window has no output")?;
    Ok(Placement {
        player_id: player.id,
        dm_output,
        target,
        landed,
        window_title: player_title.to_string(),
        player_fullscreen: player.fullscreen,
    })
}

/// Whether niri's IPC answers at all.
///
/// `niri msg outputs` is the cheapest question it can answer. A compositor
/// that is not niri has no `niri` command to answer with, and this is how the
/// shell tells "not niri" apart from "niri has not mapped the window yet".
pub(crate) fn niri_available() -> bool {
    Command::new("niri")
        .args(["msg", "-j", "outputs"])
        .output()
        .is_ok_and(|output| output.status.success())
}

fn niri_action_fullscreen(player_id: i64) -> Result<(), String> {
    let status = Command::new("niri")
        .args([
            "msg",
            "action",
            "fullscreen-window",
            "--id",
            &player_id.to_string(),
        ])
        .status()
        .map_err(|error| format!("niri fullscreen-window: {error}"))?;
    if !status.success() {
        return Err("niri refused fullscreen-window".to_string());
    }
    Ok(())
}

/// Ensure the players' window is fullscreen through niri's IPC.
///
/// GPUI's own fullscreen request is a no-op under niri's xdg-shell handling;
/// the compositor's action is the one that fills the screen. The action
/// takes the window id directly, so it does not need focus and the DM keeps
/// it. `fullscreen-window` is a toggle, so the mirror (or niri's reading, if
/// it reports one) decides whether to send it; a window already fullscreen
/// is left alone.
pub(crate) fn fullscreen_player(
    player_id: i64,
    reported_fullscreen: Option<bool>,
    mirror: &Mutex<FullscreenMirror>,
) -> Result<(), String> {
    let mut state = lock_fullscreen_mirror(mirror);
    let current = state.resolve(player_id, reported_fullscreen);
    if !niri_fullscreen_needs_toggle(current, true) {
        return Ok(());
    }
    niri_action_fullscreen(player_id)?;
    state.record(player_id, true);
    Ok(())
}

/// Toggle the players' window's fullscreen through niri's IPC, for F11.
///
/// `player_title` is the exact title the window was opened with (including
/// the test tag), matched with our PID. The action takes the window id
/// directly, so no focus moves; a failure is returned for the DM's share
/// notice.
pub(crate) fn toggle_niri_player_fullscreen(
    pid: u64,
    player_title: &str,
    mirror: &Mutex<FullscreenMirror>,
) -> Result<(), String> {
    let windows = niri_json("windows").ok_or("niri did not answer `windows`")?;
    let window = niri_window(&windows, pid, player_title)
        .ok_or_else(|| format!("niri does not list `{player_title}`"))?;
    let mut state = lock_fullscreen_mirror(mirror);
    let current = state.resolve(window.id, window.fullscreen);
    let want = !current;
    niri_action_fullscreen(window.id)?;
    state.record(window.id, want);
    Ok(())
}

/// Toggle fullscreen on a players' window using GPUI's own window call.
///
/// Windows and X11 use the platform fullscreen toggle. On macOS the
/// players' window uses *simple* fullscreen (borderless, covering the screen
/// including the menu bar) instead of native fullscreen: a projector should
/// fill the panel at once, without entering a Mission Control Space that can
/// animate, move or hide the picture.
pub(crate) fn toggle_player_fullscreen_gpui(window: &mut Window) {
    #[cfg(target_os = "macos")]
    {
        window.toggle_simple_fullscreen();
    }
    #[cfg(not(target_os = "macos"))]
    {
        window.toggle_fullscreen();
    }
}

fn player_window_is_fullscreen(window: &Window) -> bool {
    #[cfg(target_os = "macos")]
    {
        window.is_simple_fullscreen()
    }
    #[cfg(not(target_os = "macos"))]
    {
        window.is_fullscreen()
    }
}

/// Fullscreen a players' window that GPUI itself placed on a display
/// (`Placement::DisplayId`).
///
/// This is the general GPUI-window fullscreen entry point for platforms that
/// honour `display_id`; niri's compositor-owned `fullscreen-window` path is
/// [`fullscreen_player`] beside it. Windows, X11 and macOS all fullscreen the
/// window after it opens on the chosen display (macOS with simple
/// fullscreen); it is idempotent, so a window already fullscreen is left
/// alone.
pub(crate) fn fullscreen_display_id_player(app: &mut App, handle: AnyWindowHandle) {
    let _ = handle.update(app, |_, window, _| {
        if !player_window_is_fullscreen(window) {
            toggle_player_fullscreen_gpui(window);
        }
    });
}

/// Ask niri, through its documented IPC, to move the players' window to the
/// second output and fill it.
///
/// This is the fallback, not the first move: the caller checks where
/// [`WindowOptions::display_id`] actually landed first. A window already on
/// the target output only needs the fullscreen, which niri also owns. niri's
/// own `move-window-to-monitor` action is the documented hook that does work;
/// the window is found by its title and our PID, never by guessing an id.
pub(crate) fn place_player_window(
    pid: u64,
    player_title: &str,
    dm_title: &str,
    preferred: Option<&str>,
    mirror: &Mutex<FullscreenMirror>,
) -> Result<Placement, String> {
    let started = Instant::now();
    let before = query_placement(pid, player_title, dm_title, preferred)?;
    let player_id = before.player_id;
    if before.landed != before.target {
        let status = Command::new("niri")
            .args([
                "msg",
                "action",
                "move-window-to-monitor",
                "--id",
                &player_id.to_string(),
                &before.target,
            ])
            .status()
            .map_err(|error| format!("niri move-window-to-monitor: {error}"))?;
        if !status.success() {
            return Err("niri refused move-window-to-monitor".to_string());
        }
        // Give the compositor a moment to map the just-moved surface: a
        // fullscreen request in the same transaction is dropped.
        std::thread::sleep(Duration::from_millis(250));
    }
    fullscreen_player(player_id, before.player_fullscreen, mirror)?;
    // The move is a compositor transaction; read it back rather than assume
    // it. A failed read-back is still an error: the proof is where it lands.
    std::thread::sleep(Duration::from_millis(120));
    let after = query_placement(pid, player_title, dm_title, preferred)?;
    if after.landed != after.target {
        return Err(format!(
            "niri reported the move to {}, but the window landed on {}",
            after.target, after.landed
        ));
    }
    eprintln!(
        "planeweaver: player placement: {:.1} ms",
        started.elapsed().as_secs_f64() * 1000.0
    );
    Ok(after)
}

pub(crate) fn write_placement(placement: &Placement, how: &str) {
    let path = std::env::var("PLANEWEAVER_GPUI_PLACEMENT_OUT")
        .unwrap_or_else(|_| "/tmp/opencode/gpui-player-placement.log".to_string());
    let line = format!(
        "player window {} `{}`: DM output {:?}, target {}, landed on {} ({}, read back from niri)\n",
        placement.player_id,
        placement.window_title,
        placement.dm_output,
        placement.target,
        placement.landed,
        how
    );
    let _ = std::fs::write(&path, &line);
    eprintln!("planeweaver: {}", line.trim_end());
}

/// What the placement worker found.
enum PlacementOutcome {
    /// The window is on the target output and fullscreen.
    Placed,
    /// It could not be placed; the DM's chrome says why.
    Notice(String),
}

/// The blocking half of placement: niri IPC, waits and fullscreen.
///
/// This runs on the background executor. Every call here spawns a process or
/// sleeps, so none of it may run on the UI thread while the DM is typing.
fn run_player_placement(
    pid: u64,
    player_title: &str,
    dm_title: &str,
    preferred: Option<&str>,
    target_label: &str,
    single_display: bool,
    mirror: &Mutex<FullscreenMirror>,
) -> PlacementOutcome {
    if !niri_available() {
        // The compositor cannot be asked, so the shell cannot see where the
        // window landed. Saying so is the only honest answer.
        let notice = format!(
            "could not confirm it on {target_label}: this compositor has no placement query \
             (only niri's IPC is supported)"
        );
        eprintln!("planeweaver: {notice}");
        return PlacementOutcome::Notice(notice);
    }

    let mut last_error = String::new();
    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(100));
        match query_placement(pid, player_title, dm_title, preferred) {
            // On one display there is nowhere to move the window, but it
            // still fills the display the room sees through niri's IPC.
            Ok(placement) if single_display || placement.landed == placement.target => {
                return match fullscreen_player(
                    placement.player_id,
                    placement.player_fullscreen,
                    mirror,
                ) {
                    Ok(()) => {
                        write_placement(&placement, "placed by GPUI");
                        PlacementOutcome::Placed
                    }
                    Err(error) => {
                        let notice = format!(
                            "opened on {} but could not fill it: {error}",
                            placement.target
                        );
                        eprintln!("planeweaver: {notice}");
                        PlacementOutcome::Notice(notice)
                    }
                };
            }
            Ok(_) => break,
            Err(error) => last_error = error,
        }
    }
    match place_player_window(pid, player_title, dm_title, preferred, mirror) {
        Ok(placement) => {
            write_placement(&placement, "moved by niri");
            PlacementOutcome::Placed
        }
        Err(error) => {
            let notice = if single_display {
                format!("could not fill the players' window on this display: {error}")
            } else {
                format!("could not place it on {target_label}: {error}")
            };
            eprintln!("planeweaver: {notice} ({last_error})");
            PlacementOutcome::Notice(notice)
        }
    }
}

/// Ask the compositor where the players' window actually landed, and move it
/// when the answer is not the second output. A failure is shown in the DM's
/// own chrome; it is never swallowed.
///
/// The niri IPC and the waits are blocking, so they run on the background
/// executor; only the notice and the redraw touch the model.
pub(crate) fn spawn_player_placement(
    app: &mut App,
    model: Entity<Model>,
    player_title: String,
    dm_title: String,
    preferred: Option<String>,
    target_label: String,
    single_display: bool,
) {
    let pid = std::process::id() as u64;
    let mirror = model.read(app).share.player_fullscreen.clone();
    app.spawn(async move |cx| {
        let outcome = cx
            .background_executor()
            .spawn(async move {
                run_player_placement(
                    pid,
                    &player_title,
                    &dm_title,
                    preferred.as_deref(),
                    &target_label,
                    single_display,
                    &mirror,
                )
            })
            .await;
        match outcome {
            PlacementOutcome::Placed => {
                model.update(cx, |model, cx| {
                    model.app.share_notice = None;
                    cx.notify();
                });
            }
            PlacementOutcome::Notice(notice) => {
                model.update(cx, |model, cx| {
                    model.app.share_notice = Some(notice);
                    cx.notify();
                });
            }
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::TestAppContext;

    struct EmptyWindow;

    impl Render for EmptyWindow {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div().size_full()
        }
    }

    #[::core::prelude::v1::test]
    fn a_second_open_does_not_exit_a_fullscreen_window() {
        let mut app_cx = TestAppContext::single();
        app_cx.update(gpui_kit::init);
        let handle = app_cx.add_window(|_, _| EmptyWindow);
        let handle: AnyWindowHandle = handle.into();
        app_cx.update(|app| fullscreen_display_id_player(app, handle));
        let first = app_cx.update(|app| {
            handle
                .update(app, |_, window, _| window.is_fullscreen())
                .expect("the window is alive")
        });
        assert!(first, "the first open fullscreens the window");
        app_cx.update(|app| fullscreen_display_id_player(app, handle));
        let second = app_cx.update(|app| {
            handle
                .update(app, |_, window, _| window.is_fullscreen())
                .expect("the window is alive")
        });
        assert!(
            second,
            "a second open sees it is fullscreen and leaves it alone"
        );
    }

    #[::core::prelude::v1::test]
    fn the_niri_fullscreen_mirror_makes_requests_idempotent() {
        let mut mirror = FullscreenMirror::default();
        assert!(
            !mirror.resolve(10, None),
            "a new niri window starts windowed"
        );
        assert!(
            niri_fullscreen_needs_toggle(false, true),
            "the first open asks niri to fullscreen"
        );
        mirror.record(10, true);
        let current = mirror.resolve(10, None);
        assert!(
            !niri_fullscreen_needs_toggle(current, true),
            "a second open of the same fullscreen window must not toggle it off"
        );

        // F11 toggles: the first press exits fullscreen, the next enters it.
        let current = mirror.resolve(10, None);
        let want = !current;
        assert!(niri_fullscreen_needs_toggle(current, want));
        mirror.record(10, want);
        assert!(!mirror.resolve(10, None), "the first F11 exited fullscreen");
        let current = mirror.resolve(10, None);
        let want = !current;
        assert!(niri_fullscreen_needs_toggle(current, want));
        mirror.record(10, want);
        assert!(mirror.resolve(10, None), "the second F11 entered it again");

        // A new niri window id is a fresh, windowed state.
        assert!(!mirror.resolve(11, None));
        // A reading from the compositor wins over the mirror.
        assert!(mirror.resolve(10, Some(true)));
    }

    #[::core::prelude::v1::test]
    fn niri_outputs_are_sorted_for_the_picker_and_startup() {
        let value = serde_json::json!({
            "HDMI-A-1": {},
            "DP-3": {},
            "DP-5": {},
        });
        assert_eq!(
            niri_outputs(&value),
            vec![
                "DP-3".to_string(),
                "DP-5".to_string(),
                "HDMI-A-1".to_string()
            ]
        );
    }

    #[::core::prelude::v1::test]
    fn a_niri_window_may_report_fullscreen_or_omit_it() {
        let old = serde_json::json!([{
            "id": 4,
            "pid": 99,
            "title": "Players",
            "workspace_id": 1,
        }]);
        let window = niri_window(&old, 99, "Players").expect("the window");
        assert_eq!(window.id, 4);
        assert_eq!(window.workspace_id, 1);
        assert_eq!(window.fullscreen, None);

        let new = serde_json::json!([{
            "id": 4,
            "pid": 99,
            "title": "Players",
            "workspace_id": 1,
            "is_fullscreen": true,
        }]);
        assert_eq!(
            niri_window(&new, 99, "Players")
                .expect("the window")
                .fullscreen,
            Some(true)
        );
    }
}
