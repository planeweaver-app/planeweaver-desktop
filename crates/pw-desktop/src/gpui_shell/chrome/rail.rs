//! The tool dock, and the brush's controls when a brush tool is in hand.

use super::*;

use pw_core::brush::BrushShape;

/// The tool's keycap, at the one size that stays readable under an icon.
///
/// The toolkit's default keycap is 10 px; the rail needs 11 and the theme's
/// full ink so the number is legible at arm's length in a dim room.
fn tool_keycap(number: u32, cx: &App) -> Kbd {
    Kbd::label(number.to_string())
        .text_size(px(11.0))
        .text_color(cx.theme().foreground)
}

/// The tool's icon, from the Lucide set gpui-kit ships.
fn tool_icon(tool: Tool) -> &'static str {
    match tool {
        Tool::Select => "icons/mouse-pointer-2.svg",
        Tool::Reveal => "icons/eye.svg",
        Tool::Shroud => "icons/eye-off.svg",
        Tool::Token => "icons/map-pin.svg",
        Tool::Viewport => "icons/monitor-play.svg",
        Tool::Measure => "icons/ruler.svg",
        Tool::Ping => "icons/crosshair.svg",
    }
}

/// The name and shortcut a tool's tooltip and accessible label carry.
///
/// The collapsed column draws no keycap, so the label must carry the key.
fn tool_label(tool: Tool) -> String {
    pw_i18n::t_args(
        "chrome.tool.label",
        &[("tool", tool.title()), ("key", &tool.number().to_string())],
    )
}

/// One tool's face: the icon alone when collapsed, the icon, name and keycap
/// when expanded.
fn tool_face(tool: Tool, selected: bool, collapsed: bool, cx: &App) -> AnyElement {
    let icon_color = if selected {
        cx.theme().primary_foreground
    } else {
        cx.theme().muted_foreground
    };
    if collapsed {
        div()
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                Icon::default()
                    .path(tool_icon(tool))
                    .w(px(18.0))
                    .h(px(18.0))
                    .text_color(icon_color),
            )
            .into_any_element()
    } else {
        div()
            .w_full()
            .flex()
            .items_center()
            .gap(px(9.0))
            .child(
                Icon::default()
                    .path(tool_icon(tool))
                    .w(px(17.0))
                    .h(px(17.0))
                    .text_color(icon_color),
            )
            .child(div().flex_1().text_size(px(13.0)).child(tool.title()))
            .child(
                div()
                    .debug_selector(|| "pw-tool-keycap".into())
                    .child(tool_keycap(tool.number(), cx)),
            )
            .into_any_element()
    }
}

impl DmView {
    pub(crate) fn tool_rail(&self, model: &Entity<Model>, cx: &App) -> AnyElement {
        let (active, collapsed) = {
            let model = model.read(cx);
            (model.app.tool, model.rail_collapsed)
        };
        let layout = self.hud_layout(cx);
        let mut rail = div()
            .absolute()
            .left(px(layout.rail.x))
            .top(px(layout.rail.y))
            .w(px(layout.rail.width))
            .flex()
            .flex_col()
            .gap(px(RAIL_GAP))
            .p(px(RAIL_PAD))
            .rounded(px(12.0))
            .bg(cx.theme().popover)
            .border_1()
            .border_color(cx.theme().border)
            .shadow_md();

        // The column keeps every tool in both states. Collapsed, only the
        // icon stays in the 56 px card; the expanded state keeps the name
        // and keycap. The tooltip and accessible name carry the name and
        // key in both states, because the collapsed state draws no number.
        for (index, tool) in Tool::ALL.into_iter().enumerate() {
            let selected = tool == active;
            let model_for_click = model.clone();
            let face = tool_face(tool, selected, collapsed, cx);
            let label = tool_label(tool);
            let mut button = Button::new(("pw-tool", index))
                .w_full()
                .h(px(RAIL_BUTTON))
                .selected(selected)
                .accessibility_label(label.clone())
                .tooltip(label)
                .child(face)
                .on_click(move |_, _, cx| {
                    model_for_click.update(cx, |model, cx| model.set_tool(tool, cx));
                });
            button = if selected {
                button.primary()
            } else {
                button.ghost()
            };
            rail = rail.child(button);
        }

        // The toggle changes the column's width in place; it never hides a
        // tool. The tooltips name the direction.
        let model_for_toggle = model.clone();
        let (icon, label) = if collapsed {
            (
                "icons/chevron-right.svg",
                pw_i18n::t("chrome.rail.show_names"),
            )
        } else {
            ("icons/chevron-left.svg", pw_i18n::t("chrome.rail.collapse"))
        };
        let toggle = Button::new("pw-rail-toggle")
            .ghost()
            .w_full()
            .h(px(RAIL_TOGGLE))
            .accessibility_label(label)
            .tooltip(label)
            .icon(
                Icon::default()
                    .path(icon)
                    .w(px(15.0))
                    .h(px(15.0))
                    .text_color(cx.theme().muted_foreground),
            )
            .on_click(move |_, _, cx| {
                model_for_toggle.update(cx, |model, cx| model.toggle_rail(cx));
            });
        rail = rail.child(toggle);
        rail.into_any_element()
    }

    /// The brush's preview, size and shape.
    ///
    /// The whole panel is absent unless a brush tool is in hand: size and
    /// shape are the brush's, not the application's, so they must not sit
    /// beside Select or Measure as if they applied to them.
    pub(crate) fn brush_panel(&self, model: &Entity<Model>, cx: &App) -> AnyElement {
        let (tool, square, radius, shape) = {
            let model = model.read(cx);
            (
                model.app.tool,
                model.app.document.grid.square_size.max(1) as f32,
                model.app.brush.radius,
                model.app.brush.shape,
            )
        };
        if !tool.uses_brush() {
            return div().into_any_element();
        }
        let layout = self.hud_layout(cx);
        let Some(slot) = layout.rail_controls else {
            return div().into_any_element();
        };

        // The disc is the diameter the brush actually paints, on the same
        // scale as one grid square. It has no frame of its own: the old
        // one-square outline read as a maximum-size limit and is gone. The
        // disc is still bounded by the 32-point preview area, and the
        // caption carries the true radius.
        let preview = 32.0;
        let diameter = brush_disc_diameter(radius, square, preview);

        let tile = div()
            .w(px(44.0))
            .h(px(44.0))
            .flex_shrink_0()
            .rounded(px(8.0))
            .bg(cx.theme().muted)
            .border_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .relative()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .w(px(diameter))
                            .h(px(diameter))
                            .rounded_full()
                            .bg(cx.theme().foreground),
                    ),
            );

        let smaller = model.clone();
        let larger = model.clone();
        // Both steps are icon-only, so each carries the name a listener hears:
        // what it changes, not how the icon looks.
        let step =
            |id: &'static str, label: &'static str, name: &'static str, icon: &'static str| {
                Button::new(id)
                    .outline()
                    .w(px(34.0))
                    .h(px(34.0))
                    .icon(Icon::default().path(icon).w(px(14.0)).h(px(14.0)))
                    .tooltip(label)
                    .accessibility_label(name)
            };
        let size_row = div()
            .w_full()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(tile)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(10.0))
                            .text_color(cx.theme().muted_foreground)
                            .child(pw_i18n::t("chrome.brush.radius")),
                    )
                    .child(
                        div()
                            .text_size(px(18.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(cx.theme().foreground)
                            .child(format!("{radius:.0}")),
                    ),
            )
            .child(
                step(
                    "pw-brush-smaller",
                    pw_i18n::t("chrome.brush.smaller.tooltip"),
                    pw_i18n::t("chrome.brush.smaller.label"),
                    "icons/minus.svg",
                )
                .on_click(move |_, _, cx| {
                    smaller.update(cx, |model, cx| {
                        model.app.brush_size(1.0 / 1.25);
                        cx.notify();
                    });
                }),
            )
            .child(
                step(
                    "pw-brush-larger",
                    pw_i18n::t("chrome.brush.larger.tooltip"),
                    pw_i18n::t("chrome.brush.larger.label"),
                    "icons/plus.svg",
                )
                .on_click(move |_, _, cx| {
                    larger.update(cx, |model, cx| {
                        model.app.brush_size(1.25);
                        cx.notify();
                    });
                }),
            );

        let mut shape_row = div().w_full().flex().gap(px(6.0));
        for (index, candidate, label, icon) in [
            (
                0usize,
                BrushShape::Circle,
                pw_i18n::t("chrome.brush.shape.circle"),
                "icons/circle.svg",
            ),
            (
                1,
                BrushShape::Square,
                pw_i18n::t("chrome.brush.shape.square"),
                "icons/square.svg",
            ),
        ] {
            let selected = shape == candidate;
            let shape_model = model.clone();
            let mut button = Button::new(("pw-brush-shape", index))
                .w_full()
                .h(px(32.0))
                .flex_1()
                .selected(selected)
                .icon(Icon::default().path(icon).text_color(if selected {
                    cx.theme().primary_foreground
                } else {
                    cx.theme().muted_foreground
                }))
                .child(chrome_text(label))
                .on_click(move |_, _, cx| {
                    shape_model.update(cx, |model, cx| {
                        model.app.set_brush_shape(candidate);
                        cx.notify();
                    });
                });
            button = if selected {
                button.primary()
            } else {
                button.outline()
            };
            shape_row = shape_row.child(button);
        }

        // The whole-map action belongs to the brush tool it sits under:
        // Reveal reveals it, Shroud shrouds it, and no other tool has it.
        let whole_model = model.clone();
        let whole_label = pw_i18n::t_args("chrome.brush.whole_map", &[("tool", tool.title())]);
        let whole_map = Button::new("pw-brush-whole-map")
            .outline()
            .w_full()
            .h(px(32.0))
            .icon(
                Icon::default()
                    .path(tool_icon(tool))
                    .text_color(cx.theme().foreground),
            )
            .child(chrome_text(whole_label))
            .on_click(move |_, _, cx| {
                whole_model.update(cx, |model, cx| {
                    model.app.whole_map();
                    cx.notify();
                });
            });

        div()
            .absolute()
            .left(px(slot.x))
            .top(px(slot.y))
            .w(px(RAIL_EXPANDED_WIDTH))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .p(px(RAIL_PAD))
            .rounded(px(12.0))
            .bg(cx.theme().popover)
            .border_1()
            .border_color(cx.theme().border)
            .shadow_md()
            .child(size_row)
            .child(shape_row)
            .child(whole_map)
            .into_any_element()
    }

    /// The Measure tool's line, circle and cone choice, under or beside the dock.
    pub(crate) fn measure_panel(&self, model: &Entity<Model>, cx: &App) -> AnyElement {
        let (tool, mode, shared) = {
            let model = model.read(cx);
            (
                model.app.tool,
                model.app.measure_mode(),
                model.app.measure_shared(),
            )
        };
        if tool != Tool::Measure {
            return div().into_any_element();
        }
        let layout = self.hud_layout(cx);
        let Some(slot) = layout.rail_controls else {
            return div().into_any_element();
        };

        let mut modes = div()
            .w_full()
            .flex()
            .gap(px(6.0))
            .debug_selector(|| "pw-measure-modes".into());
        for (index, candidate, label, icon) in [
            (
                0usize,
                MeasureMode::Line,
                pw_i18n::t("chrome.measure.line"),
                "icons/ruler.svg",
            ),
            (
                1,
                MeasureMode::Circle,
                pw_i18n::t("chrome.measure.circle"),
                "icons/circle-dashed.svg",
            ),
        ] {
            let selected = mode == candidate;
            let model_for_click = model.clone();
            // Three modes share the card's 216 px, so each is a small
            // vertical tile: an icon over its word, both legible at a third
            // of the row. The held one is the primary, as everywhere else.
            let mut button = Button::new(("pw-measure-mode", index))
                .w_full()
                .h(px(MEASURE_TILE_HEIGHT))
                .flex_1()
                .selected(selected)
                .icon(
                    Icon::default()
                        .path(icon)
                        .w(px(15.0))
                        .h(px(15.0))
                        .text_color(if selected {
                            cx.theme().primary_foreground
                        } else {
                            cx.theme().muted_foreground
                        }),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .line_height(relative(1.0))
                        .child(label),
                )
                .on_click(move |_, _, cx| {
                    model_for_click.update(cx, |model, cx| {
                        model.app.set_measure_mode(candidate);
                        cx.notify();
                    });
                });
            button = if selected {
                button.primary()
            } else {
                button.outline()
            };
            modes = modes.child(button);
        }

        // Cone is its own row: three words plus their icons do not fit one
        // 216 px card, and a clipped mode name is worse than a second line.
        // It is as tall as the Line and Circle tiles, so the row reads as
        // the third member of one family rather than a short footer. The
        // full width leaves room for the longest label in any language.
        let cone_selected = mode == MeasureMode::Cone;
        let cone_model = model.clone();
        let mut cone_button = Button::new(("pw-measure-mode", 2usize))
            .w_full()
            .h(px(MEASURE_TILE_HEIGHT))
            .selected(cone_selected)
            .debug_selector(|| "pw-measure-cone".into())
            .icon(
                Icon::default()
                    .path("icons/cone.svg")
                    .w(px(15.0))
                    .h(px(15.0))
                    .text_color(if cone_selected {
                        cx.theme().primary_foreground
                    } else {
                        cx.theme().muted_foreground
                    }),
            )
            .child(chrome_text(pw_i18n::t("chrome.measure.cone")))
            .on_click(move |_, _, cx| {
                cone_model.update(cx, |model, cx| {
                    model.app.set_measure_mode(MeasureMode::Cone);
                    cx.notify();
                });
            });
        cone_button = if cone_selected {
            cone_button.primary()
        } else {
            cone_button.outline()
        };

        // The option the original does not have: the DM may show the same
        // line or circle on the players' window. It is a view option, not a
        // document setting, so it is a toggle in the Measure deck.
        let share_model = model.clone();
        let mut share_button = Button::new("pw-measure-share")
            .w_full()
            .h(px(32.0))
            .selected(shared)
            .accessibility_label(pw_i18n::t("chrome.measure.share.label"))
            .tooltip(pw_i18n::t("chrome.measure.share.tooltip"))
            .icon(Icon::default().path("icons/eye.svg").text_color(if shared {
                cx.theme().primary_foreground
            } else {
                cx.theme().muted_foreground
            }))
            .child(chrome_text(pw_i18n::t("chrome.measure.share.button")))
            .on_click(move |_, _, cx| {
                share_model.update(cx, |model, cx| {
                    let shared = model.app.measure_shared();
                    model.app.set_measure_shared(!shared);
                    cx.notify();
                });
            });
        share_button = if shared {
            share_button.primary()
        } else {
            share_button.outline()
        };

        div()
            .absolute()
            .left(px(slot.x))
            .top(px(slot.y))
            .w(px(RAIL_EXPANDED_WIDTH))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .p(px(RAIL_PAD))
            .rounded(px(12.0))
            .bg(cx.theme().popover)
            .border_1()
            .border_color(cx.theme().border)
            .shadow_md()
            .child(modes)
            .child(cone_button)
            .child(share_button)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{size, TestAppContext};

    struct CollapsedFaceProbe;

    impl Render for CollapsedFaceProbe {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .w(px(RAIL_ICON_WIDTH))
                .h(px(RAIL_BUTTON))
                .child(tool_face(Tool::Reveal, true, true, cx))
        }
    }

    struct ExpandedFaceProbe;

    impl Render for ExpandedFaceProbe {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .w(px(RAIL_EXPANDED_WIDTH - 2.0 * RAIL_PAD))
                .h(px(RAIL_BUTTON))
                .child(tool_face(Tool::Reveal, true, false, cx))
        }
    }

    fn keycap_bounds(view: impl Render + 'static) -> Option<Bounds<Pixels>> {
        let mut app_cx = TestAppContext::single();
        app_cx.update(gpui_kit::init);
        app_cx.update(|cx| cx.set_reduce_motion(true));
        let (_view, cx) = app_cx.add_window_view(move |_window, _cx| view);
        cx.simulate_resize(size(px(400.0), px(120.0)));
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
        });
        cx.debug_bounds("pw-tool-keycap")
    }

    #[::core::prelude::v1::test]
    fn the_collapsed_dock_draws_no_hotkey_badge() {
        assert!(
            keycap_bounds(CollapsedFaceProbe).is_none(),
            "the collapsed face still draws a keycap; the dock must show only the icon"
        );
    }

    #[::core::prelude::v1::test]
    fn the_expanded_dock_draws_its_hotkey_badge() {
        assert!(
            keycap_bounds(ExpandedFaceProbe).is_some(),
            "the expanded face lost its keycap"
        );
    }

    #[::core::prelude::v1::test]
    fn a_tool_label_names_the_tool_and_its_key() {
        assert_eq!(tool_label(Tool::Reveal), "Reveal, key 2");
        assert_eq!(tool_label(Tool::Select), "Select, key 1");
        assert_eq!(tool_label(Tool::Measure), "Measure, key 6");
    }
}
