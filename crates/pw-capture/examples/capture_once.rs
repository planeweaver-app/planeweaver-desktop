//! Capture one real frame through the capture registry and print what came
//! back: the display list, the chosen backend and why the others were
//! skipped, the frame size, a small checksum, and a PNG on disk.
//!
//! This is the end-to-end check the application runs: the registry probes the
//! backends honestly, picks the first that works on this machine, enumerates
//! the outputs and grabs a frame. On a wlroots compositor (niri, Sway,
//! Hyprland) that is `zwlr_screencopy_manager_v1`; on GNOME or KDE it is the
//! XDG portal, which may show a consent dialog bounded by
//! `PLANEWEAVER_PORTAL_CONSENT_TIMEOUT_MS`.

#[cfg(all(unix, not(target_os = "macos")))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use pw_capture::CaptureRegistry;
    use std::time::Instant;

    let _ = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::DEBUG)
        .with_target(false)
        .try_init();

    let registry = CaptureRegistry::for_current_platform();
    let choice = registry.resolve()?;
    println!("backend: {}", choice.name);
    for (name, error) in &choice.skipped {
        println!("skipped {name}: {error}");
    }

    let active = registry
        .active()
        .ok_or("no capture backend is active after resolving")?;
    println!("capabilities: {:?}", active.capabilities());

    let displays = active.displays()?;
    if displays.is_empty() {
        return Err("the compositor listed no outputs".into());
    }
    for display in &displays {
        println!(
            "display {}: {}x{} at ({}, {})",
            display.name,
            display.bounds.width,
            display.bounds.height,
            display.bounds.x,
            display.bounds.y
        );
    }

    let target = displays
        .iter()
        .find(|display| display.name == "DP-3")
        .unwrap_or(&displays[0]);
    println!("capturing {}", target.name);

    let started = Instant::now();
    let frame = registry.capture(target.id)?;
    let checksum: u64 = frame.pixels.iter().fold(0u64, |acc, byte| {
        acc.wrapping_mul(31).wrapping_add(u64::from(*byte))
    });
    println!(
        "captured {}x{} RGBA ({} bytes) from {} in {:.2}s; checksum {:#x}",
        frame.width,
        frame.height,
        frame.pixels.len(),
        target.name,
        started.elapsed().as_secs_f64(),
        checksum
    );

    let expected = frame.width as usize * frame.height as usize * 4;
    if frame.pixels.len() != expected {
        return Err(format!(
            "frame is not tightly packed RGBA: {} bytes, expected {expected}",
            frame.pixels.len()
        )
        .into());
    }
    if frame.width == 0 || frame.height == 0 {
        return Err("the captured frame is empty".into());
    }
    // A capture of a blank or black frame is still a capture, but a frame
    // where every sampled pixel is identical is worth saying out loud: it is
    // how a DPMS-off or permission-refused output looks.
    let first = &frame.pixels[0..4];
    let uniform = frame
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .all(|pixel| pixel.as_slice() == first);
    if uniform {
        println!(
            "note: every pixel is identical ({first:?}); the output may be off or the capture refused"
        );
    }

    let path = std::path::PathBuf::from(format!("{}.png", target.name));
    write_png(&path, frame.width, frame.height, &frame.pixels)?;
    println!("wrote {}", path.display());
    Ok(())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn write_png(
    path: &std::path::Path,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<(), Box<dyn std::error::Error>> {
    let buffer = image::RgbaImage::from_raw(width, height, rgba.to_vec())
        .ok_or("the frame does not match its stated size")?;
    buffer.save(path)?;
    Ok(())
}

#[cfg(not(all(unix, not(target_os = "macos"))))]
fn main() {
    eprintln!("the Wayland capture backend is only available on Linux");
}
