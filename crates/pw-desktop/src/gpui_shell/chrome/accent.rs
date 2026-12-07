//! The user-chosen accent, fitted to the theme that is wearing it.
//!
//! The product has one accent: the theme's `primary`, the key that marks the
//! held tool, the current view and the primary action. Settings lets a person
//! replace it with a preset or a colour of their own. The choice cannot be
//! pasted into the theme as-is: a yellow accent on the light deck is 1.3:1
//! against white and its own label has nowhere to go, and a navy accent on
//! the dark deck is invisible. So the pick is fitted in the theme's own space
//! (HSL, the space every gpui-kit token is already in) until
//!
//! * the accent itself clears 3:1 against the theme's popover, so a filled
//!   control is a boundary and not a smudge;
//! * the label the theme draws on it clears 4.5:1;
//! * the focus ring, which takes the accent, clears 3:1.
//!
//! The fit is reported, not silent: Settings says whether the pick was used
//! exactly or moved, and to what. A colour that cannot be fitted at all is
//! refused (there is no such colour in practice, because black and white are
//! always available, but the path exists and is tested).

use super::*;

/// The presets Settings offers, in sRGB hex.
///
/// They are a spread of hues at a saturation that survives both decks; the
/// fitting below is what makes the result readable, so a preset is a starting
/// point, not a promise of an exact hex.
pub(crate) const ACCENT_PRESETS: [&str; 8] = [
    "#3b82f6", // blue
    "#8b5cf6", // violet
    "#14b8a6", // teal
    "#10b981", // emerald
    "#f59e0b", // amber
    "#f43f5e", // rose
    "#a3a3a3", // slate
    "#fafafa", // paper
];

/// What the fitting produced, and whether it had to move the pick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct AccentFit {
    pub(crate) requested: Hsla,
    pub(crate) accent: Hsla,
    pub(crate) foreground: Hsla,
    /// The focus ring: the accent, which now clears 3:1 against the popover.
    pub(crate) ring: Hsla,
    /// The pick was moved to meet a contrast rule.
    pub(crate) adjusted: bool,
}

/// Parse `#rrggbb` (or the other forms [`Rgba::try_from`] accepts).
pub(crate) fn hsla_from_hex(text: &str) -> Option<Hsla> {
    Rgba::try_from(text).ok().map(Hsla::from)
}

/// The lowercase `#rrggbb` a person reads in Settings.
pub(crate) fn hex_from_hsla(color: Hsla) -> String {
    let rgba = Rgba::from(color);
    let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!(
        "#{:02x}{:02x}{:02x}",
        channel(rgba.r),
        channel(rgba.g),
        channel(rgba.b)
    )
}

/// The label that reads best on an accent, from the theme's own ink and
/// ground. Pure black and white are included as a last resort: a theme whose
/// ink and ground are both mid-toned still has to produce a readable key, and
/// both are the ends of the same HSL space, not a second palette.
fn best_foreground(accent: Hsla, theme: &Theme) -> Hsla {
    let mut best = theme.foreground;
    let mut best_ratio = contrast_ratio(theme.foreground, accent);
    for candidate in [
        theme.background,
        Hsla {
            h: 0.0,
            s: 0.0,
            l: 1.0,
            a: 1.0,
        },
        Hsla {
            h: 0.0,
            s: 0.0,
            l: 0.0,
            a: 1.0,
        },
    ] {
        let ratio = contrast_ratio(candidate, accent);
        if ratio > best_ratio + 0.001 {
            best = candidate;
            best_ratio = ratio;
        }
    }
    best
}

/// Fit a requested accent to a theme.
///
/// The pick keeps its hue and saturation and only its HSL lightness moves —
/// the theme's own space — until
///
/// * the accent clears 3:1 against the popover, so it is a boundary;
/// * the best label from the theme's ink and ground clears 4.5:1 on it.
///
/// The closest lightness to the pick that satisfies both wins. `None` when no
/// lightness can (a popover in the middle of the range whose best label still
/// cannot reach 4.5:1), which Settings reports as a refusal and which leaves
/// the theme untouched.
pub(crate) fn fit_accent(theme: &Theme, requested: Hsla) -> Option<AccentFit> {
    let requested = Hsla {
        a: 1.0,
        ..requested
    };
    let surface = theme.popover;

    let evaluate = |lightness: f32| {
        let accent = Hsla {
            h: requested.h,
            s: requested.s,
            l: lightness,
            a: 1.0,
        };
        let edge = contrast_ratio(accent, surface);
        if edge < 3.0 {
            return None;
        }
        let foreground = best_foreground(accent, theme);
        let text = contrast_ratio(foreground, accent);
        (text >= 4.5).then_some((accent, foreground, edge, text))
    };

    // The requested colour itself, then every lightness the theme's space can
    // express, nearest first. The scan is bounded and cheap compared with a
    // frame; it is deterministic, so the swatch preview and the applied theme
    // cannot disagree.
    let mut best: Option<(f32, Hsla, Hsla, f32, f32)> = None;
    let mut consider = |lightness: f32| {
        let Some((accent, foreground, edge, text)) = evaluate(lightness) else {
            return;
        };
        let distance = (lightness - requested.l).abs();
        let better = match best {
            None => true,
            Some((best_distance, _, _, _, best_text)) => {
                distance < best_distance - 0.0001
                    || ((distance - best_distance).abs() <= 0.0001 && text > best_text)
            }
        };
        if better {
            best = Some((distance, accent, foreground, edge, text));
        }
    };

    consider(requested.l);
    const STEPS: u16 = 400;
    for step in 0..=STEPS {
        consider(step as f32 / STEPS as f32);
    }
    drop(consider);

    let (distance, accent, foreground, edge, text) = best?;
    let adjusted = distance > 0.0001
        || contrast_ratio(requested, surface) < 3.0
        || contrast_ratio(best_foreground(requested, theme), requested) < 4.5
        || edge < 3.0
        || text < 4.5;
    Some(AccentFit {
        requested,
        accent,
        foreground,
        ring: accent,
        adjusted,
    })
}

/// Apply a fitted accent to the live theme, or leave it alone for `None`.
///
/// Every slot the primary fills is written, not only `primary`: gpui-kit's
/// button tokens are separate fields that fall back to the primary at parse
/// time, and a theme that named them explicitly would otherwise keep the old
/// key. Hover and active move toward the theme's popover, away from the label,
/// so their text keeps its contrast.
pub(crate) fn apply_accent(theme: &mut Theme, accent: Option<Hsla>) -> Option<AccentFit> {
    let fit = fit_accent(theme, accent?)?;
    let surface = theme.popover;
    let hover = mix_srgb(fit.accent, surface, 0.12);
    let active = mix_srgb(fit.accent, surface, 0.20);
    theme.primary = fit.accent;
    theme.primary_foreground = fit.foreground;
    theme.primary_hover = hover;
    theme.primary_active = active;
    theme.button_primary = fit.accent;
    theme.button_primary_foreground = fit.foreground;
    theme.button_primary_hover = hover;
    theme.button_primary_active = active;
    theme.ring = fit.ring;
    Some(fit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

    fn themes(cx: &mut App) -> Vec<(SharedString, Rc<gpui_kit::component::theme::ThemeConfig>)> {
        crate::gpui_shell::chrome::load_shipped_themes(cx);
        ThemeRegistry::global(cx)
            .sorted_themes()
            .into_iter()
            .map(|theme| (theme.name.clone(), Rc::clone(theme)))
            .collect()
    }

    #[::core::prelude::v1::test]
    fn a_hex_colour_round_trips_through_the_theme_space() {
        for text in ["#3b82f6", "#000000", "#ffffff", "#10b981"] {
            let color = hsla_from_hex(text).expect(text);
            assert_eq!(hex_from_hsla(color), text, "{text}");
        }
        assert!(hsla_from_hex("not a colour").is_none());
    }

    /// Every preset on every theme: the accent is a boundary, its label is
    /// readable, and the three boundary tokens DESIGN.md names still clear
    /// 3:1.
    #[::core::prelude::v1::test]
    fn every_preset_keeps_every_contrast_rule_on_every_theme() {
        let app_cx = TestAppContext::single();
        app_cx.update(gpui_kit::init);
        app_cx.update(|cx| {
            let themes = themes(cx);
            assert_eq!(themes.len(), 38, "every shipped theme is loaded");
            for (name, config) in themes {
                for preset in ACCENT_PRESETS {
                    let requested = hsla_from_hex(preset).expect(preset);
                    Theme::update(cx, |theme| theme.apply_config(&config));
                    let fit = Theme::update(cx, |theme| apply_accent(theme, Some(requested)))
                        .unwrap_or_else(|| panic!("{name} refused {preset}"));
                    Theme::update(cx, apply_boundary_tokens);
                    let theme = cx.theme();
                    let surface = theme.popover;
                    let accent_edge = contrast_ratio(theme.primary, surface);
                    assert!(
                        accent_edge >= 3.0,
                        "{name} / {preset}: the accent is {accent_edge:.2}:1 against its popover"
                    );
                    let text = contrast_ratio(theme.primary_foreground, theme.primary);
                    assert!(
                        text >= 4.5,
                        "{name} / {preset}: the label is {text:.2}:1 on the accent"
                    );
                    for (label, token) in [
                        ("input border", theme.input),
                        ("focus ring", theme.ring),
                        ("scrollbar thumb", theme.scrollbar_thumb),
                        ("scrollbar thumb hover", theme.scrollbar_thumb_hover),
                    ] {
                        let ratio = contrast_ratio(token, surface);
                        assert!(
                            ratio >= 3.0,
                            "{name} / {preset}: {label} is {ratio:.2}:1 against its popover"
                        );
                    }
                    assert_eq!(theme.button_primary, fit.accent);
                    assert_eq!(theme.button_primary_foreground, fit.foreground);
                }
            }
        });
    }

    /// A pick that is already legible is used exactly; one that is not is
    /// reported as adjusted and still passes.
    #[::core::prelude::v1::test]
    fn the_fit_reports_whether_it_moved_the_pick() {
        let app_cx = TestAppContext::single();
        app_cx.update(gpui_kit::init);
        app_cx.update(|cx| {
            for (mode, fine, poor) in [
                (ThemeMode::Dark, "#60a5fa", "#0a0a0a"),
                (ThemeMode::Light, "#1d4ed8", "#fefefe"),
            ] {
                Theme::change(mode, None, cx);
                Theme::update(cx, apply_boundary_tokens);
                let theme = cx.theme().clone();
                let fine = hsla_from_hex(fine).unwrap();
                let fit = fit_accent(&theme, fine).expect("a fit");
                assert!(!fit.adjusted, "{mode:?}: {fine:?} was moved");
                assert!((fit.accent.l - fine.l).abs() < 0.0001);

                let poor = hsla_from_hex(poor).unwrap();
                let fit = fit_accent(&theme, poor).expect("a fit");
                assert!(fit.adjusted, "{mode:?}: {poor:?} was not moved");
                assert!(contrast_ratio(fit.accent, theme.popover) >= 3.0);
                assert!(contrast_ratio(fit.foreground, fit.accent) >= 4.5);
            }
        });
    }
}
