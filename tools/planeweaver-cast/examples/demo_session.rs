//! Writes a demo session for a map image.
//!
//! The tool reads the session the application writes; this example writes one
//! with the same format, so `planeweaver-cast` can be run end to end without a
//! person painting fog in the desktop app. It is a fixture maker, not part of
//! the tool.
//!
//! ```text
//! cargo run --example demo_session -- map.png [map.png.planeweaver.json]
//! ```
//!
//! The session reveals two areas, publishes them, and adds one token the
//! players may see and one they may not. The players' view must show the first
//! and not the second.

use std::path::{Path, PathBuf};

use pw_core::grid::{Cell, GridSpec};
use pw_core::hlc::Hlc;
use pw_core::map::{AssetRef, Layer, LayerKind, MapDocument};
use pw_core::token::{Token, TokenKind, TokenSize};

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let map = args
        .first()
        .ok_or_else(|| "usage: demo_session <map.png> [session.json]".to_string())?;
    let map = Path::new(map);
    let session = args
        .get(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(format!("{}.planeweaver.json", map.display())));

    let image = image::open(map)
        .map_err(|error| format!("{}: {error}", map.display()))?
        .to_rgba8();
    let (width, height) = image.dimensions();
    let stem = map
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "map".to_string());
    let mut document = MapDocument::new(stem, GridSpec::new(70, width, height));
    document.layers.push(Layer::new(
        uuid::Uuid::new_v4(),
        "map",
        LayerKind::MapImage {
            asset: AssetRef::new("map"),
        },
    ));

    let at = Hlc::new(1, 0, [0; 16]);
    let (columns, rows) = document.fog_resolution();
    let reveal = |x0: u32, y0: u32, x1: u32, y1: u32, document: &mut MapDocument| {
        for y in y0..y1.min(rows) {
            for x in x0..x1.min(columns) {
                document.fog.reveal(Cell::new(x, y), at);
            }
        }
    };
    // A room at the top left and a corridor across the middle: enough edge for
    // the fog's smoothing to be visible in the dump.
    reveal(0, 0, columns / 3, rows / 4, &mut document);
    reveal(
        columns / 4,
        rows / 2,
        columns * 3 / 4,
        rows / 2 + rows / 10,
        &mut document,
    );
    document.publish_fog();

    let square = width as f32 / 20.0;
    // Inside the revealed room, with room below the token for its label:
    // the label is drawn 10 px under the token, and a label over the fog is
    // black on black.
    let mut visible = Token::new(
        uuid::Uuid::new_v4(),
        pw_core::Point::new(square * 4.5, square * 2.2),
        TokenSize::from_cells(square),
    );
    visible.label = "Aria".to_string();
    let mut hidden = Token::new(
        uuid::Uuid::new_v4(),
        pw_core::Point::new(square * 10.0, square * 10.0),
        TokenSize::from_cells(square),
    );
    hidden.kind = TokenKind::Marker;
    hidden.label = "Secret door".to_string();
    hidden.visible_to_players = false;
    document.tokens.push(visible);
    document.tokens.push(hidden);
    document.touch(at);

    let body = pw_store::serialize_map(&document).map_err(|error| error.to_string())?;
    std::fs::write(&session, body).map_err(|error| format!("{}: {error}", session.display()))?;
    println!(
        "wrote {} ({}x{} px, fog {}x{}, {} cells published, {} tokens)",
        session.display(),
        width,
        height,
        columns,
        rows,
        document
            .published_fog()
            .map(|published| published.revealed_count())
            .unwrap_or(0),
        document.tokens.len()
    );
    Ok(())
}
