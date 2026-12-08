//! Tokens: the selection, the edits the panel applies, and the token tools.

use crate::*;

use pw_core::hlc::Hlc;
use pw_core::map::{AssetRef, MapDocument, Revision};
use pw_core::token::{Token, TokenColor, TokenSize};
use pw_core::Point;

/// The tokens the DM has selected.
///
/// One today, and a collection rather than an id because the next pass adds
/// Ctrl+click, copy and paste. Every property control already writes through
/// [`App::apply_token_edit`] for one id, and the panel edits
/// [`TokenSelection::primary`]; growing this type is the change multi-select
/// needs, not a second selection path.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TokenSelection {
    ids: Vec<uuid::Uuid>,
}

impl TokenSelection {
    /// The token the panel's single-value controls edit: the first, and
    /// today the only one.
    pub fn primary(&self) -> Option<uuid::Uuid> {
        self.ids.first().copied()
    }

    pub fn contains(&self, id: uuid::Uuid) -> bool {
        self.ids.contains(&id)
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    pub fn len(&self) -> usize {
        self.ids.len()
    }

    /// The selected ids, in the order they were selected.
    ///
    /// The first is [`TokenSelection::primary`]. Copy and delete walk this
    /// list so they act on exactly what the panel shows as selected.
    pub fn ids(&self) -> &[uuid::Uuid] {
        &self.ids
    }

    /// Replace the selection with a set of ids.
    pub fn select_many(&mut self, ids: impl IntoIterator<Item = uuid::Uuid>) {
        self.ids = ids.into_iter().collect();
    }

    pub fn clear(&mut self) {
        self.ids.clear();
    }

    /// Replace the selection with one token.
    pub fn select_only(&mut self, id: uuid::Uuid) {
        self.ids.clear();
        self.ids.push(id);
    }

    /// Add a token, or drop it when it is already selected.
    ///
    /// This is the gesture Ctrl+click will call. It is here now because a
    /// selection that cannot grow is the thing the next pass would have to
    /// replace, and a set with one member is still a set.
    pub fn toggle(&mut self, id: uuid::Uuid) {
        match self.ids.iter().position(|selected| *selected == id) {
            Some(index) => {
                self.ids.remove(index);
            }
            None => self.ids.push(id),
        }
    }

    /// Drop tokens that are no longer in the document.
    pub fn retain_existing(&mut self, document: &MapDocument) {
        self.ids
            .retain(|id| document.tokens.iter().any(|token| token.id == *id));
    }
}

/// One change the token panel asks for.
///
/// The panels collect an edit and apply it after laying out, so a control is
/// never reading and writing the token at the same time. Every field is one
/// of the model's own properties: there is no UI-only token state.
#[derive(Debug, Clone, PartialEq)]
pub enum TokenEdit {
    Size(TokenSize),
    Rotation(f32),
    Color(TokenColor),
    LabelColor(TokenColor),
    Locked(bool),
    VisibleToPlayers(bool),
    MovableByPlayers(bool),
}

impl App {
    /// Find the token images beside the map.
    ///
    /// The `tokens` directory beside the map, in the order a DM would
    /// list it: sorted, so the picker is stable between runs. A missing
    /// directory is not an error - most maps have no token art, and a
    /// marker is a perfectly good token.
    pub fn scan_token_images(&mut self) {
        let Some(directory) = self.map_directory.as_ref().map(|d| d.join("tokens")) else {
            self.token_images.clear();
            return;
        };
        let Ok(entries) = std::fs::read_dir(&directory) else {
            self.token_images.clear();
            return;
        };
        let mut names: Vec<String> = entries
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.path().is_file())
            .filter(|entry| {
                entry
                    .path()
                    .extension()
                    .map(|extension| {
                        matches!(
                            extension.to_string_lossy().to_lowercase().as_str(),
                            "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp"
                        )
                    })
                    .unwrap_or(false)
            })
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .collect();
        names.sort();
        let images: Vec<AssetRef> = names.into_iter().map(AssetRef::new).collect();
        // Reopening the panel rescans for a file the DM just copied in.
        self.token_images = images;

        // A `--token` the DM named on the command line is one of them: the
        // picker should start where the flag put it, not at the marker.
        if let Some(current) = self.token_asset.as_ref() {
            if let Some(index) = self.token_images.iter().position(|a| a == current) {
                self.token_image_index = index + 1;
            }
        }

        if !self.token_images.is_empty() {
            eprintln!(
                "planeweaver: {} token image(s) in {}",
                self.token_images.len(),
                directory.display()
            );
        }
    }

    /// Pick a token image by index: zero is the marker, then the images in
    /// [`App::token_images`] order.
    ///
    /// The gallery and the `t` key both come here, so a click and a keypress
    /// cannot pick differently.
    pub fn select_token_image(&mut self, index: usize) {
        let count = self.token_images.len() + 1;
        let index = index.min(count.saturating_sub(1));
        self.token_image_index = index;
        self.token_asset = if index == 0 {
            None
        } else {
            self.token_images.get(index - 1).cloned()
        };
        match self.token_asset.as_ref() {
            Some(asset) => eprintln!("planeweaver: token image: {}", asset.as_str()),
            None => eprintln!("planeweaver: token image: marker"),
        }
    }

    /// Pick the next token image, wrapping back to the marker.
    ///
    /// The marker is part of the cycle: index zero, so a DM can always get
    /// back to a plain disc without a flag or a file.
    pub fn cycle_token_image(&mut self) {
        if self.token_images.is_empty() {
            eprintln!("planeweaver: no token images beside the map");
            return;
        }
        let count = self.token_images.len() + 1;
        self.select_token_image((self.token_image_index + 1) % count);
    }

    /// Choose where placed and dragged tokens land on the grid.
    ///
    /// This is the application's placement mode, not document state, so it
    /// neither saves nor publishes. A token already on the map keeps the
    /// position it was given; the next placement or drag uses the new mode.
    pub fn set_token_snap(&mut self, snap: pw_core::token::TokenSnap) -> bool {
        if self.token_snap == snap {
            return false;
        }
        self.token_snap = snap;
        true
    }

    /// Put a token down at the cursor.
    ///
    /// The token snaps to the grid in the mode the Tokens panel shows: a
    /// cell's centre (the default) or the nearest grid vertex. The token's
    /// image is the one the DM chose; a token with no image is a marker,
    /// which is drawn as a plain disc.
    pub fn place_token(&mut self) {
        let Some(cursor) = self.cursor else {
            return;
        };
        let position = self.snap(cursor);
        let token = Token::new(
            uuid::Uuid::new_v4(),
            position,
            pw_core::token::TokenSize::from_pixels(self.default_token_size, &self.document.grid),
        );
        let mut token = token;
        token.image = self.token_asset.clone();
        if token.image.is_none() {
            token.kind = pw_core::token::TokenKind::Marker;
        }
        let id = token.id;
        self.document.tokens.push(token);
        let at = Hlc::new(self.next_stamp(), 0, [0; 16]);
        self.document.touch(at);
        // Placing a token is one gesture and one step. Placing three in a
        // row is three: a click is not a stream.
        self.record_token_step(crate::history::TokenStep::Added { ids: vec![id] });
        // A token is document state the players draw. Coalesce a burst of
        // placements rather than rebuild their scene per press.
        self.request_publish();
        self.schedule_save();
    }

    /// Move one token to a point, snapped by the current placement mode.
    ///
    /// The Select tool reaches this with the index it grabbed at the press.
    /// The token's rotated footprint is still what was hit; this only
    /// chooses the point inside it. It stamps one document edit per motion
    /// and leaves the players' published copy alone until the next publish.
    pub(crate) fn move_token_at(&mut self, index: usize, point: Point) {
        let position = self.snap(point);
        let Some(token) = self.document.tokens.get_mut(index) else {
            return;
        };
        if token.position == position {
            return;
        }
        token.position = position;
        let at = Hlc::new(self.next_stamp(), 0, [0; 16]);
        self.document.touch(at);
        // The player window draws the published tokens, which do not move
        // until the next publish; only the DM's picture changes here.
    }

    /// Select one token: the one the panel's controls edit.
    ///
    /// The selection is what a click on a token and a click on its row both
    /// set, so the panel cannot disagree with the map about what is
    /// selected.
    pub fn select_token(&mut self, id: uuid::Uuid) {
        let Some(token) = self.document.tokens.iter().find(|token| token.id == id) else {
            return;
        };
        self.token_selection.select_only(id);
        self.token_label_draft = token.label.clone();
    }

    /// Rename a token through the document's revision rules.
    ///
    /// The label belongs to the token, so the token's revision moves as well
    /// as the document's. The players' published copy is deliberately not
    /// touched: a label is document state like a token's position, and the
    /// projector shows it only after the next publish.
    pub fn set_token_label(&mut self, id: uuid::Uuid, label: String) -> bool {
        let Some(index) = self.document.tokens.iter().position(|token| token.id == id) else {
            return false;
        };
        if self.document.tokens[index].label == label {
            return false;
        }
        let before = self.document.tokens[index].clone();
        let at = Hlc::new(self.next_stamp(), 0, [0; 16]);
        let token = &mut self.document.tokens[index];
        token.label = label;
        token.revision = Revision {
            hlc: at,
            counter: token.revision.counter + 1,
        };
        self.document.touch(at);
        // A label is typed one key at a time; the history coalesces the
        // stream into one step, so Ctrl+Z takes the word back whole.
        self.record_token_edit(id, crate::history::EditKind::Label, before);
        // The player window draws the published-token snapshot. A label is
        // typed one key at a time, so debounce the publish instead of
        // rebuilding their scene per keystroke.
        self.request_publish();
        self.schedule_save();
        true
    }

    /// Change any token property the panel owns.
    ///
    /// Every setter below funnels through this one path: find the token,
    /// apply the change only if it changes something, stamp the token's own
    /// revision and the document's, and ask for a DM frame. The players'
    /// published copy is deliberately untouched, as with the label: token
    /// properties are document state and the projector shows them after the
    /// next publish.
    fn edit_token(
        &mut self,
        id: uuid::Uuid,
        kind: crate::history::EditKind,
        edit: impl FnOnce(&mut Token) -> bool,
    ) -> bool {
        let Some(index) = self.document.tokens.iter().position(|token| token.id == id) else {
            return false;
        };
        let before = self.document.tokens[index].clone();
        let at = Hlc::new(self.next_stamp(), 0, [0; 16]);
        let token = &mut self.document.tokens[index];
        if !edit(token) {
            return false;
        }
        token.revision = Revision {
            hlc: at,
            counter: token.revision.counter + 1,
        };
        self.document.touch(at);
        // A slider or a colour picker reports a stream; the history keeps
        // one step for it. A preset and the field are the same property, so
        // they coalesce with each other too.
        self.record_token_edit(id, kind, before);
        // Panel edits (size, rotation, colour, lock, visibility) arrive as
        // a stream while the DM drags a slider or types; one publish after
        // the burst is one players' render.
        self.request_publish();
        self.schedule_save();
        true
    }

    /// Apply one panel edit to a token.
    pub fn apply_token_edit(&mut self, id: uuid::Uuid, edit: TokenEdit) -> bool {
        let kind = edit.kind();
        self.edit_token(id, kind, |token| match edit {
            TokenEdit::Size(size) => {
                let changed = (token.size.cells - size.cells).abs() > f32::EPSILON;
                token.size = size;
                changed
            }
            TokenEdit::Rotation(degrees) => {
                let before = token.rotation;
                token.set_rotation(degrees);
                (token.rotation - before).abs() > f32::EPSILON
            }
            TokenEdit::Color(color) => {
                let changed = token.color != color;
                token.color = color;
                changed
            }
            TokenEdit::LabelColor(color) => {
                let changed = token.label_color != color;
                token.label_color = color;
                changed
            }
            TokenEdit::Locked(locked) => {
                let changed = token.locked != locked;
                token.locked = locked;
                changed
            }
            TokenEdit::VisibleToPlayers(visible) => {
                let changed = token.visible_to_players != visible;
                token.visible_to_players = visible;
                changed
            }
            TokenEdit::MovableByPlayers(movable) => {
                let changed = token.movable_by_players != movable;
                token.movable_by_players = movable;
                changed
            }
        })
    }

    /// The token's size, in grid cells.
    pub fn set_token_size(&mut self, id: uuid::Uuid, size: TokenSize) -> bool {
        self.apply_token_edit(id, TokenEdit::Size(size))
    }

    /// The token's rotation, clockwise in degrees.
    pub fn set_token_rotation(&mut self, id: uuid::Uuid, degrees: f32) -> bool {
        self.apply_token_edit(id, TokenEdit::Rotation(degrees))
    }

    pub fn set_token_color(&mut self, id: uuid::Uuid, color: TokenColor) -> bool {
        self.apply_token_edit(id, TokenEdit::Color(color))
    }

    pub fn set_token_label_color(&mut self, id: uuid::Uuid, color: TokenColor) -> bool {
        self.apply_token_edit(id, TokenEdit::LabelColor(color))
    }

    /// Lock or unlock the token's position.
    ///
    /// A locked token stays selectable and its panel stays usable; it just
    /// cannot be picked up.
    pub fn set_token_locked(&mut self, id: uuid::Uuid, locked: bool) -> bool {
        self.apply_token_edit(id, TokenEdit::Locked(locked))
    }

    /// Show or hide the token from the players.
    pub fn set_token_visible_to_players(&mut self, id: uuid::Uuid, visible: bool) -> bool {
        self.apply_token_edit(id, TokenEdit::VisibleToPlayers(visible))
    }

    /// Allow or refuse the players moving the token themselves.
    ///
    /// The model still requires the token to be visible to them: an
    /// invisible token is not theirs to move whatever this flag says.
    pub fn set_token_movable_by_players(&mut self, id: uuid::Uuid, movable: bool) -> bool {
        self.apply_token_edit(id, TokenEdit::MovableByPlayers(movable))
    }
}

impl App {
    /// The index of the topmost token under a point, if there is one.
    ///
    /// The model owns the hit test: the token's **rotated** footprint, not
    /// its unrotated box. A hidden token is still hit — the DM has to be
    /// able to select what they cannot show — and a locked one is hit too:
    /// selection is not movement. [`Token::can_pick_up`] is the separate
    /// question the drag path asks.
    pub(crate) fn token_at(&self, point: Point) -> Option<usize> {
        self.document
            .tokens
            .iter()
            .rposition(|token| token.contains(point, &self.document.grid))
    }

    /// Snap a point to the grid in the current placement mode.
    ///
    /// Cell centres are the original's behaviour and the default; grid
    /// vertices put the token where the grid lines cross. A point outside
    /// the grid is left alone: there is no cell or vertex to snap it to.
    pub(crate) fn snap(&self, point: Point) -> Point {
        self.token_snap.snap(point, &self.document.grid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Args, Tool};
    use pw_core::token::TokenSnap;

    fn app() -> App {
        App::new(Args {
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
        })
    }

    fn place_at(app: &mut App, x: f32, y: f32) {
        app.set_tool(Tool::Token);
        app.cursor = Some(Point::new(x, y));
        app.begin_tool();
    }

    #[test]
    fn placement_defaults_to_the_cell_centre() {
        let mut app = app();
        assert_eq!(app.token_snap, TokenSnap::CellCentre);
        // 341,341 is in the cell that spans 280..350, so its middle is 315.
        place_at(&mut app, 341.0, 341.0);
        assert_eq!(
            app.document.tokens.last().expect("the new token").position,
            Point::new(315.0, 315.0)
        );
    }

    #[test]
    fn vertex_mode_places_and_drags_to_grid_vertices() {
        let mut app = app();
        assert!(app.set_token_snap(TokenSnap::GridVertex));

        place_at(&mut app, 341.0, 341.0);
        assert_eq!(
            app.document.tokens.last().expect("the new token").position,
            Point::new(350.0, 350.0),
            "the nearest crossing"
        );

        // The same token, dragged near the next crossing, lands on it.
        app.move_token_at(0, Point::new(419.0, 419.0));
        assert_eq!(app.document.tokens[0].position, Point::new(420.0, 420.0));
    }

    #[test]
    fn switching_the_placement_mode_is_a_toggle_that_leaves_tokens_alone() {
        let mut app = app();
        place_at(&mut app, 341.0, 341.0);
        let position = app.document.tokens[0].position;
        let revision = app.document.revision.counter;

        assert!(app.set_token_snap(TokenSnap::GridVertex));
        assert_eq!(app.token_snap, TokenSnap::GridVertex);
        assert_eq!(
            app.document.tokens[0].position, position,
            "an existing token is not moved"
        );
        assert_eq!(app.document.revision.counter, revision);

        assert!(!app.set_token_snap(TokenSnap::GridVertex));
        assert!(app.set_token_snap(TokenSnap::CellCentre));
        assert_eq!(app.token_snap, TokenSnap::CellCentre);
    }

    #[test]
    fn a_vertex_position_round_trips_through_the_session_file() {
        let mut app = app();
        assert!(app.set_token_snap(TokenSnap::GridVertex));
        place_at(&mut app, 341.0, 341.0);
        let vertex = app.document.tokens[0].position;
        assert_eq!(vertex, Point::new(350.0, 350.0));

        let body = pw_store::serialize_map(&app.document).expect("the session");
        let loaded = pw_store::parse_map(&body).expect("the session back");
        assert_eq!(loaded.tokens[0].position, vertex);
    }

    #[test]
    fn an_old_position_is_not_rewritten_by_the_session() {
        // A position saved before placement modes existed is an ordinary
        // map-image point. Loading it must not snap it again.
        let mut app = app();
        app.document.tokens.push(Token::new(
            uuid::Uuid::new_v4(),
            Point::new(123.25, 456.75),
            TokenSize::ONE,
        ));
        let body = pw_store::serialize_map(&app.document).expect("the session");
        let loaded = pw_store::parse_map(&body).expect("the session back");
        assert_eq!(loaded.tokens[0].position, Point::new(123.25, 456.75));
    }
}
