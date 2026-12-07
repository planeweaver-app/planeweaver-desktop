//! Print the outputs the portal backend enumerates, with the connector names
//! the compositor publishes. Compare with `niri msg outputs` (or the
//! equivalent for the compositor in use).

#[cfg(all(unix, not(target_os = "macos")))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use pw_capture::platform::wayland_portal::WaylandPortalBackend;
    use pw_capture::CaptureBackend;

    let backend = WaylandPortalBackend::new();
    for display in backend.displays()? {
        println!(
            "{}: position=({}, {}) logical-size={}x{} scale={} primary={}",
            display.name,
            display.bounds.x,
            display.bounds.y,
            display.bounds.width,
            display.bounds.height,
            display.scale_factor,
            display.primary
        );
    }
    Ok(())
}

#[cfg(not(all(unix, not(target_os = "macos"))))]
fn main() {
    eprintln!("the Wayland portal backend is only available on Linux");
}
