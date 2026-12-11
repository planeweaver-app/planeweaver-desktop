//! The character document screen: a character's blocks and its common fields.
//!
//! The screen is a mode of the same window, like Settings. It draws instead
//! of the campaign pane, keeps the campaign, map and editor underneath, and a
//! 32 px back control returns to the Characters tab. The campaign rail is not
//! drawn while a character is open; the character's own 168 px rail replaces
//! it.
//!
//! A rules system's sheet is not this build's: `dnd5e` is an opaque block, so
//! it draws read-only, named, and saying it needs the extension that owns it.
//! The app computes no sheet number and edits no sheet field.

use super::*;
use crate::PathTarget;
use gpui_kit::base::text::TextView;
use pw_core::character::{BlockKind, UnknownBlock};

const CHARACTER_RAIL: f32 = 168.0;
const CHARACTER_BLOCK_ROW: f32 = 40.0;
#[cfg(test)]
const CHARACTER_RAIL_ROW: f32 = 44.0;
const CHARACTER_INSET: f32 = 16.0;
const CHARACTER_COLUMN: f32 = 380.0;
const DND5E_BLOCK_TYPE: &str = "dnd5e";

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

fn block_label(block: &pw_core::character::Block) -> String {
    if !block.title.trim().is_empty() {
        return block.title.clone();
    }
    match &block.kind {
        BlockKind::Common(_) => pw_i18n::t("character.block.common").to_string(),
        BlockKind::Notes(_) => pw_i18n::t("character.block.notes").to_string(),
        BlockKind::Unknown(unknown) if unknown.block_type == DND5E_BLOCK_TYPE => {
            pw_i18n::t("character.block.dnd5e").to_string()
        }
        BlockKind::Unknown(unknown) => unknown.block_type.clone(),
    }
}

fn block_icon(block: &pw_core::character::Block) -> &'static str {
    match &block.kind {
        BlockKind::Common(_) => "icons/user.svg",
        BlockKind::Notes(_) => "icons/notebook-text.svg",
        BlockKind::Unknown(unknown) if unknown.block_type == DND5E_BLOCK_TYPE => "icons/swords.svg",
        BlockKind::Unknown(_) => "icons/square-code.svg",
    }
}

fn block_type_label(block: &pw_core::character::Block) -> String {
    block.type_name().to_string()
}

/// The character's blocks, in order, for the top bar's quiet line.
fn block_line(open: &OpenCharacter) -> String {
    let labels: Vec<String> = open
        .character
        .blocks()
        .iter()
        .map(block_label)
        .filter(|label| !label.trim().is_empty())
        .collect();
    if labels.is_empty() {
        pw_i18n::t("character.block.empty.title").to_string()
    } else {
        labels.join(" · ")
    }
}

impl DmView {
    /// The full-window character document screen.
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
        }

        let theme = cx.theme().clone();
        let top = self.character_top_bar(&open, cx);
        let rail = self.character_rail(&open, cx);
        let body = self.character_body(&open, cx);
        let model = self.model.clone();
        let focus = self.focus.clone();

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
                    div().flex().flex_col().flex_1().min_w_0().min_h_0().child(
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
                }
            })
            .into_any_element()
    }

    fn character_top_bar(&mut self, open: &OpenCharacter, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let model = self.model.clone();
        let avatar_path = {
            let model = self.model.read(cx);
            model.app.home().and_then(HomeState::character_avatar_path)
        };
        let avatar_image = avatar_path.and_then(|path| self.campaign_icon(&path, cx));
        let has_avatar_image = avatar_image.is_some();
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
            open.character.name().to_string(),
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
                            .overflow_hidden()
                            .when_some(avatar_image, |tile, image| {
                                tile.child(
                                    img(ImageSource::Render(image))
                                        .object_fit(ObjectFit::Cover)
                                        .size_full(),
                                )
                            })
                            .when(!has_avatar_image, |tile| {
                                tile.child(initials(open.character.name()))
                            }),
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
                                    .child(block_line(open)),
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
            .overflow_y_scroll()
            .role(gpui_kit::Role::List)
            .aria_label(pw_i18n::t("character.rail.aria"));

        rail = rail.child(
            div()
                .px(px(8.0))
                .pt(px(4.0))
                .pb(px(2.0))
                .text_size(px(10.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.muted_foreground)
                .child(pw_i18n::t("character.blocks")),
        );

        for (index, block) in open.character.blocks().iter().enumerate() {
            let selected = index == open.block;
            let click_model = model.clone();
            let face = div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    Icon::default()
                        .path(block_icon(block))
                        .w(px(14.0))
                        .h(px(14.0))
                        // The selected row is filled with the primary, so
                        // the icon takes the button's own foreground. Using
                        // the primary colour here painted the icon the same
                        // shade as the fill: the Common block, selected on
                        // open, was the row whose icon disappeared.
                        .text_color(if selected {
                            theme.button_primary_foreground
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
                        .child(block_label(block)),
                );
            let mut button = Button::new(("pw-character-block", index))
                .w_full()
                .h(px(CHARACTER_BLOCK_ROW))
                .selected(selected)
                .accessibility_label(block_label(block))
                .tooltip(format!(
                    "{} · {}",
                    block_label(block),
                    block_type_label(block)
                ))
                .child(face)
                .on_click(move |_, _, cx| {
                    click_model.update(cx, |model, cx| {
                        if let Some(home) = model.app.home_mut() {
                            home.set_character_block(index);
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

        let add_notes = model.clone();
        rail = rail.child(
            div().mt_auto().pt(px(8.0)).flex().gap(px(4.0)).child(
                Button::new("pw-character-add-notes")
                    .ghost()
                    .h(px(28.0))
                    .w(px(28.0))
                    .icon(
                        Icon::default()
                            .path("icons/plus.svg")
                            .w(px(13.0))
                            .h(px(13.0)),
                    )
                    .tooltip(pw_i18n::t("character.block.add.notes"))
                    .accessibility_label(pw_i18n::t("character.block.add.notes"))
                    .on_click(move |_, _, cx| {
                        add_notes.update(cx, |model, cx| {
                            if let Some(home) = model.app.home_mut() {
                                home.character_add_notes_block();
                            }
                            cx.notify();
                        });
                    }),
            ),
        );
        rail.into_any_element()
    }

    fn character_body(&mut self, open: &OpenCharacter, cx: &mut Context<Self>) -> AnyElement {
        let Some(block) = open.character.block(open.block) else {
            return self.character_empty_blocks(open, cx);
        };
        let header = self.character_block_header(open, block, open.block, cx);
        let content = match &block.kind {
            BlockKind::Common(_) => self.character_common(open, cx),
            BlockKind::Notes(_) => self.character_notes_block(open, cx),
            BlockKind::Unknown(unknown) => self.character_unknown_block(unknown, cx),
        };
        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(header)
            .child(content)
            .into_any_element()
    }

    fn character_block_header(
        &self,
        open: &OpenCharacter,
        block: &pw_core::character::Block,
        index: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let model = self.model.clone();
        let up_model = model.clone();
        let down_model = model.clone();
        let remove_model = model.clone();
        let can_remove = block.common().is_none();
        let up = Button::new("pw-character-block-up")
            .ghost()
            .h(px(26.0))
            .w(px(26.0))
            .disabled(index == 0)
            .icon(
                Icon::default()
                    .path("icons/chevron-up.svg")
                    .w(px(12.0))
                    .h(px(12.0)),
            )
            .tooltip(pw_i18n::t("character.block.move_up"))
            .accessibility_label(pw_i18n::t("character.block.move_up"))
            .on_click(move |_, _, cx| {
                up_model.update(cx, |model, cx| {
                    if let Some(home) = model.app.home_mut() {
                        home.character_move_block(index, -1);
                    }
                    cx.notify();
                });
            });
        let down = Button::new("pw-character-block-down")
            .ghost()
            .h(px(26.0))
            .w(px(26.0))
            .disabled(index + 1 >= open.character.blocks().len())
            .icon(
                Icon::default()
                    .path("icons/chevron-down.svg")
                    .w(px(12.0))
                    .h(px(12.0)),
            )
            .tooltip(pw_i18n::t("character.block.move_down"))
            .accessibility_label(pw_i18n::t("character.block.move_down"))
            .on_click(move |_, _, cx| {
                down_model.update(cx, |model, cx| {
                    if let Some(home) = model.app.home_mut() {
                        home.character_move_block(index, 1);
                    }
                    cx.notify();
                });
            });
        let remove = Button::new("pw-character-block-remove")
            .ghost()
            .h(px(26.0))
            .w(px(26.0))
            .disabled(!can_remove)
            .danger()
            .icon(
                Icon::default()
                    .path("icons/trash.svg")
                    .w(px(12.0))
                    .h(px(12.0)),
            )
            .tooltip(pw_i18n::t("character.block.remove"))
            .accessibility_label(pw_i18n::t("character.block.remove"))
            .on_click(move |_, _, cx| {
                remove_model.update(cx, |model, cx| {
                    if let Some(home) = model.app.home_mut() {
                        home.character_remove_block(index);
                    }
                    cx.notify();
                });
            });
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .pb(px(4.0))
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .min_w_0()
                    .child(
                        Icon::default()
                            .path(block_icon(block))
                            .w(px(15.0))
                            .h(px(15.0))
                            .text_color(theme.muted_foreground),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(1.0))
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(block_label(block)),
                            )
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .text_color(theme.muted_foreground)
                                    .child(block_type_label(block)),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.0))
                    .child(up)
                    .child(down)
                    .child(remove),
            )
            .into_any_element()
    }

    fn character_common(&mut self, open: &OpenCharacter, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let common = open.character.common();
        let mut left = vec![
            self.character_avatar(open, cx),
            self.field_row(
                pw_i18n::t("character.block.common.name"),
                CharacterTarget::Name,
                open.character.name().to_string(),
                cx,
            ),
            self.field_row(
                pw_i18n::t("character.block.common.description"),
                CharacterTarget::Description,
                common
                    .map(|common| common.description.clone())
                    .unwrap_or_default(),
                cx,
            ),
            self.muted(pw_i18n::t("character.block.common.name_hint"), cx),
        ];
        let mut right = Vec::new();
        if open.character.attributes().is_empty() {
            right.push(self.muted(pw_i18n::t("character.summary.custom_empty"), cx));
        } else {
            for attribute in open.character.attributes() {
                let value = match &attribute.value {
                    pw_core::character::AttributeValue::Text(text) => text.clone(),
                    pw_core::character::AttributeValue::Number(number) => number.to_string(),
                };
                right.push(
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
        right.push(self.muted(pw_i18n::t("character.summary.custom_hint"), cx));
        left.push(self.card(
            pw_i18n::t("character.block.common.title"),
            vec![self.muted(pw_i18n::t("character.block.common.hint"), cx)],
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

    /// The common block's portrait: the current image, or the initials.
    ///
    /// Choosing copies the file into the campaign through the store; the
    /// character file keeps the campaign-relative reference. Remove clears
    /// the reference and leaves the image on disk.
    fn character_avatar(&mut self, open: &OpenCharacter, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let path = {
            let model = self.model.read(cx);
            model.app.home().and_then(HomeState::character_avatar_path)
        };
        let image = path.and_then(|path| self.campaign_icon(&path, cx));
        let has_image = image.is_some();
        let has_avatar = open.character.avatar().is_some();
        let preview = div()
            .w(px(64.0))
            .h(px(64.0))
            .flex_shrink_0()
            .rounded(px(8.0))
            .overflow_hidden()
            .bg(theme.muted)
            .border_1()
            .border_color(theme.border)
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(18.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme.muted_foreground)
            .when_some(image, |preview, image| {
                preview.child(
                    img(ImageSource::Render(image))
                        .object_fit(ObjectFit::Cover)
                        .size_full(),
                )
            })
            .when(!has_image, |preview| {
                preview.child(initials(open.character.name()))
            });

        let choose_model = self.model.clone();
        let choose_focus = self.focus.clone();
        let choose_label = if has_avatar {
            pw_i18n::t("character.avatar.replace")
        } else {
            pw_i18n::t("character.avatar.choose")
        };
        let choose = Button::new("pw-character-avatar-choose")
            .outline()
            .h(px(28.0))
            .label(choose_label)
            .tooltip(pw_i18n::t("character.avatar.choose.tooltip"))
            .accessibility_label(choose_label)
            .on_click(move |_, window, cx| {
                choose_model.update(cx, |model, cx| {
                    model.home_choose_path(PathTarget::CharacterAvatar, cx);
                });
                window.focus(&choose_focus, cx);
            });
        let mut actions = div().flex().items_center().gap(px(6.0)).child(choose);
        if has_avatar {
            let remove_model = self.model.clone();
            actions = actions.child(
                Button::new("pw-character-avatar-remove")
                    .ghost()
                    .h(px(28.0))
                    .label(pw_i18n::t("character.avatar.remove"))
                    .tooltip(pw_i18n::t("character.avatar.remove.tooltip"))
                    .accessibility_label(pw_i18n::t("character.avatar.remove"))
                    .on_click(move |_, _, cx| {
                        remove_model.update(cx, |model, cx| {
                            if let Some(home) = model.app.home_mut() {
                                home.character_remove_avatar();
                            }
                            cx.notify();
                        });
                    }),
            );
        }
        let right = div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .min_w_0()
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(theme.muted_foreground)
                    .child(if has_avatar {
                        pw_i18n::t("character.avatar.hint")
                    } else {
                        pw_i18n::t("character.avatar.none")
                    }),
            )
            .child(actions);
        self.card(
            pw_i18n::t("character.avatar.title"),
            vec![div()
                .flex()
                .items_center()
                .gap(px(12.0))
                .child(preview)
                .child(right)
                .into_any_element()],
            cx,
        )
    }

    fn character_notes_block(&self, open: &OpenCharacter, cx: &mut Context<Self>) -> AnyElement {
        let block_index = open.block;
        let view = self
            .model
            .read(cx)
            .app
            .home()
            .and_then(|home| home.character_notes_block_view(block_index));
        let Some(view) = view else {
            return self.muted(pw_i18n::t("character.block.notes.none"), cx);
        };
        let mut children = Vec::new();
        let note_model = self.model.clone();
        if let Some(note) = view.note {
            let title = view
                .note_title
                .clone()
                .unwrap_or_else(|| pw_i18n::t("character.block.notes.missing_title").to_string());
            children.push(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        Button::new(format!("pw-character-note-open-{}", block_index))
                            .ghost()
                            .h(px(26.0))
                            .label(title)
                            .on_click(move |_, _, cx| {
                                note_model.update(cx, |model, cx| {
                                    if let Some(home) = model.app.home_mut() {
                                        let _ = home.open_character_note(note);
                                    }
                                    cx.notify();
                                });
                            }),
                    )
                    .child({
                        let detach_model = self.model.clone();
                        Button::new("pw-character-note-detach")
                            .ghost()
                            .h(px(26.0))
                            .label(pw_i18n::t("character.block.notes.detach"))
                            .on_click(move |_, _, cx| {
                                detach_model.update(cx, |model, cx| {
                                    if let Some(home) = model.app.home_mut() {
                                        home.character_set_notes_block_note(block_index, None);
                                    }
                                    cx.notify();
                                });
                            })
                    })
                    .into_any_element(),
            );
            if view.missing {
                children.push(panel_status(
                    StatusTone::Warning,
                    pw_i18n::t("character.block.notes.missing"),
                    cx,
                ));
            } else if view.source.trim().is_empty() {
                children.push(self.muted(pw_i18n::t("character.block.notes.empty"), cx));
            } else {
                let link_model = self.model.clone();
                let body =
                    TextView::markdown(format!("pw-character-note-{}", block_index), view.source)
                        .scrollable(false)
                        .on_link_click(move |url, _, _, cx| {
                            let url = url.to_string();
                            link_model.update(cx, |model, cx| {
                                if let Some(rest) = url.strip_prefix("pw:note/") {
                                    let id = rest.split('#').next().unwrap_or(rest);
                                    if let Ok(id) = uuid::Uuid::parse_str(id) {
                                        if let Some(home) = model.app.home_mut() {
                                            let _ = home.open_character_note(id);
                                        }
                                    }
                                }
                                cx.notify();
                            });
                        });
                children.push(body.into_any_element());
            }
        } else {
            children.push(self.muted(pw_i18n::t("character.block.notes.none"), cx));
            let notes = self
                .model
                .read(cx)
                .app
                .home()
                .map(|home| {
                    home.notes()
                        .iter()
                        .map(|entry| (entry.note.id, entry.note.title.clone()))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            if notes.is_empty() {
                children.push(self.muted(pw_i18n::t("character.block.notes.no_notes"), cx));
            } else {
                let mut list = div().flex().flex_wrap().gap(px(4.0));
                for (id, title) in notes.into_iter().take(12) {
                    let attach_model = self.model.clone();
                    list = list.child(
                        Button::new(format!("pw-character-note-attach-{id}"))
                            .ghost()
                            .h(px(26.0))
                            .label(title)
                            .on_click(move |_, _, cx| {
                                attach_model.update(cx, |model, cx| {
                                    if let Some(home) = model.app.home_mut() {
                                        home.character_set_notes_block_note(block_index, Some(id));
                                    }
                                    cx.notify();
                                });
                            }),
                    );
                }
                children.push(list.into_any_element());
            }
        }
        self.card(
            if view.title.trim().is_empty() {
                pw_i18n::t("character.block.notes.title").to_string()
            } else {
                view.title
            },
            children,
            cx,
        )
    }

    fn character_unknown_block(
        &self,
        unknown: &UnknownBlock,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let dnd5e = unknown.block_type == DND5E_BLOCK_TYPE;
        let json = serde_json::to_string_pretty(&unknown.data).unwrap_or_default();
        let mut children = vec![panel_status(
            StatusTone::Warning,
            if dnd5e {
                pw_i18n::t("character.block.dnd5e.read_only").to_string()
            } else {
                pw_i18n::t_args(
                    "character.block.unknown.read_only",
                    &[("type", unknown.block_type.as_str())],
                )
            },
            cx,
        )];
        children.push(
            div()
                .text_size(px(10.0))
                .text_color(theme.muted_foreground)
                .child(if dnd5e {
                    pw_i18n::t("character.block.dnd5e.hint").to_string()
                } else {
                    pw_i18n::t("character.block.unknown.hint").to_string()
                })
                .into_any_element(),
        );
        if dnd5e {
            children.push(
                div()
                    .text_size(px(10.0))
                    .text_color(theme.muted_foreground)
                    .child(pw_i18n::t_args(
                        "character.block.dnd5e.type",
                        &[("type", unknown.block_type.as_str())],
                    ))
                    .into_any_element(),
            );
        }
        children.push(
            div()
                .rounded(px(8.0))
                .bg(theme.muted)
                .p(px(10.0))
                .text_size(px(10.0))
                .child(json)
                .into_any_element(),
        );
        self.card(
            if dnd5e {
                pw_i18n::t("character.block.dnd5e").to_string()
            } else {
                unknown.block_type.clone()
            },
            children,
            cx,
        )
    }

    fn character_empty_blocks(&self, _open: &OpenCharacter, cx: &mut Context<Self>) -> AnyElement {
        self.card(
            pw_i18n::t("character.block.empty.title"),
            vec![self.muted(pw_i18n::t("character.block.empty.hint"), cx)],
            cx,
        )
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use pw_core::character::{Block, Character};
    use uuid::Uuid;

    fn opaque(block_type: &str, data: serde_json::Value) -> Block {
        Block::new_unknown(block_type, data)
    }

    #[::core::prelude::v1::test]
    fn a_dnd5e_block_is_named_and_drawn_read_only() {
        let block = opaque(
            DND5E_BLOCK_TYPE,
            serde_json::json!({"abilities": {"dexterity": 16}}),
        );
        assert_eq!(block_label(&block), pw_i18n::t("character.block.dnd5e"));
        assert_eq!(block_type_label(&block), "dnd5e");
        assert_eq!(block_icon(&block), "icons/swords.svg");
        assert!(!block.is_known(), "the app does not own the sheet");
        let other = opaque("acme/widget", serde_json::json!({}));
        assert_ne!(block_label(&other), pw_i18n::t("character.block.dnd5e"));
    }

    #[::core::prelude::v1::test]
    fn a_dnd5e_block_keeps_the_title_the_file_gave_it() {
        let mut block = opaque(DND5E_BLOCK_TYPE, serde_json::json!({}));
        block.title = "Rowan's sheet".to_string();
        assert_eq!(block_label(&block), "Rowan's sheet");
    }

    #[::core::prelude::v1::test]
    fn the_top_bar_line_lists_the_blocks_in_order() {
        let mut character = Character::new(Uuid::nil(), "Rowan");
        character.add_block(opaque(DND5E_BLOCK_TYPE, serde_json::json!({})));
        let line = block_line(&OpenCharacter {
            character,
            path: std::path::PathBuf::new(),
            save: CharacterSave::Saved,
            block: 0,
        });
        assert_eq!(
            line,
            format!(
                "{} · {}",
                pw_i18n::t("character.block.common"),
                pw_i18n::t("character.block.dnd5e")
            )
        );
    }

    #[::core::prelude::v1::test]
    fn the_minimum_window_fits_the_rail_the_strip_and_two_columns() {
        // docs/characters.md §4.1: at 1000 × 620 the body's two 380 px
        // columns fit the 800 px left after the 168 px rail and 16 px
        // insets, and ten block rows fit below the 60 px top bar.
        let height_below_top = 620.0 - 60.0;
        assert!(
            CHARACTER_RAIL_ROW * 10.0 <= height_below_top,
            "ten block rows fit without scrolling"
        );
        let body_width = 1000.0 - CHARACTER_RAIL - 2.0 * CHARACTER_INSET;
        assert!(
            CHARACTER_COLUMN * 2.0 + 16.0 <= body_width,
            "two columns fit the body at the minimum window"
        );
    }
}
