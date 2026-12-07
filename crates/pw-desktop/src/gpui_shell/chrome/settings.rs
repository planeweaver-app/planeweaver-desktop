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
        .accent
        .and_then(|accent| hsla_from_hex(&accent.to_hex()));
    Theme::update(cx, |theme| {
        apply_accent(theme, accent);
    });
    Theme::update(cx, apply_boundary_tokens);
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
                .w_full()
                .flex()
                .items_center()
                .gap(px(8.0))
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
            let theme = cx.theme();
            div()
                .w(px(320.0))
                .p(px(4.0))
                .rounded(px(10.0))
                .bg(theme.popover)
                .border_1()
                .border_color(theme.border)
                .shadow_lg()
                .debug_selector(|| "pw-theme-menu".into())
                .child(list)
        };

    Popover::new("pw-theme-popover")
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
    fn theme_selector(&self, model: &Entity<Model>, cx: &mut Context<Self>) -> AnyElement {
        let themes: Vec<_> = ThemeRegistry::global(cx)
            .sorted_themes()
            .into_iter()
            .map(|theme| (theme.name.clone(), theme.mode, Rc::clone(theme)))
            .collect();
        let active = Theme::global(cx).theme_name().clone();
        theme_menu(
            themes,
            active,
            self.theme_menu_open.clone(),
            Some(model.clone()),
            cx,
        )
        .into_any_element()
    }

    /// The language: English, Spanish or Chinese, applied immediately.
    fn language_selector(&self, model: &Entity<Model>, cx: &mut Context<Self>) -> AnyElement {
        let active = model.read(cx).app.appearance.resolved_language();
        let mut row = div().flex().gap(px(6.0)).w_full();
        for (index, language) in pw_i18n::Language::ALL.into_iter().enumerate() {
            let selected = language == active;
            let model_for_language = model.clone();
            let name_key = match language {
                pw_i18n::Language::English => "locale.english.name",
                pw_i18n::Language::Spanish => "locale.spanish.name",
                pw_i18n::Language::Chinese => "locale.chinese.name",
            };
            let mut button = Button::new(("pw-language-option", index))
                .flex_1()
                .h(px(30.0))
                .selected(selected)
                .debug_selector(move || format!("pw-language-option-{}", language.tag()))
                .child(chrome_text(pw_i18n::t_for(language, name_key)))
                .tooltip(pw_i18n::t_for(language, name_key))
                .accessibility_label(pw_i18n::t_args_for(
                    active,
                    "settings.language.choose",
                    &[("language", pw_i18n::t_for(language, name_key))],
                ));
            button = if selected {
                button.primary()
            } else {
                button.outline()
            };
            row = row.child(button.on_click(move |_, window, cx| {
                commit_appearance(cx, &model_for_language, |app| {
                    app.set_language_tag(Some(language.tag().to_string()));
                });
                pw_i18n::set_language(language);
                let title = model_for_language.read(cx).app.title();
                window.set_window_title(&title);
                cx.refresh_windows();
            }));
        }

        panel_section(
            pw_i18n::t("settings.language.title"),
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(row)
                .child(panel_hint(pw_i18n::t("settings.language.hint"), cx).into_any_element())
                .into_any_element(),
            cx,
        )
        .into_any_element()
    }

    /// The accent: a small palette, a custom colour and a way back to the
    /// theme's own.
    ///
    /// The swatches show the colour after fitting, not the raw preset value,
    /// so what a person previews is what the deck will wear. The line under
    /// the control says which happened: used exactly, moved for contrast, or
    /// refused.
    fn accent_selector(&self, model: &Entity<Model>, cx: &mut Context<Self>) -> AnyElement {
        let current = model.read(cx).app.appearance.accent;
        let theme = cx.theme().clone();
        let requested = current
            .and_then(|accent| hsla_from_hex(&accent.to_hex()))
            .unwrap_or(theme.primary);
        let fit = fit_accent(&theme, requested);

        let mut swatches = div().flex().flex_wrap().gap(px(6.0));
        for (index, preset) in ACCENT_PRESETS.iter().enumerate() {
            let colour = hsla_from_hex(preset).expect("a preset is a hex colour");
            let preset_fit = fit_accent(&theme, colour);
            let accent = preset_fit.map(|fit| fit.accent).unwrap_or(colour);
            let label_colour = preset_fit
                .map(|fit| fit.foreground)
                .unwrap_or(theme.primary_foreground);
            let selected = current.is_some_and(|accent| accent.to_hex() == *preset);
            let model_for_preset = model.clone();
            let picker_for_preset = self.accent_picker.clone();
            let name = preset.to_string();
            swatches = swatches.child(
                Button::new(("pw-accent-preset", index))
                    .ghost()
                    .w(px(30.0))
                    .h(px(30.0))
                    .selected(selected)
                    .debug_selector(move || format!("pw-accent-preset-{index}"))
                    .child(
                        div()
                            .w(px(20.0))
                            .h(px(20.0))
                            .rounded(px(10.0))
                            .bg(accent)
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(selected, |square| {
                                square.child(
                                    Icon::default()
                                        .path("icons/check.svg")
                                        .w(px(12.0))
                                        .h(px(12.0))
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
                        let accent =
                            pw_app::appearance::AccentColor::parse(&name).expect("a preset parses");
                        commit_appearance(cx, &model_for_preset, |app| {
                            app.set_accent(Some(accent));
                        });
                        let picker = picker_for_preset.clone();
                        picker.update(cx, |state, cx| {
                            state.set_value(colour, window, cx);
                        });
                        cx.refresh_windows();
                    }),
            );
        }

        let custom = ColorPicker::new(&self.accent_picker)
            .accessibility_label(pw_i18n::t("settings.accent.custom.label"))
            .into_any_element();

        let model_for_reset = model.clone();
        let reset = Button::new("pw-accent-reset")
            .ghost()
            .h(px(30.0))
            .disabled(current.is_none())
            .label(pw_i18n::t("settings.accent.reset"))
            .tooltip(pw_i18n::t("settings.accent.reset.tooltip"))
            .accessibility_label(pw_i18n::t("settings.accent.reset.label"))
            .on_click(move |_, _, cx| {
                commit_appearance(cx, &model_for_reset, |app| {
                    app.set_accent(None);
                });
                cx.refresh_windows();
            })
            .into_any_element();

        let note = match (current, fit) {
            (None, _) => pw_i18n::t("settings.accent.using_theme").to_string(),
            (Some(_), Some(fit)) if !fit.adjusted => pw_i18n::t_args(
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
            (Some(_), Some(fit)) => pw_i18n::t_args(
                "settings.accent.adjusted",
                &[
                    ("applied", &hex_from_hsla(fit.accent)),
                    ("requested", &hex_from_hsla(fit.requested)),
                ],
            ),
            (Some(accent), None) => {
                pw_i18n::t_args("settings.accent.refused", &[("colour", &accent.to_hex())])
            }
        };

        panel_section(
            pw_i18n::t("settings.accent.title"),
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(swatches)
                .child(custom)
                .child(reset)
                .child(panel_hint(note, cx).into_any_element())
                .into_any_element(),
            cx,
        )
        .into_any_element()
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
            .on_click(move |_, _, cx| {
                model_for_reveal.update(cx, |model, cx| {
                    model.reveal_in_file_manager(config_for_reveal.clone(), cx);
                });
            })
            .into_any_element();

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
                .into_any_element(),
            cx,
        )
    }

    pub(crate) fn settings_panel(
        &mut self,
        model: &Entity<Model>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let scope = model.read(cx).app.settings_scope();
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
        let mut body = div().flex().flex_col().gap(px(PANEL_SECTION_GAP));

        // The global sheet's own result, when Apply wrote or refused.
        if scope == crate::SettingsScope::Global {
            if let Some(notice) = model.read(cx).app.settings_notice.clone() {
                body = body.child(panel_status(StatusTone::Success, notice, cx));
            }
            if let Some(error) = model.read(cx).app.settings_error.clone() {
                body = body.child(panel_status(StatusTone::Error, error, cx));
            }
        }

        // A theme file that would not parse is a panel-level error, so it is
        // the first thing in the body, as a status row with its reason.
        for (file, reason) in theme_failures() {
            body = body.child(panel_status(
                StatusTone::Error,
                format!("{file} could not be added: {reason}"),
                cx,
            ));
        }

        // Appearance.
        let theme_count = ThemeRegistry::global(cx).themes().len();
        body = body.child(panel_section(
            pw_i18n::t("settings.appearance.title"),
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(self.theme_selector(model, cx))
                .child(self.accent_selector(model, cx))
                .child(self.language_selector(model, cx))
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

        // The start screen has no document, so its sheet ends at what is
        // global: the folders the campaigns are found in, and Apply.
        if scope == crate::SettingsScope::Global {
            body = body.child(self.library_roots_section(model, cx));
            let model_for_apply = model.clone();
            let apply = Button::new("pw-settings-apply-roots")
                .primary()
                .flex_1()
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
                .flex_1()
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
            return self.panel_card(
                Panel::Settings,
                pw_i18n::t("panel.settings.title"),
                body.into_any_element(),
                Some(panel_footer(vec![apply, reset], cx)),
                cx,
            );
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

        // The rules the rest of the panel does not set.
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

        // The foot: the only primary in the panel, outside the scroll region so
        // it is always in the same place.
        let model_for_apply = model.clone();
        let apply = Button::new("pw-settings-apply")
            .primary()
            .flex_1()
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
        let reset = Button::new("pw-settings-reset")
            .ghost()
            .flex_1()
            .child(chrome_text(pw_i18n::t("settings.reset")))
            .tooltip(pw_i18n::t("settings.reset.tooltip"))
            .accessibility_label(pw_i18n::t("settings.reset.label"))
            .on_click(move |_, window, cx| {
                let (grid, token) = model_for_reset.update(cx, |model, cx| {
                    model.app.reset_settings_drafts();
                    cx.notify();
                    (
                        model.app.settings_grid_size.to_string(),
                        cells_text(TokenSize::from_pixels(
                            model.app.settings_token_size,
                            &model.app.document.grid,
                        )),
                    )
                });
                grid_input.update(cx, |state, cx| state.set_value(&grid, window, cx));
                token_input.update(cx, |state, cx| state.set_value(&token, window, cx));
            })
            .into_any_element();
        let footer = panel_footer(vec![apply, reset], cx);

        self.panel_card(
            Panel::Settings,
            pw_i18n::t("panel.settings.title"),
            body.into_any_element(),
            Some(footer),
            cx,
        )
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum SettingsField {
    Grid,
    TokenSize,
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
                .child(theme_menu(themes, active, self.open.clone(), None, cx))
                .child(
                    div()
                        .w_full()
                        .h(px(30.0))
                        .debug_selector(|| "pw-after-menu".into()),
                )
        }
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
