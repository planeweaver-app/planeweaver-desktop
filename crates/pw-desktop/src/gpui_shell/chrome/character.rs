//! The character document screen: the seven sections of a 5e sheet.
//!
//! The screen is a mode of the same window, like Settings. It draws instead
//! of the campaign pane, keeps the campaign, map and editor underneath, and a
//! 32 px back control returns to the Characters tab. The campaign rail is not
//! drawn while a character is open; the character's own 168 px rail replaces
//! it.
//!
//! The numbers are the model's: `Sheet` computes them and its `*_terms`
//! companions explain them, so the drawing code never re-derives a formula.
//! Clicking a value points the one inline field editor at that value; a
//! committed edit is written by the store, and a failed write leaves the
//! draft in memory with the reason in the status line.

use super::*;
use pw_core::character::{Ability, HpDisclosure, Skill, SlotKind, Term, ValidationIssue};

const CHARACTER_RAIL: f32 = 168.0;
const CHARACTER_RAIL_ROW: f32 = 44.0;
const CHARACTER_SESSION: f32 = 64.0;
const CHARACTER_INSET: f32 = 16.0;
const CHARACTER_COLUMN: f32 = 380.0;

/// The fifteen standard conditions, in the order the sheet lists them.
const CONDITIONS: [&str; 15] = [
    "blinded",
    "charmed",
    "deafened",
    "frightened",
    "grappled",
    "incapacitated",
    "invisible",
    "paralyzed",
    "petrified",
    "poisoned",
    "prone",
    "restrained",
    "stunned",
    "unconscious",
    "exhaustion",
];

fn condition_label(name: &str) -> String {
    let key = format!("character.condition.{name}");
    let text = pw_i18n::t(&key);
    if text == key {
        name.to_string()
    } else {
        text.to_string()
    }
}

fn school_label(school: &str) -> String {
    let key = format!("character.school.{school}");
    let text = pw_i18n::t(&key);
    if text == key {
        school.to_string()
    } else {
        text.to_string()
    }
}

fn ability_label(ability: Ability) -> String {
    pw_i18n::t(&format!("character.ability.{}", ability.id())).to_string()
}

fn skill_label(skill: Skill) -> String {
    pw_i18n::t(&format!("character.skill.{}", skill.id())).to_string()
}

fn rank_label(rank: pw_core::character::ProficiencyRank) -> String {
    let key = match rank {
        pw_core::character::ProficiencyRank::Untrained => "character.rank.untrained",
        pw_core::character::ProficiencyRank::Half => "character.rank.half",
        pw_core::character::ProficiencyRank::Proficient => "character.rank.proficient",
        pw_core::character::ProficiencyRank::Expertise => "character.rank.expertise",
    };
    pw_i18n::t(key).to_string()
}

fn signed(value: i16) -> String {
    if value >= 0 {
        format!("+{value}")
    } else {
        value.to_string()
    }
}

fn terms_text(terms: &[Term]) -> String {
    let parts: Vec<String> = terms
        .iter()
        .map(|term| {
            let key = format!("character.term.{}", term.key);
            let label = pw_i18n::t(&key);
            let label = if label == key { term.key } else { label };
            format!("{} ({label})", term.value)
        })
        .collect();
    parts.join(" + ")
}

fn initials(name: &str) -> String {
    let mut letters = name
        .split_whitespace()
        .filter_map(|word| word.chars().next())
        .take(2)
        .collect::<String>();
    if letters.is_empty() {
        letters.push('?');
    }
    letters.to_uppercase()
}

impl DmView {
    /// The full-window character document screen.
    pub(crate) fn character_screen(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let open = {
            let model = self.model.read(cx);
            model.app.home().and_then(HomeState::character).cloned()
        };
        let Some(open) = open else {
            return div().into_any_element();
        };
        if !self.character_visible {
            self.character_visible = true;
            self.character_field_target = None;
            self.character_scroll
                .set_offset(gpui_kit::point(px(0.0), px(0.0)));
            window.focus(&self.focus, cx);
            let notes = open.character.sheet.notes.clone();
            if self.character_notes_input.read(cx).value().as_ref() != notes {
                let input = self.character_notes_input.clone();
                input.update(cx, |state, cx| state.set_value(notes, window, cx));
            }
        }

        // Proof hook: a screenshot of the part of a section below the first
        // screen. It is re-applied for a moment so the scroll view has laid
        // out; off unless asked for.
        if let Some(offset) = std::env::var("PLANEWEAVER_GPUI_CHARACTER_SCROLL")
            .ok()
            .and_then(|value| value.parse::<f32>().ok())
        {
            let scroll = self.character_scroll.clone();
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

        let theme = cx.theme().clone();
        let top = self.character_top_bar(&open, cx);
        let rail = self.character_rail(&open, cx);
        let strip = self.character_session_strip(&open, cx);
        let body = self.character_body(&open, cx);
        let model = self.model.clone();
        let focus = self.focus.clone();
        let inputs = self.text_inputs(cx);
        let notes_input = self.character_notes_input.clone();
        let field_input = self.character_field_input.clone();

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.background)
            .text_color(theme.foreground)
            .track_focus(&self.focus)
            .child(top)
            .child(
                div().flex().flex_1().min_h_0().child(rail).child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .child(strip)
                        .child(
                            div()
                                .relative()
                                .flex_1()
                                .min_h_0()
                                .child(
                                    div()
                                        .size_full()
                                        .min_h_0()
                                        .id("pw-character-scroll")
                                        .overflow_y_scroll()
                                        .track_scroll(&self.character_scroll)
                                        .child(
                                            div()
                                                .w_full()
                                                .px(px(CHARACTER_INSET))
                                                .py(px(CHARACTER_INSET))
                                                .child(body),
                                        ),
                                )
                                .vertical_scrollbar(&self.character_scroll),
                        ),
                ),
            )
            .on_key_down(move |event, window, cx| {
                let key = event.keystroke.key.to_lowercase();
                let typing = inputs.iter().any(|input| {
                    input
                        .read(cx)
                        .presentation()
                        .focus_handle()
                        .is_focused(window)
                }) || notes_input.read(cx).focus_handle(cx).is_focused(window)
                    || field_input.read(cx).focus_handle(cx).is_focused(window);
                if key == "escape" {
                    model.update(cx, |model, cx| {
                        if let Some(home) = model.app.home_mut() {
                            home.save_character();
                            home.close_character();
                        }
                        cx.notify();
                    });
                    window.focus(&focus, cx);
                    return;
                }
                if (key == "s"
                    && (event.keystroke.modifiers.control || event.keystroke.modifiers.platform))
                    || key == "f5"
                {
                    model.update(cx, |model, cx| {
                        if let Some(home) = model.app.home_mut() {
                            home.save_character();
                        }
                        cx.notify();
                    });
                    return;
                }
                if !typing {
                    if let Some(index) = key
                        .strip_prefix('f')
                        .and_then(|value| value.parse::<usize>().ok())
                    {
                        if (1..=7).contains(&index) {
                            let section = CharacterSection::ALL[index - 1];
                            model.update(cx, |model, cx| {
                                if let Some(home) = model.app.home_mut() {
                                    home.set_character_section(section);
                                }
                                cx.notify();
                            });
                        }
                    }
                }
            })
            .into_any_element()
    }

    fn character_top_bar(&self, open: &OpenCharacter, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let model = self.model.clone();
        let back = Button::new("pw-character-back")
            .outline()
            .h(px(32.0))
            .icon(
                Icon::default()
                    .path("icons/arrow-left.svg")
                    .w(px(14.0))
                    .h(px(14.0)),
            )
            .label(pw_i18n::t("character.back"))
            .tooltip(pw_i18n::t("character.back.tooltip"))
            .accessibility_label(pw_i18n::t("character.back.tooltip"))
            .on_click(move |_, window, cx| {
                model.update(cx, |model, cx| {
                    if let Some(home) = model.app.home_mut() {
                        home.save_character();
                        home.close_character();
                    }
                    cx.notify();
                });
                let _ = window;
            });
        let status = match &open.save {
            CharacterSave::Saved => div()
                .flex()
                .items_center()
                .gap(px(5.0))
                .text_size(px(11.0))
                .text_color(theme.muted_foreground)
                .child(
                    Icon::default()
                        .path("icons/circle-check.svg")
                        .w(px(13.0))
                        .h(px(13.0))
                        .text_color(theme.foreground),
                )
                .child(pw_i18n::t("character.status.saved")),
            CharacterSave::Unsaved => div()
                .flex()
                .items_center()
                .gap(px(5.0))
                .text_size(px(11.0))
                .text_color(theme.muted_foreground)
                .child(
                    Icon::default()
                        .path("icons/circle-dot.svg")
                        .w(px(13.0))
                        .h(px(13.0))
                        .text_color(theme.foreground),
                )
                .child(pw_i18n::t("character.status.unsaved")),
            CharacterSave::Failed(reason) => div()
                .flex()
                .items_center()
                .gap(px(5.0))
                .text_size(px(11.0))
                .text_color(theme.foreground)
                .child(
                    Icon::default()
                        .path("icons/circle-x.svg")
                        .w(px(13.0))
                        .h(px(13.0))
                        .text_color(theme.foreground),
                )
                .child(pw_i18n::t_args(
                    "character.status.failed",
                    &[("reason", reason.as_str())],
                )),
        };
        let name = self.value_button(
            CharacterTarget::Name,
            open.character.name.clone(),
            px(220.0),
            cx,
        );
        let share = Button::new("pw-character-share")
            .outline()
            .h(px(32.0))
            .disabled(true)
            .label(pw_i18n::t("character.share.button"))
            .tooltip(pw_i18n::t("character.share.later"))
            .accessibility_label(pw_i18n::t("character.share.later"));
        let place_model = self.model.clone();
        let place = Button::new("pw-character-place")
            .outline()
            .h(px(32.0))
            .label(pw_i18n::t("character.place_on_map"))
            .tooltip(pw_i18n::t("character.place_on_map.tooltip"))
            .accessibility_label(pw_i18n::t("character.place_on_map"))
            .on_click(move |_, _, cx| {
                place_model.update(cx, |model, cx| {
                    let _ = model.app.home_place_character_token();
                    cx.notify();
                });
            });
        div()
            .h(px(60.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .px(px(20.0))
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .min_w_0()
                    .child(back)
                    .child(
                        div()
                            .w(px(36.0))
                            .h(px(36.0))
                            .flex_shrink_0()
                            .rounded(px(999.0))
                            .bg(theme.muted)
                            .border_1()
                            .border_color(theme.border)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(initials(&open.character.name)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(1.0))
                            .min_w_0()
                            .child(name)
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(theme.muted_foreground)
                                    .truncate()
                                    .child(open.class_line()),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(status)
                    .child(share)
                    .child(place),
            )
            .into_any_element()
    }

    fn character_rail(&self, open: &OpenCharacter, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let model = self.model.clone();
        let mut rail = div()
            .w(px(CHARACTER_RAIL))
            .flex_shrink_0()
            .h_full()
            .p(px(8.0))
            .border_r_1()
            .border_color(theme.border)
            .flex()
            .flex_col()
            .gap(px(2.0))
            .id("pw-character-rail")
            .role(gpui_kit::Role::List)
            .aria_label(pw_i18n::t("character.rail.aria"));
        for (index, section) in CharacterSection::ALL.into_iter().enumerate() {
            let selected = section == open.section;
            let click_model = model.clone();
            let face = div()
                .flex()
                .items_center()
                .gap(px(9.0))
                .child(
                    Icon::default()
                        .path(section.icon())
                        .w(px(15.0))
                        .h(px(15.0))
                        .text_color(if selected {
                            theme.primary
                        } else {
                            theme.muted_foreground
                        }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(10.5))
                        .font_weight(if selected {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .truncate()
                        .child(section.label()),
                );
            let mut button = Button::new(("pw-character-section", index))
                .w_full()
                .h(px(CHARACTER_RAIL_ROW))
                .selected(selected)
                .accessibility_label(section.label())
                .tooltip(section.label())
                .child(face)
                .on_click(move |_, _, cx| {
                    click_model.update(cx, |model, cx| {
                        if let Some(home) = model.app.home_mut() {
                            home.set_character_section(section);
                        }
                        cx.notify();
                    });
                });
            button = if selected {
                button.primary()
            } else {
                button.ghost()
            };
            rail = rail.child(button);
        }
        rail.into_any_element()
    }

    fn character_session_strip(&self, open: &OpenCharacter, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let sheet = &open.character.sheet;
        let hp = &sheet.hit_points;
        let fraction = if hp.max > 0 {
            (hp.current.max(0) as f32 / hp.max as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let band = hp.band();
        let band_key = format!("character.hp.band.{band}");
        let band_text = pw_i18n::t(&band_key);
        let band_text = if band_text == band_key {
            band
        } else {
            band_text
        };
        let conditions = sheet.conditions.len();
        let concentration = sheet
            .concentration
            .as_ref()
            .map(|row| row.spell.clone())
            .unwrap_or_else(|| pw_i18n::t("character.combat.concentration.none").to_string());
        div()
            .h(px(CHARACTER_SESSION))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(18.0))
            .px(px(20.0))
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .w(px(240.0))
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.muted_foreground)
                                    .child(pw_i18n::t("character.combat.hp")),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(format!("{} / {}", hp.current.max(0), hp.max.max(0))),
                            ),
                    )
                    .child(
                        div()
                            .h(px(7.0))
                            .w_full()
                            .rounded(px(999.0))
                            .bg(theme.muted)
                            .child(
                                div()
                                    .h_full()
                                    .w(px(240.0 * fraction))
                                    .rounded(px(999.0))
                                    .bg(theme.primary),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .text_size(px(10.0))
                            .text_color(theme.muted_foreground)
                            .child(format!(
                                "{} {}",
                                pw_i18n::t("character.combat.temp"),
                                hp.temp
                            ))
                            .child(band_text.to_string()),
                    ),
            )
            .child(self.session_stat(
                pw_i18n::t("character.combat.ac"),
                sheet.ac_total().to_string(),
                &theme,
            ))
            .child(self.session_stat(
                pw_i18n::t("character.combat.initiative"),
                signed(sheet.initiative_total()),
                &theme,
            ))
            .child(self.session_stat(
                pw_i18n::t("character.combat.conditions"),
                conditions.to_string(),
                &theme,
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(10.0))
                            .text_color(theme.muted_foreground)
                            .child(pw_i18n::t("character.combat.concentration")),
                    )
                    .child(div().text_size(px(12.0)).truncate().child(concentration)),
            )
            .into_any_element()
    }

    fn session_stat(
        &self,
        label: impl Into<SharedString>,
        value: impl Into<SharedString>,
        theme: &Theme,
    ) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .child(
                div()
                    .text_size(px(10.0))
                    .text_color(theme.muted_foreground)
                    .child(label.into()),
            )
            .child(
                div()
                    .text_size(px(14.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(value.into()),
            )
            .into_any_element()
    }

    fn character_body(&self, open: &OpenCharacter, cx: &mut Context<Self>) -> AnyElement {
        match open.section {
            CharacterSection::Summary => self.character_summary(open, cx),
            CharacterSection::Combat => self.character_combat(open, cx),
            CharacterSection::Spells => self.character_spells(open, cx),
            CharacterSection::Inventory => self.character_inventory(open, cx),
            CharacterSection::Abilities => self.character_abilities(open, cx),
            CharacterSection::Features => self.character_features(open, cx),
            CharacterSection::Notes => self.character_notes(open, cx),
        }
    }

    /// The one inline editor: a value reads as a quiet button until it is
    /// clicked, then the shared input draws in its place.
    fn value_button(
        &self,
        target: CharacterTarget,
        value: impl Into<SharedString>,
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.character_field_target == Some(target) {
            return div()
                .w(width)
                .child(Input::new(&self.character_field_input))
                .into_any_element();
        }
        let value: SharedString = value.into();
        let shown: SharedString = if value.is_empty() {
            pw_i18n::t("character.empty").to_string().into()
        } else {
            value
        };
        let view = cx.entity();
        Button::new(format!("pw-character-value-{target:?}"))
            .ghost()
            .h(px(26.0))
            .w(width)
            .label(shown)
            .on_click(move |_, window, cx| {
                view.update(cx, |view, cx| {
                    view.character_field_target = Some(target);
                    let text = {
                        let model = view.model.read(cx);
                        model
                            .app
                            .home()
                            .map(|home| home.character_target_value(target))
                            .unwrap_or_default()
                    };
                    let input = view.character_field_input.clone();
                    view.set_input_value(&input, &text, window, cx);
                    let handle = input.read(cx).focus_handle(cx);
                    window.focus(&handle, cx);
                    cx.notify();
                });
            })
            .into_any_element()
    }

    fn field_row(
        &self,
        label: impl Into<SharedString>,
        target: CharacterTarget,
        value: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .min_h(px(30.0))
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(theme.muted_foreground)
                    .child(label.into()),
            )
            .child(self.value_button(target, value, px(150.0), cx))
            .into_any_element()
    }

    fn hp_field(
        &self,
        label: impl Into<SharedString>,
        target: CharacterTarget,
        value: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        div()
            .w(px(104.0))
            .flex()
            .flex_col()
            .gap(px(2.0))
            .child(
                div()
                    .text_size(px(10.0))
                    .text_color(theme.muted_foreground)
                    .child(label.into()),
            )
            .child(self.value_button(target, value, px(96.0), cx))
            .into_any_element()
    }

    fn coin_field(
        &self,
        label: &'static str,
        target: CharacterTarget,
        value: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        div()
            .w(px(64.0))
            .flex()
            .flex_col()
            .gap(px(2.0))
            .child(
                div()
                    .text_size(px(10.0))
                    .text_color(theme.muted_foreground)
                    .child(label),
            )
            .child(self.value_button(target, value, px(60.0), cx))
            .into_any_element()
    }

    fn toggle_chip(
        &self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        active: bool,
        on_click: impl Fn(&mut App) + 'static,
    ) -> AnyElement {
        let mut button = Button::new(id.into())
            .h(px(26.0))
            .label(label.into())
            .on_click(move |_, _, cx| on_click(cx));
        button = if active {
            button.primary()
        } else {
            button.ghost()
        };
        button.into_any_element()
    }

    fn column(&self, children: Vec<AnyElement>) -> AnyElement {
        div()
            .w(px(CHARACTER_COLUMN))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .children(children)
            .into_any_element()
    }

    fn card(
        &self,
        title: impl Into<SharedString>,
        children: Vec<AnyElement>,
        cx: &App,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        div()
            .w_full()
            .rounded(px(10.0))
            .bg(theme.popover)
            .border_1()
            .border_color(theme.border)
            .p(px(12.0))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .text_size(px(11.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.foreground)
                    .child(title.into()),
            )
            .children(children)
            .into_any_element()
    }

    fn muted(&self, text: impl Into<SharedString>, cx: &App) -> AnyElement {
        div()
            .text_size(px(11.0))
            .text_color(cx.theme().muted_foreground)
            .child(text.into())
            .into_any_element()
    }

    // -----------------------------------------------------------------
    // Summary

    fn character_summary(&self, open: &OpenCharacter, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let sheet = &open.character.sheet;
        let profile = &sheet.profile;
        let mut left = Vec::new();
        let mut identity = Vec::new();
        identity.push(
            div()
                .text_size(px(18.0))
                .font_weight(FontWeight::BOLD)
                .child(open.character.name.clone())
                .into_any_element(),
        );
        identity.push(
            div()
                .text_size(px(12.0))
                .text_color(theme.muted_foreground)
                .child(format!(
                    "{} · {}",
                    if profile.species.is_empty() {
                        pw_i18n::t("character.profile.species")
                    } else {
                        &profile.species
                    },
                    open.class_line()
                ))
                .into_any_element(),
        );
        let mut details = Vec::new();
        for (label, value) in [
            (
                pw_i18n::t("character.profile.background"),
                &profile.background,
            ),
            (pw_i18n::t("character.profile.player"), &profile.player),
        ] {
            details.push(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .text_size(px(11.0))
                    .child(
                        div()
                            .text_color(theme.muted_foreground)
                            .child(format!("{label}:")),
                    )
                    .child(div().child(value.clone()))
                    .into_any_element(),
            );
        }
        details.push(self.field_row(
            pw_i18n::t("character.summary.xp"),
            CharacterTarget::Xp,
            profile.xp.to_string(),
            cx,
        ));
        identity.extend(details);
        left.push(self.card(pw_i18n::t("character.summary.identity"), identity, cx));

        let mut abilities = Vec::new();
        let mut grid = div().flex().flex_wrap().gap(px(8.0));
        for ability in Ability::ALL {
            let score = sheet.abilities.score(ability);
            let modifier = sheet.ability_modifier(ability);
            let save = sheet.save_bonus(ability);
            let proficient = sheet
                .proficiencies
                .saves
                .get(&ability)
                .is_some_and(|entry| entry.rank != pw_core::character::ProficiencyRank::Untrained);
            grid = grid.child(
                div()
                    .w(px(112.0))
                    .rounded(px(8.0))
                    .bg(theme.muted)
                    .p(px(8.0))
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_size(px(10.0))
                            .text_color(theme.muted_foreground)
                            .child(ability_label(ability)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_size(px(18.0))
                                    .font_weight(FontWeight::BOLD)
                                    .child(score.to_string()),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(theme.muted_foreground)
                                    .child(signed(modifier)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .text_size(px(10.0))
                            .text_color(theme.muted_foreground)
                            .when(proficient, |row| {
                                row.child(
                                    Icon::default()
                                        .path("icons/circle-check.svg")
                                        .w(px(10.0))
                                        .h(px(10.0))
                                        .text_color(theme.foreground),
                                )
                            })
                            .child(format!(
                                "{} {}",
                                pw_i18n::t("character.save.short"),
                                signed(save)
                            )),
                    ),
            );
        }
        abilities.push(grid.into_any_element());
        abilities.push(
            div()
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(
                    div()
                        .text_size(px(10.0))
                        .text_color(theme.muted_foreground)
                        .child(pw_i18n::t("character.summary.passives")),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(12.0))
                        .text_size(px(11.0))
                        .child(format!(
                            "{} {}",
                            pw_i18n::t("character.passive.perception"),
                            sheet.passive(Skill::Perception)
                        ))
                        .child(format!(
                            "{} {}",
                            pw_i18n::t("character.passive.investigation"),
                            sheet.passive(Skill::Investigation)
                        ))
                        .child(format!(
                            "{} {}",
                            pw_i18n::t("character.passive.insight"),
                            sheet.passive(Skill::Insight)
                        )),
                )
                .into_any_element(),
        );
        left.push(self.card(pw_i18n::t("character.summary.abilities"), abilities, cx));

        let mut right = Vec::new();
        let tokens = self.model.read(cx).app.home_character_tokens();
        let mut token_rows = Vec::new();
        if tokens.is_empty() {
            token_rows.push(self.muted(pw_i18n::t("character.summary.no_tokens"), cx));
        } else {
            for token in &tokens {
                token_rows.push(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .text_size(px(11.0))
                        .child(
                            Icon::default()
                                .path("icons/user.svg")
                                .w(px(12.0))
                                .h(px(12.0))
                                .text_color(theme.muted_foreground),
                        )
                        .child(token.label.clone())
                        .child(div().text_color(theme.muted_foreground).child(
                            if token.visible_to_players {
                                pw_i18n::t("character.token.visible")
                            } else {
                                pw_i18n::t("character.token.hidden")
                            },
                        ))
                        .into_any_element(),
                );
            }
        }
        right.push(self.card(pw_i18n::t("character.summary.tokens"), token_rows, cx));

        let sharing = if sheet.sharing.shared {
            let hp = match sheet.sharing.hp {
                HpDisclosure::Hidden => pw_i18n::t("character.summary.hp_hidden"),
                HpDisclosure::Band => pw_i18n::t("character.summary.hp_band"),
                HpDisclosure::Exact => pw_i18n::t("character.summary.hp_exact"),
            };
            pw_i18n::t_args("character.summary.shared", &[("hp", hp)])
        } else {
            pw_i18n::t("character.summary.not_shared").to_string()
        };
        right.push(self.card(
            pw_i18n::t("character.summary.sharing"),
            vec![
                div().text_size(px(11.0)).child(sharing).into_any_element(),
                self.muted(pw_i18n::t("character.share.later"), cx),
            ],
            cx,
        ));

        let mut custom = Vec::new();
        if open.character.attributes.is_empty() {
            custom.push(self.muted(pw_i18n::t("character.summary.custom_empty"), cx));
        } else {
            for attribute in &open.character.attributes {
                let value = match &attribute.value {
                    pw_core::character::AttributeValue::Text(text) => text.clone(),
                    pw_core::character::AttributeValue::Number(number) => number.to_string(),
                };
                custom.push(
                    div()
                        .flex()
                        .justify_between()
                        .gap(px(8.0))
                        .text_size(px(11.0))
                        .child(attribute.key.clone())
                        .child(div().text_color(theme.muted_foreground).child(value))
                        .into_any_element(),
                );
            }
        }
        custom.push(self.muted(pw_i18n::t("character.summary.custom_hint"), cx));
        right.push(self.card(pw_i18n::t("character.summary.custom"), custom, cx));

        if open.character.sheet.classes.is_empty() {
            let model = self.model.clone();
            right.push(self.card(
                pw_i18n::t("character.summary.no_class_title"),
                vec![
                        self.muted(pw_i18n::t("character.summary.add_class_hint"), cx),
                        Button::new("pw-character-add-class-summary")
                            .primary()
                            .h(px(28.0))
                            .label(pw_i18n::t("character.summary.add_class"))
                            .on_click(move |_, _, cx| {
                                model.update(cx, |model, cx| {
                                    if let Some(home) = model.app.home_mut() {
                                        home.character_add_row(CharacterRow::Class(0));
                                    }
                                    cx.notify();
                                });
                            })
                            .into_any_element(),
                    ],
                cx,
            ));
        }

        let issues = self.validation_rows(open, cx);
        let mut body = div()
            .flex()
            .gap(px(16.0))
            .items_start()
            .child(self.column(left))
            .child(self.column(right));
        if !issues.is_empty() {
            body = body.child(
                div()
                    .w(px(CHARACTER_COLUMN))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .children(issues),
            );
        }
        body.into_any_element()
    }

    fn validation_rows(&self, open: &OpenCharacter, cx: &App) -> Vec<AnyElement> {
        open.issues()
            .into_iter()
            .map(|issue| {
                let text = match issue {
                    ValidationIssue::NameEmpty => pw_i18n::t("character.issue.name").to_string(),
                    ValidationIssue::AbilityOutOfRange(ability, score) => pw_i18n::t_args(
                        "character.issue.ability",
                        &[
                            ("ability", &ability_label(ability)),
                            ("score", &score.to_string()),
                        ],
                    ),
                    ValidationIssue::TotalLevelOverTwenty(level) => {
                        pw_i18n::t_args("character.issue.level", &[("level", &level.to_string())])
                    }
                    ValidationIssue::NegativeHitPoints => {
                        pw_i18n::t("character.issue.hp").to_string()
                    }
                    ValidationIssue::DeathSavesOutOfRange => {
                        pw_i18n::t("character.issue.death_saves").to_string()
                    }
                    ValidationIssue::TooManyAttuned(count) => {
                        pw_i18n::t_args("character.issue.attuned", &[("count", &count.to_string())])
                    }
                    ValidationIssue::PreparedOverLimit(_, prepared, max) => pw_i18n::t_args(
                        "character.issue.prepared",
                        &[
                            ("prepared", &prepared.to_string()),
                            ("max", &max.to_string()),
                        ],
                    ),
                    ValidationIssue::HitDiceMismatch(dice, level) => pw_i18n::t_args(
                        "character.issue.hit_dice",
                        &[("dice", &dice.to_string()), ("level", &level.to_string())],
                    ),
                    _ => pw_i18n::t("character.issue.other").to_string(),
                };
                panel_status(StatusTone::Warning, text, cx)
            })
            .collect()
    }

    // -----------------------------------------------------------------
    // Combat

    fn character_combat(&self, open: &OpenCharacter, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let sheet = &open.character.sheet;
        let model = self.model.clone();
        let amount = self.character_amount.trim().parse::<i16>().unwrap_or(0);
        let hp = &sheet.hit_points;
        let mut hp_card = vec![div()
            .flex()
            .gap(px(8.0))
            .child(self.hp_field(
                pw_i18n::t("character.combat.current"),
                CharacterTarget::HpCurrent,
                hp.current.to_string(),
                cx,
            ))
            .child(self.hp_field(
                pw_i18n::t("character.combat.max"),
                CharacterTarget::HpMax,
                hp.max.to_string(),
                cx,
            ))
            .child(self.hp_field(
                pw_i18n::t("character.combat.temp"),
                CharacterTarget::HpTemporary,
                hp.temp.to_string(),
                cx,
            ))
            .into_any_element()];
        let damage_model = model.clone();
        let heal_model = model.clone();
        hp_card.push(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .w(px(80.0))
                        .child(Input::new(&self.character_amount_input)),
                )
                .child(
                    Button::new("pw-character-damage")
                        .outline()
                        .h(px(28.0))
                        .label(pw_i18n::t("character.combat.damage"))
                        .on_click(move |_, _, cx| {
                            damage_model.update(cx, |model, cx| {
                                if let Some(home) = model.app.home_mut() {
                                    home.character_damage(amount);
                                }
                                cx.notify();
                            });
                        }),
                )
                .child(
                    Button::new("pw-character-heal")
                        .outline()
                        .h(px(28.0))
                        .label(pw_i18n::t("character.combat.heal"))
                        .on_click(move |_, _, cx| {
                            heal_model.update(cx, |model, cx| {
                                if let Some(home) = model.app.home_mut() {
                                    home.character_heal(amount);
                                }
                                cx.notify();
                            });
                        }),
                )
                .child(self.muted(pw_i18n::t("character.combat.amount_hint"), cx))
                .into_any_element(),
        );
        let death = &hp.death_saves;
        let success_model = model.clone();
        let failure_model = model.clone();
        let mut saves = div().flex().items_center().gap(px(8.0));
        saves = saves.child(
            div()
                .text_size(px(11.0))
                .text_color(theme.muted_foreground)
                .child(pw_i18n::t("character.combat.successes")),
        );
        for index in 0usize..3 {
            let on = death.successes as usize > index;
            let click_model = success_model.clone();
            saves = saves.child(
                Button::new(("pw-character-death-success", index))
                    .h(px(24.0))
                    .w(px(24.0))
                    .label("✓")
                    .selected(on)
                    .on_click(move |_, _, cx| {
                        click_model.update(cx, |model, cx| {
                            if let Some(home) = model.app.home_mut() {
                                if let Some(open) = home.character_mut() {
                                    let saves = &mut open.character.sheet.hit_points.death_saves;
                                    saves.successes = if saves.successes > index as u8 {
                                        index as u8
                                    } else {
                                        (index + 1) as u8
                                    };
                                    home.save_character();
                                }
                            }
                            cx.notify();
                        });
                    }),
            );
        }
        saves = saves.child(
            div()
                .text_size(px(11.0))
                .text_color(theme.muted_foreground)
                .child(pw_i18n::t("character.combat.failures")),
        );
        for index in 0usize..3 {
            let on = death.failures as usize > index;
            let click_model = failure_model.clone();
            saves = saves.child(
                Button::new(("pw-character-death-failure", index))
                    .h(px(24.0))
                    .w(px(24.0))
                    .label("✕")
                    .selected(on)
                    .on_click(move |_, _, cx| {
                        click_model.update(cx, |model, cx| {
                            if let Some(home) = model.app.home_mut() {
                                if let Some(open) = home.character_mut() {
                                    let saves = &mut open.character.sheet.hit_points.death_saves;
                                    saves.failures = if saves.failures > index as u8 {
                                        index as u8
                                    } else {
                                        (index + 1) as u8
                                    };
                                    home.save_character();
                                }
                            }
                            cx.notify();
                        });
                    }),
            );
        }
        hp_card.push(saves.into_any_element());
        let mut left = vec![self.card(pw_i18n::t("character.combat.hp"), hp_card, cx)];

        let mut dice = vec![self.table_header(
            &[
                (pw_i18n::t("character.combat.die"), 70.0),
                (pw_i18n::t("character.combat.total"), 50.0),
                (pw_i18n::t("character.combat.spent"), 50.0),
                (pw_i18n::t("character.combat.left"), 50.0),
                ("", 60.0),
            ],
            cx,
        )];
        if sheet.hit_dice.is_empty() {
            dice.push(self.muted(pw_i18n::t("character.combat.empty_hit_dice"), cx));
        }
        for (index, pool) in sheet.hit_dice.iter().enumerate() {
            let spend_model = model.clone();
            let id = pool.id;
            dice.push(
                div()
                    .flex()
                    .items_center()
                    .h(px(32.0))
                    .border_b_1()
                    .border_color(theme.border)
                    .child(div().w(px(70.0)).child(format!("d{}", pool.die.sides())))
                    .child(div().w(px(50.0)).child(pool.total.to_string()))
                    .child(div().w(px(50.0)).child(pool.spent.to_string()))
                    .child(
                        div()
                            .w(px(50.0))
                            .child(pool.total.saturating_sub(pool.spent).to_string()),
                    )
                    .child(
                        Button::new(("pw-character-spend-die", index))
                            .ghost()
                            .h(px(24.0))
                            .label(pw_i18n::t("character.combat.spend"))
                            .on_click(move |_, _, cx| {
                                spend_model.update(cx, |model, cx| {
                                    if let Some(home) = model.app.home_mut() {
                                        home.character_spend_hit_die(id);
                                    }
                                    cx.notify();
                                });
                            }),
                    )
                    .into_any_element(),
            );
        }
        let add_die_model = model.clone();
        dice.push(
            Button::new("pw-character-add-hit-die")
                .ghost()
                .h(px(26.0))
                .label(pw_i18n::t("character.combat.add_hit_die"))
                .on_click(move |_, _, cx| {
                    add_die_model.update(cx, |model, cx| {
                        if let Some(home) = model.app.home_mut() {
                            home.character_add_row(CharacterRow::HitDie(0));
                        }
                        cx.notify();
                    });
                })
                .into_any_element(),
        );
        left.push(self.card(pw_i18n::t("character.combat.hit_dice"), dice, cx));

        let mut armour = vec![
            self.field_row(
                pw_i18n::t("character.combat.ac_base"),
                CharacterTarget::AcBase,
                sheet.armour.base.to_string(),
                cx,
            ),
            self.field_row(
                pw_i18n::t("character.combat.ac_bonus"),
                CharacterTarget::AcBonus,
                sheet.armour.bonus.to_string(),
                cx,
            ),
            self.field_row(
                pw_i18n::t("character.combat.ac_cap"),
                CharacterTarget::AcDexCap,
                sheet
                    .armour
                    .dexterity_cap
                    .map(|cap| cap.to_string())
                    .unwrap_or_default(),
                cx,
            ),
            self.field_row(
                pw_i18n::t("character.combat.ac_override"),
                CharacterTarget::AcOverride,
                sheet
                    .armour
                    .override_total
                    .map(|total| total.to_string())
                    .unwrap_or_default(),
                cx,
            ),
            div()
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(pw_i18n::t("character.combat.ac_total"))
                .child(sheet.ac_total().to_string())
                .into_any_element(),
            self.muted(terms_text(&sheet.ac_terms()), cx),
        ];
        let ac_model = model.clone();
        armour.insert(
            0,
            Checkbox::new("pw-character-ac-dex")
                .label(pw_i18n::t("character.combat.add_dexterity"))
                .checked(sheet.armour.add_dexterity)
                .on_change(move |checked, _, cx| {
                    let checked = *checked;
                    ac_model.update(cx, |model, cx| {
                        if let Some(home) = model.app.home_mut() {
                            if let Some(open) = home.character_mut() {
                                open.character.sheet.armour.add_dexterity = checked;
                                home.save_character();
                            }
                        }
                        cx.notify();
                    });
                })
                .into_any_element(),
        );
        left.push(self.card(pw_i18n::t("character.combat.armour"), armour, cx));

        let mut movement = vec![
            self.field_row(
                pw_i18n::t("character.combat.walk"),
                CharacterTarget::Speed(SpeedKind::Walk),
                sheet.speed.walk.to_string(),
                cx,
            ),
            self.field_row(
                pw_i18n::t("character.combat.fly"),
                CharacterTarget::Speed(SpeedKind::Fly),
                sheet.speed.fly.to_string(),
                cx,
            ),
            self.field_row(
                pw_i18n::t("character.combat.swim"),
                CharacterTarget::Speed(SpeedKind::Swim),
                sheet.speed.swim.to_string(),
                cx,
            ),
            self.field_row(
                pw_i18n::t("character.combat.climb"),
                CharacterTarget::Speed(SpeedKind::Climb),
                sheet.speed.climb.to_string(),
                cx,
            ),
            self.field_row(
                pw_i18n::t("character.combat.burrow"),
                CharacterTarget::Speed(SpeedKind::Burrow),
                sheet.speed.burrow.to_string(),
                cx,
            ),
            self.field_row(
                pw_i18n::t("character.combat.initiative_bonus"),
                CharacterTarget::InitiativeBonus,
                sheet.initiative.bonus.to_string(),
                cx,
            ),
            div()
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(pw_i18n::t("character.combat.initiative_total"))
                .child(signed(sheet.initiative_total()))
                .into_any_element(),
            self.muted(terms_text(&sheet.initiative_terms()), cx),
        ];
        movement.push(self.muted(pw_i18n::t("character.combat.speed_unit"), cx));
        left.push(self.card(pw_i18n::t("character.combat.movement"), movement, cx));

        let mut right = Vec::new();
        let mut condition_card = Vec::new();
        let mut chips = div().flex().flex_wrap().gap(px(4.0));
        for name in CONDITIONS {
            let active = sheet.conditions.iter().any(|row| row.name == name);
            let click_model = model.clone();
            let name_owned = name.to_string();
            chips = chips.child(self.toggle_chip(
                format!("pw-character-condition-{name}"),
                condition_label(name),
                active,
                move |cx| {
                    click_model.update(cx, |model, cx| {
                        if let Some(home) = model.app.home_mut() {
                            if active {
                                if let Some(open) = home.character_mut() {
                                    open.character
                                        .sheet
                                        .conditions
                                        .retain(|row| row.name != name_owned);
                                    home.save_character();
                                }
                            } else {
                                home.character_add_condition(&name_owned);
                            }
                        }
                        cx.notify();
                    });
                },
            ));
        }
        condition_card.push(chips.into_any_element());
        for (index, condition) in sheet.conditions.iter().enumerate() {
            let remove_model = model.clone();
            condition_card.push(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .py(px(4.0))
                    .border_t_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .w(px(96.0))
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(condition_label(&condition.name)),
                            )
                            .child(self.value_button(
                                CharacterTarget::ConditionSource(index),
                                condition.source.clone(),
                                px(100.0),
                                cx,
                            ))
                            .child(self.value_button(
                                CharacterTarget::ConditionDuration(index),
                                condition.duration.clone(),
                                px(100.0),
                                cx,
                            ))
                            .child(
                                Button::new(("pw-character-remove-condition", index))
                                    .ghost()
                                    .h(px(24.0))
                                    .icon(
                                        Icon::default().path("icons/x.svg").w(px(12.0)).h(px(12.0)),
                                    )
                                    .on_click(move |_, _, cx| {
                                        remove_model.update(cx, |model, cx| {
                                            if let Some(home) = model.app.home_mut() {
                                                home.character_delete_row(CharacterRow::Condition(
                                                    index,
                                                ));
                                            }
                                            cx.notify();
                                        });
                                    }),
                            ),
                    )
                    .child(self.value_button(
                        CharacterTarget::ConditionNote(index),
                        condition.note.clone(),
                        px(300.0),
                        cx,
                    ))
                    .into_any_element(),
            );
        }
        right.push(self.card(
            pw_i18n::t("character.combat.conditions"),
            condition_card,
            cx,
        ));

        let mut concentration = Vec::new();
        if let Some(row) = &sheet.concentration {
            concentration.push(self.field_row(
                pw_i18n::t("character.combat.concentration.spell"),
                CharacterTarget::ConcentrationSpell,
                row.spell.clone(),
                cx,
            ));
            concentration.push(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .min_h(px(30.0))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(theme.muted_foreground)
                            .child(pw_i18n::t("character.combat.concentration.note")),
                    )
                    .child(self.value_button(
                        CharacterTarget::ConcentrationNote,
                        row.note.clone(),
                        px(280.0),
                        cx,
                    ))
                    .into_any_element(),
            );
            let clear_model = model.clone();
            concentration.push(
                Button::new("pw-character-clear-concentration")
                    .ghost()
                    .h(px(26.0))
                    .label(pw_i18n::t("character.combat.concentration.clear"))
                    .on_click(move |_, _, cx| {
                        clear_model.update(cx, |model, cx| {
                            if let Some(home) = model.app.home_mut() {
                                home.character_clear_concentration();
                            }
                            cx.notify();
                        });
                    })
                    .into_any_element(),
            );
        } else {
            concentration.push(self.field_row(
                pw_i18n::t("character.combat.concentration.spell"),
                CharacterTarget::ConcentrationSpell,
                String::new(),
                cx,
            ));
            concentration.push(self.muted(pw_i18n::t("character.combat.concentration.hint"), cx));
        }
        right.push(self.card(
            pw_i18n::t("character.combat.concentration"),
            concentration,
            cx,
        ));

        let mut attacks = vec![self.table_header(
            &[
                (pw_i18n::t("character.combat.attack.name"), 120.0),
                (pw_i18n::t("character.combat.attack.to_hit"), 50.0),
                (pw_i18n::t("character.combat.attack.damage"), 90.0),
                (pw_i18n::t("character.combat.attack.range"), 90.0),
            ],
            cx,
        )];
        if sheet.attacks.is_empty() {
            attacks.push(self.muted(pw_i18n::t("character.combat.empty_attacks"), cx));
        }
        for (index, attack) in sheet.attacks.iter().enumerate() {
            let key = format!("attack:{index}");
            let expanded = open.expanded.as_deref() == Some(key.as_str());
            let expand_model = model.clone();
            attacks.push(
                div()
                    .flex()
                    .items_center()
                    .h(px(32.0))
                    .border_b_1()
                    .border_color(theme.border)
                    .cursor_pointer()
                    .id(("pw-character-attack-row", index))
                    .on_click(move |_, _, cx| {
                        expand_model.update(cx, |model, cx| {
                            if let Some(home) = model.app.home_mut() {
                                let next = if expanded { None } else { Some(key.clone()) };
                                home.set_character_expanded(next);
                            }
                            cx.notify();
                        });
                    })
                    .child(div().w(px(120.0)).truncate().child(attack.name.clone()))
                    .child(div().w(px(50.0)).child(signed(sheet.attack_bonus(attack))))
                    .child(div().w(px(90.0)).truncate().child(attack.damage.clone()))
                    .child(div().w(px(90.0)).truncate().child(attack.range.clone()))
                    .into_any_element(),
            );
            if expanded {
                attacks.push(self.attack_form(open, index, cx));
            }
        }
        let add_attack_model = model.clone();
        attacks.push(
            Button::new("pw-character-add-attack")
                .ghost()
                .h(px(26.0))
                .label(pw_i18n::t("character.combat.add_attack"))
                .on_click(move |_, _, cx| {
                    add_attack_model.update(cx, |model, cx| {
                        if let Some(home) = model.app.home_mut() {
                            home.character_add_row(CharacterRow::Attack(0));
                        }
                        cx.notify();
                    });
                })
                .into_any_element(),
        );
        right.push(self.card(pw_i18n::t("character.combat.attacks"), attacks, cx));

        div()
            .flex()
            .gap(px(16.0))
            .items_start()
            .child(self.column(left))
            .child(self.column(right))
            .into_any_element()
    }

    fn attack_form(
        &self,
        open: &OpenCharacter,
        index: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let attack = &open.character.sheet.attacks[index];
        let model = self.model.clone();
        let mut form = div()
            .flex()
            .flex_wrap()
            .gap(px(10.0))
            .p(px(10.0))
            .rounded(px(8.0))
            .bg(theme.muted)
            .child(self.field_row(
                pw_i18n::t("character.combat.attack.name"),
                CharacterTarget::AttackName(index),
                attack.name.clone(),
                cx,
            ))
            .child(self.field_row(
                pw_i18n::t("character.combat.attack.magic"),
                CharacterTarget::AttackMagic(index),
                attack.magic_bonus.to_string(),
                cx,
            ))
            .child(self.field_row(
                pw_i18n::t("character.combat.attack.damage"),
                CharacterTarget::AttackDamage(index),
                attack.damage.clone(),
                cx,
            ))
            .child(self.field_row(
                pw_i18n::t("character.combat.attack.type"),
                CharacterTarget::AttackDamageType(index),
                attack.damage_type.clone(),
                cx,
            ))
            .child(self.field_row(
                pw_i18n::t("character.combat.attack.range"),
                CharacterTarget::AttackRange(index),
                attack.range.clone(),
                cx,
            ))
            .child(self.field_row(
                pw_i18n::t("character.combat.attack.notes"),
                CharacterTarget::AttackNotes(index),
                attack.notes.clone(),
                cx,
            ))
            .child(self.muted(
                pw_i18n::t_args(
                    "character.combat.attack.explain",
                    &[(
                        "terms",
                        &terms_text(&open.character.sheet.attack_terms(attack)),
                    )],
                ),
                cx,
            ));
        let ability_model = model.clone();
        let ability_button = Button::new(("pw-character-attack-ability", index))
            .ghost()
            .h(px(26.0))
            .label(format!(
                "{}: {}",
                pw_i18n::t("character.combat.attack.ability"),
                ability_label(attack.ability)
            ))
            .on_click(move |_, _, cx| {
                ability_model.update(cx, |model, cx| {
                    let next = match model
                        .app
                        .home()
                        .and_then(HomeState::character)
                        .and_then(|open| open.character.sheet.attacks.get(index))
                        .map(|attack| attack.ability)
                    {
                        Some(Ability::Strength) => Ability::Dexterity,
                        Some(Ability::Dexterity) => Ability::Constitution,
                        Some(Ability::Constitution) => Ability::Intelligence,
                        Some(Ability::Intelligence) => Ability::Wisdom,
                        Some(Ability::Wisdom) => Ability::Charisma,
                        _ => Ability::Strength,
                    };
                    if let Some(home) = model.app.home_mut() {
                        home.character_set_attack_ability(index, next);
                    }
                    cx.notify();
                });
            });
        form = form.child(ability_button);
        let delete_model = model.clone();
        form = form.child(
            Button::new(("pw-character-delete-attack", index))
                .ghost()
                .h(px(26.0))
                .label(pw_i18n::t("character.delete"))
                .on_click(move |_, _, cx| {
                    delete_model.update(cx, |model, cx| {
                        if let Some(home) = model.app.home_mut() {
                            home.character_delete_row(CharacterRow::Attack(index));
                        }
                        cx.notify();
                    });
                }),
        );
        form.into_any_element()
    }

    fn table_header(&self, cells: &[(&str, f32)], cx: &App) -> AnyElement {
        let theme = cx.theme().clone();
        let mut row = div()
            .flex()
            .items_center()
            .h(px(26.0))
            .border_b_1()
            .border_color(theme.border)
            .text_size(px(10.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme.muted_foreground);
        for (label, width) in cells {
            row = row.child(div().w(px(*width)).child((*label).to_string()));
        }
        row.into_any_element()
    }

    // -----------------------------------------------------------------
    // Spells

    fn character_spells(&self, open: &OpenCharacter, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let sheet = &open.character.sheet;
        let model = self.model.clone();
        let mut left = Vec::new();
        let mut sources = Vec::new();
        if sheet.spellcasting.is_empty() {
            sources.push(self.muted(pw_i18n::t("character.spells.empty_sources"), cx));
        }
        for (index, source) in sheet.spellcasting.iter().enumerate() {
            let dc = sheet
                .spell_save_dc(source)
                .map(|dc| dc.to_string())
                .unwrap_or_else(|| pw_i18n::t("character.spells.no_ability").to_string());
            let attack = sheet
                .spell_attack_bonus(source)
                .map(signed)
                .unwrap_or_else(|| pw_i18n::t("character.spells.no_ability").to_string());
            let prepared = sheet.prepared_count(source);
            let limit = source
                .prepared_max
                .map(|max| format!("{prepared} / {max}"))
                .unwrap_or_else(|| prepared.to_string());
            let ability_model = model.clone();
            sources.push(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .p(px(8.0))
                    .rounded(px(8.0))
                    .bg(theme.muted)
                    .child(self.field_row(
                        pw_i18n::t("character.spells.source.class"),
                        CharacterTarget::SourceClass(index),
                        source.class.clone(),
                        cx,
                    ))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                Button::new(("pw-character-source-ability", index))
                                    .ghost()
                                    .h(px(26.0))
                                    .label(format!(
                                        "{}: {}",
                                        pw_i18n::t("character.spells.source.ability"),
                                        source.ability.map(ability_label).unwrap_or_else(|| {
                                            pw_i18n::t("character.spells.no_ability").to_string()
                                        })
                                    ))
                                    .on_click(move |_, _, cx| {
                                        ability_model.update(cx, |model, cx| {
                                            let next = match model
                                                .app
                                                .home()
                                                .and_then(HomeState::character)
                                                .and_then(|open| {
                                                    open.character.sheet.spellcasting.get(index)
                                                })
                                                .and_then(|source| source.ability)
                                            {
                                                None => Some(Ability::Strength),
                                                Some(Ability::Strength) => Some(Ability::Dexterity),
                                                Some(Ability::Dexterity) => {
                                                    Some(Ability::Constitution)
                                                }
                                                Some(Ability::Constitution) => {
                                                    Some(Ability::Intelligence)
                                                }
                                                Some(Ability::Intelligence) => {
                                                    Some(Ability::Wisdom)
                                                }
                                                Some(Ability::Wisdom) => Some(Ability::Charisma),
                                                Some(Ability::Charisma) => None,
                                            };
                                            if let Some(home) = model.app.home_mut() {
                                                home.character_set_source_ability(index, next);
                                            }
                                            cx.notify();
                                        });
                                    }),
                            )
                            .child(
                                self.field_row(
                                    pw_i18n::t("character.spells.source.prepared_limit"),
                                    CharacterTarget::SourcePreparedMax(index),
                                    source
                                        .prepared_max
                                        .map(|max| max.to_string())
                                        .unwrap_or_default(),
                                    cx,
                                ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(14.0))
                            .text_size(px(11.0))
                            .text_color(theme.muted_foreground)
                            .child(format!("{} {dc}", pw_i18n::t("character.spells.source.dc")))
                            .child(format!(
                                "{} {attack}",
                                pw_i18n::t("character.spells.source.attack")
                            ))
                            .child(format!(
                                "{} {limit}",
                                pw_i18n::t("character.spells.source.prepared")
                            )),
                    )
                    .into_any_element(),
            );
        }
        let add_source_model = model.clone();
        sources.push(
            Button::new("pw-character-add-source")
                .ghost()
                .h(px(26.0))
                .label(pw_i18n::t("character.spells.add_source"))
                .on_click(move |_, _, cx| {
                    add_source_model.update(cx, |model, cx| {
                        if let Some(home) = model.app.home_mut() {
                            home.character_add_row(CharacterRow::Source(0));
                        }
                        cx.notify();
                    });
                })
                .into_any_element(),
        );
        left.push(self.card(pw_i18n::t("character.spells.sources"), sources, cx));

        let mut slots = vec![self.table_header(
            &[
                (pw_i18n::t("character.spells.slot.level"), 80.0),
                (pw_i18n::t("character.spells.slot.max"), 50.0),
                (pw_i18n::t("character.spells.slot.used"), 50.0),
                (pw_i18n::t("character.spells.slot.left"), 50.0),
                ("", 70.0),
            ],
            cx,
        )];
        if sheet.spell_slots.is_empty() {
            slots.push(self.muted(pw_i18n::t("character.spells.empty_slots"), cx));
        }
        for (index, slot) in sheet.spell_slots.iter().enumerate() {
            let use_model = model.clone();
            let level = if slot.kind == SlotKind::Pact {
                format!(
                    "{} {}",
                    slot.level,
                    pw_i18n::t("character.spells.slot.pact")
                )
            } else {
                slot.level.to_string()
            };
            slots.push(
                div()
                    .flex()
                    .items_center()
                    .h(px(32.0))
                    .border_b_1()
                    .border_color(theme.border)
                    .child(div().w(px(80.0)).child(level))
                    .child(div().w(px(50.0)).child(slot.max.to_string()))
                    .child(div().w(px(50.0)).child(slot.used.to_string()))
                    .child(
                        div()
                            .w(px(50.0))
                            .child(slot.max.saturating_sub(slot.used).to_string()),
                    )
                    .child(
                        Button::new(("pw-character-use-slot", index))
                            .ghost()
                            .h(px(24.0))
                            .label(pw_i18n::t("character.spells.slot.use"))
                            .on_click(move |_, _, cx| {
                                use_model.update(cx, |model, cx| {
                                    if let Some(home) = model.app.home_mut() {
                                        home.character_use_slot(index);
                                    }
                                    cx.notify();
                                });
                            }),
                    )
                    .into_any_element(),
            );
        }
        let add_slot_model = model.clone();
        slots.push(
            Button::new("pw-character-add-slot")
                .ghost()
                .h(px(26.0))
                .label(pw_i18n::t("character.spells.add_slot"))
                .on_click(move |_, _, cx| {
                    add_slot_model.update(cx, |model, cx| {
                        if let Some(home) = model.app.home_mut() {
                            home.character_add_row(CharacterRow::Slot(0));
                        }
                        cx.notify();
                    });
                })
                .into_any_element(),
        );
        left.push(self.card(pw_i18n::t("character.spells.slots"), slots, cx));

        let mut right = Vec::new();
        let mut spells = vec![self.table_header(
            &[
                (pw_i18n::t("character.spells.spell.prepared"), 60.0),
                (pw_i18n::t("character.spells.spell.name"), 120.0),
                (pw_i18n::t("character.spells.spell.level"), 50.0),
                (pw_i18n::t("character.spells.spell.range"), 70.0),
            ],
            cx,
        )];
        if sheet.spells.is_empty() {
            spells.push(self.muted(pw_i18n::t("character.spells.empty"), cx));
        }
        for (index, spell) in sheet.spells.iter().enumerate() {
            let key = format!("spell:{index}");
            let expanded = open.expanded.as_deref() == Some(key.as_str());
            let toggle_model = model.clone();
            let expand_model = model.clone();
            spells.push(
                div()
                    .flex()
                    .items_center()
                    .h(px(32.0))
                    .border_b_1()
                    .border_color(theme.border)
                    .cursor_pointer()
                    .id(("pw-character-spell-row", index))
                    .on_click(move |_, _, cx| {
                        expand_model.update(cx, |model, cx| {
                            if let Some(home) = model.app.home_mut() {
                                let next = if expanded { None } else { Some(key.clone()) };
                                home.set_character_expanded(next);
                            }
                            cx.notify();
                        });
                    })
                    .child(
                        div().w(px(60.0)).child(
                            Button::new(("pw-character-prepared", index))
                                .ghost()
                                .h(px(22.0))
                                .label(if spell.prepared { "✓" } else { "·" })
                                .on_click(move |_, _, cx| {
                                    toggle_model.update(cx, |model, cx| {
                                        if let Some(home) = model.app.home_mut() {
                                            home.character_toggle_prepared(index);
                                        }
                                        cx.notify();
                                    });
                                }),
                        ),
                    )
                    .child(div().w(px(120.0)).truncate().child(spell.name.clone()))
                    .child(div().w(px(50.0)).child(spell.level.to_string()))
                    .child(div().w(px(70.0)).child(spell.range.clone()))
                    .into_any_element(),
            );
            if expanded {
                spells.push(self.spell_form(open, index, cx));
            }
        }
        let add_spell_model = model.clone();
        spells.push(
            Button::new("pw-character-add-spell")
                .ghost()
                .h(px(26.0))
                .label(pw_i18n::t("character.spells.add_spell"))
                .on_click(move |_, _, cx| {
                    add_spell_model.update(cx, |model, cx| {
                        if let Some(home) = model.app.home_mut() {
                            home.character_add_row(CharacterRow::Spell(0));
                        }
                        cx.notify();
                    });
                })
                .into_any_element(),
        );
        right.push(self.card(pw_i18n::t("character.spells.list"), spells, cx));

        div()
            .flex()
            .gap(px(16.0))
            .items_start()
            .child(self.column(left))
            .child(self.column(right))
            .into_any_element()
    }

    fn spell_form(&self, open: &OpenCharacter, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let spell = &open.character.sheet.spells[index];
        let model = self.model.clone();
        let delete_model = model.clone();
        div()
            .flex()
            .flex_wrap()
            .gap(px(10.0))
            .p(px(10.0))
            .rounded(px(8.0))
            .bg(theme.muted)
            .child(self.field_row(
                pw_i18n::t("character.spells.spell.name"),
                CharacterTarget::SpellName(index),
                spell.name.clone(),
                cx,
            ))
            .child(self.field_row(
                pw_i18n::t("character.spells.spell.level"),
                CharacterTarget::SpellLevel(index),
                spell.level.to_string(),
                cx,
            ))
            .child(self.field_row(
                pw_i18n::t("character.spells.spell.school"),
                CharacterTarget::SpellSchool(index),
                school_label(&spell.school),
                cx,
            ))
            .child(self.field_row(
                pw_i18n::t("character.spells.spell.casting"),
                CharacterTarget::SpellCastingTime(index),
                spell.casting_time.clone(),
                cx,
            ))
            .child(self.field_row(
                pw_i18n::t("character.spells.spell.range"),
                CharacterTarget::SpellRange(index),
                spell.range.clone(),
                cx,
            ))
            .child(self.field_row(
                pw_i18n::t("character.spells.spell.duration"),
                CharacterTarget::SpellDuration(index),
                spell.duration.clone(),
                cx,
            ))
            .child(self.field_row(
                pw_i18n::t("character.spells.spell.damage"),
                CharacterTarget::SpellDamage(index),
                spell.damage.clone(),
                cx,
            ))
            .child(self.field_row(
                pw_i18n::t("character.spells.spell.description"),
                CharacterTarget::SpellDescription(index),
                spell.description.clone(),
                cx,
            ))
            .child(
                Button::new(("pw-character-delete-spell", index))
                    .ghost()
                    .h(px(26.0))
                    .label(pw_i18n::t("character.delete"))
                    .on_click(move |_, _, cx| {
                        delete_model.update(cx, |model, cx| {
                            if let Some(home) = model.app.home_mut() {
                                home.character_delete_row(CharacterRow::Spell(index));
                            }
                            cx.notify();
                        });
                    }),
            )
            .into_any_element()
    }

    // -----------------------------------------------------------------
    // Inventory

    fn character_inventory(&self, open: &OpenCharacter, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let sheet = &open.character.sheet;
        let model = self.model.clone();
        let encumbrance = match sheet.encumbrance() {
            pw_core::character::Encumbrance::Unencumbered => {
                pw_i18n::t("character.inventory.encumbrance.unencumbered")
            }
            pw_core::character::Encumbrance::Encumbered => {
                pw_i18n::t("character.inventory.encumbrance.encumbered")
            }
            pw_core::character::Encumbrance::HeavilyEncumbered => {
                pw_i18n::t("character.inventory.encumbrance.heavily")
            }
            pw_core::character::Encumbrance::OverCapacity => {
                pw_i18n::t("character.inventory.encumbrance.over")
            }
        };
        let mut left = Vec::new();
        left.push(self.card(
            pw_i18n::t("character.inventory.weight"),
            vec![
                div()
                    .flex()
                    .justify_between()
                    .text_size(px(12.0))
                    .child(pw_i18n::t("character.inventory.carried"))
                    .child(format!(
                        "{} / {} lb",
                        sheet.total_weight_lb(),
                        sheet.carry_capacity_lb()
                    ))
                    .into_any_element(),
                div()
                    .flex()
                    .justify_between()
                    .text_size(px(11.0))
                    .text_color(theme.muted_foreground)
                    .child(pw_i18n::t("character.inventory.encumbrance"))
                    .child(if sheet.encumbrance_variant {
                        encumbrance.to_string()
                    } else {
                        pw_i18n::t("character.inventory.encumbrance_off").to_string()
                    })
                    .into_any_element(),
                self.muted(pw_i18n::t("character.inventory.encumbrance_hint"), cx),
            ],
            cx,
        ));

        let mut coins = vec![div()
            .flex()
            .gap(px(6.0))
            .child(self.coin_field(
                "cp",
                CharacterTarget::Currency(Coin::Cp),
                sheet.currency.cp.to_string(),
                cx,
            ))
            .child(self.coin_field(
                "sp",
                CharacterTarget::Currency(Coin::Sp),
                sheet.currency.sp.to_string(),
                cx,
            ))
            .child(self.coin_field(
                "ep",
                CharacterTarget::Currency(Coin::Ep),
                sheet.currency.ep.to_string(),
                cx,
            ))
            .child(self.coin_field(
                "gp",
                CharacterTarget::Currency(Coin::Gp),
                sheet.currency.gp.to_string(),
                cx,
            ))
            .child(self.coin_field(
                "pp",
                CharacterTarget::Currency(Coin::Pp),
                sheet.currency.pp.to_string(),
                cx,
            ))
            .into_any_element()];
        coins.push(
            div()
                .flex()
                .justify_between()
                .text_size(px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(pw_i18n::t("character.inventory.total_gp"))
                .child(format!("{:.2} gp", sheet.total_gp()))
                .into_any_element(),
        );
        left.push(self.card(pw_i18n::t("character.inventory.currency"), coins, cx));

        let mut right = Vec::new();
        let mut items = vec![self.table_header(
            &[
                (pw_i18n::t("character.inventory.item.equipped"), 50.0),
                (pw_i18n::t("character.inventory.item.name"), 140.0),
                (pw_i18n::t("character.inventory.item.quantity"), 50.0),
                (pw_i18n::t("character.inventory.item.weight"), 50.0),
                (pw_i18n::t("character.inventory.item.value"), 50.0),
            ],
            cx,
        )];
        if sheet.inventory.is_empty() {
            items.push(self.muted(pw_i18n::t("character.inventory.empty"), cx));
        }
        for (index, item) in sheet.inventory.iter().enumerate() {
            let key = format!("item:{index}");
            let expanded = open.expanded.as_deref() == Some(key.as_str());
            let expand_model = model.clone();
            let equip_model = model.clone();
            items.push(
                div()
                    .flex()
                    .items_center()
                    .h(px(32.0))
                    .border_b_1()
                    .border_color(theme.border)
                    .cursor_pointer()
                    .id(("pw-character-item-row", index))
                    .on_click(move |_, _, cx| {
                        expand_model.update(cx, |model, cx| {
                            if let Some(home) = model.app.home_mut() {
                                let next = if expanded { None } else { Some(key.clone()) };
                                home.set_character_expanded(next);
                            }
                            cx.notify();
                        });
                    })
                    .child(
                        div().w(px(50.0)).child(
                            Button::new(("pw-character-equipped", index))
                                .ghost()
                                .h(px(22.0))
                                .label(if item.equipped { "✓" } else { "·" })
                                .on_click(move |_, _, cx| {
                                    equip_model.update(cx, |model, cx| {
                                        if let Some(home) = model.app.home_mut() {
                                            home.character_toggle_equipped(index);
                                        }
                                        cx.notify();
                                    });
                                }),
                        ),
                    )
                    .child(div().w(px(140.0)).truncate().child(item.name.clone()))
                    .child(div().w(px(50.0)).child(item.quantity.to_string()))
                    .child(div().w(px(50.0)).child(item.weight_lb.to_string()))
                    .child(div().w(px(50.0)).child(item.value_gp.to_string()))
                    .into_any_element(),
            );
            if expanded {
                items.push(self.item_form(open, index, cx));
            }
        }
        items.push(
            div()
                .flex()
                .justify_between()
                .text_size(px(11.0))
                .text_color(theme.muted_foreground)
                .child(pw_i18n::t("character.inventory.attuned"))
                .child(format!("{} / 3", sheet.attuned_count()))
                .into_any_element(),
        );
        let add_item_model = model.clone();
        items.push(
            Button::new("pw-character-add-item")
                .ghost()
                .h(px(26.0))
                .label(pw_i18n::t("character.inventory.add_item"))
                .on_click(move |_, _, cx| {
                    add_item_model.update(cx, |model, cx| {
                        if let Some(home) = model.app.home_mut() {
                            home.character_add_row(CharacterRow::Item(0));
                        }
                        cx.notify();
                    });
                })
                .into_any_element(),
        );
        right.push(self.card(pw_i18n::t("character.inventory.items"), items, cx));

        div()
            .flex()
            .gap(px(16.0))
            .items_start()
            .child(self.column(left))
            .child(self.column(right))
            .into_any_element()
    }

    fn item_form(&self, open: &OpenCharacter, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let item = &open.character.sheet.inventory[index];
        let model = self.model.clone();
        let attune_model = model.clone();
        let delete_model = model.clone();
        div()
            .flex()
            .flex_wrap()
            .gap(px(10.0))
            .p(px(10.0))
            .rounded(px(8.0))
            .bg(theme.muted)
            .child(self.field_row(
                pw_i18n::t("character.inventory.item.name"),
                CharacterTarget::ItemName(index),
                item.name.clone(),
                cx,
            ))
            .child(self.field_row(
                pw_i18n::t("character.inventory.item.kind"),
                CharacterTarget::ItemKind(index),
                item.kind.clone(),
                cx,
            ))
            .child(self.field_row(
                pw_i18n::t("character.inventory.item.quantity"),
                CharacterTarget::ItemQuantity(index),
                item.quantity.to_string(),
                cx,
            ))
            .child(self.field_row(
                pw_i18n::t("character.inventory.item.weight"),
                CharacterTarget::ItemWeight(index),
                item.weight_lb.to_string(),
                cx,
            ))
            .child(self.field_row(
                pw_i18n::t("character.inventory.item.value"),
                CharacterTarget::ItemValue(index),
                item.value_gp.to_string(),
                cx,
            ))
            .child(self.field_row(
                pw_i18n::t("character.inventory.item.location"),
                CharacterTarget::ItemLocation(index),
                item.location.clone(),
                cx,
            ))
            .child(self.field_row(
                pw_i18n::t("character.inventory.item.notes"),
                CharacterTarget::ItemNotes(index),
                item.notes.clone(),
                cx,
            ))
            .child(
                Button::new(("pw-character-attuned", index))
                    .ghost()
                    .h(px(26.0))
                    .label(if item.attuned {
                        pw_i18n::t("character.inventory.item.attuned")
                    } else {
                        pw_i18n::t("character.inventory.item.attune")
                    })
                    .on_click(move |_, _, cx| {
                        attune_model.update(cx, |model, cx| {
                            if let Some(home) = model.app.home_mut() {
                                home.character_toggle_attuned(index);
                            }
                            cx.notify();
                        });
                    }),
            )
            .child(
                Button::new(("pw-character-delete-item", index))
                    .ghost()
                    .h(px(26.0))
                    .label(pw_i18n::t("character.delete"))
                    .on_click(move |_, _, cx| {
                        delete_model.update(cx, |model, cx| {
                            if let Some(home) = model.app.home_mut() {
                                home.character_delete_row(CharacterRow::Item(index));
                            }
                            cx.notify();
                        });
                    }),
            )
            .into_any_element()
    }

    // -----------------------------------------------------------------
    // Abilities & skills

    fn character_abilities(&self, open: &OpenCharacter, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let sheet = &open.character.sheet;
        let model = self.model.clone();
        let mut left = Vec::new();
        let mut rows = vec![self.table_header(
            &[
                (pw_i18n::t("character.abilities.ability"), 70.0),
                (pw_i18n::t("character.abilities.score"), 50.0),
                (pw_i18n::t("character.abilities.modifier"), 50.0),
                (pw_i18n::t("character.abilities.save"), 50.0),
                (pw_i18n::t("character.abilities.proficient"), 100.0),
            ],
            cx,
        )];
        for ability in Ability::ALL {
            let entry = sheet
                .proficiencies
                .saves
                .get(&ability)
                .copied()
                .unwrap_or_default();
            let rank_model = model.clone();
            let next_rank = match entry.rank {
                pw_core::character::ProficiencyRank::Untrained => {
                    pw_core::character::ProficiencyRank::Proficient
                }
                pw_core::character::ProficiencyRank::Proficient => {
                    pw_core::character::ProficiencyRank::Expertise
                }
                _ => pw_core::character::ProficiencyRank::Untrained,
            };
            rows.push(
                div()
                    .flex()
                    .items_center()
                    .h(px(32.0))
                    .border_b_1()
                    .border_color(theme.border)
                    .child(div().w(px(70.0)).text_size(px(11.0)).child(ability.short()))
                    .child(div().w(px(50.0)).child(self.value_button(
                        CharacterTarget::Ability(ability),
                        sheet.abilities.score(ability).to_string(),
                        px(44.0),
                        cx,
                    )))
                    .child(
                        div()
                            .w(px(50.0))
                            .child(signed(sheet.ability_modifier(ability))),
                    )
                    .child(div().w(px(50.0)).child(signed(sheet.save_bonus(ability))))
                    .child(
                        div().w(px(100.0)).child(
                            Button::new(format!("pw-character-save-rank-{}", ability.id()))
                                .ghost()
                                .h(px(24.0))
                                .label(rank_label(entry.rank))
                                .on_click(move |_, _, cx| {
                                    rank_model.update(cx, |model, cx| {
                                        if let Some(home) = model.app.home_mut() {
                                            if let Some(open) = home.character_mut() {
                                                open.character
                                                    .sheet
                                                    .proficiencies
                                                    .saves
                                                    .entry(ability)
                                                    .or_default()
                                                    .rank = next_rank;
                                                home.save_character();
                                            }
                                        }
                                        cx.notify();
                                    });
                                }),
                        ),
                    )
                    .into_any_element(),
            );
        }
        left.push(self.card(pw_i18n::t("character.abilities.title"), rows, cx));

        let mut skills = vec![self.table_header(
            &[
                (pw_i18n::t("character.skills.skill"), 130.0),
                (pw_i18n::t("character.skills.ability"), 60.0),
                (pw_i18n::t("character.skills.rank"), 90.0),
                (pw_i18n::t("character.skills.total"), 50.0),
            ],
            cx,
        )];
        for skill in Skill::ALL {
            let entry = sheet
                .proficiencies
                .skills
                .get(&skill)
                .copied()
                .unwrap_or_default();
            let rank_model = model.clone();
            let next_rank = match entry.rank {
                pw_core::character::ProficiencyRank::Untrained => {
                    pw_core::character::ProficiencyRank::Half
                }
                pw_core::character::ProficiencyRank::Half => {
                    pw_core::character::ProficiencyRank::Proficient
                }
                pw_core::character::ProficiencyRank::Proficient => {
                    pw_core::character::ProficiencyRank::Expertise
                }
                pw_core::character::ProficiencyRank::Expertise => {
                    pw_core::character::ProficiencyRank::Untrained
                }
            };
            skills.push(
                div()
                    .flex()
                    .items_center()
                    .h(px(32.0))
                    .border_b_1()
                    .border_color(theme.border)
                    .child(div().w(px(130.0)).child(skill_label(skill)))
                    .child(
                        div()
                            .w(px(60.0))
                            .text_size(px(10.0))
                            .text_color(theme.muted_foreground)
                            .child(ability_label(skill.ability())),
                    )
                    .child(
                        div().w(px(90.0)).child(
                            Button::new(format!("pw-character-skill-rank-{}", skill.id()))
                                .ghost()
                                .h(px(24.0))
                                .label(rank_label(entry.rank))
                                .on_click(move |_, _, cx| {
                                    rank_model.update(cx, |model, cx| {
                                        if let Some(home) = model.app.home_mut() {
                                            if let Some(open) = home.character_mut() {
                                                open.character
                                                    .sheet
                                                    .proficiencies
                                                    .skills
                                                    .entry(skill)
                                                    .or_default()
                                                    .rank = next_rank;
                                                home.save_character();
                                            }
                                        }
                                        cx.notify();
                                    });
                                }),
                        ),
                    )
                    .child(div().w(px(50.0)).child(signed(sheet.skill_bonus(skill))))
                    .into_any_element(),
            );
        }
        left.push(self.card(pw_i18n::t("character.skills.title"), skills, cx));

        let mut right = Vec::new();
        let mut proficiencies = Vec::new();
        for (label, values) in [
            (
                pw_i18n::t("character.proficiencies.armour"),
                &sheet.proficiencies.armour,
            ),
            (
                pw_i18n::t("character.proficiencies.weapons"),
                &sheet.proficiencies.weapons,
            ),
            (
                pw_i18n::t("character.proficiencies.tools"),
                &sheet.proficiencies.tools,
            ),
            (
                pw_i18n::t("character.proficiencies.languages"),
                &sheet.proficiencies.languages,
            ),
        ] {
            proficiencies.push(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .child(
                        div()
                            .text_size(px(10.0))
                            .text_color(theme.muted_foreground)
                            .child(label),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(4.0))
                            .children(values.iter().map(|value| {
                                div()
                                    .px(px(6.0))
                                    .py(px(2.0))
                                    .rounded(px(999.0))
                                    .bg(theme.muted)
                                    .text_size(px(10.0))
                                    .child(value.clone())
                                    .into_any_element()
                            })),
                    )
                    .into_any_element(),
            );
        }
        proficiencies.push(self.muted(pw_i18n::t("character.proficiencies.hint"), cx));
        right.push(self.card(
            pw_i18n::t("character.proficiencies.title"),
            proficiencies,
            cx,
        ));

        div()
            .flex()
            .gap(px(16.0))
            .items_start()
            .child(self.column(left))
            .child(self.column(right))
            .into_any_element()
    }

    // -----------------------------------------------------------------
    // Features & resources

    fn character_features(&self, open: &OpenCharacter, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let sheet = &open.character.sheet;
        let model = self.model.clone();
        let mut left = Vec::new();
        let mut features = Vec::new();
        if sheet.features.is_empty() {
            features.push(self.muted(pw_i18n::t("character.features.empty"), cx));
        }
        for (index, feature) in sheet.features.iter().enumerate() {
            let key = format!("feature:{index}");
            let expanded = open.expanded.as_deref() == Some(key.as_str());
            let expand_model = model.clone();
            features.push(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .p(px(6.0))
                    .rounded(px(6.0))
                    .border_b_1()
                    .border_color(theme.border)
                    .cursor_pointer()
                    .id(("pw-character-feature-row", index))
                    .on_click(move |_, _, cx| {
                        expand_model.update(cx, |model, cx| {
                            if let Some(home) = model.app.home_mut() {
                                let next = if expanded { None } else { Some(key.clone()) };
                                home.set_character_expanded(next);
                            }
                            cx.notify();
                        });
                    })
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(feature.name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .text_color(theme.muted_foreground)
                                    .child(format!("{} · {}", feature.source, feature.kind)),
                            ),
                    )
                    .when(expanded, |row| {
                        row.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(self.field_row(
                                    pw_i18n::t("character.features.name"),
                                    CharacterTarget::FeatureName(index),
                                    feature.name.clone(),
                                    cx,
                                ))
                                .child(self.field_row(
                                    pw_i18n::t("character.features.source"),
                                    CharacterTarget::FeatureSource(index),
                                    feature.source.clone(),
                                    cx,
                                ))
                                .child(self.field_row(
                                    pw_i18n::t("character.features.kind"),
                                    CharacterTarget::FeatureKind(index),
                                    feature.kind.clone(),
                                    cx,
                                ))
                                .child(self.field_row(
                                    pw_i18n::t("character.features.description"),
                                    CharacterTarget::FeatureDescription(index),
                                    feature.description.clone(),
                                    cx,
                                )),
                        )
                    })
                    .into_any_element(),
            );
        }
        let add_feature_model = model.clone();
        features.push(
            Button::new("pw-character-add-feature")
                .ghost()
                .h(px(26.0))
                .label(pw_i18n::t("character.features.add"))
                .on_click(move |_, _, cx| {
                    add_feature_model.update(cx, |model, cx| {
                        if let Some(home) = model.app.home_mut() {
                            home.character_add_row(CharacterRow::Feature(0));
                        }
                        cx.notify();
                    });
                })
                .into_any_element(),
        );
        left.push(self.card(pw_i18n::t("character.features.title"), features, cx));

        let mut right = Vec::new();
        let mut resources = vec![self.table_header(
            &[
                (pw_i18n::t("character.resources.name"), 110.0),
                (pw_i18n::t("character.resources.max"), 40.0),
                (pw_i18n::t("character.resources.used"), 40.0),
                (pw_i18n::t("character.resources.left"), 40.0),
                ("", 110.0),
            ],
            cx,
        )];
        if sheet.resources.is_empty() {
            resources.push(self.muted(pw_i18n::t("character.resources.empty"), cx));
        }
        for (index, resource) in sheet.resources.iter().enumerate() {
            let use_model = model.clone();
            let reset_model = model.clone();
            let reset_key = format!("character.resources.reset.{}", resource.reset);
            let reset_label = pw_i18n::t(&reset_key);
            let reset_label = if reset_label == reset_key {
                resource.reset.clone()
            } else {
                reset_label.to_string()
            };
            resources.push(
                div()
                    .flex()
                    .items_center()
                    .h(px(32.0))
                    .border_b_1()
                    .border_color(theme.border)
                    .child(div().w(px(110.0)).truncate().child(resource.name.clone()))
                    .child(div().w(px(40.0)).child(resource.max.to_string()))
                    .child(div().w(px(40.0)).child(resource.used.to_string()))
                    .child(
                        div()
                            .w(px(40.0))
                            .child(sheet.resource_left(resource).to_string()),
                    )
                    .child(
                        div()
                            .w(px(110.0))
                            .flex()
                            .gap(px(4.0))
                            .child(
                                Button::new(("pw-character-use-resource", index))
                                    .ghost()
                                    .h(px(24.0))
                                    .label(pw_i18n::t("character.resources.use"))
                                    .on_click(move |_, _, cx| {
                                        use_model.update(cx, |model, cx| {
                                            if let Some(home) = model.app.home_mut() {
                                                home.character_use_resource(index);
                                            }
                                            cx.notify();
                                        });
                                    }),
                            )
                            .child(
                                Button::new(("pw-character-reset-resource", index))
                                    .ghost()
                                    .h(px(24.0))
                                    .label(pw_i18n::t("character.resources.reset_action"))
                                    .on_click(move |_, _, cx| {
                                        reset_model.update(cx, |model, cx| {
                                            if let Some(home) = model.app.home_mut() {
                                                home.character_reset_resource(index);
                                            }
                                            cx.notify();
                                        });
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(10.0))
                            .text_color(theme.muted_foreground)
                            .child(reset_label),
                    )
                    .into_any_element(),
            );
        }
        let add_resource_model = model.clone();
        resources.push(
            Button::new("pw-character-add-resource")
                .ghost()
                .h(px(26.0))
                .label(pw_i18n::t("character.resources.add"))
                .on_click(move |_, _, cx| {
                    add_resource_model.update(cx, |model, cx| {
                        if let Some(home) = model.app.home_mut() {
                            home.character_add_row(CharacterRow::Resource(0));
                        }
                        cx.notify();
                    });
                })
                .into_any_element(),
        );
        right.push(self.card(pw_i18n::t("character.resources.title"), resources, cx));

        let short_model = model.clone();
        let long_model = model.clone();
        let healing = self.character_amount.trim().parse::<i16>().unwrap_or(0);
        right.push(self.card(
            pw_i18n::t("character.rests.title"),
            vec![
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .w(px(72.0))
                            .child(Input::new(&self.character_amount_input)),
                    )
                    .child(
                        Button::new("pw-character-short-rest")
                            .outline()
                            .h(px(28.0))
                            .label(pw_i18n::t("character.rests.short"))
                            .on_click(move |_, _, cx| {
                                short_model.update(cx, |model, cx| {
                                    if let Some(home) = model.app.home_mut() {
                                        let _ = home.character_short_rest(&[], healing);
                                    }
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        Button::new("pw-character-long-rest")
                            .primary()
                            .h(px(28.0))
                            .label(pw_i18n::t("character.rests.long"))
                            .on_click(move |_, _, cx| {
                                long_model.update(cx, |model, cx| {
                                    if let Some(home) = model.app.home_mut() {
                                        home.character_long_rest();
                                    }
                                    cx.notify();
                                });
                            }),
                    )
                    .into_any_element(),
                self.muted(pw_i18n::t("character.rests.hint"), cx),
                self.muted(pw_i18n::t("character.rests.healing_hint"), cx),
            ],
            cx,
        ));

        div()
            .flex()
            .gap(px(16.0))
            .items_start()
            .child(self.column(left))
            .child(self.column(right))
            .into_any_element()
    }

    // -----------------------------------------------------------------
    // Notes & profile

    fn character_notes(&self, open: &OpenCharacter, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let sheet = &open.character.sheet;
        let profile = &sheet.profile;
        let mut left = Vec::new();
        let mut fields = Vec::new();
        for field in ProfileField::ALL {
            let value = self.value_button(
                CharacterTarget::Profile(field),
                match field {
                    ProfileField::Species => profile.species.clone(),
                    ProfileField::Background => profile.background.clone(),
                    ProfileField::Alignment => profile.alignment.clone(),
                    ProfileField::Gender => profile.gender.clone(),
                    ProfileField::Player => profile.player.clone(),
                    ProfileField::Age => profile.age.clone(),
                    ProfileField::Height => profile.height.clone(),
                    ProfileField::Weight => profile.weight.clone(),
                    ProfileField::Eyes => profile.eyes.clone(),
                    ProfileField::Hair => profile.hair.clone(),
                    ProfileField::Appearance => profile.appearance.clone(),
                    ProfileField::Personality => profile.personality.clone(),
                    ProfileField::Ideals => profile.ideals.clone(),
                    ProfileField::Bonds => profile.bonds.clone(),
                    ProfileField::Flaws => profile.flaws.clone(),
                },
                px(170.0),
                cx,
            );
            fields.push(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .min_h(px(30.0))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(theme.muted_foreground)
                            .child(pw_i18n::t(field.key())),
                    )
                    .child(value)
                    .into_any_element(),
            );
        }
        left.push(self.card(pw_i18n::t("character.notes.profile"), fields, cx));

        let mut linked = Vec::new();
        let notes = self
            .model
            .read(cx)
            .app
            .home()
            .map(|home| {
                home.notes()
                    .iter()
                    .filter(|entry| {
                        entry
                            .note
                            .frontmatter
                            .get("characters")
                            .map(|value| {
                                let text = format!("{value:?}");
                                text.contains(&open.character.name)
                                    || text.contains(&open.character.id.to_string())
                            })
                            .unwrap_or(false)
                    })
                    .map(|entry| entry.note.title.clone())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if notes.is_empty() {
            linked.push(self.muted(pw_i18n::t("character.notes.linked_empty"), cx));
        } else {
            for title in notes {
                linked.push(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .text_size(px(11.0))
                        .child(
                            Icon::default()
                                .path("icons/notebook-text.svg")
                                .w(px(12.0))
                                .h(px(12.0))
                                .text_color(theme.muted_foreground),
                        )
                        .child(title)
                        .into_any_element(),
                );
            }
        }
        left.push(self.card(pw_i18n::t("character.notes.linked"), linked, cx));

        let mut right = Vec::new();
        right.push(self.card(
            pw_i18n::t("character.notes.title"),
            vec![
                div()
                    .w_full()
                    .h(px(180.0))
                    .child(
                        Textarea::new(&self.character_notes_input)
                            .h(px(180.0)),
                    )
                    .into_any_element(),
                self.muted(pw_i18n::t("character.notes.hint"), cx),
            ],
            cx,
        ));

        if let Some(source) = &open.character.source {
            let mut rows = vec![
                div()
                    .flex()
                    .justify_between()
                    .text_size(px(11.0))
                    .child(pw_i18n::t("character.notes.source.provider"))
                    .child(source.provider.clone())
                    .into_any_element(),
                div()
                    .flex()
                    .justify_between()
                    .text_size(px(11.0))
                    .child(pw_i18n::t("character.notes.source.remote"))
                    .child(source.remote_id.clone())
                    .into_any_element(),
                div()
                    .flex()
                    .justify_between()
                    .text_size(px(11.0))
                    .child(pw_i18n::t("character.notes.source.url"))
                    .child(source.url.clone())
                    .into_any_element(),
                div()
                    .flex()
                    .justify_between()
                    .text_size(px(11.0))
                    .child(pw_i18n::t("character.notes.source.schema"))
                    .child(source.schema_version.to_string())
                    .into_any_element(),
                div()
                    .flex()
                    .justify_between()
                    .text_size(px(11.0))
                    .child(pw_i18n::t("character.notes.source.archive"))
                    .child(source.archive_name.clone())
                    .into_any_element(),
            ];
            rows.push(self.muted(pw_i18n::t("character.notes.source.report_hint"), cx));
            right.push(self.card(pw_i18n::t("character.notes.source"), rows, cx));
        }

        div()
            .flex()
            .gap(px(16.0))
            .items_start()
            .child(self.column(left))
            .child(self.column(right))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn the_minimum_window_fits_the_rail_the_strip_and_two_columns() {
        // docs/characters.md §4.1: at 1000 × 620 the rail's seven rows fit
        // below the 60 px top bar, and the body's two 380 px columns fit the
        // 800 px left after the 168 px rail and 16 px insets.
        let height_below_top = 620.0 - 60.0;
        assert!(
            CHARACTER_RAIL_ROW * CharacterSection::ALL.len() as f32 + 20.0 <= height_below_top,
            "the seven rail rows fit without scrolling"
        );
        let body_width = 1000.0 - CHARACTER_RAIL - 2.0 * CHARACTER_INSET;
        assert!(
            CHARACTER_COLUMN * 2.0 + 16.0 <= body_width,
            "two columns fit the body at the minimum window"
        );
    }

    #[::core::prelude::v1::test]
    fn the_rail_is_ordered_by_session_urgency_and_starts_on_summary() {
        assert_eq!(
            CharacterSection::ALL,
            [
                CharacterSection::Summary,
                CharacterSection::Combat,
                CharacterSection::Spells,
                CharacterSection::Inventory,
                CharacterSection::Abilities,
                CharacterSection::Features,
                CharacterSection::Notes,
            ]
        );
        assert_eq!(CharacterSection::default(), CharacterSection::Summary);
    }
}
