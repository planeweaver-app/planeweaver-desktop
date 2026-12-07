//! The one glance indicator and the words it carries.

use super::*;

/// The live state the one glance pill shows.
///
/// The disk is not a word on the chrome any more: saves happen on their own.
/// The pill says what the players are seeing, and adds one visible error when
/// the last save failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GlanceTone {
    Success,
    Warning,
    Neutral,
}

/// One combined status: a word, the icon that repeats it, and its tone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct GlanceIndicator {
    pub label: &'static str,
    pub icon: &'static str,
    pub tone: GlanceTone,
    /// Whether the pill must also say the save failed.
    pub save_failed: bool,
}

/// What the only glance pill says: Live / Stale / Off, plus a save error.
pub(crate) fn live_indicator(app: &crate::App) -> GlanceIndicator {
    let (label, icon, tone) = match app.publish_state() {
        GlanceState::Live => (
            pw_i18n::t("status.live"),
            "icons/radio.svg",
            GlanceTone::Success,
        ),
        GlanceState::Stale => (
            pw_i18n::t("status.stale"),
            "icons/triangle-alert.svg",
            GlanceTone::Warning,
        ),
        _ => (
            pw_i18n::t("status.off"),
            "icons/circle-off.svg",
            GlanceTone::Neutral,
        ),
    };
    let save_failed = app.save_failed();
    GlanceIndicator {
        label,
        icon: if save_failed {
            "icons/triangle-alert.svg"
        } else {
            icon
        },
        tone: if save_failed {
            GlanceTone::Warning
        } else {
            tone
        },
        save_failed,
    }
}

fn tone_ink(tone: GlanceTone, cx: &App) -> Hsla {
    match tone {
        GlanceTone::Success => cx.theme().success,
        GlanceTone::Warning => cx.theme().warning,
        GlanceTone::Neutral => cx.theme().muted_foreground,
    }
}

/// The glance chip: an icon, its word and the theme's own opaque surface.
///
/// The surface is the popover colour, not a tint over the map: a label that
/// inherits the map's colour loses the contrast the state needs. The word
/// stays the message; the icon's shape and the theme's status ink repeat it.
fn glance_pill(indicator: GlanceIndicator, cx: &App) -> AnyElement {
    let ink = tone_ink(indicator.tone, cx);
    div()
        .h(px(28.0))
        .px(px(10.0))
        .flex()
        .items_center()
        .gap(px(6.0))
        .rounded_full()
        .bg(cx.theme().popover)
        .border_1()
        .border_color(cx.theme().border)
        .text_color(cx.theme().foreground)
        .text_size(px(11.0))
        .font_weight(FontWeight::MEDIUM)
        .child(
            Icon::default()
                .path(indicator.icon)
                .w(px(13.0))
                .h(px(13.0))
                .text_color(ink),
        )
        .child(if indicator.save_failed {
            pw_i18n::t_args("status.save_failed", &[("status", indicator.label)])
        } else {
            indicator.label.to_string()
        })
        .into_any_element()
}

impl DmView {
    pub(crate) fn glance(&self, model: &Entity<Model>, cx: &App) -> AnyElement {
        let layout = self.hud_layout(cx);
        let indicator = live_indicator(&model.read(cx).app);
        div()
            .absolute()
            .left(px(layout.glance.x))
            .top(px(layout.glance.y))
            .w(px(layout.glance.width))
            .h(px(layout.glance.height))
            .flex()
            .items_center()
            .justify_end()
            .child(glance_pill(indicator, cx))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::live_indicator;
    use super::GlanceTone;
    use crate::{App, Args};

    fn app() -> App {
        App::new(Args {
            image: None,
            grid: 70,
            maps: Vec::new(),
            player_view: false,
            player_window: false,
            token_image: None,
            list_displays: false,
            capture: None,
            dump: None,
            list_extensions: None,
        })
    }

    #[core::prelude::v1::test]
    fn the_pill_speaks_only_live_stale_or_off() {
        let mut app = app();
        let live = live_indicator(&app);
        assert_eq!(live.label, "Live");
        assert_eq!(live.icon, "icons/radio.svg");
        assert_eq!(live.tone, GlanceTone::Success);
        assert!(!live.save_failed);

        app.document.touch(pw_core::hlc::Hlc::new(9, 0, [0; 16]));
        let stale = live_indicator(&app);
        assert_eq!(stale.label, "Stale");
        assert_eq!(stale.tone, GlanceTone::Warning);

        app.document.published_fog = None;
        let off = live_indicator(&app);
        assert_eq!(off.label, "Off");
        assert_eq!(off.tone, GlanceTone::Neutral);

        for label in [live.label, stale.label, off.label] {
            assert_ne!(label, "Saved");
            assert_ne!(label, "Unsaved");
        }
    }

    #[core::prelude::v1::test]
    fn a_failed_save_is_visible_but_does_not_replace_the_live_word() {
        let mut app = app();
        app.session = Some(std::path::PathBuf::from(
            "/proc/planeweaver-pill-test/session.json",
        ));
        app.save_session();
        assert!(app.save_failed());
        let indicator = live_indicator(&app);
        assert_eq!(indicator.label, "Live", "the live word stays");
        assert!(indicator.save_failed);
        assert_eq!(indicator.icon, "icons/triangle-alert.svg");
        assert_eq!(indicator.tone, GlanceTone::Warning);
    }
}
