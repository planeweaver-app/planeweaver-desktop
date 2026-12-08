//! The selection tool: drag, click, copy, paste, duplicate and delete tokens.
//!
//! The Select tool is a mode like any other tool, but its gestures are not a
//! single press action: a press on a token may become a drag, and a press on
//! empty map may become a pan. What the press grabbed is decided at the
//! moment it happens; whether it was a click is decided when the pointer is
//! released.

use crate::*;

use pw_core::hlc::Hlc;
use pw_core::map::Revision;
use pw_core::token::{Token, TokenViewer};
use pw_core::Point;
use uuid::Uuid;

/// How far the pointer has to move, in screen pixels, before a press is a
/// drag rather than a click. It is converted to map pixels through the
/// camera's zoom, so the gesture feels the same at every zoom.
const DRAG_THRESHOLD_SCREEN_PX: f32 = 3.0;

/// How far each paste moves the copied tokens, in grid cells.
const PASTE_OFFSET_CELLS: f32 = 1.0;

/// What a Select-tool press grabbed at the moment the pointer went down.
#[derive(Debug, Clone, Copy)]
enum SelectionGrab {
    /// Empty map: the drag pans the camera.
    Pan,
    /// A token: the drag moves that token, never the map.
    Token {
        index: usize,
        id: Uuid,
        /// A locked token is still selected, but it is never moved.
        movable: bool,
    },
}

/// A Select-tool drag from the press to the release.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SelectDrag {
    grab: SelectionGrab,
    /// The map point the press landed on.
    start: Point,
    /// The screen point the pointer was last at, for a pan.
    ///
    /// A pan is measured on the screen, not in map pixels: the map point
    /// under a stationary pointer changes as the camera moves, so a delta of
    /// map points would lag the pointer by one report and, before the fix,
    /// moved the camera the wrong way.
    last_screen: Point,
    /// The distance, in map pixels, at which this press becomes a drag.
    threshold: f32,
    /// Whether the pointer has moved far enough to be a drag.
    moved: bool,
    /// Whether Ctrl was held when the press happened.
    control: bool,
}

/// The tokens Ctrl+C copied.
#[derive(Debug, Clone, Default)]
pub(crate) struct TokenClipboard {
    tokens: Vec<Token>,
    /// How many times this copy has been pasted. Each paste steps one cell
    /// further, so repeated pastes do not pile up in one place.
    pastes: usize,
}

/// Which entries the token context menu shows.
///
/// The application decides what applies; the shell only draws and disables.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelectionMenu {
    pub copy: bool,
    pub paste: bool,
    pub duplicate: bool,
    pub delete: bool,
}

/// One command from the token context menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionAction {
    Copy,
    Paste,
    Duplicate,
    Delete,
}

impl App {
    /// Begin the Select tool's gesture at the cursor.
    ///
    /// The token under the pointer is recorded now, because by the time the
    /// drag ends the pointer has left it. A press on empty map records a pan
    /// instead, so a token that happens to be under the pointer later in the
    /// drag is never grabbed by a pan.
    pub(crate) fn begin_select(&mut self) {
        // A pointer gesture ends any panel edit stream: typing a label and
        // then grabbing the token are two things the DM did.
        self.seal_token_edit();
        let Some(cursor) = self.cursor else {
            return;
        };
        let threshold = DRAG_THRESHOLD_SCREEN_PX / self.camera.zoom.max(0.02);
        let grab = match self.token_at(cursor) {
            Some(index) => {
                let token = &self.document.tokens[index];
                SelectionGrab::Token {
                    index,
                    id: token.id,
                    movable: token.can_pick_up(
                        cursor,
                        &self.document.grid,
                        TokenViewer::DungeonMaster,
                    ),
                }
            }
            None => SelectionGrab::Pan,
        };
        // A drag moves the token once per pointer report; the undo step is
        // the gesture, so its "before" is the token at the press.
        self.drag_before = match grab {
            SelectionGrab::Token {
                index,
                movable: true,
                ..
            } => self.document.tokens.get(index).cloned(),
            _ => None,
        };
        self.select_drag = Some(SelectDrag {
            grab,
            start: cursor,
            last_screen: self.screen_position(cursor),
            threshold,
            moved: false,
            control: self.modifiers.control,
        });
    }

    /// Continue the Select tool's gesture to a map point.
    ///
    /// Returns whether the gesture moved the camera, which is the one thing
    /// the players' window has to redraw for.
    pub fn update_select_drag(&mut self, point: Point) -> bool {
        let Some(mut drag) = self.select_drag else {
            return false;
        };
        let dx = point.x - drag.start.x;
        let dy = point.y - drag.start.y;
        if !drag.moved && (dx * dx + dy * dy).sqrt() >= drag.threshold {
            drag.moved = true;
            // A token that was not already selected becomes the selection
            // when the drag actually starts. If it is already part of a
            // multi-selection, the drag keeps that selection: grabbing one
            // member is not the same as replacing the set.
            if let SelectionGrab::Token { id, .. } = drag.grab {
                if !self.token_selection.contains(id) {
                    self.select_token(id);
                }
            }
        }
        let mut panned = false;
        if drag.moved {
            match drag.grab {
                SelectionGrab::Pan => {
                    // The camera is moved by the pointer's **screen**
                    // movement, so the grabbed map point stays under the
                    // pointer. `pan_by_screen` subtracts: the content moves
                    // with the pointer while the camera moves against it.
                    let screen = self.screen_position(point);
                    self.pan_by_screen(
                        screen.x - drag.last_screen.x,
                        screen.y - drag.last_screen.y,
                    );
                    drag.last_screen = screen;
                    panned = true;
                }
                SelectionGrab::Token { index, movable, .. } => {
                    if movable && index < self.document.tokens.len() {
                        self.move_token_at(index, point);
                    }
                }
            }
        }
        self.select_drag = Some(drag);
        panned
    }

    /// End the Select tool's gesture.
    ///
    /// A press that never became a drag is a click: on a token it selects
    /// (or, with Ctrl, toggles) and on empty map it clears the selection.
    /// Returns whether the drag moved the camera.
    pub fn end_select_drag(&mut self) -> bool {
        let Some(drag) = self.select_drag.take() else {
            return false;
        };
        let mut panned = false;
        match drag.grab {
            SelectionGrab::Pan => {
                if drag.moved {
                    panned = true;
                } else {
                    self.clear_selection();
                }
            }
            SelectionGrab::Token { id, movable, .. } => {
                if drag.moved {
                    if movable {
                        // The motions were the work; the release is the
                        // step. One drag is one Ctrl+Z, not one per report.
                        if let Some(before) = self.drag_before.take() {
                            if let Some(after) = self
                                .document
                                .tokens
                                .iter()
                                .find(|token| token.id == id)
                                .cloned()
                            {
                                if after != before {
                                    self.record_token_step(crate::history::TokenStep::Changed {
                                        id,
                                        before: Box::new(before),
                                        after: Box::new(after),
                                    });
                                }
                            }
                        }
                        // The token was moved; publish the finished drag so
                        // the players' picture and the pill follow, and save
                        // the deferred edit. The motions themselves never
                        // published: one players' render per drag, not per
                        // pointer report.
                        self.publish_to_players();
                        self.schedule_save();
                    }
                } else if drag.control {
                    self.drag_before = None;
                    self.token_selection.toggle(id);
                    self.sync_selection_draft();
                } else {
                    self.drag_before = None;
                    self.select_token(id);
                }
            }
        }
        // A pan grabs no token; nothing may leak into the next gesture.
        if !matches!(drag.grab, SelectionGrab::Token { .. }) {
            self.drag_before = None;
        }
        panned
    }

    /// Whether a Select-tool drag is in progress.
    pub fn dragging_selection(&self) -> bool {
        self.select_drag.is_some()
    }

    /// Delete every selected token in one document change and one undo
    /// step.
    ///
    /// The tokens are kept with the index they occupied: undo puts them
    /// back where they were, not merely back, so the draw order is restored
    /// too.
    pub fn delete_selected_tokens(&mut self) -> bool {
        if self.token_selection.is_empty() {
            return false;
        }
        self.seal_token_edit();
        let ids: Vec<Uuid> = self.token_selection.ids().to_vec();
        let mut removed: Vec<(usize, Token)> = Vec::new();
        let mut index = 0usize;
        self.document.tokens.retain(|token| {
            let keep = !ids.contains(&token.id);
            if !keep {
                removed.push((index, token.clone()));
            }
            index += 1;
            keep
        });
        if removed.is_empty() {
            return false;
        }
        let at = Hlc::new(self.next_stamp(), 0, [0; 16]);
        self.document.touch(at);
        self.record_token_step(crate::history::TokenStep::Removed { tokens: removed });
        self.clear_selection();
        self.request_publish();
        self.schedule_save();
        true
    }

    /// Copy the selected tokens into the application's clipboard.
    pub fn copy_selected_tokens(&mut self) -> bool {
        let tokens: Vec<Token> = self
            .document
            .tokens
            .iter()
            .filter(|token| self.token_selection.contains(token.id))
            .cloned()
            .collect();
        if tokens.is_empty() {
            return false;
        }
        self.token_clipboard = TokenClipboard { tokens, pastes: 0 };
        true
    }

    /// Paste the clipboard with new token ids, offset one cell per paste.
    ///
    /// The copies are snapped to the grid after the offset, so their centres
    /// are cell centres like every other token's. The paste selects the new
    /// copies: the next gesture is naturally about what was just placed.
    pub fn paste_tokens(&mut self) -> bool {
        if self.token_clipboard.tokens.is_empty() {
            return false;
        }
        self.token_clipboard.pastes += 1;
        let offset = PASTE_OFFSET_CELLS
            * self.token_clipboard.pastes as f32
            * self.document.grid.square_size.max(1) as f32;
        let sources = self.token_clipboard.tokens.clone();
        let at = Hlc::new(self.next_stamp(), 0, [0; 16]);
        let mut ids = Vec::with_capacity(sources.len());
        for source in sources {
            let token = self.copy_of(&source, offset, at);
            ids.push(token.id);
            self.document.tokens.push(token);
        }
        self.document.touch(at);
        // One paste is one step, however many tokens it pasted.
        self.record_token_step(crate::history::TokenStep::Added { ids: ids.clone() });
        self.token_selection.select_many(ids);
        self.sync_selection_draft();
        self.request_publish();
        self.schedule_save();
        true
    }

    /// Duplicate the selection once, in the same pass.
    ///
    /// Every selected token gets exactly one copy, offset by one cell, and
    /// the copies become the selection. This is what the context menu's
    /// Duplicate does; it is not a clipboard paste and does not move the
    /// clipboard's paste counter.
    pub fn duplicate_selected_tokens(&mut self) -> bool {
        let sources: Vec<Token> = self
            .document
            .tokens
            .iter()
            .filter(|token| self.token_selection.contains(token.id))
            .cloned()
            .collect();
        if sources.is_empty() {
            return false;
        }
        let offset = self.document.grid.square_size.max(1) as f32;
        let at = Hlc::new(self.next_stamp(), 0, [0; 16]);
        let mut ids = Vec::with_capacity(sources.len());
        for source in sources {
            let token = self.copy_of(&source, offset, at);
            ids.push(token.id);
            self.document.tokens.push(token);
        }
        self.document.touch(at);
        self.record_token_step(crate::history::TokenStep::Added { ids: ids.clone() });
        self.token_selection.select_many(ids);
        self.sync_selection_draft();
        self.request_publish();
        self.schedule_save();
        true
    }

    /// Build a new token from an old one, with a new id and a snapped,
    /// offset position.
    fn copy_of(&self, source: &Token, offset: f32, at: Hlc) -> Token {
        let mut token = source.clone();
        token.id = Uuid::new_v4();
        token.position = self.snap(Point::new(
            source.position.x + offset,
            source.position.y + offset,
        ));
        token.revision = Revision {
            hlc: at,
            counter: source.revision.counter + 1,
        };
        token
    }

    /// The context menu's entries, with only what applies enabled.
    pub fn selection_menu(&self) -> SelectionMenu {
        let has_selection = !self.token_selection.is_empty();
        SelectionMenu {
            copy: has_selection,
            paste: !self.token_clipboard.tokens.is_empty(),
            duplicate: has_selection,
            delete: has_selection,
        }
    }

    /// Prepare the context menu for a right-click at a map point.
    ///
    /// A right-click on a token makes that token the selection when it is not
    /// already part of it, so the menu's commands have an obvious target. A
    /// right-click on empty map leaves the selection alone: the menu is there
    /// for Paste and for the selection that is already there.
    pub fn prepare_selection_menu(&mut self, point: Point) -> SelectionMenu {
        if let Some(index) = self.token_at(point) {
            let id = self.document.tokens[index].id;
            if !self.token_selection.contains(id) {
                self.select_token(id);
            }
        }
        self.selection_menu()
    }

    /// Run one command from the context menu.
    pub fn run_selection_action(&mut self, action: SelectionAction) -> bool {
        match action {
            SelectionAction::Copy => self.copy_selected_tokens(),
            SelectionAction::Paste => self.paste_tokens(),
            SelectionAction::Duplicate => self.duplicate_selected_tokens(),
            SelectionAction::Delete => self.delete_selected_tokens(),
        }
    }

    /// Drop the selection and the label draft that belongs to it.
    pub(crate) fn clear_selection(&mut self) {
        self.token_selection.clear();
        self.token_label_draft.clear();
    }

    /// Fill the label draft from the selection's primary token.
    pub(crate) fn sync_selection_draft(&mut self) {
        match self.token_selection.primary() {
            Some(id) => match self.document.tokens.iter().find(|token| token.id == id) {
                Some(token) => self.token_label_draft = token.label.clone(),
                None => self.token_label_draft.clear(),
            },
            None => self.token_label_draft.clear(),
        }
    }
}
