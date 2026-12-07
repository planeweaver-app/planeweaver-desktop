//! Where the time goes when a deliberately large map is opened.
//!
//! A benchmark, not a behaviour test: `#[ignore]`d, prints numbers, asserts
//! nothing. Run it with
//!
//! ```text
//! PLANEWEAVER_OPEN_BENCH_MAP=/tmp/opencode/pw-perf/big.png \
//!   cargo test --release -p pw-desktop --test open_large_map -- --ignored --nocapture
//! ```
//!
//! The map and its session are made by the caller; the session is the file
//! beside the image (`<image>.planeweaver.json`). The phases are the same
//! ones `load_map_for_open` and `App::adopt_loaded` run, in the same order.

use std::path::PathBuf;
use std::time::Instant;

use pw_desktop::{load_map_for_open, session_path, try_load_map, App, Args};

fn app() -> App {
    App::new(Args {
        image: None,
        grid: 70,
        maps: Vec::new(),
        player_view: false,
        player_window: true,
        dump: None,
        list_extensions: None,
        token_image: None,
        list_displays: false,
        capture: None,
    })
}

#[test]
#[ignore]
fn opening_a_large_map_phases() {
    let path = std::env::var("PLANEWEAVER_OPEN_BENCH_MAP")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("/tmp/opencode/pw-perf/big.png"));
    eprintln!("opening {}", path.display());

    let started = Instant::now();
    let (document, image) = try_load_map(&path, 70).expect("the map decodes");
    let decode = started.elapsed().as_secs_f64() * 1000.0;
    let (width, height) = document.size();
    let (columns, rows) = document.fog_resolution();
    eprintln!(
        "  decode + fresh document {width}x{height}, fog {columns}x{rows}: {decode:.1} ms \
         ({} MiB of pixels)",
        image.rgba.len() as f64 / (1024.0 * 1024.0)
    );

    let session = session_path(&path);
    let bytes = std::fs::metadata(&session).map(|m| m.len()).unwrap_or(0);
    let mut document = document;
    let started = Instant::now();
    pw_desktop::load_session(&mut document, &session);
    eprintln!(
        "  session parse ({} MiB): {:.1} ms",
        bytes as f64 / (1024.0 * 1024.0),
        started.elapsed().as_secs_f64() * 1000.0
    );

    // The whole helper, on the same files, so the parts add up to what the
    // shell asks for.
    let started = Instant::now();
    let loaded = load_map_for_open(&path, 70).expect("the map loads");
    eprintln!(
        "  load_map_for_open (decode + session): {:.1} ms",
        started.elapsed().as_secs_f64() * 1000.0
    );

    let mut app = app();
    let started = Instant::now();
    app.adopt_loaded(&path, loaded, false);
    eprintln!(
        "  adopt_loaded (old save, player copy, session swap): {:.1} ms",
        started.elapsed().as_secs_f64() * 1000.0
    );
    std::hint::black_box((document, image));
}
