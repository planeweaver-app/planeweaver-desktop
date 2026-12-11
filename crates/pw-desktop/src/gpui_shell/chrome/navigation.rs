//! The hint line, the navigation row, the view switch and Share.

use super::*;

/// The shortcut hints, in priority order: the row keeps a prefix that fits
/// and omits whole items rather than squeezing a word onto a second line.
const HINT_ITEMS: [(&str, &str); 4] = [
    ("1–6", "chrome.hint.tools"),
    ("space", "chrome.hint.players"),
    ("[ ]", "chrome.hint.brush"),
    ("Ctrl Z", "chrome.hint.undo"),
];
const HINT_GAP: f32 = 10.0;
const HINT_PADDING: f32 = 10.0;
const HINT_BORDER: f32 = 1.0;
const HINT_ITEM_GAP: f32 = 4.0;
const HINT_TEXT_SIZE: f32 = 11.0;
const HINT_KBD_PADDING: f32 = 8.0;
const HINT_KBD_MIN_WIDTH: f32 = 20.0;
/// The layout rounds each item's box up to the next point; reserve that
/// point per item so the estimate is never narrower than the painted row.
const HINT_ITEM_ROUNDING: f32 = 1.0;
/// The panel's own width is rounded too, independently of its items.
const HINT_PANEL_ROUNDING: f32 = 1.0;

/// The Kbd's own text size: `text-xs`, 0.75 rem, whatever the window's rem is.
fn hint_kbd_text_size(window: &Window) -> f32 {
    rems(0.75).to_pixels(window.rem_size()).as_f32()
}

/// The row's width at its content: the four items, their gaps, the padding
/// and the 1 px border, with nothing left over for an empty panel.
pub(crate) fn hint_content_width(widths: &[f32]) -> f32 {
    let items: f32 = widths.iter().sum();
    items
        + HINT_GAP * widths.len().saturating_sub(1) as f32
        + HINT_PADDING * 2.0
        + HINT_BORDER * 2.0
        + HINT_PANEL_ROUNDING
}

/// The width of `text` at `size`, in the window's own text system.
fn hint_text_width(window: &Window, text: &str, size: f32) -> f32 {
    let run = TextRun {
        len: text.len(),
        font: window.text_style().font(),
        color: Hsla::default(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window
        .text_system()
        .shape_line(text.to_string().into(), px(size), &[run], None)
        .width()
        .as_f32()
}

/// The width each hint item needs, in the window's own text system.
fn hint_item_widths(window: &Window) -> Vec<f32> {
    let kbd_text_size = hint_kbd_text_size(window);
    HINT_ITEMS
        .iter()
        .map(|(key, label)| {
            let label = pw_i18n::t(label);
            let kbd = (hint_text_width(window, key, kbd_text_size) + HINT_KBD_PADDING)
                .max(HINT_KBD_MIN_WIDTH);
            kbd + HINT_ITEM_GAP
                + hint_text_width(window, label, HINT_TEXT_SIZE)
                + HINT_ITEM_ROUNDING
        })
        .collect()
}

/// The hint panel at a fixed width, without its place on the window.
///
/// The width comes from [`hint_content_width`]; the panel is centered so a
/// sub-pixel measurement difference splits equally between the two sides
/// instead of eating the left padding. The first and last items carry debug
/// selectors so a test can measure the two inner paddings.
fn hint_panel(width: f32, notice: Option<&str>, cx: &App) -> AnyElement {
    let mut row = div()
        .w(px(width))
        .h(px(HINT_HEIGHT))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(HINT_GAP))
        .px(px(HINT_PADDING))
        .rounded(px(8.0))
        .bg(cx.theme().popover)
        .border_1()
        .border_color(cx.theme().border)
        .shadow_sm()
        .overflow_hidden()
        .text_size(px(HINT_TEXT_SIZE))
        .text_color(cx.theme().muted_foreground)
        .debug_selector(|| "pw-hint-panel".into());
    if let Some(notice) = notice {
        row = row.child(
            Icon::default()
                .path("icons/triangle-alert.svg")
                .w(px(14.0))
                .h(px(14.0))
                .text_color(cx.theme().warning)
                .flex_shrink_0(),
        );
        row = row.child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(notice.to_string()),
        );
    } else {
        if std::env::var_os("PLANEWEAVER_GPUI_HINT_LOG").is_some() {
            static ONCE: std::sync::Once = std::sync::Once::new();
            ONCE.call_once(|| {
                eprintln!(
                    "planeweaver: hint width {:.1}pt for {} items",
                    width,
                    HINT_ITEMS.len()
                );
            });
        }
        let last = HINT_ITEMS.len() - 1;
        for (index, (key, label)) in HINT_ITEMS.into_iter().enumerate() {
            let mut item = div()
                .flex()
                .items_center()
                .gap(px(HINT_ITEM_GAP))
                .flex_shrink_0()
                .child(Kbd::label(key))
                .child(chrome_text(pw_i18n::t(label).to_string()));
            if index == 0 {
                item = item.debug_selector(|| "pw-hint-first".into());
            }
            if index == last {
                item = item.debug_selector(|| "pw-hint-last".into());
            }
            row = row.child(item);
        }
    }
    row.into_any_element()
}

/// Which view a segment of the DM/players switch selects.
///
/// Segment 0 is the DM view and segment 1 is the players' preview. The
/// segment names its view; it is not a toggle, and it does not read which
/// segment was selected when the control was built.
pub(crate) fn view_switch_target(index: usize) -> bool {
    index == 1
}

/// Apply the state change a press on the DM/players switch makes.
///
/// This is lifted out of the button's closure so a test can press a segment
/// the way the DM does. Pressing the segment already selected asks for the
/// view already showing and changes nothing.
pub(crate) fn apply_view_segment_press(app: &mut crate::App, index: usize) {
    app.set_player_view(view_switch_target(index));
}

/// The face of the strip's compact/expand control.
///
/// The icon names the state a press asks for, not the one drawn: a compact
/// strip offers `expand`, an expanded one `collapse`. When the window's floor
/// is what keeps the strip compact, the face still offers `expand` and its
/// label carries the width the words need, so the button never pretends the
/// strip is something the window cannot draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NavToggleFace {
    /// The strip is labelled; a press asks for icons.
    Collapse,
    /// The DM asked for icons and the window honours it; a press asks for
    /// the words.
    Expand,
    /// The DM asked for the words and the window is too narrow for them; a
    /// press still asks for them and the label says the width they need.
    ExpandWhy,
}

impl NavToggleFace {
    pub(crate) fn of(expanded: bool, floored: bool) -> Self {
        if expanded {
            Self::Collapse
        } else if floored {
            Self::ExpandWhy
        } else {
            Self::Expand
        }
    }

    pub(crate) fn icon(self) -> &'static str {
        match self {
            Self::Collapse => "icons/chevron-left.svg",
            Self::Expand | Self::ExpandWhy => "icons/chevron-right.svg",
        }
    }

    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Collapse => "chrome.nav.collapse",
            Self::Expand => "chrome.nav.expand",
            Self::ExpandWhy => "chrome.nav.expand_why",
        }
    }

    /// The tooltip and the accessible name: the why form names the width the
    /// words need, so the strip's compact state always has an explanation.
    pub(crate) fn label(self) -> String {
        match self {
            Self::ExpandWhy => pw_i18n::t_args(
                self.key(),
                &[("width", &format!("{NAV_LABELLED_MIN_WIDTH:.0}"))],
            ),
            _ => pw_i18n::t(self.key()).to_string(),
        }
    }
}

impl DmView {
    /// The shortcut hint's width: its own content, or the full bar while it
    /// is carrying a players' window notice.
    pub(crate) fn hint_width(&self, model: &Entity<Model>, window: &Window, cx: &App) -> f32 {
        if model.read(cx).app.share_notice.is_some() {
            return HINT_MAX_WIDTH;
        }
        // No fixed ceiling: the layout's own fit rule decides whether the
        // measured row fits beside the navigation and the view switch. A
        // wider font then gets a wider panel instead of a clipped last word.
        hint_content_width(&hint_item_widths(window))
    }

    pub(crate) fn hint_line(&self, model: &Entity<Model>, cx: &App) -> AnyElement {
        let layout = self.hud_layout(cx);
        let Some(slot) = layout.hint else {
            return div().into_any_element();
        };
        // A placement the shell could not make stays legible: the DM has to
        // know the players' picture may be behind them. A failed save is
        // more urgent still: the work is not on disk.
        let app = &model.read(cx).app;
        let notice = app
            .share_notice
            .clone()
            .map(|notice| pw_i18n::t_args("chrome.hint.players_notice", &[("notice", &notice)]))
            .or_else(|| {
                app.save_failed()
                    .then(|| pw_i18n::t("chrome.hint.save_failed").to_string())
            });
        div()
            .absolute()
            .left(px(slot.x))
            .top(px(slot.y))
            .child(hint_panel(slot.width, notice.as_deref(), cx))
            .into_any_element()
    }

    pub(crate) fn navigation(&self, model: &Entity<Model>, cx: &App) -> AnyElement {
        let layout = self.hud_layout(cx);
        let expanded = layout.nav_expanded;
        let requested = model.read(cx).app.appearance.nav_expanded;
        let floored = requested && !expanded;
        let open_panel = panel_of(&model.read(cx).app);
        let mut row = div()
            .absolute()
            .left(px(layout.nav.x))
            .top(px(layout.nav.y))
            .w(px(layout.nav.width))
            .h(px(layout.nav.height))
            .flex()
            .gap(px(NAV_GAP))
            .p(px(NAV_PAD))
            .rounded(px(12.0))
            .bg(cx.theme().popover)
            .border_1()
            .border_color(cx.theme().border)
            .shadow_md();
        for (index, (label, key, icon, panel)) in [
            (
                pw_i18n::t("chrome.nav.maps"),
                "M",
                "icons/map.svg",
                Panel::Library,
            ),
            (
                pw_i18n::t("chrome.nav.tokens"),
                "G",
                "icons/gallery-vertical-end.svg",
                Panel::Tokens,
            ),
            (
                pw_i18n::t("chrome.nav.media"),
                "I",
                "icons/images.svg",
                Panel::Media,
            ),
            (
                pw_i18n::t("chrome.nav.notes"),
                "N",
                "icons/notebook-text.svg",
                Panel::Notes,
            ),
            (
                pw_i18n::t("chrome.nav.settings"),
                ",",
                "icons/settings.svg",
                Panel::Settings,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let model = model.clone();
            let open = open_panel == Some(panel);
            row = row.child(
                Button::new(("pw-nav", index))
                    .ghost()
                    .w_full()
                    .h_full()
                    .flex_1()
                    .selected(open)
                    .accessibility_label(pw_i18n::t_args("chrome.nav.open", &[("panel", label)]))
                    .tooltip(pw_i18n::t_args(
                        "chrome.nav.tooltip",
                        &[("panel", label), ("key", key)],
                    ))
                    .child(if expanded {
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .gap(px(7.0))
                            .child(
                                Icon::default()
                                    .path(icon)
                                    .w(px(16.0))
                                    .h(px(16.0))
                                    .text_color(cx.theme().muted_foreground),
                            )
                            .child(div().flex_1().text_size(px(12.0)).child(chrome_text(label)))
                            .child(Kbd::label(key))
                            .into_any_element()
                    } else {
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                Icon::default()
                                    .path(icon)
                                    .w(px(17.0))
                                    .h(px(17.0))
                                    .text_color(if open {
                                        cx.theme().primary
                                    } else {
                                        cx.theme().muted_foreground
                                    }),
                            )
                            .into_any_element()
                    })
                    .on_click(move |_, _, cx| {
                        model.update(cx, |model, cx| model.open_panel(panel, cx));
                    }),
            );
        }

        // The last button folds the words away or brings them back. It is the
        // dock's own footer gesture in the strip's direction, and the icon
        // names what a press asks for rather than what is drawn: a press on a
        // compact strip asks for labels even when the window's floor is what
        // keeps them off, and the tooltip carries the width they need.
        let (icon, label) = {
            let face = NavToggleFace::of(expanded, floored);
            (face.icon(), face.label())
        };
        let model_for_toggle = model.clone();
        row = row.child(
            Button::new("pw-nav-toggle")
                .ghost()
                .w(px(NAV_TOGGLE))
                .h(px(NAV_TOGGLE))
                .my(px(NAV_PAD))
                .flex_shrink_0()
                .accessibility_label(label.clone())
                .tooltip(label)
                .icon(
                    Icon::default()
                        .path(icon)
                        .w(px(16.0))
                        .h(px(16.0))
                        .text_color(cx.theme().muted_foreground),
                )
                .on_click(move |_, _, cx| {
                    model_for_toggle.update(cx, |model, cx| model.press_nav_toggle(cx));
                }),
        );
        row.into_any_element()
    }

    /// The DM/players switch, top centre over the map.
    pub(crate) fn view_switch(&self, model: &Entity<Model>, cx: &App) -> AnyElement {
        let layout = self.hud_layout(cx);
        let preview = model.read(cx).app.player_view;
        let mut row = div()
            .absolute()
            .left(px(layout.view.x))
            .top(px(layout.view.y))
            .w(px(layout.view.width))
            .h(px(layout.view.height))
            .flex()
            .gap(px(4.0))
            .p(px(4.0))
            .rounded(px(12.0))
            .bg(cx.theme().popover)
            .border_1()
            .border_color(cx.theme().border)
            .shadow_md();
        for (index, label, icon, selected) in [
            (
                0usize,
                pw_i18n::t("chrome.view.dm"),
                "icons/layout-dashboard.svg",
                !preview,
            ),
            (
                1,
                pw_i18n::t("chrome.view.players"),
                "icons/monitor-play.svg",
                preview,
            ),
        ] {
            let model = model.clone();
            let mut button = Button::new(("pw-view", index))
                .w_full()
                .h_full()
                .flex_1()
                .selected(selected)
                .accessibility_label(if selected {
                    pw_i18n::t("chrome.view.current")
                } else if index == 1 {
                    pw_i18n::t("chrome.view.show_players")
                } else {
                    pw_i18n::t("chrome.view.show_dm")
                })
                .tooltip(pw_i18n::t("chrome.view.tooltip"))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            Icon::default()
                                .path(icon)
                                .w(px(16.0))
                                .h(px(16.0))
                                .text_color(if selected {
                                    cx.theme().primary_foreground
                                } else {
                                    cx.theme().muted_foreground
                                }),
                        )
                        .child(chrome_text(label)),
                );
            button = if selected {
                button.primary()
            } else {
                button.ghost()
            };
            row = row.child(button.on_click(move |_, _, cx| {
                model.update(cx, |model, cx| model.press_view_segment(index, cx));
            }));
        }
        row.into_any_element()
    }

    /// The Share / Sharing control, under the glance pill.
    pub(crate) fn share_control(&self, model: &Entity<Model>, cx: &App) -> AnyElement {
        let layout = self.hud_layout(cx);
        let (sharing, open, label) = {
            let model = model.read(cx);
            (
                model.app.is_sharing(),
                model.app.share.open,
                model.app.share.button_label(),
            )
        };
        let ink = share_control_ink(cx.theme(), sharing, open);
        let model = model.clone();
        let mut button = Button::new("pw-share-control")
            .w(px(layout.share.width))
            .h(px(layout.share.height))
            .icon(Icon::default().path("icons/cast.svg").text_color(ink))
            .child(chrome_text(label).text_color(ink))
            .tooltip(if sharing {
                pw_i18n::t("chrome.share.live_tooltip")
            } else if open {
                pw_i18n::t("chrome.share.close_tooltip")
            } else {
                pw_i18n::t("chrome.share.open_tooltip")
            })
            .on_click(move |_, _, cx| {
                model.update(cx, |model, cx| model.toggle_share(cx));
            });
        button = if sharing {
            button.danger()
        } else if open {
            button.secondary()
        } else {
            button.primary()
        };
        div()
            .absolute()
            .left(px(layout.share.x))
            .top(px(layout.share.y))
            .w(px(layout.share.width))
            .h(px(layout.share.height))
            .rounded(px(8.0))
            .overflow_hidden()
            .bg(cx.theme().background)
            .child(button.w_full().h_full())
            .into_any_element()
    }
}

/// The ink the Share control's icon and word wear on the button's own fill.
///
/// The theme's matching foreground is not always legible on its own button
/// fill: Default Dark's danger foreground is a dark red on a light red, and
/// Default Light's danger foreground is white on red. This picks the
/// highest-contrast token from the theme's own foreground family against the
/// fill the button will paint, so every theme gets a legible cast mark
/// without a hand-kept colour.
fn share_control_ink(theme: &Theme, sharing: bool, open: bool) -> Hsla {
    let (fill, candidates): (Hsla, [Hsla; 4]) = if sharing {
        (
            theme.button_danger,
            [
                theme.button_danger_foreground,
                theme.foreground,
                theme.primary_foreground,
                theme.background,
            ],
        )
    } else if open {
        (
            theme.button_secondary,
            [
                theme.button_secondary_foreground,
                theme.foreground,
                theme.background,
                theme.primary_foreground,
            ],
        )
    } else {
        (
            theme.button_primary,
            [
                theme.button_primary_foreground,
                theme.foreground,
                theme.background,
                theme.primary_foreground,
            ],
        )
    };
    // The button's danger and secondary fills are translucent by design. The
    // control sits on an opaque background strip, so this is the colour the
    // icon actually sits on, whatever the map underneath is.
    readable_ink(theme.background.blend(fill), candidates)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::component::ThemeMode;
    use gpui_kit::{size, TestAppContext};

    struct TextProbe;

    impl Render for TextProbe {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .w(px(200.0))
                .h(px(40.0))
                .flex()
                .items_center()
                .gap(px(8.0))
                .debug_selector(|| "pw-text-row".into())
                .child(
                    div()
                        .size(px(16.0))
                        .debug_selector(|| "pw-text-icon".into())
                        .child(
                            Icon::default()
                                .path("icons/map.svg")
                                .w(px(16.0))
                                .h(px(16.0)),
                        ),
                )
                .child(
                    chrome_text("Maps")
                        .text_size(px(12.0))
                        .debug_selector(|| "pw-text-label".into()),
                )
        }
    }

    struct HintProbe;

    impl Render for HintProbe {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let width = hint_content_width(&hint_item_widths(window));
            div().size_full().child(hint_panel(width, None, cx))
        }
    }

    #[::core::prelude::v1::test]
    fn a_chrome_label_shares_the_row_s_optical_centre() {
        let mut app_cx = TestAppContext::single();
        app_cx.update(gpui_kit::init);
        let (_view, cx) = app_cx.add_window_view(|_window, _cx| TextProbe);
        cx.simulate_resize(size(px(200.0), px(80.0)));
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
        });

        let row = cx.debug_bounds("pw-text-row").expect("the row").center().y;
        let icon = cx
            .debug_bounds("pw-text-icon")
            .expect("the icon")
            .center()
            .y;
        let label = cx.debug_bounds("pw-text-label").expect("the label");
        // The tight line box is the font's own height, not 1.25 of it; that
        // is what keeps the glyphs off the descent.
        assert_eq!(label.size.height, px(12.0), "the label's line box is tight");
        // The label is centred in the row and nudged one point down to put
        // the caps, not the line box, on the row's centre.
        assert!(
            (label.center().y - row - px(1.0)).abs() <= px(0.5),
            "the label's painted centre is {:?}, the row's is {row:?}",
            label.center().y
        );
        assert_eq!(icon, row, "the icon shares the row's centre");
    }

    #[::core::prelude::v1::test]
    fn the_hint_panel_has_equal_inner_padding() {
        let mut app_cx = TestAppContext::single();
        app_cx.update(gpui_kit::init);
        app_cx.update(|cx| cx.set_reduce_motion(true));
        let (_view, cx) = app_cx.add_window_view(|_window, _cx| HintProbe);
        cx.simulate_resize(size(px(1280.0), px(720.0)));
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
        });

        let panel = cx.debug_bounds("pw-hint-panel").expect("the hint panel");
        let first = cx.debug_bounds("pw-hint-first").expect("the first hint");
        let last = cx.debug_bounds("pw-hint-last").expect("the last hint");
        let left = first.origin.x - panel.origin.x;
        let right = panel.origin.x + panel.size.width - (last.origin.x + last.size.width);
        assert!(
            (left - right).abs() < px(0.5),
            "the hint's inner padding is uneven: left {left:?}, right {right:?}"
        );
        // The panel's 1 px border, then the 10-point padding, with at most a
        // point of per-item rounding. Below 10 means the row is clipped.
        assert!(
            left >= px(HINT_PADDING) && left <= px(HINT_PADDING + HINT_BORDER + HINT_ITEM_ROUNDING),
            "the left padding is outside the declared budget: {left:?}"
        );
        assert!(
            right >= px(HINT_PADDING)
                && right <= px(HINT_PADDING + HINT_BORDER + HINT_ITEM_ROUNDING),
            "the right padding is outside the declared budget: {right:?}"
        );
    }

    /// An editor with the sample map, no window and no GPU.
    fn app() -> crate::App {
        crate::App::new(crate::Args {
            image: None,
            grid: 70,
            maps: Vec::new(),
            player_view: false,
            player_window: false,
            dump: None,
            list_extensions: None,
            token_image: None,
            list_displays: false,
            capture: None,
        })
    }

    #[::core::prelude::v1::test]
    fn a_single_press_on_each_view_segment_selects_that_view() {
        let mut app = app();
        // The switch is checked at the design size with no sheet, and at the
        // minimum window with a sheet open, where its hit area is tightest.
        for (width, height, panel_open) in [(1280.0, 720.0, false), (1000.0, 620.0, true)] {
            if panel_open {
                app.open_tokens();
            } else {
                app.close_panels();
            }
            let chrome = ChromeInput {
                panel_open,
                tool: app.tool,
                rail_collapsed: false,
                nav_expanded: false,
                share_open: false,
                hint_width: 300.0,
            };
            let layout = chrome_layout(width, height, chrome);

            // The press lands on the switch, not on the map under it.
            let x = layout.view.x + layout.view.width * 0.5;
            let y = layout.view.y + layout.view.height * 0.5;
            assert!(
                !press_reaches_map(x, y, width, height, chrome),
                "the switch owns its pixels at {width}x{height}"
            );

            // One press on Players shows the players' preview.
            apply_view_segment_press(&mut app, 1);
            assert!(
                app.player_view,
                "one press on Players selects it at {width}x{height}"
            );

            // Pressing the segment already selected changes nothing.
            apply_view_segment_press(&mut app, 1);
            assert!(
                app.player_view,
                "a second press on active Players did not fall back to the DM view"
            );

            // One press on DM view takes it back.
            apply_view_segment_press(&mut app, 0);
            assert!(
                !app.player_view,
                "one press on DM view selects it at {width}x{height}"
            );

            // Pressing the active DM segment changes nothing.
            apply_view_segment_press(&mut app, 0);
            assert!(
                !app.player_view,
                "a second press on active DM view did not fall through to Players"
            );
        }
    }

    #[::core::prelude::v1::test]
    fn the_share_control_ink_is_legible_in_every_state_and_theme() {
        let app_cx = TestAppContext::single();
        app_cx.update(gpui_kit::init);
        app_cx.update(|cx| {
            for mode in [ThemeMode::Dark, ThemeMode::Light] {
                Theme::change(mode, None, cx);
                for (sharing, open) in [(false, false), (false, true), (true, false)] {
                    let theme = cx.theme();
                    let ink = share_control_ink(theme, sharing, open);
                    let fill = if sharing {
                        theme.button_danger
                    } else if open {
                        theme.button_secondary
                    } else {
                        theme.button_primary
                    };
                    let background = theme.background.blend(fill);
                    let ratio = contrast_ratio(ink, background);
                    assert!(
                        ratio >= 4.5,
                        "{mode:?} sharing={sharing} open={open}: {ratio:.2}:1"
                    );
                }
            }
        });
    }

    #[::core::prelude::v1::test]
    fn the_hint_is_as_wide_as_what_it_says() {
        // Four items, three gaps and two paddings: no fixed 360 points.
        let widths = [60.0, 80.0, 60.0, 70.0];
        assert_eq!(
            hint_content_width(&widths),
            60.0 + 80.0
                + 60.0
                + 70.0
                + HINT_GAP * 3.0
                + HINT_PADDING * 2.0
                + HINT_BORDER * 2.0
                + HINT_PANEL_ROUNDING
        );
        // One item pays no gap; padding, border and the panel's rounding stay.
        assert_eq!(
            hint_content_width(&[42.0]),
            42.0 + HINT_PADDING * 2.0 + HINT_BORDER * 2.0 + HINT_PANEL_ROUNDING
        );
        // An empty row is padding, border and the panel's rounding.
        assert_eq!(
            hint_content_width(&[]),
            HINT_PADDING * 2.0 + HINT_BORDER * 2.0 + HINT_PANEL_ROUNDING
        );
    }
}
