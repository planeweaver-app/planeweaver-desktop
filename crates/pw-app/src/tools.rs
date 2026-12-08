//! The tools the mouse acts with, and the mode they are chosen in.

use crate::*;

use pw_core::brush::{Brush, BrushMode, BrushShape};
use pw_core::fog_edit;
use pw_core::hlc::Hlc;

/// The smallest brush radius the application offers, in fog texels.
pub const MIN_BRUSH_RADIUS: f32 = 2.0;

/// The largest brush radius the application offers, in fog texels.
///
/// The brush is measured on the fog lattice, and the new cap is a quarter of
/// the old 2048-texel one. On the 2100x1400 map at the fog's own resolution
/// it paints a 1024-pixel diameter, about fifteen 70-pixel squares: enough
/// for the largest room a DM reveals in a single stroke, without letting one
/// press cover half the map.
pub const MAX_BRUSH_RADIUS: f32 = 512.0;

/// Clamp a radius to the range every path that sets the brush shares.
///
/// A saved session, a driver script or an environment hook may carry a
/// radius from before the maximum moved. Clamping here means it still loads,
/// at the largest brush the application now offers, instead of failing or
/// leaving an oversized brush in hand. A missing or non-finite value falls
/// back to the minimum rather than poisoning the brush geometry.
pub fn clamp_brush_radius(radius: f32) -> f32 {
    if radius.is_finite() {
        radius.clamp(MIN_BRUSH_RADIUS, MAX_BRUSH_RADIUS)
    } else {
        MIN_BRUSH_RADIUS
    }
}

/// What the mouse does.
///
/// The legacy application has a tool palette and the number keys pick
/// from it. The tools here are the ones that act on the map: Select, the
/// two brush modes, the token tool, the players' viewport and Measure.
///
/// A tool is a **mode**, not a state: the mouse button that acts is
/// still the mouse button that acts, so switching tools never changes
/// what the left button does by surprise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    /// Select, drag, copy, paste and delete tokens; a drag on empty map
    /// pans the DM's camera.
    Select,
    /// Reveal the fog the brush touches, and reveal the whole map.
    Reveal,
    /// Shroud the fog the brush touches, and shroud the whole map.
    Shroud,
    /// Put a token down.
    Token,
    /// Move, resize and turn the players' viewport.
    Viewport,
    /// Measure a distance on the map, as a line or a circle.
    Measure,
    /// Ping a point on the map: a transient ring for the DM and the players.
    Ping,
}

impl Tool {
    /// Every tool, in the order the number keys pick them.
    ///
    /// The palette is built from this list, and each entry draws its own
    /// number with [`Tool::number`], so a palette button and its shortcut
    /// cannot name different tools.
    pub const ALL: [Tool; 7] = [
        Tool::Select,
        Tool::Reveal,
        Tool::Shroud,
        Tool::Token,
        Tool::Viewport,
        Tool::Measure,
        Tool::Ping,
    ];

    /// The tool a number key picks.
    ///
    /// The list and the keys are the same vocabulary: the number is the
    /// tool's position in [`Tool::ALL`], and [`Tool::from_number`] reads it
    /// back from there.
    pub fn from_number(number: u32) -> Option<Self> {
        let index = number.checked_sub(1)? as usize;
        Tool::ALL.get(index).copied()
    }

    /// The number key that picks this tool.
    pub fn number(&self) -> u32 {
        Tool::ALL
            .iter()
            .position(|tool| tool == self)
            .expect("every tool is in Tool::ALL") as u32
            + 1
    }

    /// The physical key that picks this tool.
    ///
    /// It is the digit [`Tool::number`] names, so the palette button and
    /// the keyboard shortcut resolve through the same enum value.
    pub fn key(&self) -> Key {
        match self.number() {
            1 => Key::Digit1,
            2 => Key::Digit2,
            3 => Key::Digit3,
            4 => Key::Digit4,
            5 => Key::Digit5,
            6 => Key::Digit6,
            7 => Key::Digit7,
            other => unreachable!("tool number {other} has no key"),
        }
    }

    /// The tool a name picks, for the proof hooks and scripts.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "select" => Some(Tool::Select),
            "reveal" => Some(Tool::Reveal),
            "shroud" => Some(Tool::Shroud),
            "token" => Some(Tool::Token),
            "viewport" => Some(Tool::Viewport),
            "measure" => Some(Tool::Measure),
            "ping" => Some(Tool::Ping),
            _ => None,
        }
    }

    /// Whether this tool paints with the brush, and therefore owns the
    /// rail's size control, its shape and the whole-map action.
    pub fn uses_brush(&self) -> bool {
        matches!(self, Tool::Reveal | Tool::Shroud)
    }

    /// The whole-map control's label, for the brush tools only.
    ///
    /// Reveal and Shroud each own the same action scoped to themselves:
    /// "whole map" reveals under Reveal and shrouds under Shroud.
    pub fn whole_map_label(&self) -> Option<&'static str> {
        self.uses_brush().then_some(pw_i18n::t("tool.whole_map"))
    }

    /// The name the window's title shows.
    pub fn name(&self) -> &'static str {
        match self {
            Tool::Select => pw_i18n::t("tool.select.name"),
            Tool::Reveal => pw_i18n::t("tool.reveal.name"),
            Tool::Shroud => pw_i18n::t("tool.shroud.name"),
            Tool::Token => pw_i18n::t("tool.token.name"),
            Tool::Viewport => pw_i18n::t("tool.viewport.name"),
            Tool::Measure => pw_i18n::t("tool.measure.name"),
            Tool::Ping => pw_i18n::t("tool.ping.name"),
        }
    }

    /// The name the tool palette shows.
    ///
    /// It is the same name as the title's, capitalised: the palette and the
    /// title are two views of one [`Tool`], never two vocabularies.
    pub fn title(&self) -> &'static str {
        match self {
            Tool::Select => pw_i18n::t("tool.select.title"),
            Tool::Reveal => pw_i18n::t("tool.reveal.title"),
            Tool::Shroud => pw_i18n::t("tool.shroud.title"),
            Tool::Token => pw_i18n::t("tool.token.title"),
            Tool::Viewport => pw_i18n::t("tool.viewport.title"),
            Tool::Measure => pw_i18n::t("tool.measure.title"),
            Tool::Ping => pw_i18n::t("tool.ping.title"),
        }
    }
}

impl App {
    /// Resize the brush.
    pub fn brush_size(&mut self, factor: f32) {
        let radius = clamp_brush_radius(self.brush.radius * factor);
        self.brush = Brush::new(self.brush.shape, radius);
        eprintln!("planeweaver: brush {:.0} texels", radius);
    }

    /// Set the brush radius in fog texels.
    pub fn set_brush_radius(&mut self, radius: f32) {
        let radius = clamp_brush_radius(radius);
        self.brush = Brush::new(self.brush.shape, radius);
    }

    /// Set the brush's shape: the rail's circle or square.
    pub fn set_brush_shape(&mut self, shape: BrushShape) {
        self.brush = Brush::new(shape, self.brush.radius);
    }

    /// Choose the tool the mouse acts with.
    pub fn set_tool(&mut self, tool: Tool) {
        // A measurement belongs to the Measure tool. Changing tools drops
        // it, so it can never sit over Select's drag or another tool's
        // gesture. Picking Measure again is not a change and keeps it.
        if self.tool != tool {
            self.clear_measure();
        }
        self.tool = tool;
    }

    /// Apply the current brush tool to the whole map, once.
    ///
    /// The action belongs to Reveal or Shroud: Reveal reveals every cell,
    /// Shroud shrouds every cell, and any other tool has no such action.
    /// It is a button in the brush panel, not a paint mode, so a press on
    /// the map still paints with the brush.
    ///
    /// One call is one fog edit and one undo entry. When every cell is
    /// already in the asked-for state, [`fog_edit::clear_all`] and
    /// [`fog_edit::shroud_all`] leave the grid untouched, so there is no
    /// revision, no publish and no save either.
    pub fn whole_map(&mut self) {
        let started = std::time::Instant::now();
        let reveal = match self.tool {
            Tool::Reveal => true,
            Tool::Shroud => false,
            _ => return,
        };
        self.seal_token_edit();
        let at = Hlc::new(self.next_stamp(), 0, [0; 16]);
        let entries_before = self.document.fog.undo_stack().len();
        let edit_started = std::time::Instant::now();
        let edit = if reveal {
            fog_edit::clear_all(&mut self.document, at)
        } else {
            fog_edit::shroud_all(&mut self.document, at)
        };
        let entries_after = self.document.fog.undo_stack().len();
        let edit_ms = edit_started.elapsed().as_secs_f64() * 1000.0;
        // Whole-map reveal and shroud are one inverse each (a mask, not a
        // cell list). Not recording it when nothing changed keeps a no-op
        // press out of the history, as it is out of the revision.
        if edit.changed > 0 {
            let dropped = usize::from(entries_after <= entries_before);
            self.record_fog_step(1, dropped);
        }
        let publish_started = std::time::Instant::now();
        if edit.changed > 0 {
            self.publish_to_players();
            self.schedule_save();
        }
        let publish_ms = publish_started.elapsed().as_secs_f64() * 1000.0;
        eprintln!(
            "planeweaver: whole map {} changed {} cells in {:.1} ms (edit {:.1}, publish {:.1})",
            if reveal { "reveal" } else { "shroud" },
            edit.changed,
            started.elapsed().as_secs_f64() * 1000.0,
            edit_ms,
            publish_ms
        );
    }

    /// Begin whatever the current tool does.
    ///
    /// The brush tools start a stroke; the token tool acts once, on the
    /// press, because a token is put down and not dragged.
    pub fn begin_tool(&mut self) {
        let tolerance = 12.0 / self.camera.zoom.max(0.02);
        self.begin_tool_with_tolerance(tolerance);
    }

    /// Begin the current tool with an explicit handle tolerance, in map
    /// pixels. The GPUI shell's pointer is in logical pixels, so it converts
    /// its 12-point handle through the window scale as well as the zoom.
    pub fn begin_tool_with_tolerance(&mut self, tolerance: f32) {
        // A press on the map ends any panel edit stream that is typing.
        self.seal_token_edit();
        // Shift inverts the brush: with it held, the reveal brush
        // shrouds and the shroud brush reveals. That is how the legacy
        // application lets one brush do both without switching tools.
        let inverted = self.modifiers.shift;
        match self.tool {
            Tool::Reveal => self.begin_stroke(if inverted {
                BrushMode::Shroud
            } else {
                BrushMode::Reveal
            }),
            Tool::Shroud => self.begin_stroke(if inverted {
                BrushMode::Reveal
            } else {
                BrushMode::Shroud
            }),
            Tool::Token => self.place_token(),
            Tool::Select => self.begin_select(),
            Tool::Measure => self.begin_measure(),
            // A ping acts once, on the press, like the original's Mark tool:
            // it is a mark on a spot, not a drag.
            Tool::Ping => {
                self.ping_at_cursor();
            }
            Tool::Viewport => {
                // The chrome owns its own pixels; a press that misses the
                // frame's handles is not a map edit, so nothing is painted.
                if let Some(cursor) = self.cursor {
                    self.begin_viewport_drag(cursor, tolerance);
                }
            }
        }
    }
}
