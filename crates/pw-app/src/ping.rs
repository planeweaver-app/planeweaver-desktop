//! The Ping tool: a transient mark on a map point, like the original's.
//!
//! A click places a red ring that is shown on the DM's map and on the
//! players' window and removes itself in under a second. Nothing about it is
//! in the document, so it cannot be saved, published or merged; the board in
//! [`pw_core::ping`] is the whole model.

use std::time::{Duration, Instant};

use crate::*;

pub use pw_core::ping::Ping;
use pw_core::Point;

impl App {
    /// How this map draws a ping: stroke width and colour.
    pub fn ping_style(&self) -> pw_core::ping::PingStyle {
        self.document.ping
    }

    /// The ping ring's stroke width in logical screen pixels.
    pub fn ping_thickness(&self) -> f32 {
        self.document.ping.thickness()
    }

    /// The colour a ping is drawn in, given the theme's accent.
    ///
    /// A colour chosen in Settings wins; `None` follows the theme, so a
    /// light deck and a dark deck each get an accent that reads on it.
    pub fn ping_color(&self, accent: pw_core::token::TokenColor) -> pw_core::token::TokenColor {
        self.document.ping.color_or(accent)
    }
    /// Record that transient view state changed, so the players' window
    /// redraws without a document revision.
    pub(crate) fn transient_changed(&mut self) {
        self.transient_revision = self.transient_revision.wrapping_add(1);
    }

    /// The transient half of the players' frame key.
    pub fn transient_revision(&self) -> u64 {
        self.transient_revision
    }

    /// Ping a map point, through the same model the tool calls.
    pub fn ping(&mut self, point: Point) -> bool {
        self.pings.add(point, Instant::now());
        self.transient_changed();
        true
    }

    /// Ping the spot under the cursor, the way the Ping tool's press does.
    ///
    /// Returns whether a ping was placed; a press with no known cursor (the
    /// pointer never entered the window) places nothing.
    pub fn ping_at_cursor(&mut self) -> bool {
        let Some(cursor) = self.cursor else {
            return false;
        };
        self.ping(cursor)
    }

    /// Ping a point that started `age` ago.
    ///
    /// The capture hook's path, so a proof can show a ring partway through
    /// its life without sleeping.
    pub fn ping_started(&mut self, point: Point, age: Duration) -> bool {
        let now = Instant::now();
        self.pings
            .add_started(point, now.checked_sub(age).unwrap_or(now), now);
        self.transient_changed();
        true
    }

    /// The pings visible at `now`, oldest first.
    pub fn pings(&self, now: Instant) -> Vec<Ping> {
        self.pings.active(now).copied().collect()
    }

    /// Whether any ping is visible at `now`.
    pub fn pings_active(&self, now: Instant) -> bool {
        !self.pings.is_empty(now)
    }

    /// Drop every ping, in flight or not.
    ///
    /// A tool change and clearing the map's transient marks both use it; a
    /// ping never outlives the view state that placed it.
    pub fn clear_pings(&mut self) {
        self.pings.clear();
        self.transient_changed();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let mut app = App::new(Args::parse(std::iter::empty()).unwrap().unwrap());
        app.cursor = Some(Point::new(100.0, 200.0));
        app
    }

    #[test]
    fn the_ping_tool_places_a_ping_at_the_cursor() {
        let mut app = app();
        app.set_tool(Tool::Ping);
        let revision = app.document.revision.counter;
        assert!(app.ping_at_cursor());
        assert_eq!(app.document.revision.counter, revision);
        assert!(app.pings_active(Instant::now()));
    }

    #[test]
    fn a_ping_expires_under_a_second_and_never_reaches_the_document() {
        let mut app = app();
        let revision = app.document.revision.counter;
        app.ping(Point::new(10.0, 20.0));
        let now = Instant::now();
        assert_eq!(app.pings(now).len(), 1);
        assert_eq!(app.document.revision.counter, revision, "not an edit");
        let later = now + pw_core::ping::PING_LIFETIME;
        assert!(app.pings(later).is_empty(), "the ping has expired");
    }
}
