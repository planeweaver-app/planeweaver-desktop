//! Publishing the working fog and tokens as the players' copy, and undo.

use crate::*;

use pw_core::hlc::Hlc;

impl App {
    /// The key the players' window redraws on.
    ///
    /// It moves only when the snapshot the players draw moves, never for a
    /// change to the DM's camera, tool or work in progress.
    pub fn players_revision(&self) -> u64 {
        self.players_revision
    }

    /// Everything that can change the players' picture.
    ///
    /// The published revision alone is not enough: a ping or a shared
    /// measurement is transient view state that reaches the players' window
    /// without editing or publishing the document. The players' window
    /// compares this pair, so it redraws for a ping and still stays idle
    /// when the DM moves their own camera.
    pub fn player_frame_key(&self) -> PlayersFrameKey {
        PlayersFrameKey {
            published: self.players_revision,
            transient: self.transient_revision,
            presentation: self.presentation_revision,
            sound: self.sound_revision,
        }
    }

    pub(crate) fn note_players_changed(&mut self) {
        self.players_revision = self.players_revision.wrapping_add(1);
    }

    /// Publish once the edits have been quiet for a moment.
    ///
    /// This is for the edits that arrive as a stream: a token's label is
    /// typed one key at a time and a colour picker reports every shade the
    /// pointer crosses. Publishing each one would make the players' window
    /// build a whole scene, read it back and upload a full image per
    /// keystroke. Every request pushes the due time forward, so a burst
    /// becomes one publish.
    ///
    /// A finished stroke, a finished token drag, an undo and a grid or fog
    /// setting are each a single decision and publish at once; they are
    /// not streams.
    pub(crate) fn request_publish(&mut self) {
        self.publish_due = Some(std::time::Instant::now() + std::time::Duration::from_millis(120));
    }

    /// When a debounced publish is due, if one is.
    pub fn publish_due_at(&self) -> Option<std::time::Instant> {
        self.publish_due
    }

    /// Publish if the debounce has elapsed. The shell calls this from the
    /// timer it wakes for a pending save or publish.
    pub fn service_deferred_publish(&mut self) {
        if self
            .publish_due
            .is_some_and(|due| std::time::Instant::now() >= due)
        {
            self.publish_due = None;
            self.publish_to_players();
        }
    }

    /// Publish now, cancelling a pending debounced publish.
    pub fn flush_publish(&mut self) {
        self.publish_due = None;
        self.publish_to_players();
    }

    /// Build the players' copy for a document that has just been loaded.
    ///
    /// A restored session already carries what the players last saw: the
    /// published fog and the published tokens. Materialise those rather
    /// than publishing the working document, or a save mid-stroke (or a
    /// token dragged but not published) would reach the players on the
    /// next start.
    ///
    /// A session with no published fog - a brand-new map, or a file
    /// written before the snapshot existed - keeps the old rule: publish
    /// the working state once at startup.
    pub fn prepare_player_document(&mut self) {
        self.player_document = self.document.clone();
        let Some(published) = self.document.published_fog().cloned() else {
            self.publish_to_players();
            if !self.player_window {
                // `publish_to_players` skips the materialised copy when
                // there is no projector to show it. The copy is still the
                // players' state, and here it is exactly the working one.
                self.player_document = self.document.clone();
            }
            return;
        };
        // Rebuild the player fog whole: a new map or a fresh load has no
        // previous published grid to patch, and `from_published` marks the
        // whole texture dirty for the renderer.
        self.player_document.fog = pw_core::fog::FogGrid::from_published(&published);
        self.player_document.published_fog = Some(published);
        if let Some(tokens) = self.document.published_tokens.clone() {
            self.player_document.tokens = tokens;
        }
        // A session from before token snapshots existed has its published
        // fog but no published tokens. The old startup rule was to publish
        // the working tokens, and there is nothing better to recover.
        self.note_players_changed();
    }

    /// Publish the working fog and tokens as the players' copy.
    ///
    /// The document keeps one grid and a published-revision marker; this
    /// replaces the materialised snapshot the player window draws. Both
    /// windows then redraw: the DM sees their own fog at half opacity, the
    /// players see the published one opaque.
    ///
    /// The desktop fork publishes when a stroke ends, so a drag never
    /// reaches the players halfway through.
    pub fn publish_to_players(&mut self) {
        self.publish_due = None;
        self.document.publish_fog();
        self.document.publish_tokens();
        // A single-screen session with no window and no cast has no player
        // view to keep in step, and a document can be tens of megabytes of
        // fog: do not copy it on every stroke for a picture nobody is
        // showing. A cast counts as a picture: the DM's own Players preview
        // must stay current while the television is fed from the session.
        self.player_document.tokens = self.document.tokens.clone();
        self.note_players_changed();
        if !self.player_window && !self.share.cast_alive {
            return;
        }
        // The player view draws the **published** fog, not the working
        // one. A clone of the document would carry the DM's working fog,
        // and painting after a publish would then reach the players -
        // which is exactly what the two copies exist to prevent.
        let Some(snapshot) = self.document.published_fog().cloned() else {
            return;
        };
        // Apply the new snapshot to the grid that already holds the
        // previous one, rewriting only the cells that differ. Rebuilding
        // sixteen million cells at every stroke end took three quarters of
        // a second; a room repainted changes a few thousand.
        match self.player_document.published_fog.as_ref() {
            Some(previous) => {
                self.player_document
                    .fog
                    .apply_published(previous, &snapshot);
            }
            None => {
                self.player_document.fog = pw_core::fog::FogGrid::from_published(&snapshot);
            }
        }
        self.player_document.published_fog = Some(snapshot);
        // The dirty region the snapshot marked is the player renderer's
        // to-do list. It is cleared by the player frame that uploads it,
        // never here: clearing it here was why a second publish never
        // reached the projector.
    }

    /// Undo the last thing the DM did, fog or tokens.
    ///
    /// There is one Ctrl+Z and one history, so the answer is the last step
    /// in the order it happened, not the last step in one domain. The
    /// history and the reason it marks fog steps rather than copying their
    /// inverses are in the `history` module.
    ///
    /// Both domains undo the same way: as a **new edit** carrying a later
    /// timestamp, not as the removal of an old one. That is what makes the
    /// undo survive a merge — it wins against the edit it undoes, so the
    /// fog stays undone and a restored token is not overwritten by the
    /// stale state it replaced.
    ///
    /// An undo edits the document, so it moves the revision, runs the same
    /// publish and the same deferred save as the edit it reverses. It does
    /// not touch a token's stream that is still typing: the stream is
    /// sealed first, so one Ctrl+Z takes the whole word back.
    pub fn undo(&mut self) {
        // A gesture that is still under the pointer is not a step yet, and
        // taking an older step while it runs would leave the two out of
        // order (or remove the token the drag is holding). The release
        // commits it, and the next Ctrl+Z takes it.
        if self.painting.is_some() || self.select_drag.is_some() {
            return;
        }
        // A label or a colour picker that is still streaming is one edit in
        // progress. Seal it before taking a step, or the undo would leave
        // half of it in the stack and take the other half back.
        self.seal_token_edit();
        // Fog inverses recorded by a driver hook that never went through a
        // gesture are not the DM's steps and are not taken.
        let Some(step) = self.history.pop() else {
            return;
        };
        self.stamp += 1;
        let at = Hlc::new(self.stamp, 0, [0; 16]);
        let changed = match step {
            crate::history::Step::Fog { entries } => {
                let mut changed = 0;
                // A stroke can cover several inverses; the step is the whole
                // stroke, so it pops them in the order they were recorded.
                for _ in 0..entries {
                    changed += self.document.fog.undo(at);
                }
                changed
            }
            crate::history::Step::Token(edit) => usize::from(self.apply_token_step(*edit, at)),
        };
        if changed == 0 {
            return;
        }
        self.document.touch(at);
        self.publish_to_players();
        self.schedule_save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Args, Tool};
    use pw_core::player_view::PlayerView;
    use pw_core::projection::Camera;
    use pw_core::Point;

    /// An app with no window and a camera parked on the sample map.
    fn app() -> App {
        let mut app = App::new_with_preferences(
            Args {
                image: None,
                grid: 70,
                maps: Vec::new(),
                player_view: false,
                player_window: true,
                token_image: None,
                list_displays: false,
                capture: None,
                dump: None,
                list_extensions: None,
            },
            None,
        );
        app.camera = Camera {
            center: Point::new(350.0, 350.0),
            zoom: 1.0,
        };
        app.cursor = Some(Point::new(350.0, 350.0));
        app
    }

    #[test]
    fn camera_moves_do_not_move_the_players_key() {
        let mut app = app();
        let before = app.players_revision();

        app.pan_by_screen(120.0, -40.0);
        app.zoom(1.25);
        // The shell's `fit_at` is exactly this pair of camera fields.
        app.camera.zoom = app.fit_zoom(1280.0, 720.0);
        app.camera.center = Point::new(100.0, 200.0);

        // A Select drag on empty map is a pan of the DM's camera.
        app.set_tool(Tool::Select);
        app.cursor = Some(Point::new(350.0, 350.0));
        app.begin_tool();
        app.update_select_drag(Point::new(450.0, 420.0));
        app.end_select_drag();

        assert_eq!(
            app.players_revision(),
            before,
            "the players have their own camera; a DM pan, zoom, fit or selection pan must not move it"
        );
    }

    #[test]
    fn a_share_action_does_not_publish_or_move_the_players_key() {
        // The players' window redraws on `players_revision`. Opening and
        // closing Share, or moving the DM's camera while it is open, must not
        // increment it: automatic publishing is for document edits, not for
        // the Share picker or a camera path.
        let mut app = app();
        let before = app.players_revision();
        app.open_share();
        assert_eq!(
            app.players_revision(),
            before,
            "opening Share must not publish or move the players' key"
        );
        app.close_share();
        app.open_share();
        app.pan_by_screen(120.0, -40.0);
        app.zoom(1.25);
        assert_eq!(
            app.players_revision(),
            before,
            "a camera move with Share open must not re-render the players"
        );
    }

    #[test]
    fn a_stroke_publishes_and_undo_moves_the_key() {
        let mut app = app();
        app.set_tool(Tool::Reveal);
        app.cursor = Some(Point::new(350.0, 350.0));
        let before = app.players_revision();
        assert_eq!(app.publish_state(), GlanceState::Live);

        app.begin_tool();
        app.paint_to(Point::new(420.0, 380.0));
        assert_eq!(
            app.players_revision(),
            before,
            "a stroke in progress is not published"
        );
        assert_eq!(
            app.publish_state(),
            GlanceState::Stale,
            "the working fog is ahead of the players while the stroke is down"
        );

        app.end_stroke();
        let published = app.players_revision();
        assert_ne!(published, before, "the stroke end publishes");
        assert_eq!(
            app.publish_state(),
            GlanceState::Live,
            "a finished stroke is live with no Ctrl+S"
        );

        app.undo();
        assert_ne!(
            app.players_revision(),
            published,
            "undo is a new publish, not a removal"
        );
        assert_eq!(
            app.publish_state(),
            GlanceState::Live,
            "an undo is live with no Ctrl+S"
        );
    }

    #[test]
    fn a_finished_token_drag_leaves_the_players_live() {
        let mut app = app();
        // Put a token down and let the debounced placement publish.
        app.set_tool(Tool::Token);
        app.cursor = Some(Point::new(350.0, 350.0));
        app.begin_tool();
        app.flush_publish();
        assert_eq!(app.publish_state(), GlanceState::Live);
        let id = app.document.tokens[0].id;
        let start = app.document.tokens[0].position;

        // The Select tool grabs it and drags it. No motion publishes.
        app.set_tool(Tool::Select);
        app.cursor = Some(start);
        app.begin_tool();
        let moved = Point::new(start.x + 40.0, start.y + 30.0);
        app.update_select_drag(moved);
        assert_eq!(
            app.publish_state(),
            GlanceState::Stale,
            "a token drag is work in progress"
        );
        assert_eq!(app.document.tokens[0].id, id);

        app.end_select_drag();
        assert_eq!(
            app.publish_state(),
            GlanceState::Live,
            "lifting the token publishes it with no Ctrl+S"
        );
        assert_ne!(app.document.tokens[0].position, start);
    }

    #[test]
    fn a_token_label_is_published_after_its_debounce() {
        let mut app = app();
        app.set_tool(Tool::Token);
        app.cursor = Some(Point::new(350.0, 350.0));
        app.begin_tool();
        app.flush_publish();
        let id = app.document.tokens[0].id;
        assert_eq!(app.publish_state(), GlanceState::Live);

        assert!(app.set_token_label(id, "Goblin".to_string()));
        assert_eq!(
            app.publish_state(),
            GlanceState::Stale,
            "the label moved the document ahead of the published copy"
        );

        // The shell services the debounce on its timer. Wait for it here
        // rather than reaching into the private due time.
        std::thread::sleep(std::time::Duration::from_millis(140));
        app.service_deferred_publish();
        assert_eq!(
            app.publish_state(),
            GlanceState::Live,
            "a typed label publishes itself, with no Ctrl+S"
        );
    }

    #[test]
    fn a_grid_change_leaves_the_players_live() {
        let mut app = app();
        assert!(app.set_grid_visibility(!app.document.grid.show_to_dm, true));
        assert_eq!(
            app.publish_state(),
            GlanceState::Live,
            "a grid change publishes as one decision, with no Ctrl+S"
        );
    }

    #[test]
    fn a_token_is_published_by_a_publish_not_by_placing_it() {
        let mut app = app();
        app.set_tool(Tool::Token);
        app.cursor = Some(Point::new(350.0, 350.0));
        let before = app.players_revision();

        app.begin_tool();
        assert_eq!(
            app.players_revision(),
            before,
            "placing a token edits the working copy, not the published one"
        );

        app.publish_to_players();
        assert_ne!(app.players_revision(), before, "a publish moves the key");
    }

    #[test]
    fn a_map_load_and_a_players_viewport_move_the_key() {
        let mut app = app();
        let before = app.players_revision();
        app.prepare_player_document();
        let loaded = app.players_revision();
        assert_ne!(loaded, before, "a loaded map replaces the players' copy");

        let (width, height) = app.document.size();
        app.commit_player_view(PlayerView::new(
            Point::new(width / 2.0, height / 2.0),
            1.5,
            0.0,
        ));
        assert_ne!(
            app.players_revision(),
            loaded,
            "moving the players' viewport moves the players' camera"
        );
    }

    #[test]
    fn a_grid_change_moves_the_key() {
        let mut app = app();
        let before = app.players_revision();
        assert!(app.set_grid_visibility(!app.document.grid.show_to_dm, true));
        assert_ne!(
            app.players_revision(),
            before,
            "the players draw the grid, so a grid change is their picture changing"
        );
    }
}
