//! The character document screen: a character's blocks and its common fields.
//!
//! The screen is a mode of the same window, like Settings. It draws instead
//! of the campaign pane, keeps the campaign, map and editor underneath, and a
//! 32 px back control returns to the Characters tab. The campaign rail is not
//! drawn while a character is open; the character's own 168 px rail replaces
//! it.
//!
//! The body is one page column, 720 points wide and centred in the stage —
//! the Characters list card's own width, so opening a character does not
//! change the measure. It is a page, not a stack of cards: a 12 / 600 section
//! label over its content, a 12 / 500 field label over its control, a value at
//! 13 and a hint at 11. The screen's only surfaces are the portrait tile, a
//! read-only raw block and a status row.
//!
//! A rules system's sheet is not this build's: `dnd5e` is an opaque block, so
//! it draws read-only, named, and saying it needs the extension that owns it.
//! The app computes no sheet number and edits no sheet field.

use super::panel::panel_field;
use super::*;
use crate::PathTarget;
use gpui_kit::base::text::TextView;
use pw_core::character::{BlockKind, UnknownBlock};

const CHARACTER_RAIL: f32 = 168.0;
const CHARACTER_BLOCK_ROW: f32 = 40.0;
#[cfg(test)]
const CHARACTER_RAIL_ROW: f32 = 44.0;
const CHARACTER_INSET: f32 = 16.0;
/// The body's page column. 720 is the Characters list card's width, and it
/// leaves 56 points on each side of the 832 point stage at 1000 x 620.
const CHARACTER_PAGE: f32 = 720.0;
/// The screen's one compact control size: the top bar's buttons, the rail's
/// foot and the block header's actions.
const CHARACTER_CONTROL: f32 = 32.0;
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

/// The raw payload, pretty-printed: the text the Copy control puts on the
/// clipboard and the surface draws. A block this build does not know is kept
/// byte for byte, so what is shown is what the extension will read.
fn raw_text(data: &serde_json::Value) -> String {
    serde_json::to_string_pretty(data).unwrap_or_default()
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
                                            .flex()
                                            .justify_center()
                                            .px(px(CHARACTER_INSET))
                                            .py(px(CHARACTER_INSET))
                                            .child(
                                                div()
                                                    .w_full()
                                                    .max_w(px(CHARACTER_PAGE))
                                                    .min_w_0()
                                                    .child(body),
                                            ),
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
            .h(px(CHARACTER_CONTROL))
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
        let name = self.name_field(open.character.name().to_string(), px(220.0), cx);
        let share = Button::new("pw-character-share")
            .outline()
            .h(px(CHARACTER_CONTROL))
            .disabled(true)
            .icon(
                Icon::default()
                    .path("icons/eye.svg")
                    .w(px(14.0))
                    .h(px(14.0)),
            )
            .label(pw_i18n::t("character.share.button"))
            .tooltip(pw_i18n::t("character.share.later"))
            .accessibility_label(pw_i18n::t("character.share.later"));
        let place_model = self.model.clone();
        let place = Button::new("pw-character-place")
            .primary()
            .h(px(CHARACTER_CONTROL))
            .icon(
                Icon::default()
                    .path("icons/map-pin.svg")
                    .w(px(14.0))
                    .h(px(14.0)),
            )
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
                                    .pl(px(10.0))
                                    .text_size(px(11.0))
                                    .line_height(relative(1.3))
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
                .pb(px(4.0))
                .text_size(px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.muted_foreground)
                .child(pw_i18n::t("character.blocks")),
        );

        for (index, block) in open.character.blocks().iter().enumerate() {
            let selected = index == open.block;
            let click_model = model.clone();
            // The face fills the row: a centred face would nudge each
            // row's icon by the width of its own label, so a block list
            // would have no column edge.
            let face = div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .w_full()
                .min_w_0()
                .child(
                    Icon::default()
                        .path(block_icon(block))
                        .w(px(16.0))
                        .h(px(16.0))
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
                        .text_size(px(13.0))
                        .font_weight(if selected {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        // The label inherits the screen's foreground, not the
                        // button variant's, so the selected row states its own
                        // ink too. White on the primary fill was the same bug
                        // the icon had, one line further down.
                        .text_color(if selected {
                            theme.button_primary_foreground
                        } else {
                            theme.foreground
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
            rail = rail.child(
                div()
                    .id(("pw-character-row", index))
                    .role(gpui_kit::Role::ListItem)
                    .child(button),
            );
        }

        let add_notes = model.clone();
        rail = rail.child(
            div().mt_auto().pt(px(8.0)).child(
                Button::new("pw-character-add-notes")
                    .outline()
                    .h(px(CHARACTER_CONTROL))
                    .w_full()
                    .icon(
                        Icon::default()
                            .path("icons/plus.svg")
                            .w(px(14.0))
                            .h(px(14.0)),
                    )
                    .label(pw_i18n::t("character.block.add"))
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
            .child(header)
            .child(div().w_full().pt(px(16.0)).child(content))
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
            .h(px(CHARACTER_CONTROL))
            .w(px(CHARACTER_CONTROL))
            .disabled(index == 0)
            .icon(
                Icon::default()
                    .path("icons/arrow-up.svg")
                    .w(px(14.0))
                    .h(px(14.0))
                    .text_color(theme.muted_foreground),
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
            .h(px(CHARACTER_CONTROL))
            .w(px(CHARACTER_CONTROL))
            .disabled(index + 1 >= open.character.blocks().len())
            .icon(
                Icon::default()
                    .path("icons/arrow-down.svg")
                    .w(px(14.0))
                    .h(px(14.0))
                    .text_color(theme.muted_foreground),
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
            .h(px(CHARACTER_CONTROL))
            .w(px(CHARACTER_CONTROL))
            .disabled(!can_remove)
            .danger()
            .icon(
                Icon::default()
                    .path("icons/trash.svg")
                    .w(px(14.0))
                    .h(px(14.0))
                    .text_color(theme.danger),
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
            .min_h(px(40.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .pb(px(8.0))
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
                            .w(px(16.0))
                            .h(px(16.0))
                            .text_color(theme.muted_foreground),
                    )
                    .child(
                        div()
                            .id("pw-character-block-title")
                            .role(gpui_kit::Role::Heading)
                            .aria_level(2)
                            .text_size(px(16.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.foreground)
                            .truncate()
                            .child(block_label(block)),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(theme.muted_foreground)
                            .child("·"),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(theme.muted_foreground)
                            .truncate()
                            .child(block_type_label(block)),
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
        let description = common
            .map(|common| common.description.clone())
            .unwrap_or_default();
        let name_label = pw_i18n::t("character.block.common.name");
        let description_label = pw_i18n::t("character.block.common.description");
        let fields = div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(panel_field(
                name_label,
                self.editable_row(
                    CharacterTarget::Name,
                    open.character.name().to_string(),
                    name_label,
                    false,
                    cx,
                ),
                Some(pw_i18n::t("character.block.common.name_hint").to_string()),
                cx,
            ))
            .child(panel_field(
                description_label,
                self.editable_row(
                    CharacterTarget::Description,
                    description,
                    description_label,
                    true,
                    cx,
                ),
                None,
                cx,
            ));

        let mut rows = div().flex().flex_col().gap(px(2.0));
        if open.character.attributes().is_empty() {
            rows = rows.child(panel_hint(pw_i18n::t("character.summary.custom_empty"), cx));
        } else {
            // A description list: the key in a 160 point column, its value
            // beside it. The key and the value are one line, not two ends of
            // a 720 point row.
            for attribute in open.character.attributes() {
                let value = match &attribute.value {
                    pw_core::character::AttributeValue::Text(text) => text.clone(),
                    pw_core::character::AttributeValue::Number(number) => number.to_string(),
                };
                rows = rows.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(16.0))
                        .min_h(px(28.0))
                        .child(
                            div()
                                .w(px(160.0))
                                .flex_shrink_0()
                                .truncate()
                                .text_size(px(12.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.muted_foreground)
                                .child(attribute.key.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(13.0))
                                .text_color(theme.foreground)
                                .child(value),
                        ),
                );
            }
        }
        rows = rows.child(panel_hint(pw_i18n::t("character.summary.custom_hint"), cx));

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(panel_section(
                pw_i18n::t("character.avatar.title"),
                self.character_avatar(open, cx),
                cx,
            ))
            .child(panel_section(
                pw_i18n::t("character.block.details"),
                fields.into_any_element(),
                cx,
            ))
            .child(panel_section(
                pw_i18n::t("character.block.fields"),
                rows.into_any_element(),
                cx,
            ))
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
            .h(px(CHARACTER_CONTROL))
            .icon(
                Icon::default()
                    .path("icons/image-plus.svg")
                    .w(px(14.0))
                    .h(px(14.0)),
            )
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
                    .h(px(CHARACTER_CONTROL))
                    .icon(
                        Icon::default()
                            .path("icons/image-off.svg")
                            .w(px(14.0))
                            .h(px(14.0)),
                    )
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
            .child(actions)
            .child(panel_hint(
                if has_avatar {
                    pw_i18n::t("character.avatar.hint")
                } else {
                    pw_i18n::t("character.avatar.none")
                },
                cx,
            ));
        div()
            .flex()
            .items_center()
            .gap(px(12.0))
            .child(preview)
            .child(right)
            .into_any_element()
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
            return panel_hint(pw_i18n::t("character.block.notes.none"), cx).into_any_element();
        };
        let mut children = div().flex().flex_col().gap(px(10.0));
        let note_model = self.model.clone();
        if let Some(note) = view.note {
            let title = view
                .note_title
                .clone()
                .unwrap_or_else(|| pw_i18n::t("character.block.notes.missing_title").to_string());
            let open_note = Button::new(format!("pw-character-note-open-{}", block_index))
                .ghost()
                .h(px(CHARACTER_CONTROL))
                .w_full()
                .child(
                    // The link row starts at the column's edge, like every
                    // other row; a centred face would float the title.
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .w_full()
                        .min_w_0()
                        .child(
                            Icon::default()
                                .path("icons/notebook-text.svg")
                                .w(px(14.0))
                                .h(px(14.0))
                                .text_color(cx.theme().muted_foreground),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::MEDIUM)
                                .child(title),
                        )
                        .child(
                            Icon::default()
                                .path("icons/arrow-up-right.svg")
                                .w(px(13.0))
                                .h(px(13.0))
                                .text_color(cx.theme().muted_foreground),
                        ),
                )
                .on_click(move |_, _, cx| {
                    note_model.update(cx, |model, cx| {
                        if let Some(home) = model.app.home_mut() {
                            let _ = home.open_character_note(note);
                        }
                        cx.notify();
                    });
                });
            let detach_model = self.model.clone();
            let detach = Button::new("pw-character-note-detach")
                .ghost()
                .h(px(CHARACTER_CONTROL))
                .icon(
                    Icon::default()
                        .path("icons/unlink.svg")
                        .w(px(14.0))
                        .h(px(14.0))
                        .text_color(cx.theme().muted_foreground),
                )
                .label(pw_i18n::t("character.block.notes.detach"))
                .on_click(move |_, _, cx| {
                    detach_model.update(cx, |model, cx| {
                        if let Some(home) = model.app.home_mut() {
                            home.character_set_notes_block_note(block_index, None);
                        }
                        cx.notify();
                    });
                });
            children = children.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(div().flex_1().min_w_0().child(open_note))
                    .child(detach),
            );
            if view.missing {
                children = children.child(panel_status(
                    StatusTone::Warning,
                    pw_i18n::t("character.block.notes.missing"),
                    cx,
                ));
            } else if view.source.trim().is_empty() {
                children =
                    children.child(panel_hint(pw_i18n::t("character.block.notes.empty"), cx));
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
                children = children.child(body);
            }
        } else {
            children = children.child(panel_hint(pw_i18n::t("character.block.notes.none"), cx));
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
                children =
                    children.child(panel_hint(pw_i18n::t("character.block.notes.no_notes"), cx));
            } else {
                let mut list = div().flex().flex_wrap().gap(px(6.0));
                for (id, title) in notes.into_iter().take(12) {
                    let attach_model = self.model.clone();
                    list = list.child(
                        Button::new(format!("pw-character-note-attach-{id}"))
                            .outline()
                            .h(px(28.0))
                            .max_w(px(300.0))
                            .icon(
                                Icon::default()
                                    .path("icons/link.svg")
                                    .w(px(13.0))
                                    .h(px(13.0)),
                            )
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
                children = children.child(list);
            }
        }
        children.into_any_element()
    }

    fn character_unknown_block(
        &self,
        unknown: &UnknownBlock,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let dnd5e = unknown.block_type == DND5E_BLOCK_TYPE;
        let json = raw_text(&unknown.data);
        let copy_model = self.model.clone();
        let copy_text = json.clone();
        let copy = Button::new("pw-character-raw-copy")
            .outline()
            .h(px(CHARACTER_CONTROL))
            .icon(
                Icon::default()
                    .path("icons/copy.svg")
                    .w(px(13.0))
                    .h(px(13.0))
                    .text_color(theme.muted_foreground),
            )
            .label(pw_i18n::t("character.block.copy"))
            .accessibility_label(pw_i18n::t("character.block.copy"))
            .on_click(move |_, _, cx| {
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(copy_text.clone()));
                copy_model.update(cx, |model, cx| {
                    model.toast(
                        ToastSeverity::Success,
                        pw_i18n::t("character.block.copy.done").to_string(),
                        None,
                        cx,
                    );
                });
            });
        let mut children = div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(panel_status(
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
            ))
            .child(panel_hint(
                if dnd5e {
                    pw_i18n::t("character.block.dnd5e.hint").to_string()
                } else {
                    pw_i18n::t("character.block.unknown.hint").to_string()
                },
                cx,
            ));
        if dnd5e {
            children = children.child(panel_hint(
                pw_i18n::t_args(
                    "character.block.dnd5e.type",
                    &[("type", unknown.block_type.as_str())],
                ),
                cx,
            ));
        }
        children = children
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        Icon::default()
                            .path("icons/braces.svg")
                            .w(px(14.0))
                            .h(px(14.0))
                            .text_color(theme.muted_foreground),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.foreground)
                            .child(pw_i18n::t("character.block.raw")),
                    )
                    .child(div().flex_1())
                    .child(copy),
            )
            .child(
                div()
                    .w_full()
                    .rounded(px(8.0))
                    .bg(theme.muted)
                    .p(px(10.0))
                    .font_family(theme.mono_font_family.clone())
                    .text_size(px(12.0))
                    .line_height(relative(1.5))
                    .text_color(theme.foreground)
                    .child(json),
            );
        children.into_any_element()
    }

    fn character_empty_blocks(&self, _open: &OpenCharacter, cx: &mut Context<Self>) -> AnyElement {
        panel_empty(
            "icons/layers.svg",
            pw_i18n::t("character.block.empty.title"),
            pw_i18n::t("character.block.empty.hint"),
            cx,
        )
    }

    /// The top bar's name: the screen's title, and the same inline editor as
    /// the fields below it. It reads at 16 / 600 so the screen has an anchor;
    /// the pencil says it can be edited without waiting for a hover.
    fn name_field(
        &self,
        value: impl Into<SharedString>,
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        if self.character_field_target == Some(CharacterTarget::Name) {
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
        let edit_label = pw_i18n::t_args(
            "character.field.edit",
            &[("field", pw_i18n::t("character.block.common.name"))],
        );
        Button::new("pw-character-value-Name")
            .ghost()
            .h(px(26.0))
            .w(width)
            .accessibility_label(edit_label.clone())
            .tooltip(edit_label)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .w_full()
                    .min_w_0()
                    .child(
                        // The pencil follows the name instead of waiting at
                        // the field's far edge, where it read as a second
                        // control; the name truncates before it.
                        div()
                            .max_w(px(186.0))
                            .min_w_0()
                            .truncate()
                            .text_size(px(16.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.foreground)
                            .child(shown),
                    )
                    .child(
                        Icon::default()
                            .path("icons/pencil.svg")
                            .w(px(13.0))
                            .h(px(13.0))
                            .text_color(theme.muted_foreground),
                    ),
            )
            .on_click(move |_, window, cx| {
                view.update(cx, |view, cx| {
                    view.character_field_target = Some(CharacterTarget::Name);
                    let text = {
                        let model = view.model.read(cx);
                        model
                            .app
                            .home()
                            .map(|home| home.character_target_value(CharacterTarget::Name))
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

    /// A value row: the field's own surface, a 1 px input boundary and the
    /// pencil at its end, so the row reads as editable before the pointer
    /// reaches it. A press puts the shared input in its place.
    fn editable_row(
        &self,
        target: CharacterTarget,
        value: impl Into<SharedString>,
        field: impl AsRef<str>,
        multiline: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        if self.character_field_target == Some(target) {
            return div()
                .w_full()
                .child(Input::new(&self.character_field_input))
                .into_any_element();
        }
        let value: SharedString = value.into();
        let empty = value.is_empty();
        let shown: SharedString = if empty {
            pw_i18n::t("character.empty").to_string().into()
        } else {
            value
        };
        let view = cx.entity();
        let edit_label = pw_i18n::t_args("character.field.edit", &[("field", field.as_ref())]);
        let button = Button::new(format!("pw-character-value-{target:?}"))
            .ghost()
            .w_full()
            .min_h(px(CHARACTER_CONTROL))
            .when(multiline, |button| button.py(px(6.0)))
            .accessibility_label(edit_label.clone())
            .tooltip(edit_label)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .w_full()
                    .min_w_0()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(13.0))
                            .line_height(relative(1.45))
                            .text_color(if empty {
                                theme.muted_foreground
                            } else {
                                theme.foreground
                            })
                            .when(!multiline, |text| text.truncate())
                            .child(shown),
                    )
                    .child(
                        Icon::default()
                            .path("icons/pencil.svg")
                            .w(px(13.0))
                            .h(px(13.0))
                            .text_color(theme.muted_foreground),
                    ),
            )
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
            });
        div()
            .w_full()
            .rounded(px(8.0))
            .border_1()
            .border_color(theme.input)
            .child(button)
            .into_any_element()
    }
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
    fn the_raw_block_is_the_pretty_payload_the_extension_will_read() {
        let data = serde_json::json!({"ruleset": "dnd5e-2014", "classes": [{"level": 5}]});
        let text = raw_text(&data);
        assert!(text.contains("\n"), "the payload is pretty-printed");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&text).unwrap(),
            data,
            "copying the block loses nothing"
        );
    }

    #[::core::prelude::v1::test]
    fn the_selected_block_row_wears_an_ink_that_clears_its_fill() {
        // The row is filled with the primary and its icon and label wear
        // `button_primary_foreground`. In Default Dark the screen's own
        // foreground is the fill's own colour, which is why the row is
        // measured against the pair the button states, in both themes.
        let app_cx = TestAppContext::single();
        app_cx.update(gpui_kit::init);
        app_cx.update(|cx| {
            for mode in [ThemeMode::Light, ThemeMode::Dark] {
                Theme::change(mode, None, cx);
                let theme = cx.theme();
                let ratio = contrast_ratio(theme.button_primary_foreground, theme.button_primary);
                assert!(
                    ratio >= 4.5,
                    "{mode:?}: the selected row's ink is {ratio:.2}:1 on its fill"
                );
            }
        });
    }

    #[::core::prelude::v1::test]
    fn the_minimum_window_fits_the_rail_and_the_page_column() {
        // docs/characters.md §4.1: at 1000 x 620 the 720 point page column
        // sits in the 832 point stage with a 16 point inset on each side, and
        // ten block rows fit below the 60 point top bar.
        let height_below_top = 620.0 - 60.0;
        assert!(
            CHARACTER_RAIL_ROW * 10.0 <= height_below_top,
            "ten block rows fit without scrolling"
        );
        let stage = 1000.0 - CHARACTER_RAIL;
        assert!(
            CHARACTER_PAGE + 2.0 * CHARACTER_INSET <= stage,
            "the page column and its insets fit the stage"
        );
        let side = (stage - 2.0 * CHARACTER_INSET - CHARACTER_PAGE) * 0.5;
        assert!(
            side >= 40.0,
            "the column keeps {side:.1} points on each side"
        );
    }
}
