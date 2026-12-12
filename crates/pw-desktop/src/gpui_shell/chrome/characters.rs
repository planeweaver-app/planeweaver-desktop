//! The Characters panel: the campaign's people, placed on the open map.
//!
//! It is the map's replacement for the Place on map button the character
//! editor used to carry. The list is the campaign's own, read in the order
//! the Characters tab shows; each row is a portrait and a name, and the
//! foot's one action places the selected character as a token.

use super::panel::*;
use super::*;
use pw_store::characters::CharacterEntry;

/// How many characters the list holds before the search field appears.
///
/// A short list is faster to scan than to search; twelve rows fill the
/// sheet's visible height, so past that a name is quicker to type.
pub(crate) const CHARACTER_SEARCH_THRESHOLD: usize = 12;

/// Whether the list is long enough to offer its search field.
///
/// A query that is already typed keeps the field visible even when the list
/// is short: hiding the control the DM is typing into would lose the way to
/// clear it.
pub(crate) fn character_search_visible(count: usize, query: &str) -> bool {
    count > CHARACTER_SEARCH_THRESHOLD || !query.trim().is_empty()
}

impl DmView {
    pub(crate) fn characters_panel(
        &mut self,
        model: &Entity<Model>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (total, characters, campaign_path, selected, query, notice, error) = {
            let model = model.read(cx);
            let app = &model.app;
            let campaign_path = app
                .home()
                .and_then(HomeState::opened_campaign)
                .map(|campaign| campaign.path.clone());
            (
                app.home().map(|home| home.characters().len()).unwrap_or(0),
                app.visible_characters(),
                campaign_path,
                app.selected_character(),
                app.character_search.clone(),
                app.character_notice.clone(),
                app.character_error.clone(),
            )
        };

        let mut body = div().flex().flex_col().gap(px(PANEL_SECTION_GAP));
        if let Some(error) = &error {
            body = body.child(panel_status(StatusTone::Error, error.clone(), cx));
        }
        if let Some(notice) = &notice {
            body = body.child(panel_status(StatusTone::Success, notice.clone(), cx));
        }

        let Some(campaign_path) = campaign_path else {
            body = body.child(panel_section(
                pw_i18n::t("characters.section.list"),
                panel_empty(
                    "icons/users.svg",
                    pw_i18n::t("characters.no_campaign.title"),
                    pw_i18n::t("characters.no_campaign.description"),
                    cx,
                ),
                cx,
            ));
            return self.panel_card(
                Panel::Characters,
                pw_i18n::t("panel.characters.title"),
                body.into_any_element(),
                None,
                cx,
            );
        };

        let mut section = div().flex().flex_col().gap(px(8.0));
        if character_search_visible(total, &query) {
            section = section.child(Input::new(&self.character_search_input));
        }

        if characters.is_empty() {
            if total == 0 {
                section = section.child(panel_empty(
                    "icons/users.svg",
                    pw_i18n::t("characters.empty.title"),
                    pw_i18n::t("characters.empty.description"),
                    cx,
                ));
            } else {
                section = section.child(
                    panel_hint(
                        pw_i18n::t_args("characters.search.empty", &[("query", query.trim())]),
                        cx,
                    )
                    .into_any_element(),
                );
            }
        } else {
            let mut list = div().flex().flex_col().gap(px(2.0));
            for CharacterEntry { character, .. } in &characters {
                let id = character.id;
                let name = character.name().to_string();
                let avatar = character.avatar().map(|avatar| campaign_path.join(avatar));
                let portrait = avatar
                    .as_deref()
                    .and_then(|path| self.campaign_icon(path, cx));
                let initials = initials(&name);
                let is_selected = selected == Some(id);
                let accessible = if is_selected {
                    pw_i18n::t_args("characters.row.selected", &[("name", &name)])
                } else {
                    pw_i18n::t_args("characters.row.select", &[("name", &name)])
                };
                let model_for_row = model.clone();
                list = list.child(panel_row(
                    is_selected,
                    ListItem::new(format!("pw-character-row-{id}"))
                        .min_h(px(44.0))
                        .accessibility_label(accessible)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(10.0))
                                .child(character_portrait_tile(
                                    portrait,
                                    &initials,
                                    32.0,
                                    12.0,
                                    FontWeight::MEDIUM,
                                    cx.theme().foreground,
                                    cx.theme(),
                                ))
                                .child(
                                    div()
                                        .min_w_0()
                                        .flex_1()
                                        .text_size(px(13.0))
                                        .text_color(cx.theme().foreground)
                                        .truncate()
                                        .child(name.clone()),
                                ),
                        )
                        .on_click(move |_, _, cx| {
                            model_for_row.update(cx, |model, cx| {
                                model.app.select_character(id);
                                cx.notify();
                            });
                        }),
                    cx,
                ));
            }
            section = section.child(list);
        }

        body = body.child(panel_section(
            pw_i18n::t("characters.section.list"),
            section.into_any_element(),
            cx,
        ));
        body = body.child(panel_hint(pw_i18n::t("characters.place.hint"), cx).into_any_element());

        let enabled = selected.is_some();
        let model_for_place = model.clone();
        let place = Button::new("pw-character-place")
            .primary()
            .w_full()
            .h(px(32.0))
            .label(pw_i18n::t("characters.place"))
            .accessibility_label(pw_i18n::t("characters.place"))
            .disabled(!enabled)
            .on_click(move |_, _, cx| {
                let Some(id) = model_for_place.read(cx).app.selected_character() else {
                    return;
                };
                model_for_place.update(cx, |model, cx| {
                    match model.app.place_character(id) {
                        Ok(_) => model.schedule_save_wake(cx),
                        Err(error) => model.app.character_error = Some(error),
                    }
                    cx.notify();
                });
            });

        self.panel_card(
            Panel::Characters,
            pw_i18n::t("panel.characters.title"),
            body.into_any_element(),
            Some(panel_footer(vec![place.into_any_element()], cx)),
            cx,
        )
    }
}

/// The two letters a character without a portrait stands for.
fn initials(name: &str) -> String {
    let mut letters = name
        .split_whitespace()
        .filter_map(|word| word.chars().next());
    match (letters.next(), letters.next_back()) {
        (Some(first), Some(last)) => {
            format!("{}{}", first.to_uppercase(), last.to_uppercase())
        }
        (Some(first), None) => first.to_uppercase().to_string(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn the_search_field_appears_only_when_the_list_is_long_or_being_searched() {
        assert!(!character_search_visible(0, ""));
        assert!(!character_search_visible(CHARACTER_SEARCH_THRESHOLD, ""));
        assert!(character_search_visible(CHARACTER_SEARCH_THRESHOLD + 1, ""));
        // A short list with a typed query keeps the field, so the query can
        // still be cleared.
        assert!(character_search_visible(3, "row"));
        assert!(!character_search_visible(3, "   "));
    }
}
