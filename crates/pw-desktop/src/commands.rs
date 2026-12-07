//! The commands that do not open a window: screens, capture, extensions, PNG.

use std::path::{Path, PathBuf};

/// List the screens the application can capture onto.
///
/// The connector name is what a DM picks the projector by, and what
/// `--capture` takes.
pub(crate) fn list_displays() -> Result<(), String> {
    let registry = pw_capture::CaptureRegistry::for_current_platform();
    registry
        .resolve()
        .map_err(|error| format!("no capture backend: {error}"))?;
    let active = registry
        .active()
        .ok_or_else(|| "no capture backend is active".to_string())?;
    let displays = active
        .displays()
        .map_err(|error| format!("the screens: {error}"))?;
    if displays.is_empty() {
        println!("no screens were found");
        return Ok(());
    }
    for display in displays {
        println!(
            "{}: {}x{} at ({}, {})",
            display.name,
            display.bounds.width,
            display.bounds.height,
            display.bounds.x,
            display.bounds.y
        );
    }
    Ok(())
}

/// Capture one frame from a screen and write it to a PNG.
///
/// The file name is the one `--dump` named, so the two commands write
/// the same kind of file.
pub(crate) fn capture_once(display: &str) -> Result<(), String> {
    let registry = pw_capture::CaptureRegistry::for_current_platform();
    registry
        .resolve()
        .map_err(|error| format!("no capture backend: {error}"))?;
    let active = registry
        .active()
        .ok_or_else(|| "no capture backend is active".to_string())?;
    let displays = active
        .displays()
        .map_err(|error| format!("the screens: {error}"))?;
    let chosen = displays
        .iter()
        .find(|candidate| candidate.name == display)
        .ok_or_else(|| format!("no screen called {display}"))?;
    let frame = registry
        .capture(chosen.id)
        .map_err(|error| format!("the frame: {error}"))?;
    write_png(
        std::path::Path::new(&format!("{display}.png")),
        frame.width,
        frame.height,
        &frame.pixels,
    )
}

/// Load every extension under `directory` and say what happened, then stop.
///
/// This is the loader's command-line face: it reads each `manifest.json`,
/// instantiates the module and checks the guest's manifest, but does not
/// enable anything or open a window. Without the `wasm-extensions` feature it
/// still reads and validates manifests, and reports that the build has no
/// module loader.
pub(crate) fn list_extensions(directory: &Path) -> Result<(), String> {
    let mut host = pw_extension_host::ExtensionHost::new(directory);
    let reports = host.load_all();
    if reports.is_empty() {
        println!("no extensions in {}", directory.display());
        return Ok(());
    }

    let mut failed = 0;
    for report in &reports {
        match &report.result {
            Ok(manifest) => println!(
                "{} {} (API {}) from {}",
                manifest.id,
                manifest.version,
                manifest.api_version,
                report.directory.display()
            ),
            Err(error) => {
                failed += 1;
                println!("{}: {error}", report.directory.display());
            }
        }
    }
    if failed == 0 {
        Ok(())
    } else {
        Err(format!(
            "{failed} of {} extension(s) failed to load",
            reports.len()
        ))
    }
}
/// Parse a `WIDTHxHEIGHT` development value such as `1280x720`.
pub(crate) fn parse_dump_size(value: &str) -> Option<(u32, u32)> {
    let (width, height) = value.split_once(['x', 'X'])?;
    let width = width.trim().parse::<u32>().ok()?;
    let height = height.trim().parse::<u32>().ok()?;
    (width > 0 && height > 0).then_some((width, height))
}

/// Where the players' dump goes, beside the DM's.
///
/// `shot.png` becomes `shot.player.png`, so a script can find both from the
/// one name it passed.
pub(crate) fn player_dump_path(path: &std::path::Path) -> PathBuf {
    let stem = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "frame".to_string());
    let extension = path
        .extension()
        .map(|extension| extension.to_string_lossy().into_owned())
        .unwrap_or_else(|| "png".to_string());
    path.with_file_name(format!("{stem}.player.{extension}"))
}
/// Write a frame to a PNG file.
///
/// The pixels are RGBA, in the order the renderer reads them back, and
/// the PNG wants them one pixel at a time.
pub fn write_png(
    path: &std::path::Path,
    width: u32,
    height: u32,
    pixels: &[u8],
) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("{}: {error}", parent.display()))?;
        }
    }
    let mut buffer = image::RgbaImage::new(width, height);
    for (index, pixel) in buffer.pixels_mut().enumerate() {
        let start = index * 4;
        *pixel = image::Rgba([
            pixels[start],
            pixels[start + 1],
            pixels[start + 2],
            pixels[start + 3],
        ]);
    }
    buffer
        .save(path)
        .map_err(|error| format!("{}: {error}", path.display()))
}
