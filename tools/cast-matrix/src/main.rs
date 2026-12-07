//! Casting device test matrix harness for Planeweaver.
//!
//! Exercises the `tvpipe` casting library (the library behind `pw-cast`) and
//! reports machine-readable JSON results, so that a human only has to do the
//! parts of the manual device matrix that genuinely need eyes.
//!
//! Subcommands:
//!   discover [--timeout SECS] [--json]
//!       List receivers on the local network.
//!   probe <receiver> [--timeout SECS] [--json]
//!       Report one receiver's services and streaming capability.
//!   session <receiver> [--seconds N] [--width W] [--height H] [--fps F]
//!                      [--pin PIN] [--json]
//!       Open a real session, push frames, measure, finish.
//!   self-test [--seconds N] [--width W] [--height H] [--fps F]
//!       Full session lifecycle against the built-in browser receiver, which
//!       needs no physical hardware. Prints a JSON result.
//!   schema
//!       Print the JSON schema of the results this harness emits.
//!
//! Exit codes:
//!   0  success (self-test passed, session/probe succeeded, discover found devices)
//!   1  usage or internal error
//!   2  no receivers found (discover/probe) or `no-receiver` (session/probe)
//!   3  receiver/session failure (refused, pairing-required, fairplay-required, …)

use std::time::{Duration, Instant};

use serde::Serialize;
use tvpipe::{Options, PixelFormat, SessionState, Stream, Written};

/// How long `self-test` / `session` wait for the receivers to connect before
/// giving up.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);

/// How long `discover` browses by default.
const DISCOVER_TIMEOUT_SECS: u64 = 4;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match dispatch(&args) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    };
    std::process::exit(code);
}

fn dispatch(args: &[String]) -> Result<i32, String> {
    let (cmd, rest) = match args.split_first() {
        Some((c, r)) => (c.as_str(), r),
        None => {
            eprint_usage();
            return Err("no subcommand given".into());
        }
    };
    // `--help` / `-h` after a subcommand prints that subcommand's own usage,
    // rather than running it.
    if rest.iter().any(|a| a == "--help" || a == "-h") {
        if let Some(usage) = subcommand_usage(cmd) {
            print!("{usage}");
            return Ok(0);
        }
    }
    match cmd {
        "discover" => cmd_discover(rest),
        "probe" => cmd_probe(rest),
        "session" => cmd_session(rest),
        "self-test" => cmd_self_test(rest),
        "schema" => {
            print!("{}", SCHEMA);
            Ok(0)
        }
        "help" | "--help" | "-h" => {
            eprint_usage();
            Ok(0)
        }
        other => {
            eprint_usage();
            Err(format!("unknown subcommand {other:?}"))
        }
    }
}

fn eprint_usage() {
    eprintln!(
        "cast-matrix — Planeweaver casting device test harness\n\
         \n\
         USAGE:\n\
         \x20 cast-matrix discover [--timeout SECS] [--json]\n\
         \x20 cast-matrix probe <receiver> [--timeout SECS] [--json]\n\
         \x20 cast-matrix session <receiver> [--seconds N] [--width W] [--height H] [--fps F] [--pin PIN] [--json]\n\
         \x20 cast-matrix self-test [--seconds N] [--width W] [--height H] [--fps F]\n\
         \x20 cast-matrix schema\n"
    );
}

/// Per-subcommand usage, printed by `cast-matrix <subcommand> --help`.
const USAGE_DISCOVER: &str = "cast-matrix discover — list receivers on the local network\n\nUSAGE:\n  cast-matrix discover [ADDRESS...] [--timeout SECS] [--json]\n\nARGUMENTS:\n  ADDRESS         a receiver to add by its address. Multicast is blocked on\n                  guest and AP-isolated networks, so a receiver that is\n                  perfectly reachable by its address is invisible to the\n                  broadcast search. Give its address and it is listed.\n\nOPTIONS:\n  --timeout SECS   how long to browse for receivers (default 4)\n  --json           print a JSON result instead of a table\n\nExit codes: 0 found devices, 2 no receivers found.\n";

const USAGE_PROBE: &str = "cast-matrix probe — describe one receiver\n\nUSAGE:\n  cast-matrix probe <receiver> [--timeout SECS] [--json]\n\nARGS:\n  <receiver>       the receiver's name (as discover reports it) or an IP address\n\nOPTIONS:\n  --timeout SECS   how long to browse for receivers (default 4)\n  --json           print a JSON result instead of a table\n\nExit codes: 0 found, 2 no such receiver.\n";

const USAGE_SESSION: &str = "cast-matrix session — open a cast session, push a test pattern, measure\n\nUSAGE:\n  cast-matrix session <receiver> [--seconds N] [--width W] [--height H] [--fps F] [--pin PIN] [--json]\n\nARGS:\n  <receiver>       the receiver's name (as discover reports it) or an IP address\n\nOPTIONS:\n  --seconds N      how long to stream (default 5)\n  --width W        frame width, even (default 1280)\n  --height H       frame height, even (default 720)\n  --fps F          frames per second (default 30, capped at 60)\n  --pin PIN        AirPlay pairing PIN or password (or set TVPIPE_PIN)\n  --reconnect SECS how long a receiver that dropped out is reconnected (default 0,\n                  off). A television that sleeps is the one receiver that\n                  drops out and comes back, and this is how that is tested.\n  --json           accepted; session always prints JSON\n\nExit codes: 0 ok, 2 no-receiver, 3 receiver/session failure (pairing-required, fairplay-required, ...).\n";

const USAGE_SELF_TEST: &str = "cast-matrix self-test — full session lifecycle against the built-in browser receiver (no hardware)\n\nUSAGE:\n  cast-matrix self-test [--seconds N] [--width W] [--height H] [--fps F]\n\nOPTIONS:\n  --seconds N      how long to stream (default 3)\n  --width W        frame width, even (default 640)\n  --height H       frame height, even (default 360)\n  --fps F          frames per second (default 30, capped at 60)\n\nExit codes: 0 ok, 3 failed.\n";

const USAGE_SCHEMA: &str = "cast-matrix schema — print the JSON schema of the harness's result documents\n\nUSAGE:\n  cast-matrix schema\n";

/// The usage for a subcommand, if `cmd` names one.
fn subcommand_usage(cmd: &str) -> Option<&'static str> {
    match cmd {
        "discover" => Some(USAGE_DISCOVER),
        "probe" => Some(USAGE_PROBE),
        "session" => Some(USAGE_SESSION),
        "self-test" => Some(USAGE_SELF_TEST),
        "schema" => Some(USAGE_SCHEMA),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// CLI helpers

/// Flags that take a value, in `--name value` form.
const VALUE_FLAGS: &[&str] = &[
    "--timeout",
    "--seconds",
    "--width",
    "--height",
    "--fps",
    "--pin",
];

/// The positional arguments (everything that is neither a flag nor the value
/// that follows a value-flag).
fn positional(args: &[String]) -> Vec<&str> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a.starts_with("--") {
            i += if VALUE_FLAGS.contains(&a.as_str()) { 2 } else { 1 };
        } else {
            out.push(a.as_str());
            i += 1;
        }
    }
    out
}

fn flag_value<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .map(|s| s.as_str())
}

fn flag_bool(args: &[String], name: &str) -> bool {
    args.iter().any(|a| a == name)
}

fn parse_u64(args: &[String], name: &str, default: u64) -> Result<u64, String> {
    match flag_value(args, name) {
        None => Ok(default),
        Some(v) => v
            .parse::<u64>()
            .map_err(|_| format!("{name} must be a number, got {v:?}")),
    }
}

// ---------------------------------------------------------------------------
// discover

#[derive(Serialize)]
struct DeviceView {
    name: String,
    addresses: Vec<String>,
    model: Option<String>,
    /// "cast" | "airplay" | "browser" — the production ReceiverKind.
    kind: String,
    /// Plays video over Cast Streaming or AirPlay screen mirroring.
    streaming: bool,
    /// A Cast device that does not stream (Cast audio / URL playback only).
    url_playback_only: bool,
    airplay: Option<AirPlayView>,
    cast: Option<CastView>,
}

#[derive(Serialize)]
struct AirPlayView {
    address: Option<String>,
    mirroring: bool,
    /// Shows a PIN to pair.
    pin: bool,
    /// Requires an AirPlay password (status flag / `pw`).
    password: bool,
    /// Already paired, when known.
    paired: Option<bool>,
}

#[derive(Serialize)]
struct CastView {
    address: Option<String>,
    friendly_name: Option<String>,
    model: Option<String>,
    /// Plays video over Cast (mirroring), not audio-only / URL-only.
    video: bool,
    group: bool,
}

#[derive(Serialize)]
struct DiscoverOutput {
    schema: &'static str,
    found: usize,
    /// The production `pw-cast::Receiver` model, one per device.
    receivers: Vec<pw_cast::Receiver>,
    /// Full detail from tvpipe's discovery.
    devices: Vec<DeviceView>,
}

fn cmd_discover(args: &[String]) -> Result<i32, String> {
    let json = flag_bool(args, "--json");
    let timeout = Duration::from_secs(parse_u64(args, "--timeout", DISCOVER_TIMEOUT_SECS)?);

    // An address given on the command line is a receiver that discovery
    // could not find. mDNS and SSDP multicast are blocked on guest and
    // "AP-isolated" networks, and a receiver that is perfectly reachable
    // by its address is then invisible to a broadcast search.
    let named: Vec<&str> = positional(args)
        .into_iter()
        .filter(|arg| arg.parse::<std::net::IpAddr>().is_ok())
        .collect();

    let devices = match tvpipe::discover(timeout) {
        Ok(d) => d,
        Err(e) => {
            // Discovery itself failed (e.g. no usable network interface). That
            // is a real result, not a panic.
            eprintln!("discover: {}", describe_error(&e));
            return Ok(2);
        }
    };

    if devices.is_empty() && named.is_empty() {
        eprintln!("no receivers found");
        if json {
            let out = DiscoverOutput {
                schema: "cast-matrix/discover/v1",
                found: 0,
                receivers: Vec::new(),
                devices: Vec::new(),
            };
            println!("{}", serde_json::to_string_pretty(&out).unwrap());
        }
        return Ok(2);
    }

    let mut views: Vec<DeviceView> = devices.iter().map(device_view).collect();
    let mut receivers: Vec<pw_cast::Receiver> = devices.iter().map(pw_receiver).collect();

    // The addresses that discovery could not find, added by hand.
    for address in &named {
        let receiver = pw_cast::Receiver::at_address(address)
            .map_err(|error| format!("the address {address}: {error}"))?;
        views.push(DeviceView {
            name: receiver.name.clone(),
            addresses: vec![receiver.address.clone()],
            kind: "cast".into(),
            streaming: true,
            model: None,
            url_playback_only: false,
            airplay: None,
            cast: None,
        });
        receivers.push(receiver);
    }

    if json {
        let out = DiscoverOutput {
            schema: "cast-matrix/discover/v1",
            found: receivers.len(),
            receivers,
            devices: views,
        };
        println!("{}", serde_json::to_string_pretty(&out).unwrap());
    } else {
        for v in &views {
            let addr = v.addresses.first().cloned().unwrap_or_default();
            let model = v.model.clone().unwrap_or_default();
            let cap = if v.streaming { "streaming" } else { "url-playback-only" };
            println!("{name}\t{addr}\t{kind}\t{cap}\t{model}", name = v.name, kind = v.kind);
        }
    }
    Ok(0)
}

/// Maps a tvpipe `Device` onto the production `pw-cast::Receiver` model, so a
/// harness run and the application agree on what a receiver is.
fn pw_receiver(d: &tvpipe::Device) -> pw_cast::Receiver {
    let kind = receiver_kind(d);
    let address = d.addresses.first().map(|a| a.to_string()).unwrap_or_default();
    pw_cast::Receiver {
        id: format!("{}@{address}", d.name),
        name: d.name.clone(),
        kind,
        address,
        paired: d.paired().unwrap_or(false),
    }
}

fn receiver_kind(d: &tvpipe::Device) -> pw_cast::ReceiverKind {
    // tvpipe prefers Cast when a TV offers both (AirPlay mirroring is not yet
    // implemented), so mirror that: Cast video first, then AirPlay mirroring,
    // then Cast, then AirPlay audio.
    if d.cast.as_ref().is_some_and(|c| c.video) {
        pw_cast::ReceiverKind::Cast
    } else if d.airplay.as_ref().is_some_and(|a| a.mirroring) {
        pw_cast::ReceiverKind::AirPlay
    } else if d.cast.is_some() {
        pw_cast::ReceiverKind::Cast
    } else {
        pw_cast::ReceiverKind::AirPlay
    }
}

fn device_view(d: &tvpipe::Device) -> DeviceView {
    let airplay = d.airplay.as_ref().map(|a| AirPlayView {
        address: Some(a.endpoint.address.clone()),
        mirroring: a.mirroring,
        pin: a.pin,
        password: a.password,
        paired: a.paired,
    });
    let cast = d.cast.as_ref().map(|c| CastView {
        address: Some(c.endpoint.address.clone()),
        friendly_name: c.friendly_name.clone(),
        model: c.model.clone(),
        video: c.video,
        group: c.group,
    });
    let streaming = d.plays_video();
    // A Cast receiver that does not do Cast Streaming can only play a URL.
    let url_playback_only = d.cast.is_some() && !d.cast.as_ref().is_some_and(|c| c.video);
    DeviceView {
        name: d.name.clone(),
        addresses: d.addresses.iter().map(|a| a.to_string()).collect(),
        model: d.model.clone(),
        kind: match receiver_kind(d) {
            pw_cast::ReceiverKind::Cast => "cast",
            pw_cast::ReceiverKind::AirPlay => "airplay",
            pw_cast::ReceiverKind::Browser => "browser",
        }
        .to_string(),
        streaming,
        url_playback_only,
        airplay,
        cast,
    }
}

// ---------------------------------------------------------------------------
// probe

#[derive(Serialize)]
struct ProbeOutput {
    schema: &'static str,
    found: bool,
    receiver: pw_cast::Receiver,
    device: DeviceView,
    /// The failure the application would surface for this receiver, if any.
    cast_error: Option<String>,
}

fn cmd_probe(args: &[String]) -> Result<i32, String> {
    let json = flag_bool(args, "--json");
    let pos = positional(args);
    let target = *pos
        .first()
        .ok_or_else(|| "probe needs a <receiver> name or address".to_string())?;
    let timeout = Duration::from_secs(parse_u64(args, "--timeout", DISCOVER_TIMEOUT_SECS)?);

    // A bare address has no mDNS record to read; discovery cannot describe it.
    if target.parse::<std::net::IpAddr>().is_ok() {
        eprintln!(
            "probe: {target} is an address, not a discovered name; tvpipe treats a bare \
             address as a Cast receiver (port 8009). Run `session {target}` to try it."
        );
        return Ok(0);
    }

    let devices = match tvpipe::discover(timeout) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("probe: {}", describe_error(&e));
            return Ok(2);
        }
    };
    let found = devices
        .iter()
        .find(|d| d.name.eq_ignore_ascii_case(target))
        .cloned();
    let Some(device) = found else {
        eprintln!("probe: no receiver named {target:?}");
        if json {
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "schema": "cast-matrix/probe/v1",
                    "found": false,
                    "target": target,
                }))
                .unwrap()
            );
        }
        return Ok(2);
    };

    let view = device_view(&device);
    let receiver = pw_receiver(&device);
    let cast_error = probe_cast_error(&device).map(|e| e.to_string());

    if json {
        let out = ProbeOutput {
            schema: "cast-matrix/probe/v1",
            found: true,
            receiver,
            device: view,
            cast_error,
        };
        println!("{}", serde_json::to_string_pretty(&out).unwrap());
    } else {
        let addr = view.addresses.first().cloned().unwrap_or_default();
        let model = view.model.clone().unwrap_or_default();
        println!("name:        {}", view.name);
        println!("address:     {addr}");
        println!("model:       {model}");
        println!("kind:        {}", view.kind);
        println!("streaming:   {}", if view.streaming { "yes" } else { "no" });
        if view.url_playback_only {
            println!(
                "NOTE: Cast receiver does not do Cast Streaming — URL playback only; \
                 use the UrlFlingBackend fallback."
            );
        }
        if let Some(a) = &view.airplay {
            println!(
                "airplay:     mirroring={} pin={} password={} paired={}",
                a.mirroring,
                a.pin,
                a.password,
                a.paired
                    .map(|p| p.to_string())
                    .unwrap_or_else(|| "unknown".into())
            );
        }
        if let Some(c) = &view.cast {
            println!(
                "cast:        video={} group={} model={}",
                c.video,
                c.group,
                c.model.clone().unwrap_or_default()
            );
        }
    }
    Ok(0)
}

/// The production `pw-cast::CastError` a session with this receiver would most
/// likely hit, given only its discovery record.
fn probe_cast_error(d: &tvpipe::Device) -> Option<pw_cast::CastError> {
    if d.airplay.as_ref().is_some_and(|a| a.pin || a.password)
        && d.airplay.as_ref().is_some_and(|a| !a.paired.unwrap_or(false))
    {
        return Some(pw_cast::CastError::PairingRequired(d.name.clone()));
    }
    if d.cast.is_some() && !d.cast.as_ref().is_some_and(|c| c.video) {
        return Some(pw_cast::CastError::Failed(format!(
            "{}: Cast receiver does not stream video (URL playback only)",
            d.name
        )));
    }
    None
}

// ---------------------------------------------------------------------------
// session / self-test

struct SessionConfig {
    target: String,
    seconds: u64,
    width: u32,
    height: u32,
    fps: u32,
    pin: Option<String>,
    /// This is a self-test against the browser receiver.
    self_test: bool,
    /// How long a receiver that dropped out is reconnected.
    ///
    /// Zero is off, which is the default. A television that sleeps is the
    /// one receiver that drops out and comes back, and this is how that
    /// is tested.
    reconnect: std::time::Duration,
}

#[derive(Serialize)]
struct StatsView {
    elapsed_ms: u64,
    video_frames: u64,
    audio_frames: u64,
    video_bytes: u64,
    receivers: Vec<ReceiverStatsView>,
}

#[derive(Serialize)]
struct ReceiverStatsView {
    name: String,
    pushed: u64,
    dropped: u64,
    dropped_full: u64,
    dropped_waiting: u64,
}

#[derive(Serialize)]
struct ReceiverView {
    name: String,
    protocol: Option<String>,
    state: String,
    code: Option<String>,
    error: Option<String>,
    delay_ms: Option<u32>,
}

#[derive(Serialize)]
struct SessionOutput {
    schema: &'static str,
    status: &'static str,
    target: String,
    width: u32,
    height: u32,
    fps: u32,
    requested_seconds: u64,
    player_url: Option<String>,
    connected: bool,
    connected_after_ms: Option<u64>,
    frames_written: u64,
    frames_queued: u64,
    frames_dropped: u64,
    duration_ms: u64,
    throughput_fps: f64,
    stats: Option<StatsView>,
    receivers: Vec<ReceiverView>,
    end_reason: Option<String>,
    error_code: Option<String>,
    error: Option<String>,
}

fn cmd_self_test(args: &[String]) -> Result<i32, String> {
    let cfg = SessionConfig {
        target: "browser".to_string(),
        seconds: parse_u64(args, "--seconds", 3)?,
        width: parse_u64(args, "--width", 640)? as u32,
        height: parse_u64(args, "--height", 360)? as u32,
        fps: parse_u64(args, "--fps", 30)? as u32,
        pin: None,
        self_test: true,
        reconnect: Duration::ZERO,
    };
    let out = run_session(cfg);
    println!("{}", serde_json::to_string_pretty(&out).unwrap());
    Ok(if out.status == "ok" { 0 } else { 3 })
}

fn cmd_session(args: &[String]) -> Result<i32, String> {
    let pos = positional(args);
    let target = (*pos
        .first()
        .ok_or_else(|| "session needs a <receiver> name or address".to_string())?)
    .to_string();
    let pin = flag_value(args, "--pin")
        .map(str::to_owned)
        .or_else(|| std::env::var("TVPIPE_PIN").ok())
        .filter(|p| !p.is_empty());
    let cfg = SessionConfig {
        target,
        seconds: parse_u64(args, "--seconds", 5)?,
        width: parse_u64(args, "--width", 1280)? as u32,
        height: parse_u64(args, "--height", 720)? as u32,
        fps: parse_u64(args, "--fps", 30)? as u32,
        pin,
        self_test: false,
        reconnect: Duration::from_secs(parse_u64(args, "--reconnect", 0)?),
    };
    let out = run_session(cfg);
    println!("{}", serde_json::to_string_pretty(&out).unwrap());
    Ok(match out.status {
        "ok" => 0,
        "no-receiver" => 2,
        _ => 3,
    })
}

/// Why `open_session` failed: the per-receiver states, the error code and
/// message, and (for `pairing-required`) the name of the receiver to pair.
struct ConnectFailure {
    code: Option<String>,
    message: Option<String>,
    receivers: Vec<ReceiverView>,
    name: String,
}

/// Starts a stream and waits (bounded by `deadline`) until it is streaming.
/// Returns the connected [`Stream`], or a [`ConnectFailure`] describing why.
///
/// `Stream::start` returns at once and never runs tvpipe's pairing retry, so
/// we poll the state ourselves instead of using the blocking `stream()`; that
/// keeps the harness bounded even when a receiver never answers.
fn open_session(options: &Options, deadline: Instant) -> Result<Stream, ConnectFailure> {
    let stream = Stream::start(options.clone()).map_err(|e| ConnectFailure {
        code: e.code().map(str::to_owned),
        message: Some(describe_error(&e)),
        receivers: Vec::new(),
        name: String::new(),
    })?;

    while stream.state() == SessionState::Connecting && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(25));
    }

    if stream.state() == SessionState::Streaming {
        return Ok(stream);
    }

    let receivers: Vec<ReceiverView> = stream.receivers().iter().map(receiver_view).collect();
    let (code, message) = receiver_failure(&receivers);
    let name = receivers
        .iter()
        .find(|r| r.code.as_deref() == Some("pairing-required"))
        .map(|r| r.name.clone())
        .unwrap_or_default();
    Err(ConnectFailure {
        code,
        message,
        receivers,
        name,
    })
}

/// Pairs with an AirPlay receiver, bounded by `deadline`. `tvpipe::pair`
/// blocks, so it runs on a worker thread and we give up if it overruns the
/// deadline (the thread is killed when the process exits). The pairing goes to
/// tvpipe's default storage, which is the same storage `Stream::start` reads,
/// so the retried session connects without a PIN.
fn pair_receiver(target: &str, pin: &str, deadline: Instant) -> Result<(), String> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err("the pairing deadline passed before pairing started".to_string());
    }
    eprintln!("pairing with {target} ...");
    let name = target.to_owned();
    eprintln!("pairing with {name} ...");
    let pin = pin.to_owned();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let result = tvpipe::pair(&name, |_req| Some(pin.clone()));
        let _ = tx.send(result);
    });
    match rx.recv_timeout(remaining) {
        Ok(Ok(_paired)) => {
            eprintln!("paired with {target}");
            Ok(())
        }
        Ok(Err(e)) => Err(describe_error(&e)),
        Err(_) => Err("pairing timed out".to_string()),
    }
}

/// Opens a session, waits for the receivers to connect (bounded), pushes a
/// synthetic test pattern for `seconds`, measures queued vs dropped frames,
/// and finishes. If the receiver needs pairing and a PIN was supplied, it
/// pairs and retries once. Never blocks unbounded and never panics.
fn run_session(cfg: SessionConfig) -> SessionOutput {
    let started_at = Instant::now();
    let (width, height, fps) = video_spec(&cfg);

    let mut options = Options::new()
        .to(cfg.target.as_str())
        .video(width, height, fps, PixelFormat::Rgba);
    if !cfg.reconnect.is_zero() {
        options = options.reconnect(cfg.reconnect);
    }

    // The whole connect phase (including a pairing retry) shares one deadline.
    let deadline = started_at + CONNECT_TIMEOUT;

    let mut stream = match open_session(&options, deadline) {
        Ok(stream) => stream,
        Err(first) => {
            // If the receiver needs pairing and a PIN was supplied, pair and
            // retry once — the same flow tvpipe's own `stream()` runs through
            // `pair_on_demand`, replicated here because `Stream::start` skips
            // it (see docs/casting-hardware-session.md).
            let should_pair = first.code.as_deref() == Some("pairing-required")
                && !first.name.is_empty()
                && cfg.pin.is_some();
            if !should_pair {
                return build_failure(
                    &cfg,
                    Some(first.receivers),
                    first.code,
                    first.message,
                    started_at.elapsed(),
                );
            }
            let pin = cfg.pin.as_deref().expect("cfg.pin is Some when should_pair");
            if let Err(e) = pair_receiver(&first.name, pin, deadline) {
                return build_failure(
                    &cfg,
                    Some(first.receivers),
                    Some("pairing-required".to_string()),
                    Some(e),
                    started_at.elapsed(),
                );
            }
            match open_session(&options, deadline) {
                Ok(stream) => stream,
                Err(second) => {
                    return build_failure(
                        &cfg,
                        Some(second.receivers),
                        second.code,
                        second.message,
                        started_at.elapsed(),
                    );
                }
            }
        }
    };

    let connected_after_ms = Some(started_at.elapsed().as_millis() as u64);

    let player_url = stream.player_url();
    if let Some(url) = &player_url {
        eprintln!("player page: {url}");
    }

    let frame_size = (width as usize) * (height as usize) * 4;
    let mut frame = vec![0u8; frame_size];
    let frame_interval_us = 1_000_000u64 / u64::from(fps);
    let mut written = 0u64;
    let mut queued = 0u64;
    let mut dropped = 0u64;
    let mut write_error: Option<String> = None;
    let mut n: u64 = 0;

    while stream.elapsed() < Duration::from_secs(cfg.seconds) {
        let pts = Duration::from_micros(n * frame_interval_us);
        if let Some(wait) = pts.checked_sub(stream.elapsed()) {
            std::thread::sleep(wait);
        }
        fill_frame(&mut frame, width as usize, height as usize, n as usize);
        match stream.write_video(&frame, pts) {
            Ok(Written::Queued) => queued += 1,
            Ok(Written::Dropped) => dropped += 1,
            Ok(_) => {} // future Written variants
            Err(e) => {
                write_error = Some(describe_error(&e));
                break;
            }
        }
        written += 1;
        n += 1;
    }

    let stats = stream.stats().map(stats_view);
    let receivers: Vec<ReceiverView> = stream.receivers().iter().map(receiver_view).collect();
    let end = stream.finish();

    let (end_reason, finish_error) = match &end {
        Ok(info) => (Some(info.reason.as_str().to_string()), None),
        Err(e) => (None, Some(describe_error(e))),
    };

    let duration_ms = started_at.elapsed().as_millis() as u64;
    let throughput_fps = if duration_ms > 0 {
        queued as f64 * 1000.0 / duration_ms as f64
    } else {
        0.0
    };

    SessionOutput {
        schema: if cfg.self_test {
            "cast-matrix/self-test/v1"
        } else {
            "cast-matrix/session/v1"
        },
        status: "ok",
        target: cfg.target.clone(),
        width,
        height,
        fps,
        requested_seconds: cfg.seconds,
        player_url,
        connected: true,
        connected_after_ms,
        frames_written: written,
        frames_queued: queued,
        frames_dropped: dropped,
        duration_ms,
        throughput_fps,
        stats,
        receivers,
        end_reason,
        error_code: None,
        error: write_error.or(finish_error),
    }
}

/// Pulls the failure code and message out of the receiver snapshots (a receiver
/// that failed carries `code` and `error`).
fn receiver_failure(receivers: &[ReceiverView]) -> (Option<String>, Option<String>) {
    if let Some(r) = receivers.iter().find(|r| r.code.is_some() || r.error.is_some()) {
        let msg = r
            .error
            .clone()
            .or_else(|| Some(format!("receiver {} failed", r.name)));
        return (r.code.clone(), msg);
    }
    (None, Some("the receivers did not connect in time".to_string()))
}

/// The clamped, even video geometry a session will actually use.
fn video_spec(cfg: &SessionConfig) -> (u32, u32, u32) {
    let width = (cfg.width.max(2) & !1).max(2);
    let height = (cfg.height.max(2) & !1).max(2);
    let fps = cfg.fps.clamp(1, 60);
    (width, height, fps)
}

/// Builds the failure `SessionOutput` when the stream could not be started or
/// never connected.
fn build_failure(
    cfg: &SessionConfig,
    receivers: Option<Vec<ReceiverView>>,
    code: Option<String>,
    message: Option<String>,
    elapsed: Duration,
) -> SessionOutput {
    let (width, height, fps) = video_spec(cfg);
    let status = match code.as_deref() {
        Some("no-receiver") => "no-receiver",
        Some("fairplay-required") => "fairplay-required",
        Some("pairing-required") | Some("pin-missing") => "pairing-required",
        Some("feature-disabled") => "feature-disabled",
        _ => "failed",
    };
    SessionOutput {
        schema: if cfg.self_test {
            "cast-matrix/self-test/v1"
        } else {
            "cast-matrix/session/v1"
        },
        status,
        target: cfg.target.clone(),
        width,
        height,
        fps,
        requested_seconds: cfg.seconds,
        player_url: None,
        connected: false,
        connected_after_ms: None,
        frames_written: 0,
        frames_queued: 0,
        frames_dropped: 0,
        duration_ms: elapsed.as_millis() as u64,
        throughput_fps: 0.0,
        stats: None,
        receivers: receivers.unwrap_or_default(),
        end_reason: None,
        error_code: code,
        error: message,
    }
}

fn describe_error(e: &tvpipe::Error) -> String {
    match e.code() {
        Some(code) => format!("{e} [{code}]"),
        None => e.to_string(),
    }
}

fn stats_view(s: tvpipe::Stats) -> StatsView {
    StatsView {
        elapsed_ms: s.elapsed_ms,
        video_frames: s.video_frames,
        audio_frames: s.audio_frames,
        video_bytes: s.video_bytes,
        receivers: s
            .receivers
            .iter()
            .map(|r| ReceiverStatsView {
                name: r.name.clone(),
                pushed: r.pushed,
                dropped: r.dropped,
                dropped_full: r.dropped_full,
                dropped_waiting: r.dropped_waiting,
            })
            .collect(),
    }
}

fn receiver_view(r: &tvpipe::ReceiverInfo) -> ReceiverView {
    ReceiverView {
        name: r.name.clone(),
        protocol: r.protocol.as_ref().map(|p| p.as_str().to_string()),
        state: r.state.as_str().to_string(),
        code: r.code.clone(),
        error: r.error.clone(),
        delay_ms: r.delay_ms,
    }
}

/// Fills an RGBA frame with a moving test pattern (an animated gradient plus
/// vertical bars), so consecutive frames differ and the encoder does real work.
fn fill_frame(buf: &mut [u8], w: usize, h: usize, tick: usize) {
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let i = (row + x) * 4;
            let gx = (x * 255 / w.max(1)) as u8;
            let gy = (y * 255 / h.max(1)) as u8;
            let moving = ((x + tick * 4) / 16).is_multiple_of(2);
            buf[i] = gx;
            buf[i + 1] = gy;
            buf[i + 2] = if moving { 0xff } else { 0x00 };
            buf[i + 3] = 0xff;
        }
    }
}

// ---------------------------------------------------------------------------
// JSON schema

/// The JSON schema of the harness's result documents (self-test, session,
/// probe, discover). The manual matrix results in `results/` use a separate,
/// human-filled schema described in docs/casting-test-matrix.md.
const SCHEMA: &str = r##"{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "title": "cast-matrix result",
  "description": "One result document from the Planeweaver casting harness (self-test, session, probe or discover).",
  "oneOf": [
    { "$ref": "#/$defs/session" },
    { "$ref": "#/$defs/probe" },
    { "$ref": "#/$defs/discover" }
  ],
  "$defs": {
    "session": {
      "type": "object",
      "required": ["schema", "status", "target", "width", "height", "fps", "frames_written", "frames_queued", "frames_dropped"],
      "properties": {
        "schema": { "enum": ["cast-matrix/self-test/v1", "cast-matrix/session/v1"] },
        "status": { "enum": ["ok", "no-receiver", "pairing-required", "fairplay-required", "feature-disabled", "failed"] },
        "target": { "type": "string" },
        "width": { "type": "integer" },
        "height": { "type": "integer" },
        "fps": { "type": "integer" },
        "requested_seconds": { "type": "integer" },
        "player_url": { "type": ["string", "null"] },
        "connected": { "type": "boolean" },
        "connected_after_ms": { "type": ["integer", "null"] },
        "frames_written": { "type": "integer" },
        "frames_queued": { "type": "integer" },
        "frames_dropped": { "type": "integer" },
        "duration_ms": { "type": "integer" },
        "throughput_fps": { "type": "number" },
        "stats": { "$ref": "#/$defs/stats" },
        "receivers": { "type": "array", "items": { "$ref": "#/$defs/receiver" } },
        "end_reason": { "type": ["string", "null"] },
        "error_code": { "type": ["string", "null"] },
        "error": { "type": ["string", "null"] }
      }
    },
    "probe": {
      "type": "object",
      "required": ["schema", "found"],
      "properties": {
        "schema": { "const": "cast-matrix/probe/v1" },
        "found": { "type": "boolean" },
        "receiver": { "$ref": "#/$defs/pw_receiver" },
        "device": { "$ref": "#/$defs/device" },
        "cast_error": { "type": ["string", "null"] }
      }
    },
    "discover": {
      "type": "object",
      "required": ["schema", "found"],
      "properties": {
        "schema": { "const": "cast-matrix/discover/v1" },
        "found": { "type": "integer" },
        "receivers": { "type": "array", "items": { "$ref": "#/$defs/pw_receiver" } },
        "devices": { "type": "array", "items": { "$ref": "#/$defs/device" } }
      }
    },
    "stats": {
      "type": "object",
      "properties": {
        "elapsed_ms": { "type": "integer" },
        "video_frames": { "type": "integer" },
        "audio_frames": { "type": "integer" },
        "video_bytes": { "type": "integer" },
        "receivers": { "type": "array", "items": { "$ref": "#/$defs/receiver_stats" } }
      }
    },
    "receiver": {
      "type": "object",
      "properties": {
        "name": { "type": "string" },
        "protocol": { "type": ["string", "null"] },
        "state": { "type": "string" },
        "code": { "type": ["string", "null"] },
        "error": { "type": ["string", "null"] },
        "delay_ms": { "type": ["integer", "null"] }
      }
    },
    "receiver_stats": {
      "type": "object",
      "properties": {
        "name": { "type": "string" },
        "pushed": { "type": "integer" },
        "dropped": { "type": "integer" },
        "dropped_full": { "type": "integer" },
        "dropped_waiting": { "type": "integer" }
      }
    },
    "pw_receiver": {
      "type": "object",
      "properties": {
        "id": { "type": "string" },
        "name": { "type": "string" },
        "kind": { "enum": ["air_play", "cast", "browser"] },
        "address": { "type": "string" },
        "paired": { "type": "boolean" }
      }
    },
    "device": {
      "type": "object",
      "properties": {
        "name": { "type": "string" },
        "addresses": { "type": "array", "items": { "type": "string" } },
        "model": { "type": ["string", "null"] },
        "kind": { "type": "string" },
        "streaming": { "type": "boolean" },
        "url_playback_only": { "type": "boolean" },
        "airplay": { "type": ["object", "null"] },
        "cast": { "type": ["object", "null"] }
      }
    }
  }
}
"##;
