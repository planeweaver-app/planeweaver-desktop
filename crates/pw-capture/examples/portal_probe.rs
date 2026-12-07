//! Call `SelectSources` and `Start` on the XDG ScreenCast portal and print
//! what the portal answered.
//!
//! The first run shows a consent dialog; a person has to confirm it. The wait
//! is bounded so this never becomes the hang it looks like. Set
//! `PORTAL_PROBE_TIMEOUT_MS` to change the bound (20 seconds by default).

#[cfg(all(unix, not(target_os = "macos")))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    runtime.block_on(run())
}

#[cfg(all(unix, not(target_os = "macos")))]
async fn run() -> Result<(), Box<dyn std::error::Error>> {
    use ashpd::desktop::screencast::{CursorMode, Screencast, SelectSourcesOptions, SourceType};
    use ashpd::desktop::PersistMode;
    use std::time::Duration;

    let timeout = Duration::from_millis(
        std::env::var("PORTAL_PROBE_TIMEOUT_MS")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(20_000),
    );

    let portal = Screencast::new().await?;
    println!(
        "org.freedesktop.portal.ScreenCast version {}",
        portal.version()
    );

    let session = portal.create_session(Default::default()).await?;
    println!("CreateSession: {session:?}");

    portal
        .select_sources(
            &session,
            SelectSourcesOptions::default()
                .set_sources(SourceType::MONITOR)
                .set_multiple(true)
                .set_cursor_mode(CursorMode::EMBEDDED)
                .set_persist_mode(PersistMode::ExplicitlyRevoked),
        )
        .await?;
    println!("SelectSources: answered (monitors, multiple, embedded cursor)");

    eprintln!(
        "calling Start: a consent dialog should appear; waiting up to {:.0}s for a person",
        timeout.as_secs_f64()
    );
    match tokio::time::timeout(timeout, portal.start(&session, None, Default::default())).await {
        Ok(request) => {
            let streams = request?.response()?;
            println!(
                "Start: {} stream(s), restore token: {}",
                streams.streams().len(),
                if streams.restore_token().is_some() {
                    "yes"
                } else {
                    "no"
                }
            );
            for (index, stream) in streams.streams().iter().enumerate() {
                println!(
                    "  stream {index}: node={} position={:?} size={:?} source={:?} id={:?} pipewire-serial={:?}",
                    stream.pipe_wire_node_id(),
                    stream.position(),
                    stream.size(),
                    stream.source_type(),
                    stream.id(),
                    stream.pipewire_serial(),
                );
            }

            let fd = portal
                .open_pipe_wire_remote(&session, Default::default())
                .await?;
            println!("OpenPipeWireRemote: returned a file descriptor ({fd:?})");
            drop(fd);
        }
        Err(_) => {
            eprintln!(
                "timed out after {:.0}s: the dialog was not confirmed by a person; closing the session",
                timeout.as_secs_f64()
            );
            let _ = session.close().await;
        }
    }

    Ok(())
}

#[cfg(not(all(unix, not(target_os = "macos"))))]
fn main() {
    eprintln!("the Wayland portal backend is only available on Linux");
}
