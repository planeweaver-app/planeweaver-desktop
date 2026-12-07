//! The DM's ruler: the Measure tool's line or circle and its distance.
//!
//! The overlay is drawn by the shell, but the measurement itself lives in
//! [`crate::App`], so the players' window and the document never see it. The
//! drawing uses the same projection as the map, and every stroke and glyph is
//! painted twice - a dark halo under a light line - which is the token
//! labels' own treatment for a mark that has to read over any map.

use super::*;

/// The eight offsets of the halo, in logical pixels, in the same eight
/// directions the token labels use.
const HALO: [(f32, f32); 8] = [
    (-1.0, -1.0),
    (0.0, -1.0),
    (1.0, -1.0),
    (-1.0, 0.0),
    (1.0, 0.0),
    (-1.0, 1.0),
    (0.0, 1.0),
    (1.0, 1.0),
];

/// One turn of the circle, in radians.
const TAU: f32 = std::f32::consts::TAU;

impl DmView {
    /// The Measure tool's drawing, in the DM's own view.
    pub(crate) fn measure_overlay(&self, model: &Entity<Model>, cx: &App) -> AnyElement {
        let model = model.read(cx);
        let Some(measurement) = model.app.measurement_overlay() else {
            return div().into_any_element();
        };
        let Some(distance) = model.app.measurement_text() else {
            return div().into_any_element();
        };
        let (width, height) = model.last_size;
        let scale = model.scale.max(0.1);
        let projection = view_projection(&model.app.camera, width, height, scale);
        let start = projection.map_to_screen(measurement.start);
        let end = projection.map_to_screen(measurement.end);
        let (sx, sy) = (start.x / scale, start.y / scale);
        let (ex, ey) = (end.x / scale, end.y / scale);
        let radius = (ex - sx).hypot(ey - sy);
        let circle = measurement.mode == crate::MeasureMode::Circle;
        let text = if circle {
            format!("r {distance}")
        } else {
            distance
        };

        let (label_width, label_height) = (150.0, 24.0);
        let (logical_width, logical_height) = model.last_logical;
        // The line's label sits beside its midpoint; the circle's sits at
        // the rim. Both are kept inside the window.
        let (label_x, label_y) = if circle {
            (sx + radius + 10.0, sy - label_height * 0.5)
        } else {
            ((sx + ex) * 0.5 + 10.0, (sy + ey) * 0.5 - label_height * 0.5)
        };
        let label_x = label_x.clamp(4.0, (logical_width - label_width - 4.0).max(4.0));
        let label_y = label_y.clamp(4.0, (logical_height - label_height - 4.0).max(4.0));

        let line = canvas(
            move |_, _, _| (),
            move |_, _, window, _| {
                let halo = rgb(0x000000).opacity(0.8);
                let light = rgb(0xf2f2f2);
                if circle {
                    paint_ring(window, sx, sy, radius, 5.0, halo);
                    paint_ring(window, sx, sy, radius, 2.0, light);
                } else {
                    paint_line(window, sx, sy, ex, ey, 5.0, halo);
                    paint_line(window, sx, sy, ex, ey, 2.0, light);
                }
                paint_dot(window, sx, sy, halo);
                paint_dot(window, ex, ey, halo);
                paint_dot(window, sx, sy, light);
                paint_dot(window, ex, ey, light);
            },
        )
        .absolute()
        .size_full();

        let mut overlay = div()
            .absolute()
            .left(px(0.0))
            .top(px(0.0))
            .w(px(width as f32 / scale))
            .h(px(height as f32 / scale));
        // Each copy is a direct absolute child of the overlay. The halo is
        // the same line at the eight offsets, then the glyphs themselves.
        for (dx, dy) in HALO {
            overlay = overlay.child(
                div()
                    .absolute()
                    .left(px(label_x + dx))
                    .top(px(label_y + dy))
                    .w(px(label_width))
                    .h(px(label_height))
                    .text_size(px(15.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_center()
                    .text_color(rgb(0x000000))
                    .child(text.clone()),
            );
        }
        overlay = overlay.child(
            div()
                .absolute()
                .left(px(label_x))
                .top(px(label_y))
                .w(px(label_width))
                .h(px(label_height))
                .text_size(px(15.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_center()
                .text_color(rgb(0xf2f2f2))
                .child(text),
        );

        overlay = overlay.child(line);

        overlay.into_any_element()
    }
}

fn paint_line(window: &mut Window, sx: f32, sy: f32, ex: f32, ey: f32, width: f32, color: Rgba) {
    let mut path = PathBuilder::stroke(px(width));
    path.move_to(point(px(sx), px(sy)));
    path.line_to(point(px(ex), px(ey)));
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

fn paint_ring(window: &mut Window, x: f32, y: f32, radius: f32, width: f32, color: Rgba) {
    if radius <= 0.5 {
        return;
    }
    let mut path = PathBuilder::stroke(px(width));
    path.move_to(point(px(x + radius), px(y)));
    for step in 1..=64 {
        let angle = step as f32 / 64.0 * TAU;
        path.line_to(point(
            px(x + radius * angle.cos()),
            px(y + radius * angle.sin()),
        ));
    }
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

fn paint_dot(window: &mut Window, x: f32, y: f32, color: Rgba) {
    let bounds = Bounds {
        origin: point(px(x - 3.5), px(y - 3.5)),
        size: gpui_kit::size(px(7.0), px(7.0)),
    };
    window.paint_quad(quad(
        bounds,
        px(3.5),
        color,
        px(0.0),
        color,
        Default::default(),
    ));
}
