//! `planeweaver-cast`: the players' view of a map, on a television, over Cast.
//!
//! This binary is the tool, not the library: it loads a map and the session
//! beside it, renders the **player** view (published fog, opaque; only tokens
//! the players may see) on a headless GPU, and pushes frames into a Cast
//! Streaming session with `tvpipe`. It re-renders when the published picture
//! changes, and otherwise keeps the receiver's live media clock moving with a
//! slow keepalive (2 fps by default) so the session is never silent.
//!
//! The honest limits are in `--help`: no audio, no pairing, no FairPlay, and
//! the picture itself needs a person in front of the television. Everything
//! else - the connection, the frames, the drops, the teardown - is printed and
//! measured.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use pw_cast::FrameFormat;
use serde_json::{json, Value};

use planeweaver_cast::frame::GpuProducer;
use planeweaver_cast::pump::{describe_change, Pump, Tick};
use planeweaver_cast::sink::{
    CastSink, ConnectError, EndReport, FrameSink, Push, ReceiverLine, SinkState,
};
use planeweaver_cast::source::Source;
use planeweaver_cast::{cli, frame, receiver};

/// Set by SIGINT/SIGTERM. The loop notices it, tears the Cast session down and
/// reports; a process that just dies leaves the television mirroring nothing.
static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn on_signal(_signal: libc::c_int) {
    STOP.store(true, Ordering::SeqCst);
}

fn install_signals() {
    // `signal` is the portable, async-signal-safe-enough call for a flag. The
    // flag is all the handler touches.
    unsafe {
        libc::signal(libc::SIGINT, on_signal as *const () as libc::sighandler_t);
        libc::signal(libc::SIGTERM, on_signal as *const () as libc::sighandler_t);
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match cli::parse(&args) {
        Ok(parsed) if parsed.help => {
            print!("{}", cli::USAGE);
            0
        }
        Ok(parsed) => run(parsed),
        Err(error) => {
            say(&error);
            say("try --help");
            1
        }
    };
    std::process::exit(code);
}

/// One progress line, on stderr, so stdout can hold the machine-readable
/// result alone.
fn say(message: &str) {
    eprintln!("planeweaver-cast: {message}");
}

/// `PLANEWEAVER_CAST_LOG=debug`: let `tvpipe` explain the transport.
///
/// Off by default, because the panel reads this stderr. When a session ends
/// unexpectedly the sender's own counters (frames, NACKs, PLIs, dropped)
/// are the difference between "the tool stopped sending" and "the receiver
/// stopped decoding"; this is how to see them.
fn install_tvpipe_log() {
    let Ok(value) = std::env::var("PLANEWEAVER_CAST_LOG") else {
        return;
    };
    let level = tvpipe::log::Level::from_wire(&value).unwrap_or(tvpipe::log::Level::Info);
    let _ = tvpipe::log::set_logger(level, |record| {
        eprintln!(
            "tvpipe {} {}: {}",
            record.level.label(),
            record.module,
            record.message
        );
    });
}

/// `--discover`: the same browse the no-`--cast` path does, but successful
/// even when nothing is found. With `--json`, stdout holds the array and
/// nothing else; a failure before the array is complete writes only stderr.
fn discover_receivers(args: &cli::Args) -> i32 {
    let timeout = args.browse_timeout();
    let found = match receiver::discover(timeout) {
        Ok(found) => found,
        Err(error) => {
            say(&error);
            return 1;
        }
    };

    if args.json {
        println!("{}", receiver::discovery_json(&found));
    } else if found.is_empty() {
        say(&format!(
            "no receivers found in {} s (multicast may be blocked); give the address with --cast",
            timeout.as_secs()
        ));
    } else {
        for receiver in &found {
            println!(
                "{}\t{}\t{:?}",
                receiver.name, receiver.address, receiver.kind
            );
        }
    }
    0
}

fn run(args: cli::Args) -> i32 {
    if args.discover {
        return discover_receivers(&args);
    }
    if args.map.as_os_str().is_empty() {
        say("--map is required");
        say("try --help");
        return 1;
    }
    install_signals();
    install_tvpipe_log();
    let (width, height, fps) = args.video();

    // The map and its session first: a bad path is the user's mistake, not a
    // network problem, and it deserves the usage exit code.
    let (mut source, notes) = match Source::load(&args.map, args.session.as_deref(), args.grid) {
        Ok(loaded) => loaded,
        Err(error) => {
            say(&error);
            return 1;
        }
    };
    for note in notes {
        say(&note);
    }
    if source.revealed_cells() == 0 && source.session().is_some() {
        say("the published fog reveals no cells: the players will see an empty map");
    }

    let selected = match &args.cast {
        Some(target) => match receiver::resolve(target, Duration::from_secs(4)) {
            Ok(selected) => selected,
            Err(error) => {
                say(&error);
                return 2;
            }
        },
        None => {
            say("no --cast given; browsing for receivers for 4 s (multicast may be blocked)");
            match receiver::discover(Duration::from_secs(4)) {
                Ok(found) if !found.is_empty() => {
                    for found in &found {
                        eprintln!("  {}\t{}\t{:?}", found.name, found.address, found.kind);
                    }
                    say("choose one with --cast NAME, or give its address");
                }
                Ok(_) => {
                    say("no receivers found; give the address, for example --cast 192.168.1.51")
                }
                Err(error) => say(&error),
            }
            return 2;
        }
    };
    say(&format!("receiver {}", receiver::label(&selected.receiver)));

    let mut producer = match GpuProducer::new(
        width,
        height,
        source.map.clone(),
        source.map_directory.clone(),
    ) {
        Ok(producer) => producer,
        Err(error) => {
            say(&format!("cannot render without a GPU device: {error}"));
            return 1;
        }
    };
    say(&format!("renderer {}", producer.description()));

    let started = Instant::now();
    let format = FrameFormat {
        width,
        height,
        rgba8: true,
    };
    let mut cast = match CastSink::connect(
        &selected.receiver,
        format,
        fps,
        args.reconnect,
        args.connect_timeout,
    ) {
        Ok(cast) => cast,
        Err(failure) => {
            report_connect_failure(&failure);
            let summary = json!({
                "schema": "planeweaver-cast/run/v1",
                "status": "failed",
                "receiver": receiver_json(&selected.receiver, selected.how),
                "map": args.map.display().to_string(),
                "session": source.session().map(|path| path.display().to_string()),
                "width": width,
                "height": height,
                "fps": fps,
                "renderer": producer.description(),
                "connected": false,
                "connected_after_ms": null,
                "frames_written": 0,
                "frames_queued": 0,
                "frames_dropped": 0,
                "renders": 0,
                "duration_ms": started.elapsed().as_millis() as u64,
                "throughput_fps": 0.0,
                "video_bytes": 0,
                "idle_ms": null,
                "end_reason": null,
                "stop": "connect-failed",
                "error_code": failure.code,
                "error": failure.message,
                "receivers": failure.receivers.iter().map(receiver_line_json).collect::<Vec<_>>(),
            });
            print_summary(&summary);
            return 3;
        }
    };

    let connected_after_ms = started.elapsed().as_millis() as u64;
    let keepalive = args.keepalive_interval();
    say(&format!(
        "connected in {connected_after_ms} ms; pushing {width}x{height} at {fps} fps, \
         keepalive {}, reconnect window {} s",
        if keepalive == Duration::MAX {
            "off (the receiver will treat a still map as a dead stream)".to_string()
        } else {
            format!("every {} ms", keepalive.as_millis())
        },
        args.reconnect.as_secs()
    ));
    if let Some(url) = cast.player_url() {
        say(&format!("player page {url}"));
    }
    if args.seconds.is_none() {
        say("running until interrupted (Ctrl+C) or the receiver leaves");
    }

    let mut pump = Pump::with_keepalive(keepalive);
    let mut dump_pending = args.dump.clone();
    let mut last_receivers: Vec<ReceiverLine> = cast.receivers();
    let mut last_send: Option<Instant> = None;
    let mut last_keepalive_note: Option<Instant> = None;
    let mut render_error: Option<String> = None;

    let stop: String = loop {
        if STOP.load(Ordering::SeqCst) {
            break "signal".to_string();
        }
        if let Some(limit) = args.seconds {
            if started.elapsed() >= limit {
                break "duration".to_string();
            }
        }

        match pump.tick(started.elapsed(), &mut source, &mut producer, &mut cast) {
            Ok(Tick::Idle) => {}
            Ok(Tick::Stale(note)) => say(&format!("skipped a save: {note}")),
            Ok(Tick::Sent {
                push,
                render_ms,
                change,
                keepalive,
                notes,
                frame,
            }) => {
                for note in notes {
                    say(&note);
                }
                last_send = Some(Instant::now());
                // A keepalive is not news: at 2 fps it would flood the log the
                // panel reads. Say it once every ten seconds instead; changes
                // and the first frame are always said.
                let now = Instant::now();
                let tell_keepalive = keepalive
                    && last_keepalive_note
                        .is_none_or(|last| now.duration_since(last) >= Duration::from_secs(10));
                if !keepalive || tell_keepalive {
                    if tell_keepalive {
                        last_keepalive_note = Some(now);
                    }
                    say(&format!(
                        "frame {}: {}, rendered in {render_ms:.1} ms, {} at {:.3} s",
                        pump.frames_sent(),
                        if keepalive {
                            format!("keepalive ({} so far)", pump.keepalive_frames())
                        } else {
                            describe_change(&change)
                        },
                        match push {
                            Push::Queued => "queued",
                            Push::Dropped => "dropped",
                        },
                        started.elapsed().as_secs_f64()
                    ));
                }
                if let Some(path) = dump_pending.take() {
                    match frame::write_png(&path, width, height, &frame) {
                        Ok(()) => say(&format!("wrote the frame to {}", path.display())),
                        Err(error) => say(&format!("could not write the dump: {error}")),
                    }
                }
            }
            Err(error) => {
                say(&format!("the picture stopped: {error}"));
                render_error = Some(error);
                break "error".to_string();
            }
        }

        let states = cast.receivers();
        if states != last_receivers {
            let reconnected = states.iter().any(|line| {
                line.state == "reconnected"
                    && !last_receivers
                        .iter()
                        .any(|old| old.name == line.name && old.state == "reconnected")
            });
            for line in &states {
                let detail = line
                    .error
                    .as_deref()
                    .or(line.code.as_deref())
                    .map(|detail| format!(" ({detail})"))
                    .unwrap_or_default();
                say(&format!("receiver {}: {}{detail}", line.name, line.state));
            }
            if reconnected {
                // A receiver that came back has a blank screen. The picture on
                // it is stale by definition, so send it once more even though
                // the map did not change.
                say("receiver reconnected; sending a fresh frame");
                pump.force();
            }
            last_receivers = states;
        }
        if cast.state() == SinkState::Ended {
            break "receiver-left".to_string();
        }

        let mut wait = args.poll_interval();
        if let Some(limit) = args.seconds {
            wait = wait.min(limit.saturating_sub(started.elapsed()));
        }
        if !wait.is_zero() {
            std::thread::sleep(wait);
        }
    };

    let idle_ms = last_send
        .map(|sent| sent.elapsed().as_millis() as u64)
        .unwrap_or_else(|| started.elapsed().as_millis() as u64);
    let duration_ms = started.elapsed().as_millis() as u64;
    let end = cast.end();
    report_end(
        &end,
        duration_ms,
        pump.frames_sent(),
        pump.keepalive_frames(),
        idle_ms,
    );

    let render_failed = render_error.is_some();
    let mut status = "ok";
    let mut error = render_error;
    if let Some(gave_up) = end.gave_up() {
        status = "failed";
        let reason = gave_up
            .error
            .clone()
            .unwrap_or_else(|| format!("receiver {} did not come back", gave_up.name));
        say(&format!("receiver {} gave up: {reason}", gave_up.name));
        error = Some(reason);
    } else if stop == "receiver-left" && end.reason == "receivers-gone" {
        // Someone ended the session on the television. That is a decision,
        // not a fault: report it and leave quietly.
        status = "ended";
    } else if stop == "receiver-left" {
        // The session ended without a receiver saying why. That is still a
        // session that is over, not a healthy one.
        status = "failed";
        error = Some("the cast session ended unexpectedly".to_string());
    } else if end.error.is_some() {
        status = "failed";
        error = end.error.clone();
    }

    let throughput = if duration_ms > 0 {
        end.frames_queued as f64 * 1000.0 / duration_ms as f64
    } else {
        0.0
    };
    let summary = json!({
        "schema": "planeweaver-cast/run/v1",
        "status": status,
        "receiver": receiver_json(&selected.receiver, selected.how),
        "map": args.map.display().to_string(),
        "session": source.session().map(|path| path.display().to_string()),
        "width": width,
        "height": height,
        "fps": fps,
        "renderer": producer.description(),
        "connected": true,
        "connected_after_ms": connected_after_ms,
        "frames_written": end.frames_written,
        "frames_queued": end.frames_queued,
        "frames_dropped": end.frames_dropped,
        "renders": pump.renders(),
        "keepalive_frames": pump.keepalive_frames(),
        "keepalive_ms": if keepalive == Duration::MAX {
            Value::Null
        } else {
            json!(keepalive.as_millis() as u64)
        },
        "duration_ms": duration_ms,
        "throughput_fps": throughput,
        "video_bytes": end.video_bytes(),
        "idle_ms": idle_ms,
        "end_reason": end.reason,
        "teardown_ms": end.teardown_ms,
        "stop": stop,
        "error_code": end.gave_up().and_then(|line| line.code.clone()),
        "error": error,
        "receivers": end.receivers.iter().map(receiver_line_json).collect::<Vec<_>>(),
    });
    print_summary(&summary);

    if status == "failed" {
        if render_failed {
            1
        } else {
            3
        }
    } else {
        0
    }
}

/// The summary is the machine-readable result, on stdout, one document.
fn print_summary(summary: &Value) {
    println!(
        "{}",
        serde_json::to_string_pretty(summary).expect("a JSON value")
    );
}

fn report_connect_failure(failure: &ConnectError) {
    say(&format!(
        "could not connect: {failure} (after {} ms)",
        failure.elapsed.as_millis()
    ));
    for line in &failure.receivers {
        say(&format!(
            "receiver {}: {}{}",
            line.name,
            line.state,
            line.error
                .as_deref()
                .or(line.code.as_deref())
                .map(|detail| format!(" ({detail})"))
                .unwrap_or_default()
        ));
    }
}

fn report_end(
    end: &EndReport,
    duration_ms: u64,
    frames_sent: u64,
    keepalive_frames: u64,
    idle_ms: u64,
) {
    let seconds = duration_ms as f64 / 1000.0;
    say(&format!(
        "teardown: {} in {} ms",
        end.reason, end.teardown_ms
    ));
    say(&format!(
        "frames: {frames_sent} sent by the pump ({keepalive_frames} keepalives), \
         {} written, {} queued, {} dropped; {} in {seconds:.2} s ({:.2} fps)",
        end.frames_written,
        end.frames_queued,
        end.frames_dropped,
        match end.video_bytes() {
            Some(bytes) => format!("{bytes} bytes encoded"),
            None => "no encoder byte count (its counters tick once a second while frames flow)"
                .to_string(),
        },
        if seconds > 0.0 {
            end.frames_queued as f64 / seconds
        } else {
            0.0
        }
    ));
    say(&format!(
        "idle: no frame for the last {:.2} s",
        idle_ms as f64 / 1000.0
    ));
    for line in &end.receivers {
        let counters = end.stats.as_ref().and_then(|stats| {
            stats
                .receivers
                .iter()
                .find(|receiver| receiver.name == line.name)
                .map(|receiver| (receiver.pushed, receiver.dropped))
        });
        say(&format!(
            "receiver {}: {}{}{}",
            line.name,
            line.state,
            counters
                .map(|(pushed, dropped)| format!(" ({pushed} pushed, {dropped} dropped)"))
                .unwrap_or_else(|| " (counters not reported)".to_string()),
            line.error
                .as_deref()
                .or(line.code.as_deref())
                .map(|detail| format!("; {detail}"))
                .unwrap_or_default()
        ));
    }
}

fn receiver_json(receiver: &pw_cast::Receiver, how: &str) -> Value {
    json!({
        "id": receiver.id,
        "name": receiver.name,
        "address": receiver.address,
        "kind": match receiver.kind {
            pw_cast::ReceiverKind::Cast => "cast",
            pw_cast::ReceiverKind::AirPlay => "airplay",
            pw_cast::ReceiverKind::Browser => "browser",
        },
        "selected_by": how,
    })
}

fn receiver_line_json(line: &ReceiverLine) -> Value {
    json!({
        "name": line.name,
        "state": line.state,
        "code": line.code,
        "error": line.error,
        "delay_ms": line.delay_ms,
    })
}
