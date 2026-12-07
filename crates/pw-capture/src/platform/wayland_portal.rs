//! Wayland capture through the XDG desktop portal.
//!
//! This is the **portable tier**: the one mechanism that works across
//! desktop environments, because it is implemented by the portal rather than
//! by the compositor. GNOME, KDE Plasma and every other environment with an
//! `xdg-desktop-portal` implementation support it.
//!
//! # The mechanism
//!
//! `org.freedesktop.portal.ScreenCast`. The code requires **version 4**, the
//! first version with `persist_mode` and `restore_token`; version 6 adds
//! `pipewire-serial` and is used when present, but is not required. (The
//! development machine's frontend advertises version 5, so insisting on 6
//! would make the backend unusable here.)
//!
//! 1. `SelectSources` with the `types` bitmask (`MONITOR`), a `multiple`
//!    flag, a `cursor_mode` (`EMBEDDED` here, because the pointer in the
//!    frame is what the renderer draws), a `restore_token` (v4+) and a
//!    `persist_mode` (v4+).
//! 2. The portal answers with a request handle and **shows the user a
//!    dialog**. This is the defining property of this backend: capture
//!    cannot start unattended on the first run.
//! 3. On acceptance the portal answers `Start` with a `streams` array whose
//!    entries carry `id`, `position`, `size`, `source_type` and, at v6, a
//!    `pipewire-serial`.
//! 4. `OpenPipeWireRemote(session_handle)` returns a PipeWire remote file
//!    descriptor, which is connected with `pw_context_connect_fd`.
//! 5. Frames arrive as PipeWire buffers and are converted to tightly packed
//!    RGBA in [`super::pipewire_capture`].
//!
//! # Geometry comes from the portal, the output list from the compositor
//!
//! On Wayland the portal's `position` and `size` are the only reliable
//! statement of where a captured output is, and the specification is careful
//! about what they mean: they are *in the compositor coordinate space*, and
//! *"the position may not be equivalent to a position in a pixel coordinate
//! space"*. A map projection that places itself on the wrong display because
//! it assumed otherwise is a bug that only shows up on Wayland, so the
//! portal's geometry is taken as the source of truth.
//!
//! The portal does not expose the plain output list, only the streams it was
//! asked to capture. `displays()` therefore enumerates the compositor's
//! `wl_output` globals ([`super::wayland_outputs`]) and names each output by
//! its connector name. `capture()` matches the requested display to one of
//! the portal's streams by position and size. If the person sharing the
//! screen selected a different monitor, the requested display has no stream
//! and the capture fails with an explicit error rather than returning the
//! wrong monitor's pixels.
//!
//! # Consent, and how to avoid repeating it
//!
//! `persist_mode` (v4+) asks the portal to keep the stream alive across
//! restarts, and `Start` returns a `restore_token` that can be passed back
//! to `SelectSources` to restore a previous session **without a dialog**.
//! Both GNOME and KDE implement this, and both skip the dialog when a
//! valid restore token is supplied.
//!
//! Two caveats: the token is **single use** — the new token must be stored
//! on every session, or the next start will show the dialog again — and it
//! is **invalidated when a monitor disappears**. [`RestoreTokenStore`]
//! keeps it in the user's state directory with owner-only permissions.
//!
//! # Waiting for a person, without waiting forever
//!
//! The first `Start` blocks until somebody clicks the consent dialog. The
//! backend logs that it is waiting and bounds the wait with a timeout
//! (three minutes by default, `PLANEWEAVER_PORTAL_CONSENT_TIMEOUT_MS` to
//! override). On timeout the session is closed, the dialog disappears and
//! the capture returns an error. Frame waits have their own timeout
//! (`PLANEWEAVER_PORTAL_FRAME_TIMEOUT_MS`, default five seconds) because an
//! output with DPMS off never produces a frame.
//!
//! # Rust crates
//!
//! `ashpd` is the portal client (MIT), `pipewire` the official bindings
//! (MIT), and `wayland-client`/`wayland-protocols` the compositor side
//! (MIT). The portal work runs on a dedicated worker thread with its own
//! Tokio runtime, so a slow or absent portal never blocks an application
//! thread, and a call that is already in flight cannot queue another.

use std::collections::HashMap;
use std::os::fd::OwnedFd;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use ashpd::desktop::screencast::{
    CursorMode, Screencast, SelectSourcesOptions, SourceType, Stream,
};
use ashpd::desktop::{PersistMode, Session};
use tokio::runtime::Runtime;

use super::pipewire_capture::{self, PipewireCapture};
use super::wayland_outputs;
use crate::{Capabilities, CaptureBackend, CaptureError, CapturedFrame, Display, DisplayId};

/// Default time a person has to answer the consent dialog.
const DEFAULT_CONSENT_TIMEOUT: Duration = Duration::from_secs(180);
/// Default time a frame may take once the person has consented.
const DEFAULT_FRAME_TIMEOUT: Duration = Duration::from_secs(5);
/// Slack on the caller's side of the worker reply, on top of both timeouts.
const REPLY_GRACE: Duration = Duration::from_secs(10);

/// Where the single-use restore token survives a restart.
pub(crate) trait RestoreTokenStore: Send + Sync {
    fn load(&self) -> Option<String>;
    fn save(&self, token: &str);
}

/// The real store: one small file in `$XDG_STATE_HOME`, owner-only.
pub(crate) struct FileTokenStore {
    path: PathBuf,
}

impl FileTokenStore {
    fn default_path() -> PathBuf {
        let base = std::env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state"))
            })
            .unwrap_or_else(std::env::temp_dir);
        base.join("planeweaver")
            .join("portal-screencast-restore-token")
    }

    #[cfg(test)]
    fn at(path: PathBuf) -> Self {
        Self { path }
    }
}

impl RestoreTokenStore for FileTokenStore {
    fn load(&self) -> Option<String> {
        let token = std::fs::read_to_string(&self.path).ok()?;
        let token = token.trim();
        if token.is_empty() {
            None
        } else {
            Some(token.to_owned())
        }
    }

    fn save(&self, token: &str) {
        if let Some(parent) = self.path.parent() {
            if let Err(error) = std::fs::create_dir_all(parent) {
                tracing::warn!(
                    target: "pw_capture::portal",
                    path = %parent.display(),
                    %error,
                    "cannot create the state directory for the screen-cast restore token"
                );
                return;
            }
        }

        #[cfg(unix)]
        {
            use std::io::Write;
            use std::os::unix::fs::OpenOptionsExt;

            match std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(&self.path)
            {
                Ok(mut file) => {
                    if let Err(error) = file.write_all(token.as_bytes()) {
                        tracing::warn!(
                            target: "pw_capture::portal",
                            path = %self.path.display(),
                            %error,
                            "cannot store the screen-cast restore token"
                        );
                    }
                }
                Err(error) => tracing::warn!(
                    target: "pw_capture::portal",
                    path = %self.path.display(),
                    %error,
                    "cannot open the screen-cast restore token file"
                ),
            }
        }
    }
}

/// The XDG portal capture backend.
pub struct WaylandPortalBackend {
    worker: Mutex<Option<SyncSender<Command>>>,
    tokens: Arc<dyn RestoreTokenStore>,
    consent_timeout: Duration,
    frame_timeout: Duration,
}

impl WaylandPortalBackend {
    pub fn new() -> Self {
        Self::with_store(Arc::new(FileTokenStore {
            path: FileTokenStore::default_path(),
        }))
    }

    pub(crate) fn with_store(tokens: Arc<dyn RestoreTokenStore>) -> Self {
        Self {
            worker: Mutex::new(None),
            tokens,
            consent_timeout: timeout_from_env(
                "PLANEWEAVER_PORTAL_CONSENT_TIMEOUT_MS",
                DEFAULT_CONSENT_TIMEOUT,
            ),
            frame_timeout: timeout_from_env(
                "PLANEWEAVER_PORTAL_FRAME_TIMEOUT_MS",
                DEFAULT_FRAME_TIMEOUT,
            ),
        }
    }

    fn worker(&self) -> Result<SyncSender<Command>, CaptureError> {
        let mut guard = self
            .worker
            .lock()
            .map_err(|_| CaptureError::Failed("the portal worker lock was poisoned".into()))?;
        if let Some(sender) = guard.as_ref() {
            return Ok(sender.clone());
        }

        let (sender, receiver) = mpsc::sync_channel(1);
        let tokens = Arc::clone(&self.tokens);
        thread::Builder::new()
            .name("pw-capture-portal".into())
            .spawn(move || {
                worker_main(receiver, tokens);
            })
            .map_err(|error| {
                CaptureError::Failed(format!("cannot start the portal worker thread: {error}"))
            })?;

        *guard = Some(sender.clone());
        Ok(sender)
    }

    fn capture_impl(&self, display: DisplayId) -> Result<CapturedFrame, CaptureError> {
        let sender = self.worker()?;
        let (reply_tx, reply_rx) = mpsc::channel();
        let command = Command::Capture {
            display,
            reply: reply_tx,
            consent_timeout: self.consent_timeout,
            frame_timeout: self.frame_timeout,
        };

        match sender.try_send(command) {
            Ok(()) => {}
            // One capture at a time: a queued portal call would just make
            // every caller wait for the one before it.
            Err(TrySendError::Full(_)) => return Err(CaptureError::TemporarilyUnavailable),
            Err(TrySendError::Disconnected(_)) => {
                return Err(CaptureError::Failed("the portal worker stopped".into()))
            }
        }

        // The worker has its own timeouts and should answer first; this is
        // the safety net that keeps a caller from waiting on a wedged
        // thread that cannot even reach its timeout.
        let deadline = self.consent_timeout + self.frame_timeout + REPLY_GRACE;
        match reply_rx.recv_timeout(deadline) {
            Ok(result) => result,
            Err(mpsc::RecvTimeoutError::Timeout) => Err(CaptureError::Failed(format!(
                "the portal worker did not answer within {:.0}s",
                deadline.as_secs_f64()
            ))),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                Err(CaptureError::Failed("the portal worker stopped".into()))
            }
        }
    }
}

impl Default for WaylandPortalBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl CaptureBackend for WaylandPortalBackend {
    fn name(&self) -> &'static str {
        "wayland-portal"
    }

    fn probe(&self) -> Result<Capabilities, CaptureError> {
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            if std::env::var("WAYLAND_DISPLAY").is_err() {
                return Err(CaptureError::NotSupported);
            }
            // The portal is a D-Bus service on the session bus; if it is not
            // there, this backend cannot work.
            if std::env::var("DBUS_SESSION_BUS_ADDRESS").is_err() {
                return Err(CaptureError::NotSupported);
            }
            Ok(Capabilities {
                can_capture: true,
                // Both GNOME and KDE honour the `multiple` flag.
                can_capture_multiple: true,
                // `cursor_mode` EMBEDDED draws the pointer into the frame.
                captures_cursor: true,
                // The portal shows a consent dialog on the first run. Later
                // runs can restore a persisted session without one.
                requires_user_consent: true,
            })
        }
        #[cfg(not(all(unix, not(target_os = "macos"))))]
        {
            Err(CaptureError::NotSupported)
        }
    }

    fn displays(&self) -> Result<Vec<Display>, CaptureError> {
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            wayland_outputs::enumerate()
        }
        #[cfg(not(all(unix, not(target_os = "macos"))))]
        {
            Err(CaptureError::NotSupported)
        }
    }

    fn capture(&self, display: DisplayId) -> Result<CapturedFrame, CaptureError> {
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            self.capture_impl(display)
        }
        #[cfg(not(all(unix, not(target_os = "macos"))))]
        {
            let _ = display;
            Err(CaptureError::NotSupported)
        }
    }
}

/// One request for the worker thread.
enum Command {
    Capture {
        display: DisplayId,
        reply: mpsc::Sender<Result<CapturedFrame, CaptureError>>,
        consent_timeout: Duration,
        frame_timeout: Duration,
    },
}

/// What the worker keeps between captures.
struct LiveSession {
    /// Kept alive so the D-Bus connection behind the session stays open.
    _portal: Screencast,
    session: Session<Screencast>,
    /// Which portal stream belongs to which display, by matching geometry.
    nodes: HashMap<DisplayId, u32>,
    capture: PipewireCapture,
}

impl LiveSession {
    fn close(self, runtime: &Runtime) {
        runtime.block_on(async {
            let _ = tokio::time::timeout(Duration::from_secs(2), self.session.close()).await;
        });
    }
}

/// The values `open_portal` produces.
struct OpenedPortal {
    portal: Screencast,
    session: Session<Screencast>,
    streams: Vec<Stream>,
    fd: OwnedFd,
    restore_token: Option<String>,
}

fn worker_main(receiver: Receiver<Command>, tokens: Arc<dyn RestoreTokenStore>) {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build();

    let runtime = match runtime {
        Ok(runtime) => runtime,
        Err(error) => {
            for command in receiver {
                let Command::Capture { reply, .. } = command;
                let _ = reply.send(Err(CaptureError::Failed(format!(
                    "cannot create the portal runtime: {error}"
                ))));
            }
            return;
        }
    };

    let mut session: Option<LiveSession> = None;
    while let Ok(command) = receiver.recv() {
        let Command::Capture {
            display,
            reply,
            consent_timeout,
            frame_timeout,
        } = command;
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            handle_capture(
                &runtime,
                &mut session,
                tokens.as_ref(),
                display,
                consent_timeout,
                frame_timeout,
            )
        }));
        let outcome = match outcome {
            Ok(outcome) => outcome,
            Err(_) => {
                // A panic somewhere in the portal or PipeWire glue must not
                // take the application down; drop the half-built session and
                // report an error like any other failure.
                session.take();
                Err(CaptureError::Failed(
                    "the portal worker panicked while capturing".into(),
                ))
            }
        };
        let _ = reply.send(outcome);
    }

    if let Some(session) = session {
        session.close(&runtime);
    }
}

fn handle_capture(
    runtime: &Runtime,
    session: &mut Option<LiveSession>,
    tokens: &dyn RestoreTokenStore,
    display: DisplayId,
    consent_timeout: Duration,
    frame_timeout: Duration,
) -> Result<CapturedFrame, CaptureError> {
    let outputs = wayland_outputs::enumerate()?;
    let requested = outputs.iter().find(|output| output.id == display);
    let Some(requested) = requested else {
        return Err(CaptureError::Failed(format!(
            "display {display:?} is not present; the compositor lists {}",
            describe_outputs(&outputs)
        )));
    };

    if session.is_none() {
        *session = Some(open_session(runtime, tokens, consent_timeout)?);
    }
    let live = session
        .as_ref()
        .ok_or(CaptureError::TemporarilyUnavailable)?;

    let Some(node) = live.nodes.get(&display).copied() else {
        return Err(CaptureError::Failed(format!(
            "the portal session does not include {} ({}); the person sharing \
             the screen selected {}",
            requested.name,
            display_id_text(display),
            describe_nodes(&live.nodes, &outputs)
        )));
    };

    let frame = live.capture.wait_for_frame(node, frame_timeout)?;
    let pixels = pipewire_capture::to_rgba(&frame)?;
    Ok(CapturedFrame {
        display,
        pixels,
        width: frame.width,
        height: frame.height,
    })
}

fn open_session(
    runtime: &Runtime,
    tokens: &dyn RestoreTokenStore,
    consent_timeout: Duration,
) -> Result<LiveSession, CaptureError> {
    let requested_token = tokens.load();
    if requested_token.is_some() {
        tracing::info!(
            target: "pw_capture::portal",
            "restoring the previous screen-cast session from the stored token"
        );
    }

    let opened = runtime.block_on(open_portal(requested_token.as_deref(), consent_timeout))?;

    if let Some(token) = opened.restore_token.as_deref() {
        // Single use: the token that restores *this* session is the one the
        // next run needs. Storing it here is what removes the next dialog.
        tokens.save(token);
    }

    let outputs = wayland_outputs::enumerate()?;
    let mut nodes = HashMap::new();
    for stream in &opened.streams {
        let node = stream.pipe_wire_node_id();
        tracing::info!(
            target: "pw_capture::portal",
            node,
            position = ?stream.position(),
            size = ?stream.size(),
            source = ?stream.source_type(),
            id = ?stream.id(),
            serial = ?stream.pipewire_serial(),
            "portal returned a screen-cast stream"
        );

        let (Some((x, y)), Some((width, height))) = (stream.position(), stream.size()) else {
            continue;
        };
        let width = width.max(0) as u32;
        let height = height.max(0) as u32;
        if let Some(output) = outputs.iter().find(|output| {
            output.bounds.x == x
                && output.bounds.y == y
                && output.bounds.width == width
                && output.bounds.height == height
        }) {
            nodes.insert(output.id, node);
        }
    }

    // A portal that reports physical pixels would miss the geometry match.
    // With exactly one output and one stream there is no ambiguity about
    // what was shared, so map them and say why.
    if nodes.is_empty() && outputs.len() == 1 && opened.streams.len() == 1 {
        tracing::warn!(
            target: "pw_capture::portal",
            "the portal's stream geometry did not match wl_output; \
             mapping the only output to the only stream"
        );
        nodes.insert(outputs[0].id, opened.streams[0].pipe_wire_node_id());
    }

    let node_ids: Vec<u32> = opened
        .streams
        .iter()
        .map(Stream::pipe_wire_node_id)
        .collect();
    let capture = PipewireCapture::open(opened.fd, node_ids)?;

    Ok(LiveSession {
        _portal: opened.portal,
        session: opened.session,
        nodes,
        capture,
    })
}

/// Talk to the portal through `SelectSources` and `Start`.
///
/// `Start` is the call that blocks on the consent dialog; the timeout wraps
/// the call itself, not just the response, because `ashpd` waits for the
/// portal's `Response` signal inside the `start` future.
async fn open_portal(
    restore_token: Option<&str>,
    consent_timeout: Duration,
) -> Result<OpenedPortal, CaptureError> {
    let portal = Screencast::new().await.map_err(map_portal_error)?;
    let version = portal.version();
    tracing::info!(
        target: "pw_capture::portal",
        version,
        "connected to org.freedesktop.portal.ScreenCast"
    );
    if version < 4 {
        return Err(CaptureError::NotSupported);
    }

    let session = portal
        .create_session(Default::default())
        .await
        .map_err(map_portal_error)?;

    let options = SelectSourcesOptions::default()
        .set_sources(SourceType::MONITOR)
        .set_multiple(true)
        .set_cursor_mode(CursorMode::EMBEDDED)
        .set_persist_mode(PersistMode::ExplicitlyRevoked)
        .set_restore_token(restore_token);

    // `SelectSources` has no dialog, but it still emits a `Response`
    // signal; waiting for it keeps `Start` from racing the options.
    match tokio::time::timeout(
        Duration::from_secs(10),
        portal.select_sources(&session, options),
    )
    .await
    {
        Ok(result) => {
            result.map_err(map_portal_error)?;
        }
        Err(_) => {
            let _ = tokio::time::timeout(Duration::from_secs(2), session.close()).await;
            return Err(CaptureError::Failed(
                "the portal did not answer SelectSources within 10s".into(),
            ));
        }
    }

    if restore_token.is_some() {
        tracing::info!(
            target: "pw_capture::portal",
            "waiting for the screen-cast session to be restored (no consent dialog expected)"
        );
    } else {
        tracing::info!(
            target: "pw_capture::portal",
            "waiting for a person to confirm the screen-cast consent dialog"
        );
    }

    // `ashpd` waits for the portal's `Response` signal inside `start`, so
    // this is where the dialog is actually answered.
    let request = match tokio::time::timeout(
        consent_timeout,
        portal.start(&session, None, Default::default()),
    )
    .await
    {
        Ok(result) => result.map_err(map_portal_error)?,
        Err(_) => {
            let _ = tokio::time::timeout(Duration::from_secs(2), session.close()).await;
            return Err(CaptureError::Failed(format!(
                "the screen-cast consent dialog was not confirmed within {:.0}s; \
                 a person must confirm it on screen",
                consent_timeout.as_secs_f64()
            )));
        }
    };
    let response = request.response().map_err(map_portal_error)?;

    let streams = response.streams().to_vec();
    let new_token = response.restore_token().map(ToOwned::to_owned);
    if streams.is_empty() {
        return Err(CaptureError::PermissionDenied);
    }
    if new_token.is_none() {
        tracing::warn!(
            target: "pw_capture::portal",
            "the portal returned no restore token; the next session will ask again"
        );
    }

    let fd = portal
        .open_pipe_wire_remote(&session, Default::default())
        .await
        .map_err(map_portal_error)?;

    Ok(OpenedPortal {
        portal,
        session,
        streams,
        fd,
        restore_token: new_token,
    })
}

fn map_portal_error(error: ashpd::Error) -> CaptureError {
    match error {
        ashpd::Error::Response(ashpd::desktop::ResponseError::Cancelled) => {
            CaptureError::PermissionDenied
        }
        ashpd::Error::Response(ashpd::desktop::ResponseError::Other) => CaptureError::Refused,
        ashpd::Error::PortalNotFound(_) => CaptureError::NotSupported,
        ashpd::Error::RequiresVersion(_, _) => CaptureError::NotSupported,
        ashpd::Error::Zbus(_) | ashpd::Error::IO(_) => CaptureError::TemporarilyUnavailable,
        other => CaptureError::Failed(other.to_string()),
    }
}

fn timeout_from_env(name: &str, default: Duration) -> Duration {
    std::env::var(name)
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|millis| *millis > 0)
        .map(Duration::from_millis)
        .unwrap_or(default)
}

fn describe_outputs(outputs: &[Display]) -> String {
    if outputs.is_empty() {
        return "no outputs".into();
    }
    outputs
        .iter()
        .map(|output| {
            format!(
                "{} ({}x{})",
                output.name, output.bounds.width, output.bounds.height
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn describe_nodes(nodes: &HashMap<DisplayId, u32>, outputs: &[Display]) -> String {
    if nodes.is_empty() {
        return "no matching monitor".into();
    }
    nodes
        .keys()
        .filter_map(|id| outputs.iter().find(|output| output.id == *id))
        .map(|output| output.name.clone())
        .collect::<Vec<_>>()
        .join(", ")
}

fn display_id_text(display: DisplayId) -> String {
    format!("{:016x}", display.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;

    #[derive(Default)]
    struct FakeTokenStore {
        token: Mutex<Option<String>>,
        saves: AtomicUsize,
    }

    impl RestoreTokenStore for FakeTokenStore {
        fn load(&self) -> Option<String> {
            self.token.lock().ok().and_then(|guard| guard.clone())
        }

        fn save(&self, token: &str) {
            self.saves.fetch_add(1, Ordering::SeqCst);
            if let Ok(mut guard) = self.token.lock() {
                *guard = Some(token.to_owned());
            }
        }
    }

    #[test]
    fn the_restore_token_round_trips_through_a_fake() {
        let store = FakeTokenStore::default();
        assert_eq!(store.load(), None);

        store.save("first-session-token");
        assert_eq!(store.load().as_deref(), Some("first-session-token"));

        // A token is single use: the next session writes the replacement.
        store.save("second-session-token");
        assert_eq!(store.load().as_deref(), Some("second-session-token"));
        assert_eq!(store.saves.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_file_token_store_round_trips_and_replaces() {
        let directory = std::env::temp_dir().join(format!(
            "pw-capture-token-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = directory.join("token");
        let store = FileTokenStore::at(path.clone());

        assert_eq!(store.load(), None);
        store.save("  token-one\n");
        assert_eq!(store.load().as_deref(), Some("token-one"));
        store.save("token-two");
        assert_eq!(store.load().as_deref(), Some("token-two"));

        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn a_cancelled_portal_request_is_a_permission_denial() {
        assert_eq!(
            map_portal_error(ashpd::Error::Response(
                ashpd::desktop::ResponseError::Cancelled
            )),
            CaptureError::PermissionDenied
        );
        assert_eq!(
            map_portal_error(ashpd::Error::PortalNotFound(
                "org.freedesktop.portal.ScreenCast"
                    .try_into()
                    .expect("a valid interface name")
            )),
            CaptureError::NotSupported
        );
    }

    #[test]
    fn timeouts_come_from_the_environment_but_never_zero() {
        let name = "PLANEWEAVER_TEST_PORTAL_TIMEOUT_MS";
        std::env::set_var(name, "250");
        assert_eq!(
            timeout_from_env(name, Duration::from_secs(9)),
            Duration::from_millis(250)
        );
        std::env::set_var(name, "0");
        assert_eq!(
            timeout_from_env(name, Duration::from_secs(9)),
            Duration::from_secs(9)
        );
        std::env::remove_var(name);
    }
}
