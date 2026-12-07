//! Capture one real frame through the X11 backend and print what came back:
//! the display list, the frame size, a small checksum and a PNG on disk. Run
//! at DEBUG logging to see whether the frame came through MIT-SHM or plain
//! `GetImage`.
//!
//! This is the X11 end-to-end proof. It uses the backend directly rather
//! than the registry, because on a Wayland session `DISPLAY` usually points
//! at XWayland while the registry correctly prefers the Wayland backend.
//!
//! ```text
//! Xvfb :99 -screen 0 1280x720x24 &
//! DISPLAY=:99 cargo run -p pw-capture --example x11_capture -- screen
//! PLANEWEAVER_X11_FORCE_GETIMAGE=1 DISPLAY=:99 \
//!     cargo run -p pw-capture --example x11_capture -- screen
//! ```
//!
//! The optional argument is a display name from the list (the first display
//! is used when it is omitted).

#[cfg(all(unix, not(target_os = "macos")))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use pw_capture::platform::x11::X11Backend;
    use pw_capture::CaptureBackend;
    use std::time::Instant;

    let _ = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::DEBUG)
        .with_target(false)
        .try_init();

    let requested = std::env::args().nth(1);
    let backend = X11Backend::new();

    println!(
        "DISPLAY={}",
        std::env::var("DISPLAY").unwrap_or_else(|_| "<unset>".into())
    );
    println!("probe: {:?}", backend.probe()?);

    let displays = backend.displays()?;
    if displays.is_empty() {
        return Err("the X11 server listed no displays".into());
    }
    for display in &displays {
        println!(
            "display {}: {}x{} at ({}, {}) primary={}",
            display.name,
            display.bounds.width,
            display.bounds.height,
            display.bounds.x,
            display.bounds.y,
            display.primary
        );
    }

    let target = match requested.as_deref() {
        Some(name) => displays
            .iter()
            .find(|display| display.name == name)
            .ok_or_else(|| format!("no X11 display called {name}"))?,
        None => &displays[0],
    };
    println!("capturing {}", target.name);

    let started = Instant::now();
    let frame = backend.capture(target.id)?;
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
            "the frame is not tightly packed RGBA: {} bytes, expected {expected}",
            frame.pixels.len()
        )
        .into());
    }
    if frame.width == 0 || frame.height == 0 {
        return Err("the captured frame is empty".into());
    }

    // A capture of a blank frame is still a capture, but a single repeated
    // colour is how a refused or unconfigured server looks, so say it.
    let first = &frame.pixels[0..4];
    let uniform = frame
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .all(|pixel| pixel.as_slice() == first);
    if uniform {
        println!("note: every pixel is identical ({first:?})");
    }

    let name = target.name.replace(['/', '\\'], "_");
    let path = std::path::PathBuf::from(format!("{name}.png"));
    let buffer = image::RgbaImage::from_raw(frame.width, frame.height, frame.pixels)
        .ok_or("the frame does not match its stated size")?;
    buffer.save(&path)?;
    println!("wrote {}", path.display());
    Ok(())
}

#[cfg(not(all(unix, not(target_os = "macos"))))]
fn main() {
    eprintln!("the X11 capture backend is only available on Linux");
}
