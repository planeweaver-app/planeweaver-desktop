//! The players' viewport rectangle, its handles and its grip.

use super::*;

impl DmView {
    /// The viewport tool's rectangle, handles and rotation grip.
    pub(crate) fn viewport_overlay(&self, model: &Entity<Model>, cx: &App) -> AnyElement {
        let model = model.read(cx);
        if model.app.tool != Tool::Viewport || model.app.player_view {
            return div().into_any_element();
        }
        let (width, height) = model.last_size;
        let scale = model.scale.max(0.1);
        let projection = view_projection(&model.app.camera, width, height, scale);
        let rect = model.app.player_view_rect();
        let corners: Vec<Point<Pixels>> = rect
            .corners()
            .iter()
            .map(|corner| {
                let screen = projection.map_to_screen(*corner);
                point(px(screen.x / scale), px(screen.y / scale))
            })
            .collect();
        let handle_map = model.app.viewport_rotation_handle();
        let handle_screen = projection.map_to_screen(handle_map);
        let handle = point(px(handle_screen.x / scale), px(handle_screen.y / scale));
        let top_mid = point(
            px((corners[0].x.as_f32() + corners[1].x.as_f32()) / 2.0),
            px((corners[0].y.as_f32() + corners[1].y.as_f32()) / 2.0),
        );
        let accent = cx.theme().primary;
        let on_accent = cx.theme().primary_foreground;
        let corners_for_paint = corners.clone();
        canvas(
            move |_, _, _| (),
            move |_, _, window, _| {
                let mut fill = PathBuilder::fill();
                fill.move_to(corners_for_paint[0]);
                for corner in &corners_for_paint[1..] {
                    fill.line_to(*corner);
                }
                fill.close();
                if let Ok(path) = fill.build() {
                    window.paint_path(path, accent.opacity(0.16));
                }
                let mut outline = PathBuilder::stroke(px(1.5));
                outline.move_to(corners_for_paint[0]);
                for corner in &corners_for_paint[1..] {
                    outline.line_to(*corner);
                }
                outline.close();
                if let Ok(path) = outline.build() {
                    window.paint_path(path, accent);
                }
                let mut stem = PathBuilder::stroke(px(1.0));
                stem.move_to(top_mid);
                stem.line_to(handle);
                if let Ok(path) = stem.build() {
                    window.paint_path(path, accent);
                }
                for corner in &corners_for_paint {
                    let bounds = Bounds {
                        origin: point(corner.x - px(4.5), corner.y - px(4.5)),
                        size: gpui_kit::size(px(9.0), px(9.0)),
                    };
                    window.paint_quad(quad(
                        bounds,
                        px(1.5),
                        accent,
                        px(1.0),
                        on_accent,
                        Default::default(),
                    ));
                }
                let bounds = Bounds {
                    origin: point(handle.x - px(5.0), handle.y - px(5.0)),
                    size: gpui_kit::size(px(10.0), px(10.0)),
                };
                window.paint_quad(quad(
                    bounds,
                    px(5.0),
                    accent,
                    px(1.0),
                    on_accent,
                    Default::default(),
                ));
            },
        )
        .absolute()
        .size_full()
        .into_any_element()
    }
}
