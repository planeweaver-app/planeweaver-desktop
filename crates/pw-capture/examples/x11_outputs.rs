//! Print what the X11 backend enumerates: the RandR monitors with their
//! connector names and rectangles, or the root screen when RandR has no
//! monitors. This is the X11 equivalent of `list_outputs`, but it talks to
//! the X11 backend directly so a capture can be aimed at `DISPLAY=:99` even
//! while a Wayland session is running (the registry would pick Wayland there).
//!
//! Run it with `DISPLAY=:99 cargo run -p pw-capture --example x11_outputs`.

#[cfg(all(unix, not(target_os = "macos")))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use pw_capture::platform::x11::X11Backend;
    use pw_capture::CaptureBackend;

    println!(
        "DISPLAY={}",
        std::env::var("DISPLAY").unwrap_or_else(|_| "<unset>".into())
    );

    let backend = X11Backend::new();
    match backend.probe() {
        Ok(capabilities) => println!("probe: {capabilities:?}"),
        Err(error) => {
            eprintln!("probe failed: {error}");
            return Err(error.into());
        }
    }

    let displays = backend.displays()?;
    if displays.is_empty() {
        println!("the X11 server listed no displays");
    }
    for display in displays {
        println!(
            "{}: {}x{} at ({}, {}) scale={} primary={}",
            display.name,
            display.bounds.width,
            display.bounds.height,
            display.bounds.x,
            display.bounds.y,
            display.scale_factor,
            display.primary
        );
    }
    Ok(())
}

#[cfg(not(all(unix, not(target_os = "macos"))))]
fn main() {
    eprintln!("the X11 capture backend is only available on Linux");
}
