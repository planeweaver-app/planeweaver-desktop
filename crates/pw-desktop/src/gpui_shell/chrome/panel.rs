//! The sheet every panel sits in, and the anatomy every panel is built from.
//!
//! One vocabulary for the right-hand panels: a section label, a field, a
//! hint, a status row, an empty state and a foot. They exist so the panels
//! cannot drift into different section rhythms; the numbers are in
//! `DESIGN.md` under *Panel anatomy*.

use super::*;

use pw_i18n::t;

/// The gap between two sections of a panel body.
pub(crate) const PANEL_SECTION_GAP: f32 = 16.0;

/// The clear room under a panel body's last section.
///
/// Measured in a real window: the scroll area's viewport is a little taller
/// than the sheet's own inner box, so a body that ends exactly at its last
/// section leaves the end of that section below the last pixel the DM can
/// scroll to. Two rows of clear room put every panel's last line inside the
/// reachable area with the sheet's own inset under it; the same shortfall is
/// why Settings' Apply used to sit at the bottom of a column that could not
/// quite reach it.
pub(crate) const PANEL_BODY_TAIL: f32 = 64.0;

/// How far the scrollbar's track sits from the sheet's right edge.
///
/// The sheet's content inset is [`PANEL_INSET`]; the bar is allowed into
/// that inset so it reads as part of the sheet's edge instead of floating a
/// finger-width inside it. Four pixels leaves the active thumb (eight wide,
/// four in from its track) eight pixels from the edge.
pub(crate) const PANEL_BAR_INSET: f32 = 4.0;

/// The extra left clearance the sheet's content keeps for a view switch
/// centred on the window.
///
/// At 1000 x 620 the centred 244 point switch ends at x = 622, while the
/// sheet's surface starts at 604 and its 16 point inset puts content at
/// 620. The switch is persistent chrome and stays above the sheet, so the
/// content starts two points further in and no line is ever covered. At
/// every wider window the clearance is invisible surplus.
pub(crate) const PANEL_SWITCH_CLEARANCE: f32 = 2.0;

/// The track width gpui-base's scrollbar reserves at the viewport's edge.
///
/// It is the active thumb's eight pixels plus four of inset on each side.
/// The body reserves this much plus [`PANEL_BAR_CLEARANCE`], so the bar can
/// never sit over a line of text.
pub(crate) const PANEL_BAR_WIDTH: f32 = 16.0;
pub(crate) const PANEL_BAR_CLEARANCE: f32 = 2.0;
pub(crate) const PANEL_BODY_RIGHT_PAD: f32 = PANEL_BAR_WIDTH + PANEL_BAR_CLEARANCE;

/// The width a field fills inside a panel sheet.
///
/// The sheet's 380 points include a 1 px border on each side; the body is
/// inset 16 on the right and 18 on the left (the 16 px inset plus the 2 px
/// clearance for the centred view switch), reaches 12 points further right
/// to meet the scrollbar's inset, and reserves the bar's 18 points. Settings'
/// selects are this wide: 338 points at either window size.
pub(crate) const PANEL_FIELD_WIDTH: f32 =
    PANEL_WIDTH - 2.0 - PANEL_INSET - (PANEL_INSET + PANEL_SWITCH_CLEARANCE)
        + (PANEL_INSET - PANEL_BAR_INSET)
        - PANEL_BODY_RIGHT_PAD;

/// The tone of a panel-level status row.
///
/// The tone names the icon's *shape* only. It never names the icon's ink or
/// the text's: in Default Light the theme's status colours are 2.28:1
/// (success), 1.92:1 (warning) and 3.76:1 (danger) against the popover, so no
/// status colour can carry a 14 px icon in that theme either.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StatusTone {
    Success,
    Warning,
    Error,
}

impl StatusTone {
    /// The shape that says what happened: a tick, a triangle or a cross.
    pub(crate) fn icon(self) -> &'static str {
        match self {
            StatusTone::Success => "icons/circle-check.svg",
            StatusTone::Warning => "icons/triangle-alert.svg",
            StatusTone::Error => "icons/circle-x.svg",
        }
    }

    /// The row's edge. A status colour is allowed only as a 1 px boundary:
    /// `danger` on the popover is 7.16:1 in dark and 3.76:1 in light, both
    /// above the 3:1 a boundary needs, and it is a line, not the message.
    /// Warning's own ink is 1.92:1 in Light, below a boundary's 3:1, so its
    /// edge is the theme's muted foreground: the icon's shape and the words
    /// already carry the state.
    fn border(self, theme: &Theme) -> Hsla {
        match self {
            StatusTone::Error => theme.danger,
            StatusTone::Warning => theme.muted_foreground,
            StatusTone::Success => theme.border,
        }
    }
}

/// The ink a status icon and its sentence wear, in every tone and theme.
///
/// Shape and words carry the state; the ink stays the theme's own foreground
/// (18.97:1 dark, 19.80:1 light), which is the only pair that clears 4.5:1 in
/// both themes.
pub(crate) fn status_ink(theme: &Theme) -> Hsla {
    theme.foreground
}

/// A panel-level status: an icon, a sentence, an opaque surface.
///
/// It replaces bare coloured text. The text is `foreground` and the icon is
/// `foreground`; the tone shows in the icon's shape and, for an error, in the
/// row's 1 px edge. `Role::Alert` tells assistive technology to announce it.
pub(crate) fn panel_status(
    tone: StatusTone,
    message: impl Into<SharedString>,
    cx: &App,
) -> AnyElement {
    let message = message.into();
    let theme = cx.theme();
    div()
        .id(format!("pw-panel-status-{message}"))
        .debug_selector(|| "pw-panel-status".into())
        .flex()
        .items_start()
        .gap(px(8.0))
        .min_h(px(32.0))
        .px(px(10.0))
        .py(px(6.0))
        .rounded(px(8.0))
        .bg(theme.muted)
        .border_1()
        .border_color(tone.border(theme))
        .role(gpui_kit::Role::Alert)
        .aria_label(message.clone())
        .child(
            div()
                .flex_shrink_0()
                .mt(px(1.0))
                .debug_selector(|| "pw-panel-status-icon".into())
                .child(
                    Icon::default()
                        .path(tone.icon())
                        .w(px(14.0))
                        .h(px(14.0))
                        .text_color(status_ink(theme)),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(12.0))
                .line_height(relative(1.4))
                .text_color(theme.foreground)
                .debug_selector(|| "pw-panel-status-text".into())
                .child(message),
        )
        .into_any_element()
}

/// A list row, marking the current one the way the deck marks selection: the
/// theme's muted fill, not a hue.
///
/// gpui-kit's `ListItem` paints its own selected state with `list_active` —
/// a blue tint in both default themes — which would be a second accent in a
/// panel whose only accent is the primary. The row keeps its click, its hover
/// and its accessible name; the fill says "this is the one" without a colour
/// of its own.
pub(crate) fn panel_row(selected: bool, row: ListItem, cx: &App) -> AnyElement {
    div()
        .rounded(px(6.0))
        .when(selected, |wrapper| wrapper.bg(cx.theme().muted))
        .child(row)
        .into_any_element()
}

/// A section: a 12 px / 600 label, then its content, 8 px below.
///
/// The label is a heading for assistive technology (level 3, under the
/// panel's own level-2 title) and 16 px below the section above it, which the
/// body column's gap provides.
pub(crate) fn panel_section(
    label: impl Into<SharedString>,
    content: AnyElement,
    cx: &App,
) -> AnyElement {
    let label = label.into();
    div()
        .flex()
        .flex_col()
        .flex_shrink_0()
        .gap(px(8.0))
        .child(
            div()
                .id(format!("pw-panel-section-{label}"))
                .aria_level(3)
                .role(gpui_kit::Role::Heading)
                .text_size(px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(cx.theme().foreground)
                .child(label),
        )
        .child(content)
        .into_any_element()
}

/// A field: a 12 px / 500 label, its control, then an optional 11 px
/// description under it.
///
/// The label is built here rather than by gpui-kit's `Field`, which renders
/// its own at 14 px — a size the One Scale Rule does not have. The weight is
/// the only difference from a section label.
pub(crate) fn panel_field(
    label: impl Into<SharedString>,
    control: AnyElement,
    description: Option<String>,
    cx: &App,
) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            div()
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(cx.theme().foreground)
                .child(label.into()),
        )
        .child(control)
        .when_some(description, |field, description| {
            field.child(panel_hint(description, cx).into_any_element())
        })
        .into_any_element()
}

/// One 11 px line of help, inside the section it explains.
///
/// Hints sit on the popover, where `muted_foreground` is 4.74:1 in Light;
/// they are never placed on a `muted` surface, where it is 4.35:1.
pub(crate) fn panel_hint(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_size(px(11.0))
        .line_height(relative(1.4))
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

/// An empty state: the condition, what to do about it, and a quiet icon.
///
/// It replaces the *content* of its section, never the whole panel: the
/// section's own action stays above it. An empty state is not a status, so it
/// carries no colour beyond the theme's muted ink.
pub(crate) fn panel_empty(
    icon: &'static str,
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    cx: &App,
) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(6.0))
        .px(px(12.0))
        .py(px(20.0))
        .child(
            Icon::default()
                .path(icon)
                .w(px(24.0))
                .h(px(24.0))
                .text_color(cx.theme().muted_foreground),
        )
        .child(
            div()
                .text_size(px(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(cx.theme().foreground)
                .child(title.into()),
        )
        .child(
            div()
                .max_w(px(240.0))
                .text_size(px(11.0))
                .line_height(relative(1.45))
                .text_center()
                .text_color(cx.theme().muted_foreground)
                .child(description.into()),
        )
        .into_any_element()
}

/// The panel's foot: a 1 px rule, then the row of actions it carries.
///
/// The foot lives outside the scroll region, so a panel's one primary action
/// is always in the same place. It is the second and last divider in the
/// system (the header separator is the first). The Share picker reuses it for
/// its Stop foot.
pub(crate) fn panel_footer(children: Vec<AnyElement>, cx: &App) -> AnyElement {
    div()
        .flex()
        .gap(px(8.0))
        .pt(px(12.0))
        .border_t_1()
        .border_color(cx.theme().border)
        .debug_selector(|| "pw-panel-footer".into())
        .children(children)
        .into_any_element()
}
/// The panel's title row: its icon and name, and the close button.
///
/// The row is centred rather than top-aligned: the close control is a 32 px
/// icon button, and top-aligning it left its icon visibly below the title's
/// line. The title and the close wrapper carry debug selectors so the layout
/// test can prove the two centres agree.
fn panel_header(
    icon: &'static str,
    title: &str,
    description: &str,
    close: impl IntoElement,
    cx: &App,
) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(9.0))
                        .child(
                            Icon::default()
                                .path(icon)
                                .w(px(18.0))
                                .h(px(18.0))
                                .text_color(cx.theme().primary),
                        )
                        .child(
                            div()
                                .id("pw-panel-title-heading")
                                .aria_level(2)
                                .role(gpui_kit::Role::Heading)
                                .text_size(px(16.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(cx.theme().foreground)
                                .debug_selector(|| "pw-panel-title".into())
                                .child(chrome_text(title.to_string())),
                        ),
                )
                .child(
                    div()
                        .debug_selector(|| "pw-panel-close".into())
                        .child(close),
                ),
        )
        .child(
            div()
                .text_size(px(12.0))
                .text_color(cx.theme().muted_foreground)
                .child(description.to_string()),
        )
        .child(Separator::horizontal())
        .into_any_element()
}

impl Panel {
    /// The panel's icon, its title and its one-line purpose.
    fn heading(self, scope: crate::SettingsScope) -> (&'static str, &'static str, &'static str) {
        match self {
            Panel::Library => (
                "icons/map.svg",
                t("panel.library.title"),
                t("panel.library.description"),
            ),
            Panel::Characters => (
                "icons/users.svg",
                t("panel.characters.title"),
                t("panel.characters.description"),
            ),
            Panel::Tokens => (
                "icons/gallery-vertical-end.svg",
                t("panel.tokens.title"),
                t("panel.tokens.description"),
            ),
            Panel::Media => (
                "icons/images.svg",
                t("panel.media.title"),
                t("panel.media.description"),
            ),
            Panel::Notes => (
                "icons/notebook-text.svg",
                t("panel.notes.title"),
                t("panel.notes.description"),
            ),
            Panel::Settings => (
                "icons/settings.svg",
                t("panel.settings.title"),
                scope.description(),
            ),
        }
    }
}

impl DmView {
    pub(crate) fn panel_card(
        &self,
        panel: Panel,
        title: &str,
        body: AnyElement,
        footer: Option<AnyElement>,
        cx: &App,
    ) -> AnyElement {
        let mut state = self.model.read(cx).chrome_input();
        state.panel_open = true;
        state.share_open = false;
        let layout = chrome_layout(
            self.model.read(cx).last_logical.0,
            self.model.read(cx).last_logical.1,
            state,
        );
        let model = self.model.clone();
        let scope = model.read(cx).app.settings_scope();
        let scroll = self.panel_scroll.clone();
        // The close button is the first element in the header, so in tab order
        // it would be the first stop inside the sheet — the way out before
        // anything in the panel. It is taken out of the tab order instead:
        // Escape and the panel keys close it, a pointer still clicks it, and
        // its accessible name stays "Close panel". GPUI's `tab_index(-1)`
        // would sort it first rather than skip it, so `tab_stop(false)` is
        // the mechanism that means "not in the tab order" here.
        let close = Button::new(format!("pw-panel-close-{panel:?}"))
            .ghost()
            .icon(Icon::default().path("icons/x.svg").w(px(16.0)).h(px(16.0)))
            .tooltip(t("panel.close.tooltip"))
            .accessibility_label(t("panel.close.label"))
            .tab_stop(false)
            .on_click(move |_, _, cx| {
                model.update(cx, |model, cx| model.close_panels(cx));
            });
        let (icon, _, description) = panel.heading(scope);
        let header = panel_header(icon, title, description, close, cx);
        panel_sheet(
            panel,
            layout.panel.expect("a panel has a sheet"),
            header,
            body,
            footer,
            // The Notes sheet divides its whole body between two regions;
            // every other panel is one natural-height column.
            panel == Panel::Notes,
            &scroll,
            cx,
        )
    }
}

/// The sheet itself: a fixed header, one scrolling body, an optional foot.
///
/// The body and the themed scrollbar are siblings inside a `relative`
/// viewport, so the thumb stays in the viewport while the content moves. The
/// foot is a sibling of both, which is what keeps a panel's primary action
/// visible at any scroll position.
#[allow(clippy::too_many_arguments)]
pub(crate) fn panel_sheet(
    panel: Panel,
    rect: HudRect,
    header: AnyElement,
    body: AnyElement,
    footer: Option<AnyElement>,
    body_fills: bool,
    scroll: &ScrollHandle,
    cx: &App,
) -> AnyElement {
    // gpui-kit's `GroupBox` is a content-sized group, not a fixed-height
    // sheet, so the panel's surface is a card built from a div with the
    // theme's popover colour, border, radius and shadow. The viewport reaches
    // into the sheet's right inset so the scrollbar sits near the edge, and
    // the body reserves the track's full width plus a clearance so no line
    // runs under it.
    div()
        .absolute()
        .left(px(rect.x))
        .top(px(rect.y))
        .w(px(PANEL_WIDTH))
        .h(px(rect.height))
        .rounded(px(14.0))
        .debug_selector(|| "pw-panel-sheet".into())
        .bg(cx.theme().popover)
        .border_1()
        .border_color(cx.theme().border)
        .shadow_lg()
        // The sheet owns every press on its own pixels, exactly as the
        // start screen's modal does: without it a press in the sheet's
        // padding would reach a map card under the sheet.
        .occlude()
        .child(
            div()
                .flex()
                .flex_col()
                .w_full()
                .h(px(rect.height))
                .min_h_0()
                .overflow_hidden()
                .p(px(PANEL_INSET))
                .pl(px(PANEL_INSET + PANEL_SWITCH_CLEARANCE))
                .gap(px(12.0))
                .child(header)
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .min_w_0()
                        // Reach from the content inset out to the bar's own
                        // 4 px inset: 12 px to the right for a 16 px inset.
                        .mr(px(-(PANEL_INSET - PANEL_BAR_INSET)))
                        .debug_selector(|| "pw-panel-viewport".into())
                        .child(
                            div()
                                .size_full()
                                .min_h_0()
                                .id(format!("pw-panel-body-{panel:?}"))
                                .pr(px(PANEL_BODY_RIGHT_PAD))
                                .track_scroll(scroll)
                                .overflow_y_scroll()
                                // The body keeps its natural height. Without
                                // this the scroll viewport's definite height
                                // reaches the column, its sections shrink to
                                // fit, and the last one is squashed to nothing
                                // — a section the DM cannot scroll to.
                                //
                                // The Notes body is the exception: it owns the
                                // viewport's full height and divides it, and
                                // only grows past it when a window too short
                                // for both regions has to scroll.
                                .child(if body_fills {
                                    div().w_full().min_h_full().flex_shrink_0().child(
                                        div()
                                            .w_full()
                                            .debug_selector(|| "pw-panel-content".into())
                                            .child(body),
                                    )
                                } else {
                                    div()
                                        .flex_shrink_0()
                                        .w_full()
                                        .pb(px(PANEL_BODY_TAIL))
                                        .child(
                                            div()
                                                .w_full()
                                                .debug_selector(|| "pw-panel-content".into())
                                                .child(body),
                                        )
                                }),
                        )
                        // The bar is a sibling of the scrolling area, not a
                        // child of it: it stays in the viewport while the
                        // content moves, so the thumb tracks the offset and
                        // dragging it scrolls the body.
                        .vertical_scrollbar(scroll),
                )
                .children(footer),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{point, size, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext};

    struct HeaderProbe;

    impl Render for HeaderProbe {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div().w(px(300.0)).p(px(12.0)).child(panel_header(
                "icons/settings.svg",
                "Settings",
                "Appearance, grid and fog.",
                Button::new("pw-probe-close")
                    .ghost()
                    .icon(Icon::default().path("icons/x.svg").w(px(16.0)).h(px(16.0))),
                cx,
            ))
        }
    }

    struct ScrollProbe {
        long: bool,
    }

    impl Render for ScrollProbe {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .w(px(200.0))
                .h(px(100.0))
                .id("pw-scroll-probe")
                .overflow_y_scrollbar()
                .child(
                    div().flex().flex_col().flex_shrink_0().child(
                        div()
                            .h(px(if self.long { 240.0 } else { 40.0 }))
                            .flex_shrink_0()
                            .debug_selector(|| "pw-scroll-content".into()),
                    ),
                )
        }
    }

    /// Two sections, a status row and a long body with a foot, drawn through
    /// the same `panel_sheet` a real panel uses.
    struct AnatomyProbe {
        scroll: ScrollHandle,
    }

    impl Render for AnatomyProbe {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let body = div()
                .flex()
                .flex_col()
                .gap(px(PANEL_SECTION_GAP))
                .child(panel_status(
                    StatusTone::Success,
                    "Copied 3 maps into Tomb.",
                    cx,
                ))
                .child(panel_section(
                    "Maps",
                    div()
                        .debug_selector(|| "pw-probe-section-content".into())
                        .h(px(1200.0))
                        .into_any_element(),
                    cx,
                ))
                .child(panel_section(
                    "Rules",
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .debug_selector(|| "pw-probe-last".into())
                        .child(
                            div()
                                .flex()
                                .gap(px(6.0))
                                .child(Button::new("pw-probe-last-button").label("Restore"))
                                .child(Button::new("pw-probe-last-button-2").label("Open")),
                        )
                        .into_any_element(),
                    cx,
                ));
            let footer = div()
                .flex()
                .gap(px(8.0))
                .pt(px(12.0))
                .border_t_1()
                .border_color(cx.theme().border)
                .child(
                    div()
                        .debug_selector(|| "pw-probe-foot-action".into())
                        .h(px(32.0)),
                )
                .into_any_element();
            let outer = div()
                .flex()
                .flex_col()
                .flex_shrink_0()
                .gap(px(PANEL_SECTION_GAP))
                .child(body);
            div().size_full().child(panel_sheet(
                Panel::Settings,
                HudRect {
                    x: 10.0,
                    y: 10.0,
                    width: PANEL_WIDTH,
                    height: 560.0,
                },
                div().h(px(40.0)).into_any_element(),
                outer.into_any_element(),
                Some(footer),
                false,
                &self.scroll,
                cx,
            ))
        }
    }

    fn draw(cx: &mut VisualTestContext) {
        cx.run_until_parked();
        cx.update(|window, cx| {
            _ = window.draw(cx);
        });
    }

    fn scroll_down(cx: &mut VisualTestContext) {
        cx.simulate_event(ScrollEvent {
            position: point(px(20.0), px(20.0)),
            delta: ScrollDelta::Pixels(point(px(0.0), px(-60.0))),
            ..Default::default()
        });
        draw(cx);
    }

    fn content_top(long: bool) -> f32 {
        let mut app_cx = TestAppContext::single();
        app_cx.update(gpui_kit::init);
        let (_view, cx) = app_cx.add_window_view(|_window, _cx| ScrollProbe { long });
        cx.simulate_resize(size(px(300.0), px(200.0)));
        draw(cx);
        let before = cx
            .debug_bounds("pw-scroll-content")
            .expect("the content")
            .top();
        scroll_down(cx);
        let after = cx
            .debug_bounds("pw-scroll-content")
            .expect("the content")
            .top();
        (after - before).as_f32()
    }

    #[::core::prelude::v1::test]
    fn the_panel_close_icon_sits_on_the_title_s_line() {
        let mut app_cx = TestAppContext::single();
        app_cx.update(gpui_kit::init);
        let (_view, cx) = app_cx.add_window_view(|_window, _cx| HeaderProbe);
        cx.simulate_resize(size(px(300.0), px(200.0)));
        draw(cx);
        let title = cx
            .debug_bounds("pw-panel-title")
            .expect("the title")
            .center()
            .y;
        let close = cx
            .debug_bounds("pw-panel-close")
            .expect("the close wrapper")
            .center()
            .y;
        assert!(
            (title - close).abs() <= px(0.5),
            "the close button's centre is {close:?}, the title's is {title:?}"
        );
    }

    #[::core::prelude::v1::test]
    fn a_panel_scrolls_only_when_its_content_overflows() {
        // Short content: the scroll area owns no travel, so a wheel event
        // leaves it where it is. gpui-component's Scrollbar hides itself for
        // the same reason (`scroll_area <= viewport`), so no thumb is drawn.
        assert_eq!(content_top(false), 0.0, "short content moved");

        // Long content: the same wheel event moves it, and the themed
        // scrollbar gpui-component overlays is the one the panel shows.
        assert!(
            content_top(true) < -1.0,
            "long content did not scroll; the panel has no scrollbar"
        );
    }

    #[::core::prelude::v1::test]
    fn a_panel_bar_sits_near_the_edge_and_clear_of_its_content() {
        let mut app_cx = TestAppContext::single();
        app_cx.update(gpui_kit::init);
        let (_view, cx) = app_cx.add_window_view(|_window, _cx| AnatomyProbe {
            scroll: ScrollHandle::new(),
        });
        cx.simulate_resize(size(px(420.0), px(620.0)));
        draw(cx);

        let sheet = cx.debug_bounds("pw-panel-sheet").expect("the sheet");
        let viewport = cx
            .debug_bounds("pw-panel-viewport")
            .expect("the scroll viewport");
        let content = cx
            .debug_bounds("pw-panel-content")
            .expect("the panel content");

        // The bar track ends at the viewport's right edge. The sheet's own
        // inset is 16 inside its 1 px border, and the viewport reaches 12 px
        // into it.
        let inner_right = sheet.right() - px(1.0);
        let bar_inset = inner_right - viewport.right();
        assert!(
            (bar_inset - px(PANEL_BAR_INSET)).abs() <= px(0.5),
            "the scrollbar viewport ends {bar_inset:?} from the sheet edge, not {}",
            PANEL_BAR_INSET
        );
        // The active thumb is eight wide with four of inset, so its outer
        // edge is another four pixels in: eight from the sheet's inner edge.
        let thumb_inset = bar_inset + px(4.0);
        assert!(
            (thumb_inset - px(8.0)).abs() <= px(0.5),
            "the thumb sits {thumb_inset:?} from the sheet edge"
        );
        let content_pad = viewport.right() - content.right();
        assert!(
            (content_pad - px(PANEL_BODY_RIGHT_PAD)).abs() <= px(0.5),
            "the content keeps {content_pad:?} from the bar's edge, not {}",
            PANEL_BODY_RIGHT_PAD
        );
        // The track starts at viewport.right - 16; the content must end
        // before it, with the two-pixel clearance.
        let track_left = viewport.right() - px(PANEL_BAR_WIDTH);
        assert!(
            content.right() <= track_left - px(PANEL_BAR_CLEARANCE) + px(0.5),
            "content {:?} reaches under the track at {track_left:?}",
            content
        );
    }

    #[::core::prelude::v1::test]
    fn a_panel_status_carries_its_word_and_its_icon() {
        let mut app_cx = TestAppContext::single();
        app_cx.update(gpui_kit::init);
        let (_view, cx) = app_cx.add_window_view(|_window, _cx| AnatomyProbe {
            scroll: ScrollHandle::new(),
        });
        cx.simulate_resize(size(px(420.0), px(620.0)));
        draw(cx);
        let row = cx.debug_bounds("pw-panel-status").expect("the status row");
        let icon = cx
            .debug_bounds("pw-panel-status-icon")
            .expect("the status icon");
        let text = cx
            .debug_bounds("pw-panel-status-text")
            .expect("the status sentence");
        assert!(
            (icon.size.width - px(14.0)).abs() <= px(0.5)
                && (icon.size.height - px(14.0)).abs() <= px(0.5),
            "the status icon is 14 px square, not {:?}",
            icon.size
        );
        assert!(
            icon.right() <= text.left(),
            "the icon sits before its sentence: {icon:?} {text:?}"
        );
        assert!(
            row.size.height >= px(32.0),
            "a status row is at least 32 px tall: {:?}",
            row.size
        );

        // The tone names the shape, never the ink. In Default Light the
        // status colours are 2.28 / 1.92 / 3.76:1 on the popover, so an icon
        // or a sentence wearing one would fail in that theme.
        let app_cx = TestAppContext::single();
        let (ink, foreground) = app_cx.update(|cx| {
            gpui_kit::init(cx);
            (status_ink(cx.theme()), cx.theme().foreground)
        });
        assert_eq!(ink, foreground, "a status wears the theme's foreground ink");
        assert_eq!(
            StatusTone::Success.icon(),
            "icons/circle-check.svg",
            "success is a tick: its shape has to say so"
        );
        assert_eq!(StatusTone::Error.icon(), "icons/circle-x.svg");
    }

    #[::core::prelude::v1::test]
    fn a_panel_footer_outlives_the_scroll_region() {
        let mut app_cx = TestAppContext::single();
        app_cx.update(gpui_kit::init);
        let (_view, cx) = app_cx.add_window_view(|_window, _cx| AnatomyProbe {
            scroll: ScrollHandle::new(),
        });
        cx.simulate_resize(size(px(420.0), px(620.0)));
        draw(cx);
        let foot_before = cx
            .debug_bounds("pw-probe-foot-action")
            .expect("the foot's action");
        let content_before = cx
            .debug_bounds("pw-probe-section-content")
            .expect("the body")
            .top();
        assert!(
            foot_before.top() > px(500.0),
            "the foot is at the bottom of the sheet: {foot_before:?}"
        );

        cx.simulate_event(ScrollEvent {
            position: point(px(100.0), px(200.0)),
            delta: ScrollDelta::Pixels(point(px(0.0), px(-300.0))),
            ..Default::default()
        });
        draw(cx);
        let content_after = cx
            .debug_bounds("pw-probe-section-content")
            .expect("the body")
            .top();
        assert!(
            content_after < content_before - px(1.0),
            "the body scrolled: {content_before:?} -> {content_after:?}"
        );
        assert_eq!(
            cx.debug_bounds("pw-probe-foot-action")
                .expect("the foot's action"),
            foot_before,
            "the foot is outside the scroll region, so it does not move"
        );
    }

    #[::core::prelude::v1::test]
    fn the_end_of_a_panel_body_can_be_reached() {
        // The last section must be scrollable into view whole: a sheet whose
        // viewport is taller than its own inner box hides the end of the
        // content at every scroll position.
        let mut app_cx = TestAppContext::single();
        app_cx.update(gpui_kit::init);
        let (_view, cx) = app_cx.add_window_view(|_window, _cx| AnatomyProbe {
            scroll: ScrollHandle::new(),
        });
        cx.simulate_resize(size(px(420.0), px(620.0)));
        draw(cx);
        for _ in 0..8 {
            cx.simulate_event(ScrollEvent {
                position: point(px(100.0), px(200.0)),
                delta: ScrollDelta::Pixels(point(px(0.0), px(-400.0))),
                ..Default::default()
            });
            draw(cx);
        }
        let viewport = cx
            .debug_bounds("pw-panel-viewport")
            .expect("the scroll viewport");
        let sheet = cx.debug_bounds("pw-panel-sheet").expect("the sheet");
        let last = cx.debug_bounds("pw-probe-last").expect("the last section");
        assert!(
            viewport.bottom() <= sheet.bottom() - px(PANEL_INSET) + px(1.5),
            "the scroll viewport ends inside the sheet: viewport {viewport:?}, sheet {sheet:?}"
        );
        assert!(
            last.bottom() <= viewport.bottom() + px(0.5),
            "the end of the body is inside the viewport: viewport {viewport:?}, last {last:?}"
        );
        assert!(
            last.top() >= viewport.top(),
            "and it is not scrolled past the top: {last:?}"
        );
        assert!(
            last.size.height >= px(32.0),
            "the last section keeps its content's height: {last:?}"
        );
    }
}
