//! The settings panel and the drafts it edits.

use super::panel::*;
use super::*;
use crate::gpui_shell::home::folder_label;

use std::rc::Rc;
use std::sync::OnceLock;

use gpui_kit::component::popover::{Popover, PopoverState};
use gpui_kit::component::theme::ThemeConfig;

/// Every theme file gpui-kit v0.12.0 ships, vendored from its `themes/`
/// directory so the list is complete without a network call at runtime.
const SHIPPED_THEMES: [(&str, &str); 21] = [
    ("adventure.json", include_str!("themes/adventure.json")),
    ("alduin.json", include_str!("themes/alduin.json")),
    ("asciinema.json", include_str!("themes/asciinema.json")),
    ("aurora.json", include_str!("themes/aurora.json")),
    ("ayu.json", include_str!("themes/ayu.json")),
    ("catppuccin.json", include_str!("themes/catppuccin.json")),
    ("everforest.json", include_str!("themes/everforest.json")),
    ("fahrenheit.json", include_str!("themes/fahrenheit.json")),
    ("flexoki.json", include_str!("themes/flexoki.json")),
    ("gruvbox.json", include_str!("themes/gruvbox.json")),
    ("harper.json", include_str!("themes/harper.json")),
    ("hybrid.json", include_str!("themes/hybrid.json")),
    ("jellybeans.json", include_str!("themes/jellybeans.json")),
    ("kibble.json", include_str!("themes/kibble.json")),
    (
        "macos-classic.json",
        include_str!("themes/macos-classic.json"),
    ),
    ("mellifluous.json", include_str!("themes/mellifluous.json")),
    ("molokai.json", include_str!("themes/molokai.json")),
    ("solarized.json", include_str!("themes/solarized.json")),
    ("spaceduck.json", include_str!("themes/spaceduck.json")),
    ("tokyonight.json", include_str!("themes/tokyonight.json")),
    ("twilight.json", include_str!("themes/twilight.json")),
];

/// The theme files that could not be added, with the parser's reason.
static THEME_FAILURES: OnceLock<Vec<(String, String)>> = OnceLock::new();

/// The settings screen's reading column, and the air between its sections.
///
/// A full window is not a licence to stretch a form across it: the column
/// keeps the line lengths and the scan pattern of the panel it replaces,
/// while the screen's top bar and foot use the whole width.
const SETTINGS_COLUMN: f32 = 640.0;
const SETTINGS_SECTION_GAP: f32 = 28.0;
const SETTINGS_FIELD: f32 = 520.0;

/// The build's version facts, read from the files that pin them.
///
/// `crates/pw-desktop/build.rs` resolves each one at build time: the app's
/// own version from Cargo, the core rev from the workspace manifest, the
/// three libraries from `Cargo.lock`, and the two video runners from their
/// own pins. None is typed here, so About cannot drift from what is linked.
const ABOUT_APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const ABOUT_CORE_REV: &str = env!("PLANEWEAVER_CORE_REV");
const ABOUT_GPUI_VERSION: &str = env!("PLANEWEAVER_GPUI_VERSION");
const ABOUT_GPUI_KIT_VERSION: &str = env!("PLANEWEAVER_GPUI_KIT_VERSION");
const ABOUT_WGPU_VERSION: &str = env!("PLANEWEAVER_WGPU_VERSION");
const ABOUT_FFMPEG_VERSION: &str = env!("PLANEWEAVER_FFMPEG_VERSION");
const ABOUT_TVPIPE_VERSION: &str = env!("PLANEWEAVER_TVPIPE_VERSION");

/// The projects About links to, each with the repository its own manifest
/// declares: the two Planeweaver repositories, `gpui-kit`, the GPUI snapshot
/// under Zed, wgpu, and the two video projects.
const ABOUT_PROJECTS: [(&str, &str); 7] = [
    (
        "settings.about.project.desktop",
        "https://github.com/planeweaver-app/planeweaver-desktop",
    ),
    (
        "settings.about.project.core",
        "https://github.com/planeweaver-app/planeweaver-core",
    ),
    (
        "settings.about.project.gpui_kit",
        "https://github.com/longbridge/gpui-kit",
    ),
    (
        "settings.about.project.gpui",
        "https://github.com/zed-industries/zed",
    ),
    (
        "settings.about.project.wgpu",
        "https://github.com/gfx-rs/wgpu",
    ),
    ("settings.about.project.ffmpeg", "https://ffmpeg.org/"),
    (
        "settings.about.project.tvpipe",
        "https://github.com/mitsuhiko/tvpipe",
    ),
];

/// Load every theme gpui-kit ships into the registry.
///
/// A file that does not parse is not silently dropped: it is kept with the
/// reason and named in Settings. Loading is idempotent, and a theme whose
/// name is already registered is left alone.
pub(crate) fn load_shipped_themes(cx: &mut App) -> Vec<(String, String)> {
    let mut failures = Vec::new();
    for (file, body) in SHIPPED_THEMES {
        if let Err(error) = ThemeRegistry::global_mut(cx).load_themes_from_str(body) {
            failures.push((file.to_string(), error.to_string()));
        }
    }
    let _ = THEME_FAILURES.set(failures.clone());
    failures
}

/// The theme files that could not be added, for the panel to name.
pub(crate) fn theme_failures() -> &'static [(String, String)] {
    THEME_FAILURES.get().map(Vec::as_slice).unwrap_or_default()
}

/// Load the chosen theme and paint the person's accent over it.
///
/// A theme file resets every colour, including the primary and its label, so
/// the accent is applied again after every theme change as well as after an
/// accent change. The boundary pass runs last and may leave the ring alone,
/// because the fitted accent already clears 3:1.
///
/// While the accent follows the theme, nothing is painted over the config:
/// its own primary is the accent, and it changes with the theme by
/// construction.
pub(crate) fn apply_appearance_to_theme(cx: &mut App, appearance: &pw_app::Appearance) {
    let named = ThemeRegistry::global(cx)
        .themes()
        .get(appearance.theme.as_str())
        .cloned();
    if let Some(config) = named {
        Theme::update(cx, |theme| theme.apply_config(&config));
    }
    Theme::update(cx, apply_product_theme_style);
    let accent = appearance
        .accent_color()
        .and_then(|accent| hsla_from_hex(&accent.to_hex()));
    Theme::update(cx, |theme| {
        apply_accent(theme, accent);
    });
    Theme::update(cx, apply_boundary_tokens);
}

/// The accent the theme is wearing, and the fit that produced it.
///
/// The theme's own accent is used exactly as the theme defines it. A picked
/// colour is fitted in the theme's own space; when no lightness can satisfy
/// the contrast rules the theme's own accent stays, which is what Settings
/// reports as a refusal.
pub(crate) fn effective_accent(
    theme: &Theme,
    choice: pw_app::AccentChoice,
) -> (Hsla, Option<AccentFit>) {
    match choice {
        pw_app::AccentChoice::Theme => (theme.primary, None),
        pw_app::AccentChoice::Custom(accent) => {
            let requested = hsla_from_hex(&accent.to_hex()).unwrap_or(theme.primary);
            match fit_accent(theme, requested) {
                Some(fit) => (fit.accent, Some(fit)),
                None => (theme.primary, None),
            }
        }
    }
}

/// Persist the appearance and repaint the chrome from it.
pub(crate) fn commit_appearance(
    cx: &mut App,
    model: &Entity<Model>,
    change: impl FnOnce(&mut pw_app::App),
) {
    model.update(cx, |model, _| {
        change(&mut model.app);
        let _ = model.app.save_appearance();
    });
    let appearance = model.read(cx).app.appearance.clone();
    apply_appearance_to_theme(cx, &appearance);
}

/// One entry in the theme menu: its name, its mode and the config to apply.
type ThemeEntry = (SharedString, ThemeMode, Rc<ThemeConfig>);

/// The width a Settings select fills in each presentation.
///
/// The field and its popup are one column: the trigger fills this width, and
/// the popup takes the same number instead of a width of its own. The sheet's
/// value is derived from the panel's anatomy ([`PANEL_FIELD_WIDTH`]); the
/// screen's is the 520 point field inside its 640 point column. A popover is
/// drawn in a separate layer, so it cannot inherit the trigger's layout
/// width, but both sides can agree on the field they belong to.
fn select_width(scope: crate::SettingsScope) -> f32 {
    match scope {
        crate::SettingsScope::Document => PANEL_FIELD_WIDTH,
        crate::SettingsScope::Global => SETTINGS_FIELD,
    }
}

/// The shared popup surface of a Settings select.
///
/// It takes exactly the width of the field the trigger fills, so the list is
/// neither narrower nor wider than its control. The padding and border sit
/// inside that width, as they do on the trigger, so the two agree in the 338
/// point sheet and the 520 point screen column. The popover may slide at a
/// window edge to stay inside it, but it is never resized.
fn select_popup(width: f32, debug: &'static str, list: impl IntoElement, theme: &Theme) -> Div {
    div()
        .w(px(width))
        .p(px(4.0))
        .rounded(px(10.0))
        .bg(theme.popover)
        .border_1()
        .border_color(theme.border)
        .shadow_lg()
        .debug_selector(move || debug.into())
        .child(list)
}

/// The theme control and its menu.
///
/// The trigger is an ordinary button; the list is a popover anchored under
/// it. A popover is drawn in its own layer, so opening it does not push the
/// rest of Settings down: the panel's layout is the same open and closed.
/// The list scrolls, marks the active theme and is reached with the keyboard
/// through the trigger and the menu's tab group.
pub(crate) fn theme_menu(
    themes: Vec<ThemeEntry>,
    active: SharedString,
    open: Rc<std::cell::Cell<bool>>,
    model: Option<Entity<Model>>,
    width: f32,
    cx: &App,
) -> impl IntoElement {
    let active_mode = themes
        .iter()
        .find(|(name, _, _)| *name == active)
        .map(|(_, mode, _)| *mode)
        .unwrap_or(ThemeMode::Dark);
    let icon = if active_mode.is_dark() {
        "icons/moon.svg"
    } else {
        "icons/sun.svg"
    };
    let trigger = Button::new("pw-theme-select")
        .outline()
        .w_full()
        .h(px(32.0))
        .child(
            div()
                // Fill what is left beside the caret instead of claiming the
                // whole content row: `w_full` here squeezes the caret out of
                // the control's own padding.
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(8.0))
                .debug_selector(|| "pw-theme-label".into())
                .child(
                    Icon::default()
                        .path(icon)
                        .w(px(14.0))
                        .h(px(14.0))
                        .text_color(cx.theme().muted_foreground),
                )
                .child(chrome_text(active.clone())),
        )
        .dropdown_caret(true)
        .tooltip(pw_i18n::t("settings.theme.tooltip"))
        .accessibility_label(pw_i18n::t_args(
            "settings.theme.label",
            &[("theme", active.as_ref())],
        ))
        .debug_selector(|| "pw-theme-trigger".into());
    let open_for_change = open.clone();
    let content_themes = themes;
    let content_active = active;
    let content_open = open.clone();
    let content_model = model;
    let menu =
        move |_state: &mut PopoverState, _window: &mut Window, cx: &mut Context<PopoverState>| {
            let mut list = div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .w_full()
                .max_h(px(300.0))
                .id("pw-theme-list")
                .overflow_y_scrollbar()
                .debug_selector(|| "pw-theme-list".into());
            for (index, (name, mode, config)) in content_themes.iter().enumerate() {
                let selected = content_active == *name;
                let config = Rc::clone(config);
                let name_for_tooltip = name.clone();
                let name_for_state = name.clone();
                let open = content_open.clone();
                let model = content_model.clone();
                let mut row = Button::new(("pw-theme-option", index))
                    .w_full()
                    .h(px(28.0))
                    .selected(selected)
                    .debug_selector(move || format!("pw-theme-option-{index}"))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                Icon::default()
                                    .path(if mode.is_dark() {
                                        "icons/moon.svg"
                                    } else {
                                        "icons/sun.svg"
                                    })
                                    .w(px(13.0))
                                    .h(px(13.0))
                                    .text_color(if selected {
                                        cx.theme().primary_foreground
                                    } else {
                                        cx.theme().muted_foreground
                                    }),
                            )
                            .child(chrome_text(name.clone())),
                    )
                    .tooltip(pw_i18n::t_args(
                        "settings.theme.use",
                        &[("theme", name_for_tooltip.as_ref())],
                    ))
                    .accessibility_label(pw_i18n::t_args(
                        "settings.theme.use",
                        &[("theme", name_for_tooltip.as_ref())],
                    ))
                    .on_click(move |_, _, cx| {
                        if let Some(model) = &model {
                            let model = model.clone();
                            commit_appearance(cx, &model, |app| {
                                app.set_theme_name(name_for_state.clone());
                            });
                        } else {
                            Theme::update(cx, |theme| theme.apply_config(&config));
                            Theme::update(cx, apply_product_theme_style);
                            Theme::update(cx, apply_boundary_tokens);
                        }
                        open.set(false);
                        cx.refresh_windows();
                    });
                row = if selected { row.primary() } else { row.ghost() };
                list = list.child(row);
            }
            select_popup(width, "pw-theme-menu", list, cx.theme())
        };

    // The width is part of the identity: the same menu opened over the start
    // screen (520) and then over the map's sheet (338) is two layouts, and a
    // popover kept open across that change must build its list at the new
    // width instead of reusing the old layer.
    Popover::new(("pw-theme-popover", width.to_bits() as usize))
        .appearance(false)
        .anchor(Anchor::TopLeft)
        .trigger_style(StyleRefinement::default().w_full())
        .trigger(trigger)
        .open(open_for_change.get())
        .on_open_change(move |is_open, _, cx| {
            open_for_change.set(*is_open);
            cx.refresh_windows();
        })
        .content(menu)
}

/// The catalogue key for a language's own name.
fn language_name_key(language: pw_i18n::Language) -> &'static str {
    match language {
        pw_i18n::Language::English => "locale.english.name",
        pw_i18n::Language::Spanish => "locale.spanish.name",
        pw_i18n::Language::Chinese => "locale.chinese.name",
    }
}

/// The language control and its menu.
///
/// The same anatomy as the theme menu: an outline trigger that shows the
/// current choice, a popover list that marks it and closes on a pick. The
/// list is short, so it does not scroll; a language added later appears here
/// without a second table.
fn language_menu(
    active: pw_i18n::Language,
    open: Rc<std::cell::Cell<bool>>,
    model: Entity<Model>,
    width: f32,
    cx: &App,
) -> impl IntoElement {
    let active_name = pw_i18n::t_for(active, language_name_key(active));
    let trigger = Button::new("pw-language-select")
        .outline()
        .w_full()
        .h(px(32.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(8.0))
                .debug_selector(|| "pw-language-label".into())
                .child(
                    Icon::default()
                        .path("icons/languages.svg")
                        .w(px(14.0))
                        .h(px(14.0))
                        .text_color(cx.theme().muted_foreground),
                )
                .child(chrome_text(active_name)),
        )
        .dropdown_caret(true)
        .tooltip(pw_i18n::t("settings.language.tooltip"))
        .accessibility_label(pw_i18n::t_args(
            "settings.language.label",
            &[("language", active_name)],
        ))
        .debug_selector(|| "pw-language-trigger".into());
    let open_for_change = open.clone();
    let content_open = open.clone();
    let menu =
        move |_state: &mut PopoverState, _window: &mut Window, cx: &mut Context<PopoverState>| {
            let mut list = div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .w_full()
                .id("pw-language-list")
                .debug_selector(|| "pw-language-list".into());
            for (index, language) in pw_i18n::Language::ALL.into_iter().enumerate() {
                let selected = language == active;
                let name = pw_i18n::t_for(language, language_name_key(language)).to_string();
                let model = model.clone();
                let open = content_open.clone();
                // The row is the language's own name and the menu's active
                // marker (the selected fill); there is no icon per item.
                let mut row = Button::new(("pw-language-option", index))
                    .w_full()
                    .h(px(30.0))
                    .selected(selected)
                    .debug_selector(move || format!("pw-language-option-{}", language.tag()))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .child(chrome_text(name.clone())),
                    )
                    .tooltip(pw_i18n::t_args(
                        "settings.language.choose",
                        &[("language", &name)],
                    ))
                    .accessibility_label(pw_i18n::t_args(
                        "settings.language.choose",
                        &[("language", &name)],
                    ))
                    .on_click(move |_, window, cx| {
                        commit_appearance(cx, &model, |app| {
                            app.set_language_tag(Some(language.tag().to_string()));
                        });
                        pw_i18n::set_language(language);
                        let title = model.read(cx).app.title();
                        window.set_window_title(&tagged(&title));
                        open.set(false);
                        cx.refresh_windows();
                    });
                row = if selected { row.primary() } else { row.ghost() };
                list = list.child(row);
            }
            select_popup(width, "pw-language-menu", list, cx.theme())
        };

    // Same reason as the theme menu: the width is part of the popover's
    // identity so a scope change rebuilds the list at the new field width.
    Popover::new(("pw-language-popover", width.to_bits() as usize))
        .appearance(false)
        .anchor(Anchor::TopLeft)
        .trigger_style(StyleRefinement::default().w_full())
        .trigger(trigger)
        .open(open_for_change.get())
        .on_open_change(move |is_open, _, cx| {
            open_for_change.set(*is_open);
            cx.refresh_windows();
        })
        .content(menu)
}

impl DmView {
    /// The theme as one closed control: its button opens the list.
    ///
    /// The list is read from the registry rather than written here, so a
    /// theme added later appears without a second table.
    fn theme_selector(
        &self,
        model: &Entity<Model>,
        scope: crate::SettingsScope,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let themes: Vec<_> = ThemeRegistry::global(cx)
            .sorted_themes()
            .into_iter()
            .map(|theme| (theme.name.clone(), theme.mode, Rc::clone(theme)))
            .collect();
        let active = Theme::global(cx).theme_name().clone();
        let width = select_width(scope);
        div()
            .w(px(width))
            .child(theme_menu(
                themes,
                active,
                self.theme_menu_open.clone(),
                Some(model.clone()),
                width,
                cx,
            ))
            .into_any_element()
    }

    /// The language: English, Spanish or Chinese, applied immediately.
    fn language_selector(
        &self,
        model: &Entity<Model>,
        scope: crate::SettingsScope,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active = model.read(cx).app.appearance.resolved_language();
        let width = select_width(scope);
        panel_field(
            pw_i18n::t("settings.language.title"),
            div()
                .w(px(width))
                .child(language_menu(
                    active,
                    self.language_menu_open.clone(),
                    model.clone(),
                    width,
                    cx,
                ))
                .into_any_element(),
            Some(pw_i18n::t("settings.language.hint").to_string()),
            cx,
        )
        .into_any_element()
    }

    /// The accent: the picker, its hex value, the way back to the theme's
    /// own, and the colours that were used recently.
    ///
    /// The picker and the hex label show the colour the deck is wearing now.
    /// While the accent follows the theme that is the theme's own primary,
    /// so both move with a theme change; a picked colour is fitted for
    /// contrast and the hex reads the fitted value. The line under the
    /// control says which happened: the theme's own, used exactly, moved for
    /// contrast, or refused. With no history yet, the row offers the
    /// theme-tested suggestions instead of pretending they were used.
    fn accent_selector(&self, model: &Entity<Model>, cx: &mut Context<Self>) -> AnyElement {
        let choice = model.read(cx).app.appearance.accent;
        let theme = cx.theme().clone();
        let (effective, fit) = effective_accent(&theme, choice);
        let hex = hex_from_hsla(effective);

        let picker = ColorPicker::new(&self.accent_picker)
            .w(px(36.0))
            .accessibility_label(pw_i18n::t("settings.accent.custom.label"))
            .into_any_element();
        let hex_label = div()
            .id("pw-accent-hex")
            .aria_label(pw_i18n::t_args(
                "settings.accent.hex.label",
                &[("colour", &hex)],
            ))
            .text_size(px(12.0))
            .font_family(theme.mono_font_family.clone())
            .text_color(theme.foreground)
            .debug_selector(|| "pw-accent-hex".into())
            .child(hex.clone());

        let model_for_reset = model.clone();
        let picker_for_reset = self.accent_picker.clone();
        let reset = Button::new("pw-accent-reset")
            .ghost()
            .h(px(30.0))
            .disabled(choice.is_theme())
            .icon(
                Icon::default()
                    .path("icons/rotate-ccw.svg")
                    .w(px(13.0))
                    .h(px(13.0))
                    .text_color(theme.muted_foreground),
            )
            .label(pw_i18n::t("settings.accent.reset"))
            .tooltip(pw_i18n::t("settings.accent.reset.tooltip"))
            .accessibility_label(pw_i18n::t("settings.accent.reset.label"))
            .on_click(move |_, window, cx| {
                commit_appearance(cx, &model_for_reset, |app| {
                    app.set_accent_choice(pw_app::AccentChoice::Theme);
                });
                let base = cx.theme().primary;
                picker_for_reset.update(cx, |state, cx| state.set_value(base, window, cx));
                cx.refresh_windows();
            })
            .into_any_element();

        let recent = model.read(cx).app.appearance.recent_accents.clone();
        let (recent_label, colours) = if recent.is_empty() {
            (
                pw_i18n::t("settings.accent.suggestions"),
                ACCENT_PRESETS
                    .iter()
                    .filter_map(|preset| pw_app::appearance::AccentColor::parse(preset))
                    .collect::<Vec<_>>(),
            )
        } else {
            (pw_i18n::t("settings.accent.recent"), recent)
        };
        let mut swatches = div().flex().items_center().gap(px(4.0)).flex_wrap();
        for (index, accent) in colours.iter().enumerate() {
            let accent = *accent;
            let colour = hsla_from_hex(&accent.to_hex()).unwrap_or(theme.primary);
            let accent_fit = fit_accent(&theme, colour);
            let shown = accent_fit.map(|fit| fit.accent).unwrap_or(colour);
            let label_colour = accent_fit
                .map(|fit| fit.foreground)
                .unwrap_or(theme.primary_foreground);
            let selected = choice == pw_app::AccentChoice::Custom(accent);
            let name = accent.to_hex();
            let model_for_swatch = model.clone();
            let picker_for_swatch = self.accent_picker.clone();
            swatches = swatches.child(
                Button::new(("pw-accent-recent", index))
                    .ghost()
                    .w(px(26.0))
                    .h(px(26.0))
                    .selected(selected)
                    .debug_selector(move || format!("pw-accent-recent-{index}"))
                    .child(
                        div()
                            .w(px(16.0))
                            .h(px(16.0))
                            .rounded(px(4.0))
                            .bg(shown)
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(selected, |square| {
                                square.child(
                                    Icon::default()
                                        .path("icons/check.svg")
                                        .w(px(11.0))
                                        .h(px(11.0))
                                        .text_color(label_colour),
                                )
                            }),
                    )
                    .tooltip(pw_i18n::t_args(
                        "settings.accent.preset.tooltip",
                        &[("colour", &name)],
                    ))
                    .accessibility_label(pw_i18n::t_args(
                        "settings.accent.preset.tooltip",
                        &[("colour", &name)],
                    ))
                    .on_click(move |_, window, cx| {
                        commit_appearance(cx, &model_for_swatch, |app| {
                            app.set_accent(Some(accent));
                        });
                        let picker = picker_for_swatch.clone();
                        picker.update(cx, |state, cx| {
                            state.set_value(colour, window, cx);
                        });
                        cx.refresh_windows();
                    }),
            );
        }
        let recent_row = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .flex_wrap()
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(theme.muted_foreground)
                    .child(recent_label),
            )
            .child(swatches);

        let note = match (choice, fit) {
            (pw_app::AccentChoice::Theme, _) => {
                pw_i18n::t("settings.accent.using_theme").to_string()
            }
            (pw_app::AccentChoice::Custom(_), Some(fit)) if !fit.adjusted => pw_i18n::t_args(
                "settings.accent.used",
                &[
                    ("colour", &hex_from_hsla(fit.accent)),
                    (
                        "text",
                        &format!("{:.1}", contrast_ratio(fit.foreground, fit.accent)),
                    ),
                    (
                        "edge",
                        &format!("{:.1}", contrast_ratio(fit.accent, theme.popover)),
                    ),
                ],
            ),
            (pw_app::AccentChoice::Custom(_), Some(fit)) => pw_i18n::t_args(
                "settings.accent.adjusted",
                &[
                    ("applied", &hex_from_hsla(fit.accent)),
                    ("requested", &hex_from_hsla(fit.requested)),
                ],
            ),
            (pw_app::AccentChoice::Custom(accent), None) => {
                pw_i18n::t_args("settings.accent.refused", &[("colour", &accent.to_hex())])
            }
        };

        let control = div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(10.0))
                    .child(picker)
                    .child(hex_label)
                    .child(reset),
            )
            .child(recent_row)
            .into_any_element();

        panel_field(pw_i18n::t("settings.accent.title"), control, Some(note), cx).into_any_element()
    }
}

impl DmView {
    /// The global sheet's Library section: the folders Planeweaver scans.
    ///
    /// The rows are a draft. Removing one costs nothing until Apply, and the
    /// configuration file is named with a way to look at it, so the file is
    /// not a secret the app owns.
    fn library_roots_section(&self, model: &Entity<Model>, cx: &mut Context<Self>) -> AnyElement {
        let roots = model.read(cx).app.settings_roots.clone();
        let mut list = div().flex().flex_col().gap(px(6.0));
        for (index, root) in roots.iter().enumerate() {
            let path = root.clone();
            let label = folder_label(root);
            let model_for_remove = model.clone();
            let remove = Button::new(("pw-settings-root-remove", index))
                .ghost()
                .w(px(24.0))
                .h(px(24.0))
                .icon(
                    Icon::default()
                        .path("icons/x.svg")
                        .w(px(13.0))
                        .h(px(13.0))
                        .text_color(cx.theme().muted_foreground),
                )
                .tooltip(pw_i18n::t_args(
                    "settings.library.remove.tooltip",
                    &[("path", &path.display().to_string())],
                ))
                .accessibility_label(pw_i18n::t_args(
                    "settings.library.remove.tooltip",
                    &[("path", &path.display().to_string())],
                ))
                .on_click(move |_, _, cx| {
                    model_for_remove.update(cx, |model, cx| {
                        model.app.settings_remove_root(index);
                        cx.notify();
                    });
                })
                .into_any_element();
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .h(px(32.0))
                    .px(px(8.0))
                    .rounded(px(6.0))
                    .bg(cx.theme().muted)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(11.0))
                            // On the muted fill, the light theme's muted ink
                            // is 4.2:1; the folder's own name uses foreground.
                            .text_color(cx.theme().foreground)
                            .child(label),
                    )
                    .child(remove),
            );
        }
        if roots.is_empty() {
            list = list.child(
                div()
                    .text_size(px(11.0))
                    .text_color(cx.theme().foreground)
                    .child(pw_i18n::t("settings.library.empty")),
            );
        }

        let model_for_add = model.clone();
        let add = Button::new("pw-settings-add-root")
            .ghost()
            .h(px(30.0))
            .icon(
                Icon::default()
                    .path("icons/plus.svg")
                    .w(px(14.0))
                    .h(px(14.0)),
            )
            .label(pw_i18n::t("settings.library.add"))
            .tooltip(pw_i18n::t("settings.library.add.tooltip"))
            .accessibility_label(pw_i18n::t("settings.library.add.label"))
            .self_start()
            .on_click(move |_, _, cx| {
                model_for_add.update(cx, |model, cx| {
                    model.home_choose_path(crate::PathTarget::LibraryRoot, cx);
                });
            })
            .into_any_element();

        let config = pw_store::library::library_config_path();
        let config_label = folder_label(&config);
        let model_for_reveal = model.clone();
        let config_for_reveal = config.clone();
        let reveal = Button::new("pw-settings-reveal-config")
            .ghost()
            .h(px(30.0))
            .icon(
                Icon::default()
                    .path("icons/folder-open.svg")
                    .w(px(14.0))
                    .h(px(14.0)),
            )
            .label(pw_i18n::t("settings.library.reveal"))
            .tooltip(pw_i18n::t("settings.library.reveal.tooltip"))
            .accessibility_label(pw_i18n::t("settings.library.reveal.label"))
            .self_start()
            .on_click(move |_, _, cx| {
                model_for_reveal.update(cx, |model, cx| {
                    model.reveal_in_file_manager(config_for_reveal.clone(), cx);
                });
            })
            .into_any_element();

        // How a note opens is the one behaviour the file manager has, so it
        // ends this section instead of getting a header of its own. The
        // choice is one binary and it is stored with the list/grid view in
        // `notes.json`, not with the map.
        let model_for_open = model.clone();
        let open_double = model.read(cx).app.note_open() == crate::NoteOpen::Double;
        let open_notes = panel_field(
            pw_i18n::t("settings.notes.open"),
            Checkbox::new("pw-settings-note-open")
                .label(pw_i18n::t("settings.notes.open.double"))
                .checked(open_double)
                .on_change(move |checked, _, cx| {
                    let checked = *checked;
                    model_for_open.update(cx, |model, _| {
                        model.app.set_note_open(if checked {
                            crate::NoteOpen::Double
                        } else {
                            crate::NoteOpen::Single
                        });
                    });
                })
                .into_any_element(),
            Some(pw_i18n::t("settings.notes.open.hint").to_string()),
            cx,
        );

        panel_section(
            pw_i18n::t("settings.library.title"),
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(panel_hint(pw_i18n::t("settings.library.hint"), cx).into_any_element())
                .child(list)
                .child(add)
                .child(
                    panel_hint(
                        pw_i18n::t_args("settings.library.config", &[("path", &config_label)]),
                        cx,
                    )
                    .into_any_element(),
                )
                .child(reveal)
                .child(div().mt(px(8.0)).child(open_notes))
                .into_any_element(),
            cx,
        )
    }

    /// The settings body: the sections, without the screen around them.
    fn settings_body(
        &self,
        model: &Entity<Model>,
        scope: crate::SettingsScope,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (map_width, map_height, current_columns, current_rows, current_grid, current_preset) = {
            let model = model.read(cx);
            let app = &model.app;
            let (columns, rows) = app.document.fog_resolution();
            (
                app.document.size().0,
                app.document.size().1,
                columns,
                rows,
                app.document.grid.square_size,
                app.fog_preset(),
            )
        };
        let (grid_to_dm, grid_to_players, measure_metres) = {
            let model = model.read(cx);
            (
                model.app.settings_grid_to_dm,
                model.app.settings_grid_to_players,
                model.app.settings_measure_metres,
            )
        };
        let mut body = div().flex().flex_col().gap(px(SETTINGS_SECTION_GAP));

        // The screen's own result, when Apply wrote or refused. A success is
        // a toast; the failure stays here, where the fields that caused it
        // are.
        if scope == crate::SettingsScope::Global {
            if let Some(error) = model.read(cx).app.settings_error.clone() {
                body = body.child(panel_status(StatusTone::Error, error, cx));
            }
        }

        // A theme file that would not parse is a screen-level error, so it is
        // the first thing in the body, as a status row with its reason.
        for (file, reason) in theme_failures() {
            body = body.child(panel_status(
                StatusTone::Error,
                format!("{file} could not be added: {reason}"),
                cx,
            ));
        }

        // Appearance. The three controls are fields of one section, in the
        // order a person meets them: the whole deck, then its accent, then
        // the language.
        let theme_count = ThemeRegistry::global(cx).themes().len();
        body = body.child(panel_section(
            pw_i18n::t("settings.appearance.title"),
            div()
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(panel_field(
                    pw_i18n::t("settings.theme.title"),
                    self.theme_selector(model, scope, cx),
                    None,
                    cx,
                ))
                .child(self.accent_selector(model, cx))
                .child(self.language_selector(model, scope, cx))
                .child(
                    panel_hint(
                        pw_i18n::t_args(
                            "settings.appearance.hint",
                            &[("count", &theme_count.to_string())],
                        ),
                        cx,
                    )
                    .into_any_element(),
                )
                .into_any_element(),
            cx,
        ));

        // The start screen has no document, so its screen ends at what is
        // global: the folders the campaigns are found in.
        if scope == crate::SettingsScope::Global {
            return body
                .child(self.library_roots_section(model, cx))
                .child(self.about_section(model, cx))
                .into_any_element();
        }

        // Grid: the square size, the two grid switches, and the map's own
        // size as the context those numbers belong to.
        let squares_across = if current_grid > 0 {
            (map_width / current_grid as f32).round().max(1.0) as u32
        } else {
            0
        };
        let grid_description = if squares_across > 0 {
            pw_i18n::t_args(
                "settings.grid.now",
                &[
                    ("size", &current_grid.to_string()),
                    ("squares", &squares_across.to_string()),
                ],
            )
        } else {
            pw_i18n::t_args(
                "settings.grid.now_short",
                &[("size", &current_grid.to_string())],
            )
        };
        let model_for_dm = model.clone();
        let model_for_players = model.clone();
        body = body.child(panel_section(
            pw_i18n::t("settings.grid.title"),
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(panel_field(
                    pw_i18n::t("settings.grid.square"),
                    Input::new(&self.grid_input).into_any_element(),
                    Some(grid_description),
                    cx,
                ))
                .child(
                    panel_hint(
                        pw_i18n::t_args(
                            "settings.grid.map_size",
                            &[
                                ("width", &map_width.to_string()),
                                ("height", &map_height.to_string()),
                            ],
                        ),
                        cx,
                    )
                    .into_any_element(),
                )
                .child(
                    Checkbox::new("pw-grid-dm")
                        .label(pw_i18n::t("settings.grid.show_dm"))
                        .checked(grid_to_dm)
                        .on_change(move |checked, _, cx| {
                            let checked = *checked;
                            model_for_dm
                                .update(cx, |model, _| model.app.settings_grid_to_dm = checked);
                        }),
                )
                .child(
                    Checkbox::new("pw-grid-players")
                        .label(pw_i18n::t("settings.grid.show_players"))
                        .checked(grid_to_players)
                        .on_change(move |checked, _, cx| {
                            let checked = *checked;
                            model_for_players.update(cx, |model, _| {
                                model.app.settings_grid_to_players = checked
                            });
                        }),
                )
                .into_any_element(),
            cx,
        ));

        // Measure: one binary, drawn like the two grid binaries above it.
        let model_for_measure = model.clone();
        body = body.child(panel_section(
            pw_i18n::t("settings.measure.title"),
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    Checkbox::new("pw-measure-metres")
                        .label(pw_i18n::t("settings.measure.metres"))
                        .checked(measure_metres)
                        .on_change(move |checked, _, cx| {
                            let checked = *checked;
                            model_for_measure
                                .update(cx, |model, _| model.app.settings_measure_metres = checked);
                        }),
                )
                .child(panel_hint(pw_i18n::t("settings.measure.hint"), cx).into_any_element())
                .into_any_element(),
            cx,
        ));

        // Ping: the transient mark's ring. Its appearance is saved with the
        // map; the ping itself never is. The number is the ring's final
        // radius, so the default is the tuned 38 px reach.
        let (ping_thickness, ping_is_accent) = {
            let model = model.read(cx);
            (
                model.app.settings_ping_thickness,
                model.app.settings_ping_color.is_none(),
            )
        };
        let model_for_accent = model.clone();
        let picker_for_accent = self.ping_color_picker.clone();
        let accent_button = Button::new("pw-ping-accent")
            .ghost()
            .h(px(30.0))
            .disabled(ping_is_accent)
            .icon(
                Icon::default()
                    .path("icons/rotate-ccw.svg")
                    .w(px(13.0))
                    .h(px(13.0))
                    .text_color(cx.theme().muted_foreground),
            )
            .label(pw_i18n::t("settings.ping.accent"))
            .tooltip(pw_i18n::t("settings.ping.accent.tooltip"))
            .accessibility_label(pw_i18n::t("settings.ping.accent.label"))
            .on_click(move |_, window, cx| {
                model_for_accent.update(cx, |model, cx| {
                    model.app.settings_ping_color = None;
                    cx.notify();
                });
                let accent = cx.theme().primary;
                picker_for_accent.update(cx, |state, cx| state.set_value(accent, window, cx));
            });
        body = body.child(panel_section(
            pw_i18n::t("settings.ping.title"),
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(panel_field(
                    pw_i18n::t("settings.ping.thickness"),
                    Input::new(&self.ping_thickness_input).into_any_element(),
                    Some(pw_i18n::t_args(
                        "settings.ping.thickness.hint",
                        &[
                            ("value", &format!("{ping_thickness:.1}")),
                            ("min", &pw_core::ping::PING_MIN_RADIUS.to_string()),
                            ("max", &pw_core::ping::PING_MAX_RADIUS.to_string()),
                        ],
                    )),
                    cx,
                ))
                .child(panel_field(
                    pw_i18n::t("settings.ping.color"),
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            ColorPicker::new(&self.ping_color_picker)
                                .w(px(36.0))
                                .accessibility_label(pw_i18n::t("settings.ping.color.label"))
                                .into_any_element(),
                        )
                        .child(accent_button)
                        .into_any_element(),
                    Some(pw_i18n::t("settings.ping.color.hint").to_string()),
                    cx,
                ))
                .into_any_element(),
            cx,
        ));

        // Fog resolution: three equal segments, the current one in primary.
        let mut presets = div().flex().gap(px(6.0)).w_full();
        for preset in FogPreset::ALL {
            let selected = current_preset == Some(preset);
            let model_for_preset = model.clone();
            let mut button = Button::new(("pw-fog-preset", preset as usize))
                .flex_1()
                .h(px(30.0))
                .selected(selected)
                .child(chrome_text(preset.label()))
                .tooltip(preset.description())
                .accessibility_label(pw_i18n::t_args(
                    "settings.fog.preset.label",
                    &[("preset", preset.label())],
                ));
            button = if selected {
                button.primary()
            } else {
                button.outline()
            };
            presets = presets.child(button.on_click(move |_, _, cx| {
                model_for_preset.update(cx, |model, cx| {
                    model.app.apply_fog_preset(preset);
                    model.schedule_save_wake(cx);
                    cx.notify();
                });
            }));
        }
        let preset_note = match current_preset {
            Some(preset) => {
                pw_i18n::t_args("settings.fog.note_preset", &[("preset", preset.label())])
            }
            None => pw_i18n::t("settings.fog.note_custom").to_string(),
        };
        body = body.child(panel_section(
            pw_i18n::t("settings.fog.title"),
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(presets)
                .child(
                    panel_hint(
                        pw_i18n::t_args(
                            "settings.fog.now",
                            &[
                                ("columns", &current_columns.to_string()),
                                ("rows", &current_rows.to_string()),
                                ("note", &preset_note),
                            ],
                        ),
                        cx,
                    )
                    .into_any_element(),
                )
                .into_any_element(),
            cx,
        ));

        // Token defaults.
        body = body.child(panel_section(
            pw_i18n::t("settings.tokens.title"),
            panel_field(
                pw_i18n::t("settings.tokens.default_size"),
                Input::new(&self.token_size_input).into_any_element(),
                Some(pw_i18n::t("settings.tokens.default_size.hint").to_string()),
                cx,
            ),
            cx,
        ));

        // The rules the rest of the screen does not set.
        body = body.child(panel_section(
            pw_i18n::t("settings.rules.title"),
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(panel_hint(pw_i18n::t("settings.rules.fog"), cx).into_any_element())
                .child(panel_hint(pw_i18n::t("settings.rules.undo"), cx).into_any_element())
                .into_any_element(),
            cx,
        ));

        body.into_any_element()
    }

    /// About: the version this window is and the projects it is built from.
    ///
    /// A global fact, so it lives on the global Settings screen's 640 px
    /// column; the document Settings sheet is 380 px and reports the map, not
    /// the build. The values are monospace, one per line, each with its own
    /// copy control; the links are the projects' own pages opened by the
    /// platform's browser.
    fn about_section(&self, model: &Entity<Model>, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let rows = [
            ("settings.about.version", ABOUT_APP_VERSION),
            ("settings.about.core", ABOUT_CORE_REV),
            ("settings.about.gpui", ABOUT_GPUI_VERSION),
            ("settings.about.gpui_kit", ABOUT_GPUI_KIT_VERSION),
            ("settings.about.wgpu", ABOUT_WGPU_VERSION),
            ("settings.about.ffmpeg", ABOUT_FFMPEG_VERSION),
            ("settings.about.tvpipe", ABOUT_TVPIPE_VERSION),
        ];
        let mut values = div().flex().flex_col();
        for (index, (key, value)) in rows.into_iter().enumerate() {
            let label = pw_i18n::t(key).to_string();
            let copy_model = model.clone();
            let copied = value.to_string();
            let tooltip = pw_i18n::t_args("settings.about.copy.tooltip", &[("name", &label)]);
            let copy = Button::new(("pw-about-copy", index))
                .ghost()
                .w(px(26.0))
                .h(px(26.0))
                .icon(
                    Icon::default()
                        .path("icons/copy.svg")
                        .w(px(13.0))
                        .h(px(13.0))
                        .text_color(theme.muted_foreground),
                )
                .tooltip(tooltip.clone())
                .accessibility_label(tooltip)
                .on_click(move |_, _, cx| {
                    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(copied.clone()));
                    copy_model.update(cx, |model, cx| {
                        model.toast(
                            ToastSeverity::Success,
                            pw_i18n::t("settings.about.copied").to_string(),
                            None,
                            cx,
                        );
                    });
                });
            values = values.child(
                div()
                    .id(("pw-about-row", index))
                    .h(px(30.0))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .when(index > 0, |row| row.border_t_1().border_color(theme.border))
                    .child(
                        div()
                            .w(px(150.0))
                            .flex_shrink_0()
                            .truncate()
                            .text_size(px(12.0))
                            .text_color(theme.muted_foreground)
                            .child(label),
                    )
                    .child(
                        div()
                            .id(("pw-about-value", index))
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_family(theme.mono_font_family.clone())
                            .text_size(px(12.0))
                            .text_color(theme.foreground)
                            .child(value),
                    )
                    .child(copy),
            );
        }

        let mut links = div().flex().flex_wrap().gap(px(4.0));
        for (index, (key, url)) in ABOUT_PROJECTS.into_iter().enumerate() {
            let label = pw_i18n::t(key);
            let open_model = model.clone();
            let tooltip = pw_i18n::t_args("settings.about.open.tooltip", &[("name", label)]);
            let link = Button::new(("pw-about-link", index))
                .ghost()
                .h(px(28.0))
                .icon(
                    Icon::default()
                        .path("icons/external-link.svg")
                        .w(px(13.0))
                        .h(px(13.0))
                        .text_color(theme.muted_foreground),
                )
                .label(label)
                .tooltip(tooltip.clone())
                .accessibility_label(tooltip)
                .on_click(move |_, _, cx| {
                    if let Err(error) = crate::gpui_shell::dialog::open_in_browser(url) {
                        open_model.update(cx, |model, cx| {
                            model.toast(
                                ToastSeverity::Error,
                                pw_i18n::t_args(
                                    "settings.about.open.failed",
                                    &[("reason", &error)],
                                ),
                                None,
                                cx,
                            );
                        });
                    }
                });
            links = links.child(link);
        }

        panel_section(
            pw_i18n::t("settings.about.title"),
            div()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(values)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_size(px(12.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.foreground)
                                .child(pw_i18n::t("settings.about.projects")),
                        )
                        .child(links),
                )
                .into_any_element(),
            cx,
        )
    }

    /// The screen's foot: the one primary action and Reset, in the bar that
    /// stays put while the body scrolls.
    fn settings_footer(
        &self,
        model: &Entity<Model>,
        scope: crate::SettingsScope,
        _cx: &mut Context<Self>,
    ) -> AnyElement {
        if scope == crate::SettingsScope::Global {
            let model_for_apply = model.clone();
            let apply = Button::new("pw-settings-apply-roots")
                .primary()
                .w(px(150.0))
                .child(chrome_text(pw_i18n::t("settings.apply")))
                .accessibility_label(pw_i18n::t("settings.apply.folders.label"))
                .on_click(move |_, _, cx| {
                    model_for_apply.update(cx, |model, cx| {
                        let _ = model.app.apply_library_roots();
                        cx.notify();
                    });
                })
                .into_any_element();
            let model_for_reset = model.clone();
            let reset = Button::new("pw-settings-reset-roots")
                .ghost()
                .w(px(110.0))
                .child(chrome_text(pw_i18n::t("settings.reset")))
                .tooltip(pw_i18n::t("settings.reset.folders.tooltip"))
                .accessibility_label(pw_i18n::t("settings.reset.folders.label"))
                .on_click(move |_, _, cx| {
                    model_for_reset.update(cx, |model, cx| {
                        model.app.reset_settings_roots();
                        cx.notify();
                    });
                })
                .into_any_element();
            return div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(apply)
                .child(reset)
                .into_any_element();
        }

        let model_for_apply = model.clone();
        let apply = Button::new("pw-settings-apply")
            .primary()
            .w(px(150.0))
            .child(chrome_text(pw_i18n::t("settings.apply")))
            .accessibility_label(pw_i18n::t("settings.apply.label"))
            .on_click(move |_, _, cx| {
                model_for_apply.update(cx, |model, cx| {
                    model.app.apply_settings();
                    model.schedule_save_wake(cx);
                    cx.notify();
                });
            })
            .into_any_element();
        let model_for_reset = model.clone();
        let grid_input = self.grid_input.clone();
        let token_input = self.token_size_input.clone();
        let thickness_input = self.ping_thickness_input.clone();
        let ping_picker = self.ping_color_picker.clone();
        let reset = Button::new("pw-settings-reset")
            .ghost()
            .w(px(110.0))
            .child(chrome_text(pw_i18n::t("settings.reset")))
            .tooltip(pw_i18n::t("settings.reset.tooltip"))
            .accessibility_label(pw_i18n::t("settings.reset.label"))
            .on_click(move |_, window, cx| {
                let (grid, token, thickness, ping) = model_for_reset.update(cx, |model, cx| {
                    model.app.reset_settings_drafts();
                    cx.notify();
                    (
                        model.app.settings_grid_size.to_string(),
                        cells_text(TokenSize::from_pixels(
                            model.app.settings_token_size,
                            &model.app.document.grid,
                        )),
                        format!("{:.1}", model.app.settings_ping_thickness),
                        model
                            .app
                            .settings_ping_color
                            .map(hsla_from_token_color)
                            .unwrap_or_else(|| cx.theme().primary),
                    )
                });
                grid_input.update(cx, |state, cx| state.set_value(&grid, window, cx));
                token_input.update(cx, |state, cx| state.set_value(&token, window, cx));
                thickness_input.update(cx, |state, cx| state.set_value(&thickness, window, cx));
                ping_picker.update(cx, |state, cx| state.set_value(ping, window, cx));
            })
            .into_any_element();
        div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(apply)
            .child(reset)
            .into_any_element()
    }

    /// The document Settings sheet, beside the map.
    ///
    /// It is the same section vocabulary as the full-window screen, in the
    /// 380 px right-hand sheet: a fixed header, one scrolling body and the
    /// Apply/Reset foot. It never writes the document on open or close; only
    /// Apply does.
    pub(crate) fn settings_panel(
        &mut self,
        model: &Entity<Model>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let scope = model.read(cx).app.settings_scope();
        if !self.settings_panel_visible {
            self.settings_panel_visible = true;
            window.focus(&self.focus, cx);
            self.sync_inputs(Some(Panel::Settings), true, window, cx);
        } else {
            self.sync_inputs(Some(Panel::Settings), false, window, cx);
        }
        let body = self.settings_body(model, scope, cx);
        let footer = self.settings_footer(model, scope, cx);
        self.panel_card(
            Panel::Settings,
            pw_i18n::t("panel.settings.title"),
            body,
            Some(footer),
            cx,
        )
    }

    /// The full-window Settings screen.
    ///
    /// It is a mode of the same window, not a sheet: the editor's document,
    /// camera, tool and open campaign stay exactly where they were, because
    /// nothing here writes them. The screen draws instead of the map or the
    /// start screen, and Back returns to whichever was underneath.
    pub(crate) fn settings_screen(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let model = self.model.clone();
        let scope = model.read(cx).app.settings_scope();
        if !self.settings_visible {
            self.settings_visible = true;
            window.focus(&self.focus, cx);
            self.sync_inputs(Some(Panel::Settings), true, window, cx);
            // Proof hook: a screenshot of the lower part of a long screen.
            if let Some(offset) = std::env::var("PLANEWEAVER_GPUI_SETTINGS_SCROLL")
                .ok()
                .and_then(|value| value.parse::<f32>().ok())
            {
                let scroll = self.settings_scroll.clone();
                scroll.set_offset(gpui_kit::point(px(0.0), px(-offset)));
                cx.spawn(async move |view, cx| {
                    for _ in 0..40 {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(80))
                            .await;
                        scroll.set_offset(gpui_kit::point(px(0.0), px(-offset)));
                        if view.update(cx, |_, cx| cx.notify()).is_err() {
                            break;
                        }
                    }
                })
                .detach();
            }
        } else {
            self.sync_inputs(Some(Panel::Settings), false, window, cx);
        }

        let body = self.settings_body(&model, scope, cx);
        let footer = self.settings_footer(&model, scope, cx);

        let back_model = self.model.clone();
        let back_focus = self.focus.clone();
        let back = Button::new("pw-settings-back")
            .outline()
            .h(px(32.0))
            .icon(
                Icon::default()
                    .path("icons/arrow-left.svg")
                    .w(px(14.0))
                    .h(px(14.0)),
            )
            .label(pw_i18n::t("settings.back"))
            .tooltip(pw_i18n::t("settings.back.tooltip"))
            .accessibility_label(pw_i18n::t("settings.back.tooltip"))
            .debug_selector(|| "pw-settings-back".into())
            .on_click(move |_, window, cx| {
                back_model.update(cx, |model, cx| {
                    model.app.close_settings();
                    cx.notify();
                });
                window.focus(&back_focus, cx);
            })
            .into_any_element();

        let theme = cx.theme();
        let top_bar = div()
            .h(px(60.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_between()
            .px(px(20.0))
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(self.brand_mark(30.0))
                    .child(
                        div()
                            .text_size(px(16.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.foreground)
                            .child(pw_i18n::t("app.name")),
                    ),
            )
            .child(back);

        let title = div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        Icon::default()
                            .path("icons/settings.svg")
                            .w(px(20.0))
                            .h(px(20.0))
                            .text_color(theme.primary),
                    )
                    .child(
                        div()
                            .id("pw-settings-title")
                            .text_size(px(30.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme.foreground)
                            .role(gpui_kit::Role::Heading)
                            .aria_level(1)
                            .child(pw_i18n::t("panel.settings.title")),
                    ),
            )
            .child(
                div()
                    .text_size(px(13.0))
                    .text_color(theme.muted_foreground)
                    .child(scope.description()),
            );

        let footer_bar = div()
            .h(px(64.0))
            .flex_shrink_0()
            .border_t_1()
            .border_color(theme.border)
            .flex()
            .items_center()
            .justify_center()
            .px(px(40.0))
            .child(
                div()
                    .w_full()
                    .max_w(px(SETTINGS_COLUMN))
                    .flex()
                    .items_center()
                    .justify_end()
                    .child(footer),
            );

        let inputs = self.text_inputs(cx);
        let key_model = self.model.clone();
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.background)
            .text_color(theme.foreground)
            .track_focus(&self.focus)
            .child(top_bar)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .size_full()
                            .min_h_0()
                            .id("pw-settings-scroll")
                            .overflow_y_scroll()
                            .track_scroll(&self.settings_scroll)
                            .child(
                                div()
                                    .w_full()
                                    .flex()
                                    .justify_center()
                                    .px(px(40.0))
                                    .py(px(36.0))
                                    .child(
                                        div()
                                            .w_full()
                                            .max_w(px(SETTINGS_COLUMN))
                                            .flex()
                                            .flex_col()
                                            .gap(px(SETTINGS_SECTION_GAP))
                                            .child(title)
                                            .child(body),
                                    ),
                            ),
                    )
                    .vertical_scrollbar(&self.settings_scroll),
            )
            .child(footer_bar)
            .on_key_down(move |event, window, cx| {
                let typing = inputs.iter().any(|input| {
                    input
                        .read(cx)
                        .presentation()
                        .focus_handle()
                        .is_focused(window)
                });
                let event = event.clone();
                key_model.update(cx, |model, cx| model.key(&event, typing, cx));
            })
            .into_any_element()
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum SettingsField {
    Grid,
    TokenSize,
    PingThickness,
}

impl Model {
    pub(crate) fn set_settings_field(&mut self, field: SettingsField, text: &str) {
        let text = text.trim();
        match field {
            SettingsField::Grid => {
                if let Ok(value) = text.parse::<u32>() {
                    self.app.settings_grid_size = value;
                }
            }
            SettingsField::TokenSize => {
                if let Ok(value) = text.trim().parse::<f32>() {
                    // The field is in cells, the same unit a token is
                    // measured in; the application keeps the pixel diameter
                    // it has always placed new tokens with.
                    self.app.settings_token_size =
                        TokenSize::from_cells(value).diameter(&self.app.document.grid);
                }
            }
            SettingsField::PingThickness => {
                if let Ok(value) = text.parse::<f32>() {
                    self.app.settings_ping_thickness = value.clamp(
                        pw_core::ping::PING_MIN_RADIUS,
                        pw_core::ping::PING_MAX_RADIUS,
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{point, size, TestAppContext};

    struct MenuProbe {
        open: Rc<std::cell::Cell<bool>>,
    }

    impl Render for MenuProbe {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let themes: Vec<_> = ThemeRegistry::global(cx)
                .sorted_themes()
                .into_iter()
                .map(|theme| (theme.name.clone(), theme.mode, Rc::clone(theme)))
                .collect();
            let active = Theme::global(cx).theme_name().clone();
            div()
                .w(px(420.0))
                .p(px(16.0))
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(theme_menu(
                    themes,
                    active,
                    self.open.clone(),
                    None,
                    388.0,
                    cx,
                ))
                .child(
                    div()
                        .w_full()
                        .h(px(30.0))
                        .debug_selector(|| "pw-after-menu".into()),
                )
        }
    }

    #[::core::prelude::v1::test]
    fn the_settings_selects_fill_their_presentations() {
        // The sheet is 380 points including its 1 px border each side; the
        // body insets, the scrollbar's reach and the bar's reserve leave a
        // 338 point field. The screen's field is 520 inside its 640 column.
        assert_eq!(select_width(crate::SettingsScope::Document), 338.0);
        assert_eq!(select_width(crate::SettingsScope::Global), 520.0);
    }

    fn draw(cx: &mut gpui_kit::VisualTestContext) {
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
        });
    }

    #[::core::prelude::v1::test]
    fn the_theme_menu_overlays_without_moving_the_panel() {
        let mut app_cx = TestAppContext::single();
        app_cx.update(gpui_kit::init);
        app_cx.update(|cx| {
            load_shipped_themes(cx);
        });
        let open = Rc::new(std::cell::Cell::new(false));
        let (_view, cx) = app_cx.add_window_view({
            let open = open.clone();
            move |_window, _cx| MenuProbe { open }
        });
        cx.simulate_resize(size(px(440.0), px(400.0)));
        draw(cx);

        let marker = cx.debug_bounds("pw-after-menu").expect("the panel body");
        assert!(
            cx.debug_bounds("pw-theme-menu").is_none(),
            "the menu starts closed"
        );
        let trigger = cx.debug_bounds("pw-theme-trigger").expect("the trigger");

        cx.simulate_click(trigger.center(), Default::default());
        draw(cx);
        draw(cx);
        assert!(open.get(), "the trigger opens the menu");
        let menu = cx.debug_bounds("pw-theme-menu").expect("the open menu");
        assert!(cx.debug_bounds("pw-theme-list").is_some());
        assert!(
            menu.size.height <= px(320.0),
            "the menu is bounded, not the whole theme list: {:?}",
            menu.size
        );
        // The list is the trigger's column, not a width of its own: the
        // sheet is 340 points and the screen field 520, and both used to
        // starve the popup or let it run past the sheet's right edge.
        assert_eq!(
            menu.size.width, trigger.size.width,
            "the popup takes the trigger's width ({:?} against {:?})",
            menu.size, trigger.size
        );
        assert_eq!(
            menu.left(),
            trigger.left(),
            "the popup starts on the trigger's left edge"
        );
        assert_eq!(
            menu.right(),
            trigger.right(),
            "the popup ends on the trigger's right edge"
        );
        let label = cx
            .debug_bounds("pw-theme-label")
            .expect("the trigger's icon and label");
        assert!(
            label.right() < trigger.right() - px(20.0),
            "the label leaves the caret inside the trigger: label ends at {:?}, trigger at {:?}",
            label.right(),
            trigger.right()
        );
        assert_eq!(
            cx.debug_bounds("pw-after-menu").expect("the panel body"),
            marker,
            "opening the menu must not move the panel's content"
        );

        cx.simulate_click(point(px(4.0), px(4.0)), Default::default());
        draw(cx);
        assert!(!open.get(), "a press outside closes the menu");
        assert!(cx.debug_bounds("pw-theme-menu").is_none());
        assert_eq!(
            cx.debug_bounds("pw-after-menu").expect("the panel body"),
            marker,
            "closing the menu must not move the panel's content"
        );

        // The caret end is still the trigger: a press on the field's last
        // few points opens the list, so the control is one surface and not
        // a label that happens to sit beside a button.
        cx.simulate_click(
            point(trigger.right() - px(4.0), trigger.center().y),
            Default::default(),
        );
        draw(cx);
        draw(cx);
        assert!(
            open.get(),
            "a press on the trigger's caret end opens the menu"
        );
        cx.simulate_click(point(px(4.0), px(4.0)), Default::default());
        draw(cx);
        assert!(
            !open.get(),
            "the caret-end press did not leave it stuck open"
        );

        // The trigger is the first tab stop; Enter on it opens the menu,
        // whose rows are in a tab group and are buttons of their own.
        cx.update(|window, cx| window.focus_next(cx));
        cx.simulate_keystrokes("enter");
        draw(cx);
        draw(cx);
        assert!(open.get(), "Enter on the focused trigger opens the menu");
        assert!(cx.debug_bounds("pw-theme-menu").is_some());
    }

    #[::core::prelude::v1::test]
    fn the_accent_follows_the_theme_unless_a_colour_was_picked() {
        let app_cx = TestAppContext::single();
        app_cx.update(gpui_kit::init);
        app_cx.update(|cx| {
            let _ = load_shipped_themes(cx);

            // The default choice is the theme's own: the accent is the
            // config's primary and it moves when the theme does.
            let mut appearance = pw_app::Appearance::default();
            apply_appearance_to_theme(cx, &appearance);
            let dark = effective_accent(cx.theme(), appearance.accent).0;
            assert_eq!(dark, cx.theme().primary, "the theme's own accent is used");
            assert_eq!(Theme::global(cx).theme_name().as_ref(), "Default Dark");

            appearance.theme = "Default Light".to_string();
            apply_appearance_to_theme(cx, &appearance);
            let light = effective_accent(cx.theme(), appearance.accent).0;
            assert_eq!(light, cx.theme().primary);
            assert_ne!(
                hex_from_hsla(light),
                hex_from_hsla(dark),
                "the accent followed the theme change"
            );
            assert_eq!(Theme::global(cx).theme_name().as_ref(), "Default Light");

            // A picked colour is the choice and stays it; each theme wears
            // its own fitting of the same hue.
            let accent = pw_app::AccentColor::parse("#8b5cf6").unwrap();
            appearance.accent = pw_app::AccentChoice::Custom(accent);
            appearance.theme = "Default Dark".to_string();
            apply_appearance_to_theme(cx, &appearance);
            let (dark_pick, dark_fit) = effective_accent(cx.theme(), appearance.accent);
            assert!(dark_fit.is_some(), "a preset fits the dark deck");
            assert_eq!(cx.theme().primary, dark_pick, "the pick is worn");

            appearance.theme = "Default Light".to_string();
            apply_appearance_to_theme(cx, &appearance);
            let (light_pick, light_fit) = effective_accent(cx.theme(), appearance.accent);
            assert!(light_fit.is_some());
            assert_eq!(cx.theme().primary, light_pick);
            assert_eq!(
                appearance.accent,
                pw_app::AccentChoice::Custom(accent),
                "the choice survives the theme change, not a resolved colour"
            );
            assert!(
                (light_pick.h - dark_pick.h).abs() < 0.001,
                "the same hue is fitted on both decks"
            );

            // Reset returns to following the theme, not to the colour it
            // happened to show before the reset.
            appearance.accent = pw_app::AccentChoice::Theme;
            apply_appearance_to_theme(cx, &appearance);
            let reset = effective_accent(cx.theme(), appearance.accent).0;
            assert_eq!(reset, cx.theme().primary);
            let fresh = pw_app::Appearance {
                theme: "Default Light".to_string(),
                ..pw_app::Appearance::default()
            };
            apply_appearance_to_theme(cx, &fresh);
            assert_eq!(
                hex_from_hsla(reset),
                hex_from_hsla(effective_accent(cx.theme(), fresh.accent).0),
                "the reset accent is the light theme's own"
            );
        });
    }

    #[::core::prelude::v1::test]
    fn about_names_the_build_from_its_pins() {
        // The values are the build script's, so this catches a pin that
        // stopped being readable far earlier; what it proves here is that
        // every one is a real, short release string and that each project
        // link is an https address the platform opener can take.
        for (what, value) in [
            ("app", ABOUT_APP_VERSION),
            ("core", ABOUT_CORE_REV),
            ("gpui", ABOUT_GPUI_VERSION),
            ("gpui-kit", ABOUT_GPUI_KIT_VERSION),
            ("wgpu", ABOUT_WGPU_VERSION),
            ("ffmpeg", ABOUT_FFMPEG_VERSION),
            ("tvpipe", ABOUT_TVPIPE_VERSION),
        ] {
            assert!(!value.is_empty(), "{what} has no version");
            assert!(
                value.len() <= 64,
                "{what} is too long for the About column: {value}"
            );
            assert!(
                value
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || ".+-_".contains(c)),
                "{what} is not a version string: {value}"
            );
        }
        for (key, url) in ABOUT_PROJECTS {
            assert!(
                url.starts_with("https://"),
                "{key} does not link to an https address: {url}"
            );
            for language in pw_i18n::Language::ALL {
                assert!(
                    pw_i18n::value_for(language, key).is_some(),
                    "{key} is missing from {}",
                    language.tag()
                );
            }
        }
    }

    #[::core::prelude::v1::test]
    fn every_shipped_theme_loads_and_keeps_its_name() {
        let app_cx = TestAppContext::single();
        app_cx.update(gpui_kit::init);
        app_cx.update(|cx| {
            let failures = load_shipped_themes(cx);
            assert!(failures.is_empty(), "theme files failed: {failures:?}");
            let names: Vec<String> = ThemeRegistry::global(cx)
                .themes()
                .keys()
                .map(|name| name.to_string())
                .collect();
            // The two defaults plus the 36 themes in gpui-kit's themes/.
            assert_eq!(names.len(), 38, "registered themes: {names:?}");
            for expected in [
                "Default Dark",
                "Default Light",
                "Catppuccin Mocha",
                "Tokyo Night",
                "Gruvbox Dark",
                "Solarized Light",
                "macOS Classic Dark",
            ] {
                assert!(
                    names.iter().any(|name| name == expected),
                    "{expected} is missing from {names:?}"
                );
            }
        });
    }
}
