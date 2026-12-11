//! The DM's ruler: the Measure tool's line, circle, cone or square and its
//! distance.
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
    pub(crate) fn measure_overlay(
        &self,
        model: &Entity<Model>,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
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
        let mode = measurement.mode;
        let circle = mode == crate::MeasureMode::Circle;
        let cone = mode == crate::MeasureMode::Cone;
        let square = mode == crate::MeasureMode::Square;
        let text = if circle {
            format!("r {distance}")
        } else {
            distance
        };
        // The label is measured in the window's own text system: a cone's
        // "20480.0 ft · 4096.0 sq" is wider than the line's "5.0 ft", and a
        // fixed 150 point box clipped it. The halo copies the same box, so
        // growing it never lets the glyphs run under the map.
        const LABEL_TEXT_SIZE: f32 = 15.0;
        let label_width = {
            let run = TextRun {
                len: text.len(),
                font: window.text_style().font(),
                color: Hsla::default(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let measured = window
                .text_system()
                .shape_line(text.clone().into(), px(LABEL_TEXT_SIZE), &[run], None)
                .width()
                .as_f32();
            (measured + 20.0).max(150.0)
        };

        // A cone's two far corners and its sampled arc, in the overlay's
        // logical pixels. The map points are projected first so the shape
        // turns and zooms with the map, exactly like the line and circle.
        let (mut left, mut right) = (None, None);
        let mut arc: Vec<(f32, f32)> = Vec::new();
        if cone {
            let corners = measurement.cone_arc();
            for (point, corner) in [(corners.0, &mut left), (corners.1, &mut right)] {
                let screen = projection.map_to_screen(point);
                *corner = Some((screen.x / scale, screen.y / scale));
            }
            arc = measurement
                .cone_arc_points(pw_viewer::CONE_ARC_SEGMENTS)
                .into_iter()
                .map(|point| {
                    let screen = projection.map_to_screen(point);
                    (screen.x / scale, screen.y / scale)
                })
                .collect();
        }
        // A square's four corners, projected the same way: the shape stays
        // under the map's zoom, pan and rotation instead of the screen's.
        let square_points: Vec<(f32, f32)> = if square {
            measurement
                .square_corners()
                .into_iter()
                .map(|point| {
                    let screen = projection.map_to_screen(point);
                    (screen.x / scale, screen.y / scale)
                })
                .collect()
        } else {
            Vec::new()
        };

        let label_height = 24.0;
        let (logical_width, logical_height) = model.last_logical;
        // The line's label sits beside its midpoint, the circle's at the
        // rim, and the cone's along its axis; every one is kept inside the
        // window.
        let (label_x, label_y) = if circle {
            (sx + radius + 10.0, sy - label_height * 0.5)
        } else if cone {
            let anchor_x = sx + (ex - sx) * 0.45;
            let anchor_y = sy + (ey - sy) * 0.45;
            (anchor_x + 10.0, anchor_y - label_height * 0.5)
        } else if square {
            let min_x = square_points
                .iter()
                .map(|(x, _)| *x)
                .fold(f32::INFINITY, f32::min);
            let max_x = square_points
                .iter()
                .map(|(x, _)| *x)
                .fold(f32::NEG_INFINITY, f32::max);
            let min_y = square_points
                .iter()
                .map(|(_, y)| *y)
                .fold(f32::INFINITY, f32::min);
            (
                (min_x + max_x) * 0.5 - label_width * 0.5,
                min_y - label_height - 6.0,
            )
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
                } else if let (true, Some(left), Some(right)) = (cone, left, right) {
                    for (width, color) in [(5.0, halo), (2.0, light)] {
                        paint_line(window, sx, sy, left.0, left.1, width, color);
                        paint_line(window, sx, sy, right.0, right.1, width, color);
                        paint_polyline(window, &arc, width, color);
                    }
                } else if square && square_points.len() == 4 {
                    for (width, color) in [(5.0, halo), (2.0, light)] {
                        for index in 0..square_points.len() {
                            let from = square_points[index];
                            let to = square_points[(index + 1) % square_points.len()];
                            paint_line(window, from.0, from.1, to.0, to.1, width, color);
                        }
                    }
                } else {
                    paint_line(window, sx, sy, ex, ey, 5.0, halo);
                    paint_line(window, sx, sy, ex, ey, 2.0, light);
                }
                let dots: Vec<(f32, f32)> = if cone {
                    let mut dots = vec![(sx, sy)];
                    if let Some(left) = left {
                        dots.push(left);
                    }
                    if let Some(right) = right {
                        dots.push(right);
                    }
                    dots
                } else if circle {
                    vec![(sx, sy)]
                } else if square {
                    square_points.clone()
                } else {
                    vec![(sx, sy), (ex, ey)]
                };
                for (x, y) in dots.iter().copied() {
                    paint_dot(window, x, y, halo);
                }
                for (x, y) in dots {
                    paint_dot(window, x, y, light);
                }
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
                    .text_size(px(LABEL_TEXT_SIZE))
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
                .text_size(px(LABEL_TEXT_SIZE))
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

fn paint_polyline(window: &mut Window, points: &[(f32, f32)], width: f32, color: Rgba) {
    let Some((first, rest)) = points.split_first() else {
        return;
    };
    let mut path = PathBuilder::stroke(px(width));
    path.move_to(point(px(first.0), px(first.1)));
    for (x, y) in rest {
        path.line_to(point(px(*x), px(*y)));
    }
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
