//! The source: a map image plus the session file beside it.
//!
//! # What the players get
//!
//! The players' view is drawn from the **published** fog, never from the
//! working one. That rule lives in two places already and both are honoured
//! here:
//!
//! * `pw_core::map::MapDocument::published_fog` is a snapshot of what the DM
//!   published, and `pw_core::fog::FogGrid::from_published` materialises it;
//! * `pw_viewer` draws that grid opaque in the player view.
//!
//! This module does not re-implement either rule. It loads the session the
//! application writes (a whole `MapDocument` next to the map), takes its fog
//! and tokens, and materialises the published snapshot into the document the
//! viewer draws.
//!
//! # Why the working fog is never drawn
//!
//! A session file holds the DM's working fog, which changes while a stroke is
//! in progress. Drawing it would show the players the room before the DM let
//! go of the mouse. The application publishes at the end of a stroke and saves
//! after that, so the file's `published_fog` is what the DM chose to show.
//! When a file predates the published snapshot, the application's own startup
//! rule is applied: the working fog is published (the app calls
//! `publish_to_players` at startup), and a note says so.
//!
//! # When it is re-read
//!
//! The file's length and modification time are checked on every poll. Only
//! when they moved is the file read, and only when its bytes differ is it
//! parsed: a save is a multi-megabyte JSON document on a large map, and
//! parsing it four times a second would cost more than the picture. The
//! published snapshot is then applied with
//! `FogGrid::apply_published`, which rewrites only the cells that differ and
//! returns `None` when they do not - which is the cheapest possible "nothing
//! to send".
//!
//! A save is a truncate-then-write, so a poll can catch a half-written file.
//! A parse failure is therefore not fatal: it is reported once and the next
//! save is read. The tool keeps showing the last good picture.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use pw_core::fog::{CellRegion, FogGrid};
use pw_core::grid::GridSpec;
use pw_core::map::{AssetRef, Layer, LayerKind, MapDocument, PublishedFog};
use pw_core::token::Token;
use pw_render::gpu::{AssetImage, AssetSource};
use pw_store::parse_map;

/// The asset name the map image is uploaded under. It is the same name the
/// desktop client uses, because the draw list names the asset and the
/// renderer caches by name.
pub const MAP_ASSET: &str = "map";

/// What a poll found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Change {
    /// The part of the fog that changed, if any. `None` also means "the file
    /// changed but what the players see did not".
    pub fog: Option<CellRegion>,
    /// Player-visible tokens moved, appeared, disappeared or were relabelled.
    pub tokens_changed: bool,
}

impl Change {
    pub fn is_change(&self) -> bool {
        self.fog.is_some() || self.tokens_changed
    }
}

/// What one poll of the session file produced.
#[derive(Debug, Default)]
pub struct Refresh {
    pub change: Change,
    /// Things a person should know, each said once.
    pub notes: Vec<String>,
}

/// A file's length and modification time: enough to skip reading it.
type Stamp = (u64, Option<SystemTime>);

/// Where the fog is saved beside a map.
///
/// This must agree with `pw_desktop::session_path`, byte for byte, or the tool
/// reads a file nobody writes. It is repeated rather than depended on because
/// depending on `pw-desktop` would drag a window system into a headless tool.
pub fn session_path(map: &Path) -> PathBuf {
    let mut path = map.to_path_buf();
    let name = map
        .file_name()
        .map(|name| format!("{}.planeweaver.json", name.to_string_lossy()))
        .unwrap_or_else(|| "map.planeweaver.json".to_string());
    path.set_file_name(name);
    path
}

/// The pixels and the document the players' frame is built from.
pub struct Source {
    session: Option<PathBuf>,
    /// The last read of the session, so an unchanged file is not parsed.
    last_body: Option<Vec<u8>>,
    last_stamp: Option<Stamp>,
    /// A missing session is normal (a map nobody has painted on).
    missing_session: bool,
    /// The mismatch warning is said once, not on every save.
    warned_shape: bool,
    /// The unpublished-token warning is said once, not on every save.
    warned_tokens: bool,
    /// The map image, as the renderer wants it.
    pub map: AssetImage,
    /// Where token images are looked for: beside the map.
    pub map_directory: Option<PathBuf>,
    /// The document the player view draws: its fog is the materialised
    /// published snapshot.
    pub document: MapDocument,
    /// The snapshot the document's fog was materialised from.
    pub published: Option<PublishedFog>,
}

impl Source {
    /// Load the map and, if it exists, the session beside it.
    ///
    /// `session` overrides the default path. An explicitly named session that
    /// does not exist is an error; the default one missing is normal.
    pub fn load(
        map_path: &Path,
        session: Option<&Path>,
        grid: u32,
    ) -> Result<(Self, Vec<String>), String> {
        let image = image::open(map_path)
            .map_err(|error| format!("could not read the map {}: {error}", map_path.display()))?
            .to_rgba8();
        let (width, height) = image.dimensions();
        if width == 0 || height == 0 {
            return Err(format!("the map {} is empty", map_path.display()));
        }
        let name = map_path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_else(|| "map".to_string());
        let mut document = MapDocument::new(name, GridSpec::new(grid, width, height));
        document.layers.push(Layer::new(
            uuid::Uuid::new_v4(),
            "map",
            LayerKind::MapImage {
                asset: AssetRef::new(MAP_ASSET),
            },
        ));

        let explicit = session.is_some();
        let session = session
            .map(Path::to_path_buf)
            .unwrap_or_else(|| session_path(map_path));
        let exists = session.exists();
        if explicit && !exists {
            return Err(format!(
                "the session file {} does not exist",
                session.display()
            ));
        }

        let mut source = Self {
            session: if exists { Some(session.clone()) } else { None },
            last_body: None,
            last_stamp: None,
            missing_session: !exists,
            warned_shape: false,
            warned_tokens: false,
            map: AssetImage {
                width,
                height,
                rgba: image.into_raw(),
            },
            map_directory: map_path.parent().map(Path::to_path_buf),
            document,
            published: None,
        };

        let mut notes = vec![format!(
            "map {:?} {}x{} px, grid {}; fog {}x{}",
            source.document.name,
            width,
            height,
            grid,
            source.document.fog.columns(),
            source.document.fog.rows()
        )];
        if !exists {
            notes.push(format!(
                "no session at {}: the players' view is fully shrouded",
                session.display()
            ));
        } else {
            // A session that cannot be read is not a reason to refuse to
            // cast: the desktop application starts with a fresh fog in that
            // case too. It is a reason to say so.
            let stamp = std::fs::metadata(&session)
                .map(|metadata| (metadata.len(), metadata.modified().ok()))
                .unwrap_or((0, None));
            match source.read_now(&session) {
                Ok(body) => {
                    let parsed = std::str::from_utf8(&body)
                        .map_err(|_| "it is not UTF-8".to_string())
                        .and_then(|text| parse_map(text).map_err(|error| error.to_string()));
                    match parsed {
                        Ok(saved) => {
                            if let Err(note) = source.apply(&saved, &mut notes) {
                                notes.push(note);
                            }
                            source.last_body = Some(body);
                        }
                        Err(error) => notes.push(format!(
                            "could not read {}: {error}; starting fully shrouded",
                            session.display()
                        )),
                    }
                }
                Err(error) => notes.push(format!(
                    "could not read {}: {error}; starting fully shrouded",
                    session.display()
                )),
            }
            // The bytes just read are remembered even when they could not be
            // parsed: a file that is already broken is not re-parsed four
            // times a second.
            source.last_stamp = Some(stamp);
        }
        Ok((source, notes))
    }

    /// Check the session file and apply anything new.
    ///
    /// The cheap path does no file I/O at all: a file whose length and
    /// modification time did not move is not read. A file whose bytes did not
    /// change is not parsed.
    pub fn refresh(&mut self) -> Result<Refresh, String> {
        let Some(path) = self.session.clone() else {
            return Ok(Refresh::default());
        };
        let metadata = match std::fs::metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                // The DM may have moved or deleted the session. Keep the last
                // good picture rather than going black.
                let mut refresh = Refresh::default();
                if !self.missing_session {
                    self.missing_session = true;
                    refresh.notes.push(format!(
                        "{} is gone; keeping the last picture",
                        path.display()
                    ));
                }
                return Ok(refresh);
            }
            Err(error) => return Err(format!("could not stat {}: {error}", path.display())),
        };
        let stamp = (metadata.len(), metadata.modified().ok());
        if self.last_stamp == Some(stamp) {
            return Ok(Refresh::default());
        }

        let body = self
            .read_now(&path)
            .map_err(|error| format!("could not read {}: {error}", path.display()))?;
        // The stamp is the one taken *before* reading, so a writer that
        // changed the file while it was being read leaves a stamp that does
        // not match the next poll and the change is not missed.
        if self.last_body.as_deref() == Some(body.as_slice()) {
            // The writer touched the file without changing it.
            self.last_stamp = Some(stamp);
            return Ok(Refresh::default());
        }
        self.last_stamp = Some(stamp);
        // The bytes are remembered even when they cannot be parsed: a
        // half-written save is retried when it changes, not on every poll.
        self.last_body = Some(body);

        let mut notes = Vec::new();
        if self.missing_session {
            self.missing_session = false;
            notes.push(format!("{} appeared", path.display()));
        }
        let text = std::str::from_utf8(self.last_body.as_deref().unwrap_or_default())
            .map_err(|_| format!("{} is not UTF-8", path.display()))?;
        let saved: MapDocument = match parse_map(text) {
            Ok(saved) => saved,
            Err(error) => {
                return Err(format!(
                    "{} was skipped: {error} (a save may be in progress)",
                    path.display()
                ));
            }
        };
        match self.apply(&saved, &mut notes) {
            Ok(change) => Ok(Refresh { change, notes }),
            Err(note) => {
                notes.push(note);
                Ok(Refresh {
                    change: Change::default(),
                    notes,
                })
            }
        }
    }

    /// Read the session once.
    fn read_now(&self, path: &Path) -> Result<Vec<u8>, String> {
        std::fs::read(path).map_err(|error| format!("{error}"))
    }

    /// Apply a parsed session to the document.
    ///
    /// The first application materialises the snapshot (`from_published`); a
    /// later save only rewrites the cells that differ (`apply_published`).
    ///
    /// The `Err` case is a note about a session that cannot be used, not a
    /// failure: a fog of the wrong shape is the application's own "start with
    /// a fresh fog" case.
    fn apply(&mut self, saved: &MapDocument, notes: &mut Vec<String>) -> Result<Change, String> {
        let (columns, rows) = self.document.fog_resolution();
        let (saved_columns, saved_rows) = saved.fog_resolution();
        if (columns, rows) != (saved_columns, saved_rows) {
            if !self.warned_shape {
                self.warned_shape = true;
                notes.push(format!(
                    "the saved fog is {saved_columns}x{saved_rows} but this map wants \
                     {columns}x{rows}; the players' view stays fully shrouded"
                ));
            }
            return Ok(Change::default());
        }

        // The published snapshot, or the application's startup rule when a
        // session predates it. Never the working fog mid-stroke: a save is
        // written when the app decides to save, and it publishes at stroke
        // end, so `published_fog` is the DM's decision.
        let (published, fallback) = match &saved.published_fog {
            Some(published) => (published.clone(), false),
            None => (PublishedFog::snapshot(&saved.fog, saved.revision), true),
        };
        if fallback && self.published.is_none() {
            notes.push(
                "the session has no published snapshot; publishing its working fog, as the \
                 app does at startup"
                    .to_string(),
            );
        }

        // Tokens have no published snapshot in the document; the only thing
        // the session records is the revision the fog was published at. A
        // save whose document revision is that revision is exactly the
        // published state. A later revision may hold a token the DM has
        // dragged but not published (the application's player window does
        // not move a token until the next publish), so its tokens are held
        // back. At startup the application publishes the working fog and
        // its tokens, and the first read does the same.
        let first = self.published.is_none();
        let tokens_published = saved
            .published_fog
            .as_ref()
            .is_none_or(|published| published.revision == saved.revision);

        // The first load materialises the whole snapshot; a later save only
        // rewrites the cells that differ, which is what keeps a brush stroke
        // on a sixteen-million-cell fog cheap.
        let mut change = Change {
            fog: match self.published.as_ref() {
                Some(previous) => self.document.fog.apply_published(previous, &published),
                None => {
                    self.document.fog = FogGrid::from_published(&published);
                    self.document.fog.dirty_region()
                }
            },
            tokens_changed: false,
        };
        self.published = Some(published);

        if tokens_differ(&self.document.tokens, &saved.tokens) {
            if first || tokens_published {
                change.tokens_changed = true;
                self.document.tokens = saved.tokens.clone();
            } else if !self.warned_tokens {
                self.warned_tokens = true;
                notes.push(
                    "the session's tokens changed without a publish; keeping the last \
                     published tokens until the next publish"
                        .to_string(),
                );
            }
        }
        Ok(change)
    }

    /// How many fog cells the published snapshot reveals.
    pub fn revealed_cells(&self) -> usize {
        self.published
            .as_ref()
            .map(PublishedFog::revealed_count)
            .unwrap_or(0)
    }

    /// The session file being watched, if there is one.
    pub fn session(&self) -> Option<&Path> {
        self.session.as_deref()
    }
}

/// Whether the players' picture differs between two token lists.
///
/// Only tokens the players may see matter. A token the DM hid from the players
/// can move all it likes without changing the projector's picture, and
/// re-encoding that frame would be work for nothing.
fn tokens_differ(old: &[Token], new: &[Token]) -> bool {
    let visible = |tokens: &[Token]| -> Vec<Token> {
        tokens
            .iter()
            .filter(|token| token.visible_to_players)
            .cloned()
            .collect()
    };
    visible(old) != visible(new)
}

/// The assets the renderer asks for: the map, and token images beside the map.
///
/// The renderer caches what it uploads and asks only once per asset, so this
/// reads a token's file at most once.
pub struct Assets {
    map: Option<AssetImage>,
    tokens: HashMap<String, AssetImage>,
    directory: Option<PathBuf>,
}

impl Assets {
    pub fn new(map: AssetImage, directory: Option<PathBuf>) -> Self {
        Self {
            map: Some(map),
            tokens: HashMap::new(),
            directory,
        }
    }
}

impl AssetSource for Assets {
    fn pixels(&mut self, asset: &AssetRef) -> Option<AssetImage> {
        if asset.as_str() == MAP_ASSET {
            return self.map.clone();
        }
        if let Some(cached) = self.tokens.get(asset.as_str()) {
            return Some(cached.clone());
        }
        let path = self.directory.as_ref()?.join(asset.as_str());
        let image = image::open(&path).ok()?.to_rgba8();
        let (width, height) = image.dimensions();
        let asset_image = AssetImage {
            width,
            height,
            rgba: image.into_raw(),
        };
        self.tokens
            .insert(asset.as_str().to_string(), asset_image.clone());
        Some(asset_image)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pw_core::grid::Cell;
    use pw_core::hlc::Hlc;

    #[test]
    fn the_session_path_is_beside_the_map_and_named_after_it() {
        assert_eq!(
            session_path(Path::new("/maps/crypt.png")),
            PathBuf::from("/maps/crypt.png.planeweaver.json")
        );
        assert_eq!(
            session_path(Path::new("crypt.png")),
            PathBuf::from("crypt.png.planeweaver.json")
        );
    }

    fn token(label: &str, visible: bool) -> Token {
        let mut token = Token::new(
            uuid::Uuid::new_v4(),
            pw_core::Point::new(1.0, 1.0),
            pw_core::token::TokenSize::from_cells(10.0),
        );
        token.label = label.to_string();
        token.visible_to_players = visible;
        token
    }

    #[test]
    fn a_hidden_token_does_not_count_as_a_players_change() {
        let before = vec![token("orc", false)];
        let mut after = before.clone();
        after[0].position = pw_core::Point::new(50.0, 50.0);
        assert!(!tokens_differ(&before, &after));

        let mut after = before.clone();
        after[0].visible_to_players = true;
        assert!(tokens_differ(&before, &after));
    }

    #[test]
    fn a_label_change_is_a_change() {
        let before = vec![token("orc", true)];
        let mut after = before.clone();
        after[0].label = "orc chief".into();
        assert!(tokens_differ(&before, &after));
    }

    #[test]
    fn a_published_snapshot_is_what_the_player_grid_holds() {
        let mut grid = FogGrid::new(8, 8);
        let at = Hlc::new(1, 0, [0; 16]);
        grid.reveal(Cell::new(1, 1), at);
        let published = PublishedFog::snapshot(&grid, Default::default());
        // A later stroke on the working grid is not in the snapshot.
        grid.reveal(Cell::new(5, 5), at);

        let player = FogGrid::from_published(&published);
        let visible =
            |grid: &FogGrid, cell: Cell| grid.state(cell).is_some_and(|state| state.is_visible());
        assert!(visible(&player, Cell::new(1, 1)));
        assert!(!visible(&player, Cell::new(5, 5)));
    }
}
