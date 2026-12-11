//! The DM's ruler: a distance measured on the map, never in the document.
//!
//! A measurement is local view state like the camera. It is not a fog edit,
//! it never reaches the players unless the DM asks for it, it is never saved,
//! and changing the tool drops it. That is why it lives on [`App`] beside the
//! camera rather than on [`pw_core::map::MapDocument`].
//!
//! The geometry and the 5-foot square live in [`pw_core::measure`], so the
//! player view reads the same numbers the DM's chrome does.

use crate::*;

use pw_core::grid::MeasureUnit;
use pw_core::hlc::Hlc;
use pw_core::Point;

pub use pw_core::measure::{MeasureMode, Measurement, DEFAULT_CELL_FEET, FEET_TO_METRES};

impl App {
    /// Begin a measurement at the cursor.
    pub fn begin_measure(&mut self) {
        let Some(cursor) = self.cursor else {
            return;
        };
        self.measurement = Some(Measurement {
            start: cursor,
            end: cursor,
            mode: self.measure_mode,
        });
        self.measure_dragging = true;
        self.measure_transient_changed();
    }

    /// Continue the measurement to a map point.
    ///
    /// Returns whether the drawing changed, so the shell can ask for a frame.
    pub fn update_measure(&mut self, point: Point) -> bool {
        if !self.measure_dragging {
            return false;
        }
        let Some(measurement) = self.measurement.as_mut() else {
            return false;
        };
        if measurement.end == point {
            return false;
        }
        measurement.end = point;
        self.measure_transient_changed();
        true
    }

    /// End the drag. The measurement stays visible until the tool changes.
    pub fn end_measure(&mut self) -> bool {
        let was_dragging = self.measure_dragging;
        self.measure_dragging = false;
        was_dragging
    }

    /// Whether a Measure drag is in progress.
    pub fn measure_dragging(&self) -> bool {
        self.measure_dragging
    }

    /// Drop the measurement and any drag in progress.
    ///
    /// [`App::set_tool`] calls this when the tool actually changes, so a
    /// measurement cannot survive a tool change and cannot appear over
    /// another tool's gesture.
    pub(crate) fn clear_measure(&mut self) {
        if self.measurement.take().is_some() {
            self.measure_transient_changed();
        }
        self.measure_dragging = false;
    }

    /// The mode the Measure tool's next drag uses.
    pub fn measure_mode(&self) -> MeasureMode {
        self.measure_mode
    }

    /// Choose a measurement mode. An existing measurement keeps its ends
    /// and is read in the new mode.
    pub fn set_measure_mode(&mut self, mode: MeasureMode) {
        self.measure_mode = mode;
        if let Some(measurement) = self.measurement.as_mut() {
            measurement.mode = mode;
        }
        self.measure_transient_changed();
    }

    /// Tell the players' window only when it has a measurement to redraw.
    ///
    /// With the option off, dragging the DM's ruler changes nothing the
    /// players can see, so it must not make their window render a frame.
    fn measure_transient_changed(&mut self) {
        if self.measure_shared {
            self.transient_changed();
        }
    }

    /// Whether the Measure tool's drawing is also shown to the players.
    ///
    /// Off is the original's behaviour: a ruler is the DM's planning tool,
    /// not a mark on the players' map. The option is local view state and is
    /// never saved into the document.
    pub fn measure_shared(&self) -> bool {
        self.measure_shared
    }

    /// Show or hide the Measure tool's drawing on the players' picture.
    ///
    /// Returns whether the option changed. Turning it off leaves the DM's
    /// own measurement untouched; it only stops reaching the players.
    pub fn set_measure_shared(&mut self, shared: bool) -> bool {
        if self.measure_shared == shared {
            return false;
        }
        self.measure_shared = shared;
        self.transient_changed();
        true
    }

    /// The measurement currently drawn, if there is one.
    pub fn measurement(&self) -> Option<Measurement> {
        self.measurement
    }

    /// The measurement the DM's window draws.
    ///
    /// It is the DM's own view: the players' preview is the players'
    /// picture, where the measurement appears only when
    /// [`App::measure_shared`] is on.
    pub fn measurement_overlay(&self) -> Option<Measurement> {
        if self.player_view || self.tool != Tool::Measure {
            return None;
        }
        self.measurement
    }

    /// The measurement the players may see, when the option is on.
    ///
    /// It exists only while the Measure tool is in hand, exactly like the
    /// DM's own overlay, so a tool change cannot leave a ruler on the
    /// players' map. It is drawn from the same [`Measurement`] the DM sees,
    /// so both windows draw the same mark.
    pub fn shared_measurement(&self) -> Option<Measurement> {
        if !self.measure_shared || self.tool != Tool::Measure {
            return None;
        }
        self.measurement
    }

    /// The measured distance in the map's unit: the line's length, the
    /// circle's radius, the cone's length or the square's side.
    pub fn measurement_distance(&self) -> Option<f32> {
        let measurement = self.measurement?;
        Some(measurement.distance(
            self.document.grid.measure_unit,
            self.document.grid.square_size.max(1) as f32,
        ))
    }

    /// The distance as the chrome shows it.
    pub fn measurement_text(&self) -> Option<String> {
        let measurement = self.measurement?;
        Some(measurement.text(
            self.document.grid.measure_unit,
            self.document.grid.square_size.max(1) as f32,
        ))
    }

    /// The unit the map is measured in.
    pub fn measure_unit(&self) -> MeasureUnit {
        self.document.grid.measure_unit
    }

    /// Change the measurement unit, which is saved with the map's grid.
    pub fn set_measure_unit(&mut self, unit: MeasureUnit) -> bool {
        if self.document.grid.measure_unit == unit {
            return false;
        }
        self.document.grid.measure_unit = unit;
        let at = Hlc::new(self.next_stamp(), 0, [0; 16]);
        self.document.touch(at);
        self.player_document.grid = self.document.grid.clone();
        // The unit is part of the grid the players draw; publish so the
        // document revision and the published marker agree again.
        self.publish_to_players();
        self.schedule_save();
        true
    }
}
