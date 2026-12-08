//! The Share panel's shell side: starting and stopping a share, the
//! background discovery, the casting child and the live truth.
//!
//! `pw_app` owns the panel's state and the target models. This module is the
//! only place that enumerates outputs, opens the players' window, starts a
//! process or writes a compositor config.

use super::share_rule::ConfigLookup;
use super::*;

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use pw_app::share::{
    parse_discovery, rule_style, share_policy, validate_address, CastTarget, Discovery, Placement,
    Platform, RuleStyle, ScreenTarget, ShareEnded, ShareTab,
};

/// A rule waiting for the person to read the exact text and confirm.
#[derive(Debug, Clone)]
pub(crate) struct RulePrompt {
    pub(crate) style: RuleStyle,
    pub(crate) path: PathBuf,
    pub(crate) output: String,
    pub(crate) text: String,
}

/// The shell's share state: what the panel does not need to know.
pub(crate) struct ShareRuntime {
    /// The session, as detected at startup (and refreshed when the panel
    /// opens, because a monitor can be plugged in while it runs).
    pub(crate) platform: Platform,
    pub(crate) rule_style: Option<RuleStyle>,
    /// The compositor tool, when it was found.
    pub(crate) tool: Option<PathBuf>,
    /// Whether an open of the players' window is in flight.
    pub(crate) opening_screen: bool,
    /// A Stop that arrived while the window was still opening.
    pub(crate) cancel_open: bool,
    /// The living casting process, if one was started.
    pub(crate) cast_child: Option<Child>,
    /// Where the casting child's stderr is written, so a failure can say why.
    pub(crate) cast_log: Option<PathBuf>,
    /// A child is being stopped. It is still alive while this is true, so
    /// the control still says Stop sharing.
    pub(crate) stopping_cast: bool,
    /// The target the running cast was started for, for notices.
    pub(crate) cast_target: Option<String>,
    /// Whether the idle watcher is running.
    pub(crate) cast_watch: bool,
    /// The exact rule text the panel is showing, before any write.
    pub(crate) rule_prompt: Option<RulePrompt>,
    /// The output typed for a rule on a compositor that could not list.
    pub(crate) rule_output: String,
    /// The result of the last rule write.
    pub(crate) rule_notice: Option<String>,
}

impl Default for ShareRuntime {
    fn default() -> Self {
        Self {
            platform: Platform::Other("unknown".to_string()),
            rule_style: None,
            tool: locate_cast_tool(),
            opening_screen: false,
            cancel_open: false,
            cast_child: None,
            cast_log: None,
            stopping_cast: false,
            cast_target: None,
            cast_watch: false,
            rule_prompt: None,
            rule_output: String::new(),
            rule_notice: None,
        }
    }
}

impl ShareRuntime {
    /// Whether a casting process exists, including one being stopped.
    pub(crate) fn cast_alive(&self) -> bool {
        self.cast_child.is_some() || self.stopping_cast
    }

    /// Take the rule prompt for the one write it allows.
    ///
    /// The confirmation button takes the prompt before it touches the disk,
    /// so a second press (or a queued one) finds nothing to write and cannot
    /// fire the action twice while the first write is in flight.
    pub(crate) fn take_rule_prompt(&mut self) -> Option<RulePrompt> {
        self.rule_prompt.take()
    }
}

/// The words the Chromecast tab uses when the tool is not installed.
pub(crate) fn tool_help() -> String {
    pw_i18n::t("share.tool_help").to_string()
}

/// Find `planeweaver-cast`: the override, a named target directory, beside
/// this binary, PATH, then the cast workspace's own target.
///
/// Beside the binary comes before PATH on purpose. An AppImage ships the
/// sender under `usr/bin`, and `AppRun` puts that directory first on PATH;
/// but a system or older copy on PATH must never take its place. The last
/// entry is what makes `cargo run -p pw-desktop` work: the repository's cargo
/// runner builds `tools/planeweaver-cast/target/release/planeweaver-cast`
/// first (`.cargo/config.toml`), and the app finds it there without a second
/// manual command. The cast workspace keeps its own lockfile, so this lookup
/// adds no tvpipe dependency to the main workspace.
pub(crate) fn locate_cast_tool() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("PLANEWEAVER_CAST") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return found(path);
        }
    }
    if let Some(directory) = std::env::var_os("PLANEWEAVER_CAST_TARGET_DIR") {
        if let Some(path) = cast_in_target(Path::new(&directory)) {
            return found(path);
        }
    }
    if let Some(beside) = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf))
        .map(|directory| directory.join(executable_name()))
    {
        if beside.is_file() {
            return found(beside);
        }
    }
    if let Some(paths) = std::env::var_os("PATH") {
        for directory in std::env::split_paths(&paths) {
            let candidate = directory.join(executable_name());
            if candidate.is_file() {
                return found(candidate);
            }
        }
    }
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    cast_in_target(&workspace.join("tools/planeweaver-cast/target"))
}

/// The AppImage's own variables that must not reach the external sender.
///
/// `AppRun` exports `LD_LIBRARY_PATH=$APPDIR/usr/lib`, and the AppImage
/// runtime exports `APPDIR`, `ARGV0` and `OWD`. The sender is an ordinary
/// host binary either way, but a child that inherits the AppImage's library
/// path can load a bundled library instead of the system one, which is the
/// kind of failure that never reproduces in a terminal. Casting children get
/// their environment filtered instead of inherited. `CARGO_MANIFEST_DIR`'s
/// sibling on PATH is unrelated; this removes only these four names.
const CAST_ENVIRONMENT_SCRUB: [&str; 4] = ["LD_LIBRARY_PATH", "APPDIR", "ARGV0", "OWD"];

/// A copy of `vars` without the AppImage variables. The rest is inherited
/// exactly as before, so PATH, `DISPLAY`, `WAYLAND_DISPLAY`, `HOME` and the
/// rest of the session still reach the sender.
pub(crate) fn cast_environment(
    vars: impl Iterator<Item = (OsString, OsString)>,
) -> Vec<(OsString, OsString)> {
    vars.filter(|(name, _)| {
        !CAST_ENVIRONMENT_SCRUB
            .iter()
            .any(|scrubbed| name == std::ffi::OsStr::new(scrubbed))
    })
    .collect()
}

/// A fresh file for one cast's stderr.
fn cast_log_path() -> PathBuf {
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "planeweaver-cast-{}-{sequence}.stderr",
        std::process::id()
    ))
}

/// The sender's last useful words, for the panel.
///
/// A status code alone cannot be acted on. The sender writes its diagnosis to
/// stderr; the panel shows a short tail of it inside its own translated
/// sentence, not a dump. MangoHud's timestamped lines and the JSON summary (on
/// stdout) are not diagnosis, and the `planeweaver-cast:` prefix is noise on
/// every line of a tool that is already named in the sentence.
fn cast_stderr_tail(path: &Path) -> Option<String> {
    let body = std::fs::read_to_string(path).ok()?;
    let lines: Vec<&str> = body
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .filter(|line| !line.starts_with('['))
        .filter(|line| !line.starts_with('{'))
        .map(|line| line.strip_prefix("planeweaver-cast: ").unwrap_or(line))
        .collect();
    if lines.is_empty() {
        return None;
    }
    let start = lines.len().saturating_sub(3);
    let mut tail = lines[start..].join(" — ");
    const LIMIT: usize = 400;
    if tail.chars().count() > LIMIT {
        tail = tail.chars().take(LIMIT).collect::<String>() + "…";
    }
    Some(tail)
}

/// Remove a finished cast's stderr file.
fn forget_cast_log(path: Option<PathBuf>) {
    if let Some(path) = path {
        let _ = std::fs::remove_file(path);
    }
}

/// What the panel says when a cast's process is gone.
///
/// A failure gets the sender's own last words inside the translated sentence;
/// a status code on its own is not a diagnosis. A clean end keeps the short
/// sentence, because its stderr is progress, not a reason.
fn cast_ended_notice(
    target: &str,
    status: &std::process::ExitStatus,
    log: Option<&Path>,
) -> String {
    let detail = if status.success() {
        None
    } else {
        log.and_then(cast_stderr_tail)
    };
    let status_text = status.to_string();
    match detail {
        Some(detail) => pw_i18n::t_args(
            "share.notice.cast_ended_output",
            &[
                ("target", target),
                ("status", &status_text),
                ("output", &detail),
            ],
        ),
        None => pw_i18n::t_args(
            "share.notice.cast_ended",
            &[("target", target), ("status", &status_text)],
        ),
    }
}

fn cast_in_target(target: &Path) -> Option<PathBuf> {
    for profile in ["release", "debug"] {
        let candidate = target.join(profile).join(executable_name());
        if candidate.is_file() {
            return found(candidate);
        }
    }
    None
}

fn found(path: PathBuf) -> Option<PathBuf> {
    if std::env::var_os("PLANEWEAVER_CAST_LOG").is_some() {
        eprintln!("planeweaver: casting tool {}", path.display());
    }
    Some(path)
}

fn executable_name() -> &'static str {
    if cfg!(windows) {
        "planeweaver-cast.exe"
    } else {
        "planeweaver-cast"
    }
}

/// The destination a screen choice asks the players' window for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PlayerDestination {
    /// The old rule: the environment's name, then a display that is not the
    /// DM's.
    Auto,
    /// A display id on a window manager that honours it.
    Display(u64),
    /// A compositor output name, placed through its IPC after the open.
    Output(String),
}

impl Model {
    /// Detect the session and install its policy and screen list.
    pub(crate) fn configure_share(&mut self, cx: &mut Context<Self>) {
        let info = platform::detect(cx);
        let policy = share_policy(&info.platform);
        self.share.platform = info.platform.clone();
        self.share.rule_style = rule_style(&info.platform);
        self.app.share.configure(policy, info.screens, info.note);
    }

    /// The panel is about to be read: refresh the outputs, then the tab's
    /// work.
    pub(crate) fn open_share(&mut self, cx: &mut Context<Self>) {
        self.app.open_share();
        self.configure_share(cx);
        if self.app.share.tab == ShareTab::Chromecast
            && matches!(
                self.app.share.discovery,
                Discovery::NotStarted | Discovery::Failed(_)
            )
        {
            self.start_discovery(cx);
        }
        cx.notify();
    }

    /// Switch the tab and remember it across restarts.
    pub(crate) fn set_share_tab(&mut self, tab: ShareTab, cx: &mut Context<Self>) {
        self.app.share_set_tab(tab);
        if tab == ShareTab::Chromecast && matches!(self.app.share.discovery, Discovery::NotStarted)
        {
            self.start_discovery(cx);
        }
        if tab == ShareTab::Screen {
            self.refresh_screens(cx);
        }
        cx.notify();
    }

    /// Ask the compositor again which screens it has.
    pub(crate) fn refresh_screens(&mut self, cx: &mut Context<Self>) {
        self.configure_share(cx);
    }

    /// Start the players' window on a listed screen.
    pub(crate) fn share_screen(&mut self, target: ScreenTarget, cx: &mut Context<Self>) {
        let stopped_cast = self.share.cast_alive();
        if stopped_cast {
            self.stop_cast(cx);
        }
        let replaced_window = self.player_handle.is_some();
        if replaced_window {
            self.stop_screen(cx);
        }
        let destination = match self.app.share.policy.placement {
            Placement::LiveIpc => PlayerDestination::Output(target.id.clone()),
            Placement::DisplayId => match target.id.parse() {
                Ok(id) => PlayerDestination::Display(id),
                Err(_) => PlayerDestination::Auto,
            },
            // A rule is how this screen is chosen; the window itself opens
            // where the compositor puts it, and the rule applies next time.
            Placement::RuleOnly | Placement::CompositorDecides => PlayerDestination::Auto,
        };
        self.app.share.notice = Some(if self.app.share.policy.placement == Placement::RuleOnly {
            pw_i18n::t_args("share.notice.rule_only", &[("target", &target.label)])
        } else {
            match (stopped_cast, replaced_window) {
                (true, _) => pw_i18n::t_args(
                    "share.notice.stopped_cast_open",
                    &[("target", &target.label)],
                ),
                (false, true) => {
                    pw_i18n::t_args("share.notice.moved_window", &[("target", &target.label)])
                }
                (false, false) => {
                    pw_i18n::t_args("share.notice.opening_window", &[("target", &target.label)])
                }
            }
        });
        self.open_screen(destination, cx);
    }

    /// The one action the Screen tab offers when the compositor decides.
    pub(crate) fn share_screen_auto(&mut self, cx: &mut Context<Self>) {
        if self.share.cast_alive() {
            self.stop_cast(cx);
            self.app.share.notice = Some(pw_i18n::t("share.notice.stopped_cast_auto").to_string());
        }
        if self.player_handle.is_some() {
            self.stop_screen(cx);
        }
        self.app.share.notice = Some(pw_i18n::t("share.notice.opening_auto").to_string());
        self.open_screen(PlayerDestination::Auto, cx);
    }

    fn open_screen(&mut self, destination: PlayerDestination, cx: &mut Context<Self>) {
        if self.last_logical.1 > 0.0 {
            self.app.player_aspect = self.last_logical.0 / self.last_logical.1;
        }
        if self.share.opening_screen || self.player_handle.is_some() {
            // A window exists or an open is already in flight.
            return;
        }
        self.share.opening_screen = true;
        self.share.cancel_open = false;
        self.app.player_window = true;
        self.open_player_window(destination, cx);
        cx.notify();
    }

    /// Start a cast, stopping whatever was sharing first.
    pub(crate) fn share_cast(&mut self, target: CastTarget, cx: &mut Context<Self>) {
        let Some(tool) = self.share.tool.clone() else {
            self.app.share.notice = Some(tool_help());
            cx.notify();
            return;
        };
        let Some(map) = self.app.map_path.clone() else {
            self.app.share.notice = Some(pw_i18n::t("share.notice.cast_needs_map").to_string());
            cx.notify();
            return;
        };
        let Some(session) = self.app.session.clone() else {
            self.app.share.notice = Some(pw_i18n::t("share.notice.cast_needs_session").to_string());
            cx.notify();
            return;
        };

        let stopped_window = self.player_handle.is_some();
        if stopped_window {
            self.stop_screen(cx);
        }
        let stopped_cast = self.share.cast_alive();
        if stopped_cast {
            self.stop_cast(cx);
        }

        // The tool reads the session file itself. Write what the DM has
        // published before starting it, so the first frame is current.
        self.app.save_session();

        let cast_to = if target.address.trim().is_empty() {
            target.name.clone()
        } else {
            target.address.clone()
        };
        // The child's stderr is the diagnosis the panel shows when the cast
        // ends badly. A file, not a pipe: the exit and the last line race in
        // a pipe, while a closed file is complete when `try_wait` reaps.
        let log = cast_log_path();
        let stderr = std::fs::File::create(&log)
            .map(Stdio::from)
            .unwrap_or_else(|_| Stdio::null());
        let mut command = Command::new(&tool);
        command
            .arg("--map")
            .arg(&map)
            .arg("--session")
            .arg(&session)
            .arg("--cast")
            .arg(&cast_to)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(stderr)
            // Never inherit the AppImage's library path and mount variables.
            .env_clear()
            .envs(cast_environment(std::env::vars_os()));
        match command.spawn() {
            Ok(child) => {
                self.share.cast_child = Some(child);
                self.share.cast_log = Some(log);
                self.share.cast_target = Some(target.label());
                self.app.share.notice = Some(pw_i18n::t_args(
                    "share.notice.casting",
                    &[
                        (
                            "prefix",
                            if stopped_window {
                                pw_i18n::t("share.notice.cast_stopped_window")
                            } else {
                                ""
                            },
                        ),
                        (
                            "prefix2",
                            if stopped_cast {
                                pw_i18n::t("share.notice.cast_stopped_previous")
                            } else {
                                ""
                            },
                        ),
                        ("target", target.name.as_str()),
                    ],
                ));
                self.app.share_remember_address(&target.address);
                self.watch_cast(cx);
            }
            Err(error) => {
                forget_cast_log(Some(log));
                self.app.share.notice = Some(pw_i18n::t_args(
                    "share.notice.cast_failed",
                    &[
                        ("tool", &tool.display().to_string()),
                        ("error", &error.to_string()),
                        ("help", &tool_help()),
                    ],
                ));
            }
        }
        self.refresh_liveness(cx);
        cx.notify();
    }

    /// Cast to a typed address.
    pub(crate) fn share_cast_address(&mut self, text: &str, cx: &mut Context<Self>) {
        match validate_address(text) {
            Ok(address) => self.share_cast(CastTarget::at_address(&address), cx),
            Err(error) => {
                self.app.share.notice = Some(error.to_string());
                cx.notify();
            }
        }
    }

    /// Stop the players' window and/or the cast, then close the panel.
    pub(crate) fn stop_sharing(&mut self, cx: &mut Context<Self>) {
        let was_sharing = self.app.is_sharing();
        self.stop_screen(cx);
        self.stop_cast(cx);
        self.app.share.open = false;
        if was_sharing {
            self.app.share.notice = Some(pw_i18n::t("share.notice.stopped_sharing").to_string());
        }
        self.refresh_liveness(cx);
        cx.notify();
    }

    fn stop_screen(&mut self, cx: &mut Context<Self>) {
        if self.share.opening_screen {
            // The window is still being created; the open path closes it as
            // soon as it exists instead of leaving a Stop that did not stop.
            self.share.cancel_open = true;
        }
        if let Some(handle) = self.player_handle.take() {
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        }
        self.app.set_sharing(false, None);
        if self.last_logical.1 > 0.0 {
            self.app.player_aspect = self.last_logical.0 / self.last_logical.1;
        }
    }

    /// Ask the casting child to stop and reap it without freezing the frame.
    fn stop_cast(&mut self, cx: &mut Context<Self>) {
        if self.share.stopping_cast {
            return;
        }
        let Some(mut child) = self.share.cast_child.take() else {
            return;
        };
        let log = self.share.cast_log.take();
        self.share.stopping_cast = true;
        self.app.share.stopping_cast = true;
        let model = cx.entity();
        cx.spawn(async move |_this, cx| {
            let reaped = cx
                .background_executor()
                .spawn(async move { terminate_child(&mut child) })
                .await;
            forget_cast_log(log);
            model.update(cx, |model, cx| {
                model.share.stopping_cast = false;
                model.app.share.stopping_cast = false;
                model.app.share.notice = Some(if reaped {
                    pw_i18n::t("share.notice.stopped_casting").to_string()
                } else {
                    pw_i18n::t("share.notice.cast_would_not_exit").to_string()
                });
                model.refresh_liveness(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Report the two live facts and record what ended.
    pub(crate) fn refresh_liveness(&mut self, cx: &mut Context<Self>) {
        if let Some(child) = self.share.cast_child.as_mut() {
            match child.try_wait() {
                Ok(Some(status)) => {
                    let target = self
                        .share
                        .cast_target
                        .clone()
                        .unwrap_or_else(|| pw_i18n::t("share.receiver_fallback").to_string());
                    self.share.cast_child = None;
                    self.share.cast_watch = false;
                    // A failure's diagnosis is on stderr; a clean end's is
                    // not worth reading. Either way the file is done with.
                    let log = self.share.cast_log.take();
                    if !self.app.share.stopping_cast {
                        self.app.share.notice =
                            Some(cast_ended_notice(&target, &status, log.as_deref()));
                    }
                    forget_cast_log(log);
                }
                Ok(None) => {}
                Err(error) => {
                    self.share.cast_child = None;
                    forget_cast_log(self.share.cast_log.take());
                    self.app.share.notice = Some(pw_i18n::t_args(
                        "share.notice.cast_check_failed",
                        &[("error", &error.to_string())],
                    ));
                }
            }
        }
        let screen_alive = self.player_handle.is_some();
        let cast_alive = self.share.cast_alive();
        let ended = self.app.share.observe(screen_alive, cast_alive);
        self.app.player_window = screen_alive;
        if let Some(ended) = ended {
            if self.app.share.notice.is_none() {
                self.app.share.notice = Some(match ended {
                    ShareEnded::Screen => pw_i18n::t("share.notice.screen_closed").to_string(),
                    ShareEnded::Cast => pw_i18n::t("share.notice.cast_process_ended").to_string(),
                });
            }
        }
        let _ = cx;
    }

    /// Poll a cast that was started, so its death is noticed while idle.
    fn watch_cast(&mut self, cx: &mut Context<Self>) {
        if self.share.cast_watch {
            return;
        }
        self.share.cast_watch = true;
        let model = cx.entity();
        cx.spawn(async move |_this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(400))
                    .await;
                let alive = model.update(cx, |model, cx| {
                    model.refresh_liveness(cx);
                    cx.notify();
                    model.share.cast_alive()
                });
                if !alive {
                    break;
                }
            }
            model.update(cx, |model, _| model.share.cast_watch = false);
        })
        .detach();
    }

    /// Run `planeweaver-cast --discover --json` in the background.
    pub(crate) fn start_discovery(&mut self, cx: &mut Context<Self>) {
        if self.app.share.discovery.is_searching() {
            return;
        }
        let Some(tool) = self.share.tool.clone() else {
            self.app.share.discovery = Discovery::Failed(tool_help());
            cx.notify();
            return;
        };
        self.app.share.discovery = Discovery::Searching;
        let model = cx.entity();
        cx.spawn(async move |_this, cx| {
            let output = cx
                .background_executor()
                .spawn(async move {
                    Command::new(tool)
                        .args(["--discover", "--json", "--discover-timeout", "2"])
                        // Discovery is the same external binary: it must not
                        // inherit the AppImage's library path either.
                        .env_clear()
                        .envs(cast_environment(std::env::vars_os()))
                        .output()
                })
                .await;
            model.update(cx, |model, cx| model.finish_discovery(output, cx));
        })
        .detach();
        cx.notify();
    }

    fn finish_discovery(
        &mut self,
        output: io::Result<std::process::Output>,
        cx: &mut Context<Self>,
    ) {
        self.app.share.discovery = match output {
            Err(error) => Discovery::Failed(pw_i18n::t_args(
                "share.notice.discovery_run_failed",
                &[("error", &error.to_string())],
            )),
            Ok(output) if !output.status.success() => {
                let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
                Discovery::Failed(if stderr.is_empty() {
                    pw_i18n::t_args(
                        "share.notice.discovery_exit",
                        &[("status", &output.status.to_string())],
                    )
                } else {
                    pw_i18n::t_args("share.notice.discovery_failed", &[("stderr", &stderr)])
                })
            }
            Ok(output) => {
                let text = String::from_utf8_lossy(&output.stdout);
                match parse_discovery(&text) {
                    Ok(found) if found.is_empty() => Discovery::Empty,
                    Ok(found) => Discovery::Found(found),
                    Err(error) => Discovery::Failed(pw_i18n::t_args(
                        "share.notice.discovery_unreadable",
                        &[("error", &error.to_string())],
                    )),
                }
            }
        };
        cx.notify();
    }

    /// Prepare the exact rule text and show it; write nothing yet.
    pub(crate) fn prompt_rule(&mut self, output: String, cx: &mut Context<Self>) {
        let Some(style) = self.share.rule_style else {
            self.app.share.notice = Some(pw_i18n::t("share.notice.no_rule_platform").to_string());
            cx.notify();
            return;
        };
        self.share.rule_notice = None;
        match share_rule::config_lookup(style) {
            ConfigLookup::Found(path) => match share_rule::preview(style, &output) {
                Ok(text) => {
                    self.share.rule_prompt = Some(RulePrompt {
                        style,
                        path,
                        output,
                        text,
                    });
                    self.app.share.notice = None;
                }
                Err(error) => self.app.share.notice = Some(error),
            },
            ConfigLookup::Missing { looked } => {
                self.app.share.notice = Some(ConfigLookup::missing_sentence(&looked));
            }
        }
        cx.notify();
    }

    /// Write the rule the panel is showing. This is the only write path.
    pub(crate) fn confirm_rule(&mut self, cx: &mut Context<Self>) {
        let Some(prompt) = self.share.take_rule_prompt() else {
            return;
        };
        match share_rule::write_rule(prompt.style, &prompt.path, &prompt.output) {
            Ok(write) => {
                self.share.rule_notice = Some(pw_i18n::t_args(
                    "share.notice.rule_written",
                    &[
                        ("output", &prompt.output),
                        ("path", &write.path.display().to_string()),
                        ("backup", &write.backup.display().to_string()),
                    ],
                ));
                self.app.share.notice = None;
            }
            Err(error) => {
                self.app.share.notice = Some(error);
                self.share.rule_notice = None;
            }
        }
        cx.notify();
    }

    pub(crate) fn cancel_rule(&mut self, cx: &mut Context<Self>) {
        self.share.rule_prompt = None;
        cx.notify();
    }
}

/// Ask the child to stop, then reap it.
///
/// On Unix a SIGTERM first: the casting tool installs a handler that tears
/// its session down, so the receiver is left with nothing rather than a
/// frozen last frame. A process that ignores it is killed after two seconds
/// and waited for, so nothing is left unreaped.
pub(crate) fn terminate_child(child: &mut Child) -> bool {
    #[cfg(unix)]
    {
        let pid = child.id() as libc::pid_t;
        unsafe {
            libc::kill(pid, libc::SIGTERM);
        }
    }
    #[cfg(not(unix))]
    {
        let _ = child.kill();
    }
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return true,
            Ok(None) => {}
            Err(_) => return false,
        }
        if Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let _ = child.kill();
    child.wait().is_ok()
}

#[cfg(test)]
mod tests {
    use super::{
        cast_ended_notice, cast_environment, terminate_child, tool_help, RulePrompt, ShareRuntime,
    };
    use pw_app::share::RuleStyle;
    use std::ffi::OsString;
    use std::path::PathBuf;
    use std::process::Command;
    use std::time::Duration;

    #[test]
    fn a_rule_prompt_can_be_confirmed_once() {
        let mut runtime = ShareRuntime {
            rule_prompt: Some(RulePrompt {
                style: RuleStyle::Niri,
                path: PathBuf::from("/tmp/planeweaver-test-config.kdl"),
                output: "winit".to_string(),
                text: "window-rule".to_string(),
            }),
            ..ShareRuntime::default()
        };
        assert!(
            runtime.take_rule_prompt().is_some(),
            "the first press gets the rule"
        );
        assert!(
            runtime.take_rule_prompt().is_none(),
            "a second press has no rule left to write"
        );
    }

    fn temporary(name: &str) -> PathBuf {
        let directory = std::env::temp_dir().join(format!(
            "planeweaver-share-stop-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        directory
    }

    #[cfg(unix)]
    #[test]
    fn stop_terminates_a_fake_casting_child() {
        use std::os::unix::fs::PermissionsExt;

        let directory = temporary("child");
        let script = directory.join("fake-cast.sh");
        std::fs::write(
            &script,
            "#!/bin/sh\ntrap 'exit 0' TERM\nwhile :; do sleep 0.05; done\n",
        )
        .unwrap();
        let mut permissions = std::fs::metadata(&script).unwrap().permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&script, permissions).unwrap();

        let mut child = Command::new("sh").arg(&script).spawn().unwrap();
        std::thread::sleep(Duration::from_millis(120));
        assert!(child.try_wait().unwrap().is_none(), "the child is running");
        assert!(terminate_child(&mut child));
        assert!(
            child.try_wait().unwrap().is_some(),
            "the child exited and was reaped"
        );
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn the_tool_message_names_the_build_entry_point() {
        let help = tool_help();
        assert!(help.contains("tools/dev/build.sh"));
        assert!(help.contains("PLANEWEAVER_CAST"));
    }

    #[test]
    fn a_cast_child_does_not_inherit_the_appimages_environment() {
        let inherited = [
            ("LD_LIBRARY_PATH", "/tmp/.mount_planew/usr/lib"),
            ("APPDIR", "/tmp/.mount_planew"),
            ("ARGV0", "/home/kioraga/Applications/planeweaver.AppImage"),
            ("OWD", "/home/kioraga"),
            ("WAYLAND_DISPLAY", "wayland-1"),
            ("PATH", "/tmp/.mount_planew/usr/bin:/usr/bin"),
        ]
        .into_iter()
        .map(|(name, value)| (OsString::from(name), OsString::from(value)))
        .collect::<Vec<_>>();

        let kept = cast_environment(inherited.into_iter());

        for scrubbed in ["LD_LIBRARY_PATH", "APPDIR", "ARGV0", "OWD"] {
            assert!(
                !kept.iter().any(|(name, _)| name == scrubbed),
                "{scrubbed} must not reach the casting child"
            );
        }
        assert!(
            kept.iter().any(|(name, _)| name == "WAYLAND_DISPLAY"),
            "the rest of the session still reaches the sender"
        );
        assert!(
            kept.iter().any(|(name, _)| name == "PATH"),
            "the sender still needs a PATH"
        );
    }

    #[test]
    fn a_failed_cast_notice_carries_the_senders_stderr() {
        let directory = temporary("stderr");
        let log = directory.join("cast.stderr");
        std::fs::write(
            &log,
            "planeweaver-cast: map \"demo\" 1400x1050 px, grid 70\n\
             [2026-12-08 12:00:00.000] [MANGOHUD] [info] noise\n\
             planeweaver-cast: receiver 192.168.1.12 at 192.168.1.12 (Cast)\n\
             planeweaver-cast: cannot render without a GPU device: no adapter\n",
        )
        .unwrap();
        let failed = Command::new("sh")
            .args(["-c", "exit 1"])
            .status()
            .expect("a shell that exits 1");

        let notice = cast_ended_notice("Salón", &failed, Some(&log));

        assert!(
            notice.contains("cannot render without a GPU device: no adapter"),
            "the panel must show the sender's own diagnosis, not only the status: {notice}"
        );
        assert!(
            notice.contains(&failed.to_string()),
            "the sentence still names the status: {notice}"
        );
        assert!(
            !notice.contains("MANGOHUD"),
            "the panel is not a raw stderr dump: {notice}"
        );
        assert!(
            !notice.contains("planeweaver-cast:"),
            "the sender is named in the sentence, not repeated on every line: {notice}"
        );
        let _ = std::fs::remove_dir_all(&directory);
    }
}
