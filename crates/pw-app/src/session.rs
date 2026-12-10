//! The session file: where the fog is saved, when, and how it is restored.

use crate::*;
use std::path::PathBuf;
use std::time::Instant;

use pw_core::map::MapDocument;

impl App {
    /// Write the fog once the pointer has been still for a moment.
    ///
    /// The document is serialised as JSON, and on a large map that is tens
    /// of milliseconds: paying it inside the event that lifts the brush
    /// drops frames after every stroke. Deferring it to the moment the
    /// event loop would otherwise sleep keeps the input path clear. Quitting
    /// and an explicit save (`s`, Ctrl+S) still write at once.
    pub(crate) fn schedule_save(&mut self) {
        if self.session.is_some() {
            self.save_error = false;
            self.save_generation = self.save_generation.wrapping_add(1);
            self.save_epoch
                .store(self.save_generation, std::sync::atomic::Ordering::Relaxed);
            self.save_due = Some(std::time::Instant::now() + std::time::Duration::from_millis(400));
        }
    }

    /// Take the snapshot a background save will serialise.
    ///
    /// The clone has no undo stack and no dirty regions, so its cost follows
    /// the document, not the evening's painting. Serialising the JSON takes
    /// about a hundred milliseconds on a large fog and is what used to block
    /// the UI after every stroke.
    pub fn begin_background_save(&mut self) -> Option<(PathBuf, MapDocument, u64)> {
        if self.save_in_flight {
            return None;
        }
        let path = self.session.clone()?;
        self.save_due = None;
        self.save_in_flight = true;
        Some((
            path,
            self.document.snapshot_for_save(),
            self.save_generation,
        ))
    }

    /// Record a background save's outcome.
    ///
    /// A newer edit during the write leaves the pill unsaved and the next
    /// deferred save will carry it; only the generation that was
    /// snapshotted may report the disk current.
    pub fn finish_background_save(&mut self, generation: u64, result: Result<(), String>) {
        self.save_in_flight = false;
        match result {
            Ok(()) => {
                if generation == self.save_generation {
                    self.save_error = false;
                    self.save_due = None;
                }
            }
            Err(error) => {
                eprintln!("planeweaver: could not save the fog: {error}");
                self.save_error = true;
            }
        }
    }

    /// Write the fog next to the map.
    ///
    /// The whole document is written, not only the fog, because the document
    /// is what a later version will have to migrate: the grid, the layers
    /// and the fog's own resolution all have to agree with the map they were
    /// painted on.
    pub fn save_session(&mut self) {
        // Cloned so the redraw below can take `&mut self` while the path is
        // still in hand.
        let Some(path) = self.session.clone() else {
            return;
        };
        // A manual save is newer than any background snapshot already
        // serialising; that writer checks the epoch before it writes.
        self.save_generation = self.save_generation.wrapping_add(1);
        self.save_epoch
            .store(self.save_generation, std::sync::atomic::Ordering::Relaxed);
        let serialize_started = std::time::Instant::now();
        let body = match pw_store::serialize_map(&self.document) {
            Ok(body) => body,
            Err(error) => {
                eprintln!("planeweaver: could not save the fog: {error}");
                self.save_due = None;
                self.save_error = true;
                return;
            }
        };
        let serialized = serialize_started.elapsed();
        let started = std::time::Instant::now();
        match std::fs::write(&path, body) {
            Ok(()) => {
                eprintln!(
                    "planeweaver: saved the fog to {} in {:.1} ms (serialised in {:.1} ms)",
                    path.display(),
                    started.elapsed().as_secs_f64() * 1000.0,
                    serialized.as_secs_f64() * 1000.0
                );
                self.save_due = None;
                self.save_error = false;
            }
            Err(error) => {
                eprintln!("planeweaver: could not save the fog: {error}");
                self.save_due = None;
                self.save_error = true;
            }
        }
        // The chrome reads the save error, so a finished write is a picture
        // change: the live pill's error must clear without waiting for the
        // next input event.
    }

    /// Serve the deferred save if it has come due.
    ///
    /// The shell calls this from the timer it wakes for a pending save, so
    /// the write happens on the same due time as any other.
    pub fn service_deferred_save(&mut self) {
        if self.save_due.is_some_and(|due| Instant::now() >= due) {
            self.save_due = None;
            self.save_session();
        }
    }

    /// When a deferred save is waiting, if one is.
    pub fn save_due_at(&self) -> Option<Instant> {
        self.save_due
    }
}

/// Where a map's fog is saved: next to the map, named after it.
pub fn session_path(map: &std::path::Path) -> PathBuf {
    let mut path = map.to_path_buf();
    let name = map
        .file_name()
        .map(|name| format!("{}.planeweaver.json", name.to_string_lossy()))
        .unwrap_or_else(|| "map.planeweaver.json".to_string());
    path.set_file_name(name);
    path
}

/// Restore the fog a previous run saved, if there is one.
///
/// The fog is taken from the saved document rather than merged with the
/// fresh one: the fresh one is fully shrouded, and shrouding everything is
/// not an edit anyone made.
pub fn load_session(document: &mut MapDocument, path: &std::path::Path) {
    load_session_with_progress(document, path, &mut |_| {})
}

/// Restore a session, reporting the read and the parse separately.
pub fn load_session_with_progress(
    document: &mut MapDocument,
    path: &std::path::Path,
    progress: &mut dyn FnMut(crate::LoadStage),
) {
    progress(crate::LoadStage::ReadingSession);
    let Ok(body) = std::fs::read_to_string(path) else {
        return;
    };
    progress(crate::LoadStage::ParsingSession);
    match pw_store::parse_map(&body) {
        Ok(saved) => {
            // The session is the same map's document: the map image was
            // rebuilt fresh, but the grid settings and the fog resolution a
            // DM chose are in the session. Adopt them when the image is the
            // same size. A session left over from a different map with the
            // same file name is not ours to apply.
            if saved.grid.map_width != document.grid.map_width
                || saved.grid.map_height != document.grid.map_height
            {
                eprintln!(
                    "planeweaver: the saved grid is {}x{} but this map is {}x{}; keeping the \
                     fresh document",
                    saved.grid.map_width,
                    saved.grid.map_height,
                    document.grid.map_width,
                    document.grid.map_height
                );
                return;
            }
            let mut grid = saved.grid;
            if grid.row_size == 0 {
                grid.row_size = grid.square_size;
            }
            document.grid = grid;
            document.fog = saved.fog;
            // The revision is what the published snapshot records, and what
            // the next edit must sort after. Keeping the fresh document's
            // zero would make a saved session look unpublished forever.
            document.revision = saved.revision;
            // The tokens come back too: a DM who put a token on the map
            // expects it to still be there tomorrow, and a token is as
            // much a part of the session as the fog is.
            document.tokens = saved.tokens;
            // So does what the players last saw. Dropping these made the
            // startup publish send the working state - including a stroke
            // saved mid-paint, and a token dragged but not published.
            // `None` is an older session and keeps the startup fallback.
            document.published_fog = saved.published_fog;
            document.published_tokens = saved.published_tokens;
            // A ping's mark is transient, but how this map draws one is
            // saved with it, like its grid: the same map draws the same
            // ring tomorrow and on another machine.
            document.ping = saved.ping;
            // The players' view is document state like the fog's
            // resolution: a frame the DM set once should be there
            // tomorrow, not reset to fit.
            // The stored field is an `f32`; an older session's angle is kept
            // as-is, folded into [0, 360), not rounded to a quarter turn.
            document.player_view = saved.player_view.map(|view| view.clamped());
            eprintln!(
                "planeweaver: restored the fog, {} tokens and the published snapshot from {}",
                document.tokens.len(),
                path.display()
            );
        }
        Err(error) => eprintln!("planeweaver: could not read {}: {error}", path.display()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Args, Tool};
    use pw_core::brush::BrushMode;
    use pw_core::Point;

    fn app() -> App {
        App::new_with_preferences(
            Args {
                image: None,
                grid: 70,
                maps: Vec::new(),
                player_view: false,
                player_window: false,
                token_image: None,
                list_displays: false,
                capture: None,
                dump: None,
                list_extensions: None,
            },
            None,
        )
    }

    #[test]
    fn a_change_is_saved_and_published_without_ctrl_s() {
        let directory =
            std::env::temp_dir().join(format!("planeweaver-autosave-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("a temporary directory");
        let path = directory.join("map.planeweaver.json");
        let mut app = app();
        app.session = Some(path.clone());
        assert_eq!(app.publish_state(), GlanceState::Live);

        // A real finished stroke: the change itself publishes, and it leaves
        // a due time for the writer with no Ctrl+S or `s`.
        app.set_tool(Tool::Reveal);
        app.cursor = Some(Point::new(350.0, 350.0));
        app.begin_stroke(BrushMode::Reveal);
        app.paint_to(Point::new(420.0, 380.0));
        app.end_stroke();

        assert_eq!(
            app.publish_state(),
            GlanceState::Live,
            "the change reached the players"
        );
        assert!(app.save_due.is_some(), "the write is automatic and pending");
        assert!(!app.save_error);

        let (path, document, generation) =
            app.begin_background_save().expect("a snapshot to write");
        assert!(app.save_in_flight);
        let body = pw_store::serialize_map(&document).expect("the session");
        std::fs::write(&path, body).expect("the session file");
        app.finish_background_save(generation, Ok(()));
        assert!(!app.save_in_flight);
        assert!(!app.save_error);
        assert!(app.save_due.is_none(), "the automatic write cleared it");
        assert!(path.exists());
        let saved = pw_store::parse_map(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(
            saved.fog.visible_count(),
            app.document.fog.visible_count(),
            "the file carries the change"
        );
        let _ = std::fs::remove_dir_all(&directory);
    }
}
