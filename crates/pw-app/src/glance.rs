//! The live fact the DM catches at a glance, and the saved fact kept for
//! diagnostics.
//!
//! The chrome shows only [`GlanceState::Live`] / `Stale` / `Off`: saving is
//! automatic and the disk is not a word on the deck. [`App::save_state`] is
//! still the one source of truth for the measurement log and the tests, and
//! [`App::save_failed`] is what the live pill adds as its error.

use crate::*;

/// The live state, plus the internal save state used by diagnostics.
///
/// The pill shows Live / Stale / Off only. Saved and Unsaved stay in this
/// enum because the measurement report and the application tests read the
/// disk fact directly; no chrome label uses them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlanceState {
    /// The fog is on disk, or the map has no session yet.
    Saved,
    /// There is work the disk does not have.
    Unsaved,
    /// The players' copy is the current revision.
    Live,
    /// The players are behind the working fog.
    Stale,
    /// Nothing has ever been published to the players.
    Off,
}

impl GlanceState {
    /// The diagnostic word for this state.
    ///
    /// The chrome builds its one live word from [`App::publish_state`] and
    /// [`App::save_failed`], so `Saved` and `Unsaved` appear only in the
    /// measurement log and in tests.
    pub fn label(self) -> &'static str {
        match self {
            GlanceState::Saved => "Saved",
            GlanceState::Unsaved => "Unsaved",
            GlanceState::Live => "Live",
            GlanceState::Stale => "Stale",
            GlanceState::Off => "Off",
        }
    }
}

impl App {
    /// The disk fact the measurement log reads.
    ///
    /// This no longer drives a chrome label; saving is automatic and the one
    /// glance pill speaks about the players.
    pub fn save_state(&self) -> GlanceState {
        match self.session.as_ref() {
            // The sample map has no file to save to; its fog is not on disk.
            None => GlanceState::Unsaved,
            Some(_) if self.save_due.is_some() || self.save_error || self.save_in_flight => {
                GlanceState::Unsaved
            }
            Some(_) => GlanceState::Saved,
        }
    }

    /// Whether the last save failed, so the one glance pill can say so.
    ///
    /// The failure is visible until a save succeeds. It does not gate going
    /// home, because the editor keeps the document and the next write can
    /// still carry it.
    pub fn save_failed(&self) -> bool {
        self.save_error
    }

    /// The live fact the one glance pill shows.
    pub fn publish_state(&self) -> GlanceState {
        match self.document.published_fog() {
            Some(published) if published.revision.counter == self.document.revision.counter => {
                GlanceState::Live
            }
            Some(_) => GlanceState::Stale,
            None => GlanceState::Off,
        }
    }
}

/// The diameter of the brush disc in the brush tile, in points.
///
/// The preview area is one grid square, and `Brush::radius` is a radius in
/// fog texels, so a brush paints a disc twice its radius across. The disc is
/// that painted diameter at the cell's scale: "30 texels on 70 px squares"
/// is 42 points in a 49 point cell, which is 0.857 of a square, the size it
/// actually covers on the map.
///
/// A disc at or beyond the preview's edge is clamped to the preview area.
/// The number under it still carries the true radius, so a brush bigger than
/// one square is bounded by the preview rather than misreported.
pub fn brush_disc_diameter(radius: f32, square_size: f32, cell: f32) -> f32 {
    let square = square_size.max(1.0);
    let cell = cell.max(2.0);
    ((2.0 * radius) / square * cell).clamp(2.0, cell)
}
