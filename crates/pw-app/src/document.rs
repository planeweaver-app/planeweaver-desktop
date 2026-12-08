//! Building a document and its map: a real image, or the sample map.

use std::path::Path;

use pw_core::grid::{Cell, GridSpec};
use pw_core::hlc::Hlc;
use pw_core::map::{AssetRef, Layer, LayerKind, MapDocument};
use pw_render::gpu::AssetImage;

/// The name of the map layer's asset.
///
/// The renderer caches an uploaded texture by this name and asks the
/// application for its pixels only when the name is new. Every document used
/// to call its map `map`, so opening a second map in the same window kept
/// drawing the first one's pixels: the name has to name the map, not the role
/// it plays.
pub const MAP_ASSET: &str = "map";

/// This document's name for its map pixels.
///
/// A fresh document is a fresh map, so it gets a fresh texture. Two windows
/// that share one document agree on the name, and a map opened twice in one
/// run is two documents with two names: the cached texture is never the wrong
/// picture.
pub fn map_asset_name(id: uuid::Uuid) -> String {
    format!("{MAP_ASSET}:{id}")
}

/// Whether an asset name belongs to the open map, whatever document named it.
pub fn is_map_asset(name: &str) -> bool {
    name == MAP_ASSET
        || name
            .strip_prefix(MAP_ASSET)
            .is_some_and(|rest| rest.starts_with(':'))
}

/// The stages a map open goes through, in order.
///
/// The loading card names the stage rather than pretending to know a
/// percentage: a decode has no useful fraction until it is done, and the
/// first-frame upload is one indivisible GPU copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum LoadStage {
    /// Reading and decoding the image file.
    Decoding = 0,
    /// Allocating the fog grid and building the fresh document.
    BuildingFog = 1,
    /// Reading the session file beside the map.
    ReadingSession = 2,
    /// Parsing the session JSON and restoring the document.
    ParsingSession = 3,
    /// Installing the document and building/uploading the first frame.
    Uploading = 4,
}

impl LoadStage {
    pub const COUNT: usize = 5;

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn label(self) -> &'static str {
        match self {
            LoadStage::Decoding => pw_i18n::t("load.stage.decoding"),
            LoadStage::BuildingFog => pw_i18n::t("load.stage.building_fog"),
            LoadStage::ReadingSession => pw_i18n::t("load.stage.reading_session"),
            LoadStage::ParsingSession => pw_i18n::t("load.stage.parsing_session"),
            LoadStage::Uploading => pw_i18n::t("load.stage.uploading"),
        }
    }

    pub fn from_u8(value: u8) -> Self {
        match value {
            1 => LoadStage::BuildingFog,
            2 => LoadStage::ReadingSession,
            3 => LoadStage::ParsingSession,
            4 => LoadStage::Uploading,
            _ => LoadStage::Decoding,
        }
    }
}

/// Load a map image from disk, or say why it could not be loaded.
///
/// The fog starts fully shrouded, because a map the DM has just opened is a
/// map the players have not seen: the first thing the DM does is reveal the
/// room the party is in.
///
/// This is the fallible half of [`load_map`]: opening a map from the
/// library must not quietly substitute the sample map, because the old map
/// is supposed to stay open when a file will not load.
pub fn try_load_map(path: &Path, grid: u32) -> Result<(MapDocument, AssetImage), String> {
    try_load_map_with_progress(path, grid, &mut |_| {})
}

/// Load a map image, reporting each stage as it starts.
pub fn try_load_map_with_progress(
    path: &Path,
    grid: u32,
    progress: &mut dyn FnMut(LoadStage),
) -> Result<(MapDocument, AssetImage), String> {
    progress(LoadStage::Decoding);
    let image = image::open(path)
        .map_err(|error| error.to_string())?
        .to_rgba8();
    progress(LoadStage::BuildingFog);
    let (width, height) = image.dimensions();
    if width == 0 || height == 0 {
        return Err("the image has no pixels".to_string());
    }
    let name = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "map".to_string());

    let mut document = MapDocument::new(name, GridSpec::new(grid, width, height));
    document.layers.push(Layer::new(
        uuid::Uuid::new_v4(),
        "map",
        LayerKind::MapImage {
            asset: AssetRef::new(map_asset_name(document.id)),
        },
    ));

    let map = AssetImage {
        width,
        height,
        rgba: image.into_raw(),
    };
    Ok((document, map))
}

/// Load a map image from disk, falling back to the sample map.
///
/// The command-line map is the startup picture: a mistake there should
/// still give a working window, so the failure opens the sample map and
/// says why. The library uses [`try_load_map`] instead: there, a failure
/// must leave the previous map alone.
pub fn load_map(path: &std::path::Path, grid: u32) -> (MapDocument, AssetImage) {
    match try_load_map(path, grid) {
        Ok(loaded) => loaded,
        Err(error) => {
            eprintln!("planeweaver: could not read {}: {error}", path.display());
            eprintln!("planeweaver: opening the sample map instead");
            (sample_document(grid), sample_map())
        }
    }
}

/// A synthetic battle map: rooms with dark walls between them.
///
/// The rooms are 70 pixels across, which is the legacy application's default
/// square size, so the grid lines fall on the walls.
pub fn sample_map() -> AssetImage {
    const SIZE: u32 = 700;
    const ROOM: u32 = 70;

    let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let room = (x / ROOM) as u64 * 7 + (y / ROOM) as u64 * 13;
            let tone = 150 + (room % 5) as u32 * 12;
            let wall = x % ROOM < 2 || y % ROOM < 2;
            let value = if wall { tone - 70 } else { tone };
            rgba.extend_from_slice(&[
                value as u8,
                value.saturating_add(6) as u8,
                value.saturating_sub(18) as u8,
                255,
            ]);
        }
    }
    AssetImage {
        width: SIZE,
        height: SIZE,
        rgba,
    }
}

/// The sample map, with part of its fog revealed.
///
/// The fog's top third is revealed, so the picture shows the fog's edge
/// across the map, and the difference between the DM's view and the player's
/// view, without anyone having to paint first.
pub fn sample_document(grid: u32) -> MapDocument {
    let mut document = MapDocument::new("Sample map", GridSpec::new(grid, 700, 700));
    document.layers.push(Layer::new(
        uuid::Uuid::new_v4(),
        "map",
        LayerKind::MapImage {
            asset: AssetRef::new(map_asset_name(document.id)),
        },
    ));

    let at = Hlc::new(1, 0, [0; 16]);
    let (columns, rows) = document.fog_resolution();
    for y in 0..rows / 3 {
        for x in 0..columns {
            document.fog.reveal(Cell::new(x, y), at);
        }
    }
    document
}
