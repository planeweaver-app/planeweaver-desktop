//! One undo history for the whole map, fog and tokens together.
//!
//! The DM has one Ctrl+Z, so the application has one answer to it: the last
//! thing they did, whichever domain it was in. A second undo stack per
//! domain would make the same key mean "undo the fog" or "undo the token"
//! depending on which one the DM happened to touch last, and the order the
//! two were actually done in would be lost.
//!
//! The fog's inverse is not copied here. [`FogGrid`](pw_core::fog::FogGrid)
//! already records it, as cells and the state they had before the edit, and
//! that inverse is the CRDT-correct one: the undo is a new edit with a later
//! timestamp, so it wins the merge against the edit it undoes. A whole-map
//! inverse is a two-megabyte mask, and copying it into a second stack would
//! double that for nothing. So a fog step here is a **marker**: it says how
//! many of the grid's newest inverses belong to one gesture (a stroke across
//! ten frames recorded ten; a whole-map reveal recorded one), and undoing
//! the step pops that many. Token inverses are small, so they live here.
//!
//! The stack is bounded at [`UNDO_DEPTH`] steps and belongs to the open
//! document: it is never serialised, and opening another map starts a new
//! one. There is no redo, so no future to clear: an edit after an undo
//! simply becomes the next step.

use crate::*;

use pw_core::token::Token;
use uuid::Uuid;

/// How many steps the DM can take back.
///
/// A step is a gesture, not a pointer report: a drag, a resize, a typed
/// label, a stroke. A hundred is several evenings of token work, and the
/// memory a hundred holds is bounded by the tokens themselves. The fog's
/// inverses are bounded by the grid's own, smaller stack (64), so very deep
/// fog history runs out before the token history does.
pub const UNDO_DEPTH: usize = 100;

/// The inverse of one token edit.
#[derive(Debug, Clone)]
pub(crate) enum TokenStep {
    /// Tokens that were added: a placement, a paste, a duplicate.
    Added { ids: Vec<Uuid> },
    /// Tokens that were removed, each with the index it occupied.
    ///
    /// The indices are the list's order, which is the draw order; putting
    /// the token back at its old index is what makes the restored map look
    /// the way it did, not merely contain the token.
    Removed { tokens: Vec<(usize, Token)> },
    /// One token replaced by an edit: a drag, a resize, a rotation, a
    /// colour, a label, a lock or a visibility flag.
    Changed {
        id: Uuid,
        before: Box<Token>,
        after: Box<Token>,
    },
}

/// One step of the history.
#[derive(Debug, Clone)]
pub(crate) enum Step {
    /// A fog gesture, covering the newest `entries` inverses in the grid's
    /// own stack.
    Fog { entries: usize },
    /// A token edit, with the inverse to apply.
    Token(Box<TokenStep>),
}

/// The open document's undo history, oldest step first.
#[derive(Debug, Default)]
pub(crate) struct History {
    steps: Vec<Step>,
    /// Fog inverses at the bottom of the grid's stack that no step covers.
    ///
    /// A step can be evicted when the history is full, and the grid outlives
    /// it; those inverses stay in the grid. They are a prefix, so a drop from
    /// the grid's own bound discards them before it touches a marker.
    unrepresented_fog: usize,
}

impl History {
    pub(crate) fn push(&mut self, step: Step) {
        self.steps.push(step);
        if self.steps.len() > UNDO_DEPTH {
            if let Step::Fog { entries } = self.steps.remove(0) {
                self.unrepresented_fog += entries;
            }
        }
    }

    pub(crate) fn pop(&mut self) -> Option<Step> {
        self.steps.pop()
    }

    pub(crate) fn len(&self) -> usize {
        self.steps.len()
    }

    pub(crate) fn clear(&mut self) {
        self.steps.clear();
        self.unrepresented_fog = 0;
    }

    /// Drop fog inverses the grid itself discarded.
    ///
    /// The grid's stack is bounded on its own. When it drops the oldest
    /// inverse, a marker that still covered it would be a lie: undoing that
    /// step would pop a newer edit instead. Markers are a suffix of the
    /// grid's stack, so the correction is to shrink the oldest fog marker,
    /// or remove it when this drop was all it had left.
    pub(crate) fn forget_fog_entries(&mut self, dropped: usize) {
        let mut left = dropped;
        // The grid drops its oldest inverses, and the ones no step covers
        // are older than every marker.
        let gaps = left.min(self.unrepresented_fog);
        self.unrepresented_fog -= gaps;
        left -= gaps;
        while left > 0 {
            let Some(index) = self
                .steps
                .iter()
                .position(|step| matches!(step, Step::Fog { .. }))
            else {
                return;
            };
            let Step::Fog { entries, .. } = &mut self.steps[index] else {
                unreachable!("the position found a fog step");
            };
            if *entries <= left {
                left -= *entries;
                self.steps.remove(index);
            } else {
                *entries -= left;
                left = 0;
            }
        }
    }
}

/// How long a stream of edits from one control stays one step.
///
/// A label is typed a key at a time, a colour picker reports every shade
/// the pointer crosses and a size field changes on every valid keystroke.
/// The DM thinks of each as one edit. An edit of the same property of the
/// same token within this window joins the step in progress; a different
/// property, a different token, a pointer gesture or an undo ends it.
pub(crate) const COALESCE_WINDOW: std::time::Duration = std::time::Duration::from_millis(800);

/// Which property an edit writes, for coalescing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EditKind {
    Size,
    Rotation,
    Color,
    LabelColor,
    Image,
    Locked,
    VisibleToPlayers,
    MovableByPlayers,
    Label,
}

impl EditKind {
    /// Whether this control reports a stream while the DM holds or types.
    ///
    /// A label, a colour picker and a numeric field do. A checkbox does not:
    /// two clicks are two decisions, even a moment apart.
    fn is_stream(self) -> bool {
        matches!(
            self,
            Self::Size | Self::Rotation | Self::Color | Self::LabelColor | Self::Label
        )
    }
}

impl TokenEdit {
    pub(crate) fn kind(&self) -> EditKind {
        match self {
            Self::Size(_) => EditKind::Size,
            Self::Rotation(_) => EditKind::Rotation,
            Self::Color(_) => EditKind::Color,
            Self::LabelColor(_) => EditKind::LabelColor,
            Self::Image(_) => EditKind::Image,
            Self::Locked(_) => EditKind::Locked,
            Self::VisibleToPlayers(_) => EditKind::VisibleToPlayers,
            Self::MovableByPlayers(_) => EditKind::MovableByPlayers,
        }
    }
}

/// A token edit stream that is still one undo step.
#[derive(Debug)]
pub(crate) struct PendingTokenEdit {
    pub(crate) id: Uuid,
    pub(crate) kind: EditKind,
    /// The token as it was before the first edit of the stream.
    pub(crate) before: Token,
    /// When the last edit of the stream was applied.
    pub(crate) last: std::time::Instant,
}

impl App {
    /// How many steps Ctrl+Z can take back.
    ///
    /// A gesture, not a pointer report: a drag, a resize, a typed label or
    /// a stroke is one step.
    pub fn undo_depth(&self) -> usize {
        self.history.len()
    }

    /// Start a new document's history.
    ///
    /// The history belongs to the open map: an undo cannot cross a load,
    /// because the old document's inverses mean nothing in the new one.
    pub(crate) fn clear_history(&mut self) {
        self.history.clear();
        self.pending_token_edit = None;
        self.drag_before = None;
    }

    /// Record a token edit's inverse, joining the stream it belongs to.
    ///
    /// `before` is the token as it was immediately before this edit. A
    /// stream of the same property of the same token inside
    /// [`COALESCE_WINDOW`] keeps the stream's first `before`, so one undo
    /// takes the whole gesture back. Anything else commits the stream that
    /// was in progress first.
    pub(crate) fn record_token_edit(&mut self, id: Uuid, kind: EditKind, before: Token) {
        let now = std::time::Instant::now();
        let joins = kind.is_stream()
            && self.pending_token_edit.as_ref().is_some_and(|pending| {
                pending.id == id
                    && pending.kind == kind
                    && now.duration_since(pending.last) <= COALESCE_WINDOW
            });
        if joins {
            let pending = self
                .pending_token_edit
                .as_mut()
                .expect("the check above found it");
            pending.last = now;
            return;
        }
        self.seal_token_edit();
        self.pending_token_edit = Some(PendingTokenEdit {
            id,
            kind,
            before,
            last: now,
        });
    }

    /// Commit the token edit stream in progress as one undo step.
    ///
    /// Called by the next edit of another property, a pointer gesture, an
    /// undo and a map load. It is public because a shell that ends a typing
    /// session (a field losing focus) has a better boundary than the time
    /// window does.
    pub fn seal_token_edit(&mut self) {
        let Some(pending) = self.pending_token_edit.take() else {
            return;
        };
        let Some(after) = self
            .document
            .tokens
            .iter()
            .find(|token| token.id == pending.id)
            .cloned()
        else {
            // The token was deleted while the edit was pending; its delete
            // is the step that matters, and the delete sealed this first.
            return;
        };
        if after == pending.before {
            return;
        }
        self.history.push(Step::Token(Box::new(TokenStep::Changed {
            id: pending.id,
            before: Box::new(pending.before),
            after: Box::new(after),
        })));
    }

    /// Record one finished token gesture.
    pub(crate) fn record_token_step(&mut self, edit: TokenStep) {
        self.seal_token_edit();
        self.history.push(Step::Token(Box::new(edit)));
    }

    /// Record one finished fog gesture.
    ///
    /// `entries` is how many inverses the grid's own stack gained, and
    /// `dropped` how many the grid's bound discarded while the gesture ran
    /// (only possible when the stack was already full).
    pub(crate) fn record_fog_step(&mut self, entries: usize, dropped: usize) {
        if entries == 0 {
            return;
        }
        self.seal_token_edit();
        if dropped > 0 {
            self.history.forget_fog_entries(dropped);
        }
        self.history.push(Step::Fog { entries });
    }

    /// Apply a token step's inverse.
    ///
    /// Returns whether the document changed. Restored tokens are stamped
    /// with the undo's own timestamp: like the fog's undo, a token undo is a
    /// new edit, and a restored value cannot carry the old revision or a
    /// later sync would put the edit it undoes back.
    pub(crate) fn apply_token_step(&mut self, edit: TokenStep, at: pw_core::hlc::Hlc) -> bool {
        match edit {
            TokenStep::Added { ids } => {
                let before = self.document.tokens.len();
                self.document
                    .tokens
                    .retain(|token| !ids.contains(&token.id));
                self.token_selection.retain_existing(&self.document);
                self.sync_selection_draft();
                self.document.tokens.len() != before
            }
            TokenStep::Removed { tokens } => {
                let mut ids = Vec::with_capacity(tokens.len());
                for (index, mut token) in tokens {
                    token.revision = pw_core::map::Revision {
                        hlc: at,
                        counter: token.revision.counter.saturating_add(1),
                    };
                    let index = index.min(self.document.tokens.len());
                    ids.push(token.id);
                    self.document.tokens.insert(index, token);
                }
                self.token_selection.select_many(ids);
                self.sync_selection_draft();
                true
            }
            TokenStep::Changed { id, before, after } => {
                let Some(index) = self.document.tokens.iter().position(|token| token.id == id)
                else {
                    return false;
                };
                let mut token = before;
                token.revision = pw_core::map::Revision {
                    hlc: at,
                    counter: after
                        .revision
                        .counter
                        .max(token.revision.counter)
                        .saturating_add(1),
                };
                self.document.tokens[index] = *token;
                self.sync_selection_draft();
                true
            }
        }
    }
}
