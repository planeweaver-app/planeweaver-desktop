//! Painting the fog: the stroke in progress and the coalesced per-frame stamp.

use crate::*;

use pw_core::brush::BrushMode;
use pw_core::fog_edit;
use pw_core::hlc::Hlc;
use pw_core::Point;

/// A stroke in progress.
pub struct Stroke {
    pub mode: BrushMode,
    /// The last point stamped, so the next one can be joined to it.
    pub last: Point,
    /// Whether the stroke has stamped anything yet.
    ///
    /// The press stamps the first dab at the cursor, and the first motion
    /// can report that same position. That second one is a duplicate; the
    /// first is the dab that starts the stroke.
    painted: bool,
}

impl App {
    /// Begin a stroke at the cursor.
    ///
    /// A press with no pointer position yet does not paint: the window
    /// may have opened with the pointer already over it, and painting the
    /// map's corner instead of where the pointer is would be worse than
    /// painting nothing.
    pub fn begin_stroke(&mut self, mode: BrushMode) {
        let Some(cursor) = self.cursor else {
            return;
        };
        self.painting = Some(Stroke {
            mode,
            last: cursor,
            painted: false,
        });
        self.pending_paint = None;
        self.paint_to(cursor);
    }

    /// Continue the stroke to a point.
    pub fn paint_to(&mut self, point: Point) {
        if self.paint_segment(point) {}
    }

    /// Stamp the segment from where the stroke last painted to `point`.
    ///
    /// Returns whether any cell changed. The caller decides whether that
    /// needs a frame: a motion does, a frame that is already being drawn
    /// does not.
    fn paint_segment(&mut self, point: Point) -> bool {
        let Some(stroke) = self.painting.as_ref() else {
            return false;
        };
        let mode = stroke.mode;
        let last = stroke.last;
        // A compositor can repeat the pointer's position. Stamping the
        // same dab again writes the same cells and costs a brush's worth
        // of work for no change. The press's first dab is not a duplicate,
        // even though it starts at `last`.
        if stroke.painted && point == last {
            return false;
        }
        // The press stamped its own dab; a later segment starts from a
        // point the previous frame already stamped. Skipping it here is
        // most of what makes a cap-sized brush affordable, because the
        // duplicate is a whole disc.
        let continuing = stroke.painted;
        self.stamp += 1;
        let at = Hlc::new(self.stamp, 0, [0; 16]);
        // A stroke is stamped continuously between the two points, so a
        // fast drag does not leave a dotted line.
        let edit = if continuing {
            fog_edit::stroke_continuing(&mut self.document, &[last, point], &self.brush, mode, at)
        } else {
            fog_edit::stroke(&mut self.document, &[last, point], &self.brush, mode, at)
        };
        if let Some(stroke) = self.painting.as_mut() {
            stroke.last = point;
            stroke.painted = true;
        }
        edit.changed > 0
    }

    /// Record where the pointer has reached, to be painted with the next
    /// frame.
    ///
    /// This is what a pointer motion does, instead of [`App::paint_to`].
    /// The difference is the difference between one stamp per **pointer
    /// report** and one per **frame**: a stamp is a disc of cells — about
    /// two thousand eight hundred at radius 30 — and an 8 kHz mouse reports
    /// eight thousand positions a second, which is twenty-two million cells
    /// a second of work the app cannot do. It does not drop the extra
    /// positions either: they queue, the loop paints them one by one, and
    /// the window stops presenting. Painting once per frame bounds the work
    /// by the frame rate, which is what a brush of any size can afford.
    ///
    /// Nothing is lost by waiting: the next frame stamps from the last
    /// point actually painted to this one, so the line stays continuous.
    pub fn paint_later(&mut self, point: Point) {
        if self.painting.is_none() || self.pending_paint == Some(point) {
            return;
        }
        self.pending_paint = Some(point);
    }

    /// Paint the pointer's motion since the last frame.
    ///
    /// The window calls this at the start of a frame, before it builds the
    /// draw list, so the frame uploads exactly the fog it shows. It asks for
    /// no frame of its own: the one being drawn already shows the result.
    /// [`App::end_stroke`] calls it too, so lifting the brush never leaves
    /// the last few pixels of the drag unpainted.
    pub fn paint_pending(&mut self) {
        let Some(point) = self.pending_paint.take() else {
            return;
        };
        self.paint_segment(point);
    }

    /// End the stroke, publish it, and keep what it painted.
    ///
    /// The fog is saved when the brush is lifted rather than on every
    /// motion event: a drag is one edit, and the file is the whole
    /// document. The desktop fork publishes at the same moment, so the
    /// players see a finished stroke and never half of one.
    pub fn end_stroke(&mut self) {
        self.end_viewport_drag();
        if self.painting.is_some() {
            // The release can arrive before the frame that would have
            // painted the last motion; publish what was painted, not less.
            self.paint_pending();
            self.painting = None;
            self.publish_to_players();
            self.schedule_save();
        }
    }
}
