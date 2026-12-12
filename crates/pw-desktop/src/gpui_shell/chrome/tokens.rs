//! The token gallery and the selected token's properties.
//!
//! Four sections, in the order the DM works: the art new tokens are made
//! from, where they snap, the tokens already on the map, and the properties of
//! the one being edited. The properties exist only while a token is selected,
//! so the panel says nothing about a token it does not have.

use super::panel::*;
use super::*;

use crate::PathTarget;

/// The colour picker's colour for a token's stored channels.
pub(crate) fn hsla_from_token_color(color: TokenColor) -> Hsla {
    Rgba {
        r: color.r as f32 / 255.0,
        g: color.g as f32 / 255.0,
        b: color.b as f32 / 255.0,
        a: 1.0,
    }
    .into()
}

/// The token colour a picker's colour resolves to.
///
/// The model stores opaque sRGB, so a translucent pick is drawn opaque:
/// a token's own colour is its body, not a tint.
pub(crate) fn token_color_from_hsla(color: Hsla) -> TokenColor {
    let rgba = Rgba::from(color);
    let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    TokenColor::new(channel(rgba.r), channel(rgba.g), channel(rgba.b))
}

/// A token's size as the property field shows it: cells, to two places.
pub(crate) fn cells_text(size: TokenSize) -> String {
    let text = format!("{:.2}", size.cells);
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The sections the panel always shows. The fourth, the selected token's
/// properties, exists only while a token is selected; it is built by
/// [`selected_token_section`] and its label carries the token's name.
const TOKEN_SECTIONS: [&str; 3] = [
    "tokens.section.images",
    "tokens.section.placement",
    "tokens.section.on_map",
];

/// The heading of the fourth section, naming the token being edited.
fn selected_token_section(name: &str) -> String {
    pw_i18n::t_args("tokens.selected_section", &[("name", name)])
}

/// The snap choice's word. The core enum is the application's; this is the
/// shell's catalogue, because the core is shared with clients that have no
/// panel.
fn snap_label(snap: TokenSnap) -> &'static str {
    match snap {
        TokenSnap::CellCentre => pw_i18n::t("tokens.snap.cell_centre"),
        TokenSnap::GridVertex => pw_i18n::t("tokens.snap.grid_vertex"),
    }
}

/// One 12 px / 500 label and its control, for the colour pair under the
/// "Colour" field. The weight keeps it a field label, not a second heading.
fn sub_field(label: &str, control: AnyElement, cx: &App) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .flex_1()
        .child(
            div()
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(cx.theme().foreground)
                .child(label.to_string()),
        )
        .child(control)
        .into_any_element()
}

impl DmView {
    pub(crate) fn tokens_panel(
        &mut self,
        model: &Entity<Model>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (
            images,
            selected_image,
            tokens,
            selection,
            snap,
            has_map_folder,
            image_notice,
            image_error,
        ) = {
            let model = model.read(cx);
            let app = &model.app;
            (
                app.token_images.clone(),
                app.token_image_index,
                app.document
                    .tokens
                    .iter()
                    .enumerate()
                    .map(|(index, token)| {
                        (
                            token.id,
                            if token.label.trim().is_empty() {
                                pw_i18n::t_args(
                                    "tokens.unnamed",
                                    &[("index", &(index + 1).to_string())],
                                )
                            } else {
                                token.label.clone()
                            },
                        )
                    })
                    .collect::<Vec<_>>(),
                app.token_selection.clone(),
                app.token_snap,
                app.map_directory.is_some(),
                app.token_image_notice.clone(),
                app.token_image_error.clone(),
            )
        };
        let mut body = div().flex().flex_col().gap(px(PANEL_SECTION_GAP));
        if let Some(error) = &image_error {
            body = body.child(panel_status(StatusTone::Error, error.clone(), cx));
        }
        if let Some(notice) = &image_notice {
            body = body.child(panel_status(StatusTone::Success, notice.clone(), cx));
        }

        // Token images: where the art comes from, then the art.
        let model_for_image = model.clone();
        let mut gallery = div().flex().flex_wrap().gap(px(8.0));
        gallery = gallery.child(self.token_tile(
            0,
            pw_i18n::t("tokens.marker"),
            None,
            selected_image == 0,
            cx,
            move |index, cx| {
                model_for_image.update(cx, |model, _| model.app.select_token_image(index));
            },
        ));
        for (offset, asset) in images.iter().enumerate() {
            let index = offset + 1;
            let name = asset.as_str().to_string();
            let thumb = self.thumb(&name, cx);
            let model_for_image = model.clone();
            gallery = gallery.child(self.token_tile(
                index,
                &name,
                thumb,
                selected_image == index,
                cx,
                move |index, cx| {
                    model_for_image.update(cx, |model, _| model.app.select_token_image(index));
                },
            ));
        }
        let images_hint = if has_map_folder {
            pw_i18n::t("tokens.images_hint")
        } else {
            pw_i18n::t("tokens.images_no_map")
        };
        body = body.child(panel_section(
            pw_i18n::t(TOKEN_SECTIONS[0]),
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(panel_hint(images_hint, cx).into_any_element())
                .child(gallery)
                .into_any_element(),
            cx,
        ));

        // Placement: one segmented choice, the picked one in primary.
        let mut snap_choices = div().flex().flex_wrap().gap(px(4.0));
        for (index, choice) in TokenSnap::ALL.into_iter().enumerate() {
            let picked = snap == choice;
            let model_for_snap = model.clone();
            let mut button = Button::new(("pw-token-snap", index))
                .h(px(30.0))
                .label(snap_label(choice))
                .accessibility_label(pw_i18n::t_args(
                    "tokens.snap.label",
                    &[("snap", snap_label(choice))],
                ))
                .on_click(move |_, _, cx| {
                    model_for_snap.update(cx, |model, cx| {
                        if model.app.set_token_snap(choice) {
                            cx.notify();
                        }
                    });
                });
            button = if picked {
                button.primary()
            } else {
                button.ghost()
            };
            snap_choices = snap_choices.child(button);
        }
        body = body.child(panel_section(
            pw_i18n::t(TOKEN_SECTIONS[1]),
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(snap_choices)
                .child(panel_hint(pw_i18n::t("tokens.snap.hint"), cx).into_any_element())
                .into_any_element(),
            cx,
        ));

        // The tokens on this map, as rows.
        let token_list = if tokens.is_empty() {
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(panel_empty(
                    "icons/circle-dot.svg",
                    pw_i18n::t("tokens.empty.title"),
                    pw_i18n::t("tokens.empty.description"),
                    cx,
                ))
                .into_any_element()
        } else {
            let mut list = div().flex().flex_col().gap(px(2.0));
            for (id, label) in &tokens {
                let id = *id;
                let model_for_token = model.clone();
                let selected = selection.contains(id);
                let accessible = if selected {
                    pw_i18n::t_args("tokens.row.selected", &[("name", label)])
                } else {
                    pw_i18n::t_args("tokens.row.select", &[("name", label)])
                };
                list = list.child(panel_row(
                    selected,
                    ListItem::new(format!("pw-token-row-{id}"))
                        .min_h(px(32.0))
                        .accessibility_label(accessible)
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(cx.theme().foreground)
                                .child(label.clone()),
                        )
                        .on_click(move |_, _, cx| {
                            model_for_token.update(cx, |model, _| model.app.select_token(id));
                        }),
                    cx,
                ));
            }
            list.into_any_element()
        };
        let mut on_map = div().flex().flex_col().gap(px(8.0)).child(token_list);
        if !tokens.is_empty() && selection.primary().is_none() {
            on_map =
                on_map.child(panel_hint(pw_i18n::t("tokens.pick_hint"), cx).into_any_element());
        }
        body = body.child(panel_section(
            pw_i18n::t(TOKEN_SECTIONS[2]),
            on_map.into_any_element(),
            cx,
        ));

        // The selected token's properties. Nothing here is committed by a
        // button: every control reaches the players as it is used.
        if let Some(id) = selection.primary() {
            let token = model
                .read(cx)
                .app
                .document
                .tokens
                .iter()
                .find(|token| token.id == id)
                .cloned();
            if let Some(token) = token {
                let name = if token.label.trim().is_empty() {
                    pw_i18n::t("tokens.unnamed_short").to_string()
                } else {
                    token.label.clone()
                };
                let mut fields = div().flex().flex_col().gap(px(10.0));

                // The token's picture: what it draws now, the two actions
                // that change it, and the sources the Change control offers.
                let (image, picker_open, media_entries, has_media) = {
                    let model = model.read(cx);
                    let app = &model.app;
                    let media_entries = if app.token_image_picker {
                        app.media
                            .index
                            .entries
                            .iter()
                            .filter(|entry| entry.kind != pw_store::media::MediaKind::Video)
                            .cloned()
                            .collect::<Vec<_>>()
                    } else {
                        Vec::new()
                    };
                    (
                        token.image.clone(),
                        app.token_image_picker,
                        media_entries,
                        app.media.media_dir().is_some(),
                    )
                };
                let preview = match image
                    .as_ref()
                    .and_then(|image| self.thumb(image.as_str(), cx))
                {
                    Some(image) => img(ImageSource::Render(image))
                        .object_fit(ObjectFit::Cover)
                        .w(px(56.0))
                        .h(px(56.0))
                        .rounded(px(28.0))
                        .into_any_element(),
                    None => div()
                        .w(px(56.0))
                        .h(px(56.0))
                        .rounded(px(28.0))
                        .bg(hsla_from_token_color(token.color))
                        .border_1()
                        .border_color(cx.theme().border)
                        .into_any_element(),
                };
                let current = match image.as_ref() {
                    Some(image) => {
                        pw_i18n::t_args("tokens.image.current", &[("name", image.as_str())])
                    }
                    None => pw_i18n::t("tokens.image.none").to_string(),
                };
                let model_for_picker = model.clone();
                let change = Button::new("pw-token-image-change")
                    .h(px(30.0))
                    .label(pw_i18n::t("tokens.image.change"))
                    .accessibility_label(pw_i18n::t("tokens.image.change"))
                    .on_click(move |_, _, cx| {
                        model_for_picker.update(cx, |model, cx| {
                            model.app.token_image_picker = !model.app.token_image_picker;
                            cx.notify();
                        });
                    });
                let model_for_remove = model.clone();
                let remove = Button::new("pw-token-image-remove")
                    .h(px(30.0))
                    .label(pw_i18n::t("tokens.image.remove"))
                    .accessibility_label(pw_i18n::t("tokens.image.remove"))
                    .disabled(image.is_none())
                    .on_click(move |_, _, cx| {
                        model_for_remove.update(cx, |model, cx| {
                            model.app.remove_token_image();
                            model.schedule_save_wake(cx);
                            cx.notify();
                        });
                    });
                let mut picture = div()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(preview)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .line_height(relative(1.4))
                                            .text_color(cx.theme().foreground)
                                            .truncate()
                                            .child(current),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_wrap()
                                            .gap(px(4.0))
                                            .child(change)
                                            .child(remove),
                                    ),
                            ),
                    )
                    .child(panel_hint(pw_i18n::t("tokens.image.hint"), cx).into_any_element());
                if picker_open {
                    let model_for_file = model.clone();
                    let choose_file = Button::new("pw-token-image-file")
                        .h(px(30.0))
                        .label(pw_i18n::t("tokens.image.choose_file"))
                        .accessibility_label(pw_i18n::t("tokens.image.choose_file"))
                        .on_click(move |_, _, cx| {
                            model_for_file.update(cx, |model, cx| {
                                model.home_choose_path(PathTarget::TokenImage, cx);
                            });
                        });
                    let mut sources = div().flex().flex_col().gap(px(6.0)).child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(cx.theme().foreground)
                            .child(pw_i18n::t("tokens.image.from_media")),
                    );
                    if has_media && !media_entries.is_empty() {
                        let mut tiles = div().flex().flex_wrap().gap(px(6.0));
                        for entry in &media_entries {
                            let thumb = self.media_thumb(entry, cx);
                            let relative = entry.relative_path();
                            let name = entry.name.clone();
                            let model_for_media = model.clone();
                            let mut tile = div()
                                .id(format!("pw-token-media-{relative}"))
                                .w(px(44.0))
                                .h(px(44.0))
                                .rounded(px(6.0))
                                .overflow_hidden()
                                .bg(cx.theme().muted)
                                .cursor_pointer()
                                .role(gpui_kit::Role::Button)
                                .aria_label(pw_i18n::t_args(
                                    "tokens.tile.label",
                                    &[("name", &name)],
                                ))
                                .on_click(move |_, _, cx| {
                                    model_for_media.update(cx, |model, cx| {
                                        if let Err(error) =
                                            model.app.token_image_from_media(&relative)
                                        {
                                            model.app.token_image_error = Some(error);
                                        }
                                        model.schedule_save_wake(cx);
                                        cx.notify();
                                    });
                                });
                            if let Some(thumb) = thumb {
                                tile = tile.child(
                                    img(ImageSource::Render(thumb))
                                        .object_fit(ObjectFit::Cover)
                                        .size_full(),
                                );
                            } else {
                                tile = tile.child(
                                    div()
                                        .size_full()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(
                                            Icon::default()
                                                .path("icons/images.svg")
                                                .w(px(18.0))
                                                .h(px(18.0))
                                                .text_color(cx.theme().muted_foreground),
                                        ),
                                );
                            }
                            tiles = tiles.child(tile);
                        }
                        sources = sources.child(tiles);
                    } else if !has_media {
                        sources = sources.child(
                            panel_hint(pw_i18n::t("tokens.image.no_campaign"), cx)
                                .into_any_element(),
                        );
                    } else {
                        sources = sources.child(
                            panel_hint(pw_i18n::t("tokens.image.no_media"), cx).into_any_element(),
                        );
                    }
                    picture = picture.child(sources).child(choose_file);
                }
                fields = fields.child(panel_field(
                    pw_i18n::t("tokens.image"),
                    picture.into_any_element(),
                    None,
                    cx,
                ));

                // Label.
                fields = fields.child(panel_field(
                    pw_i18n::t("tokens.label"),
                    Input::new(&self.label_input).into_any_element(),
                    Some(pw_i18n::t("tokens.label.hint").to_string()),
                    cx,
                ));

                // Size: the presets are shortcuts through the same number the
                // field holds, so they are one fact with two ways in.
                let mut presets = div().flex().flex_wrap().gap(px(4.0));
                for (index, (size, label)) in [
                    (TokenSize::QUARTER, "¼x"),
                    (TokenSize::HALF, "½x"),
                    (TokenSize::ONE, "1x"),
                    (TokenSize::TWO, "2x"),
                    (TokenSize::THREE, "3x"),
                ]
                .into_iter()
                .enumerate()
                {
                    let picked = (token.size.cells - size.cells).abs() < 1e-3;
                    let model_for_size = model.clone();
                    let cells_input = self.token_cells_input.clone();
                    let mut button = Button::new(("pw-token-size-preset", index))
                        .h(px(30.0))
                        .label(label)
                        .on_click(move |_, window, cx| {
                            cells_input.update(cx, |state, cx| {
                                state.set_value(cells_text(size), window, cx)
                            });
                            model_for_size.update(cx, |model, cx| {
                                if let Some(id) = model.app.token_selection.primary() {
                                    if model.app.set_token_size(id, size) {
                                        model.schedule_save_wake(cx);
                                    }
                                }
                                cx.notify();
                            });
                        });
                    button = if picked {
                        button.primary()
                    } else {
                        button.ghost()
                    };
                    presets = presets.child(button);
                }
                fields = fields.child(panel_field(
                    pw_i18n::t("tokens.size"),
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(presets)
                        .child(Input::new(&self.token_cells_input))
                        .into_any_element(),
                    Some(pw_i18n::t("tokens.size.hint").to_string()),
                    cx,
                ));

                // Rotation: the chips are the quarters, the field is the angle.
                let mut turns = div().flex().flex_wrap().gap(px(4.0));
                for (index, degrees) in [0.0_f32, 90.0, 180.0, 270.0].into_iter().enumerate() {
                    let picked = (token.rotation - degrees).abs() < 0.5;
                    let model_for_turn = model.clone();
                    let rotation_input = self.token_rotation_input.clone();
                    let mut button = Button::new(("pw-token-turn", index))
                        .h(px(30.0))
                        .label(format!("{degrees:.0}°"))
                        .on_click(move |_, window, cx| {
                            rotation_input.update(cx, |state, cx| {
                                state.set_value(format!("{degrees:.0}"), window, cx)
                            });
                            model_for_turn.update(cx, |model, cx| {
                                if let Some(id) = model.app.token_selection.primary() {
                                    if model.app.set_token_rotation(id, degrees) {
                                        model.schedule_save_wake(cx);
                                    }
                                }
                                cx.notify();
                            });
                        });
                    button = if picked {
                        button.primary()
                    } else {
                        button.ghost()
                    };
                    turns = turns.child(button);
                }
                fields = fields.child(panel_field(
                    pw_i18n::t("tokens.rotation"),
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(turns)
                        .child(Input::new(&self.token_rotation_input))
                        .into_any_element(),
                    Some(pw_i18n::t("tokens.rotation.hint").to_string()),
                    cx,
                ));

                // Colour: which of the two swatches is which, by name.
                fields = fields.child(panel_field(
                    pw_i18n::t("tokens.colour"),
                    div()
                        .flex()
                        .gap(px(8.0))
                        .child(sub_field(
                            pw_i18n::t("tokens.colour.token"),
                            ColorPicker::new(&self.token_color_picker)
                                .accessibility_label(pw_i18n::t("tokens.colour.token.label"))
                                .into_any_element(),
                            cx,
                        ))
                        .child(sub_field(
                            pw_i18n::t("tokens.colour.label_text"),
                            ColorPicker::new(&self.token_label_color_picker)
                                .accessibility_label(pw_i18n::t("tokens.colour.label_text.label"))
                                .into_any_element(),
                            cx,
                        ))
                        .into_any_element(),
                    None,
                    cx,
                ));

                // Visibility: three binaries, then the rule they follow.
                let model_for_lock = model.clone();
                let model_for_visible = model.clone();
                let model_for_movable = model.clone();
                let mut visibility = div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        Checkbox::new("pw-token-locked")
                            .label(pw_i18n::t("tokens.locked"))
                            .checked(token.locked)
                            .on_change(move |checked, _, cx| {
                                let checked = *checked;
                                model_for_lock.update(cx, |model, cx| {
                                    if let Some(id) = model.app.token_selection.primary() {
                                        if model.app.set_token_locked(id, checked) {
                                            model.schedule_save_wake(cx);
                                        }
                                    }
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        Checkbox::new("pw-token-visible")
                            .label(pw_i18n::t("tokens.visible"))
                            .checked(token.visible_to_players)
                            .on_change(move |checked, _, cx| {
                                let checked = *checked;
                                model_for_visible.update(cx, |model, cx| {
                                    if let Some(id) = model.app.token_selection.primary() {
                                        if model.app.set_token_visible_to_players(id, checked) {
                                            model.schedule_save_wake(cx);
                                        }
                                    }
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        Checkbox::new("pw-token-movable")
                            .label(pw_i18n::t("tokens.movable"))
                            .checked(token.movable_by_players)
                            .disabled(!token.visible_to_players)
                            .on_change(move |checked, _, cx| {
                                let checked = *checked;
                                model_for_movable.update(cx, |model, cx| {
                                    if let Some(id) = model.app.token_selection.primary() {
                                        if model.app.set_token_movable_by_players(id, checked) {
                                            model.schedule_save_wake(cx);
                                        }
                                    }
                                    cx.notify();
                                });
                            }),
                    )
                    .child(panel_hint(pw_i18n::t("tokens.visibility.hint"), cx).into_any_element());
                if !token.visible_to_players {
                    visibility = visibility
                        .child(panel_hint(pw_i18n::t("tokens.hidden.hint"), cx).into_any_element());
                }
                fields = fields.child(panel_field(
                    pw_i18n::t("tokens.visibility"),
                    visibility.into_any_element(),
                    None,
                    cx,
                ));

                // Note: a link, read-only. The document holds the note's id,
                // not its text.
                let note = match token.note {
                    Some(_) => div()
                        .text_size(px(12.0))
                        .line_height(relative(1.4))
                        .text_color(cx.theme().foreground)
                        .child(pw_i18n::t("tokens.note_linked"))
                        .into_any_element(),
                    None => panel_hint(pw_i18n::t("tokens.note_none"), cx).into_any_element(),
                };
                fields = fields.child(panel_field(pw_i18n::t("tokens.note"), note, None, cx));

                body = body.child(panel_section(
                    selected_token_section(&name),
                    fields.into_any_element(),
                    cx,
                ));
            }
        }

        self.panel_card(
            Panel::Tokens,
            pw_i18n::t("panel.tokens.title"),
            body.into_any_element(),
            None,
            cx,
        )
    }

    pub(crate) fn token_tile(
        &mut self,
        index: usize,
        name: &str,
        thumb: Option<Arc<RenderImage>>,
        selected: bool,
        cx: &App,
        on_pick: impl Fn(usize, &mut App) + 'static,
    ) -> AnyElement {
        let name = name.to_string();
        let preview = match thumb {
            Some(image) => img(ImageSource::Render(image))
                .object_fit(ObjectFit::Cover)
                .w(px(48.0))
                .h(px(48.0))
                .rounded(px(6.0))
                .into_any_element(),
            None => Icon::default()
                .path("icons/circle-dot.svg")
                .w(px(24.0))
                .h(px(24.0))
                .text_color(cx.theme().muted_foreground)
                .into_any_element(),
        };
        // The picked tile is marked twice: the primary border and fill, and a
        // tick on a primary disc in the preview's corner. A hue alone would be
        // the only thing saying which image new tokens use.
        let corner = div()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .child(preview)
            .when(selected, |preview| {
                preview.child(
                    div()
                        .absolute()
                        .top(px(-4.0))
                        .right(px(-4.0))
                        .size(px(18.0))
                        .rounded_full()
                        .bg(cx.theme().primary)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            Icon::default()
                                .path("icons/check.svg")
                                .w(px(12.0))
                                .h(px(12.0))
                                .text_color(cx.theme().primary_foreground),
                        ),
                )
            });
        Button::new(("pw-token-tile", index))
            .ghost()
            .selected(selected)
            .w(px(TOKEN_TILE))
            .h(px(TOKEN_TILE + 24.0))
            .p(px(6.0))
            .rounded(px(8.0))
            .bg(if selected {
                cx.theme().muted
            } else {
                cx.theme().popover
            })
            .border_1()
            .border_color(if selected {
                cx.theme().primary
            } else {
                cx.theme().border
            })
            .accessibility_label(pw_i18n::t_args("tokens.tile.label", &[("name", &name)]))
            .tooltip(pw_i18n::t_args("tokens.tile.tooltip", &[("name", &name)]))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .size_full()
                    .gap(px(6.0))
                    .child(corner)
                    .child(
                        div()
                            .w_full()
                            .text_size(px(11.0))
                            .text_color(cx.theme().foreground)
                            .truncate()
                            .text_center()
                            .child(name),
                    ),
            )
            .on_click(move |_, _, cx| {
                on_pick(index, cx);
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{selected_token_section, TOKEN_SECTIONS};

    #[::core::prelude::v1::test]
    fn the_token_panel_shows_three_sections_and_a_fourth_when_a_token_is_picked() {
        assert_eq!(
            TOKEN_SECTIONS,
            [
                "tokens.section.images",
                "tokens.section.placement",
                "tokens.section.on_map"
            ],
            "the gallery, where new tokens snap, and the tokens already placed"
        );
        assert_eq!(pw_i18n::t(TOKEN_SECTIONS[0]), "Token images");
        assert_eq!(pw_i18n::t(TOKEN_SECTIONS[1]), "Placement");
        assert_eq!(pw_i18n::t(TOKEN_SECTIONS[2]), "On this map");
        // The properties are a section of their own, named with the token, so
        // the DM can tell the art picker from the token being edited.
        assert_eq!(selected_token_section("Scout"), "Selected token — Scout");
        assert_ne!(
            selected_token_section("Scout"),
            TOKEN_SECTIONS[2],
            "the fourth section is not the third one renamed"
        );
    }
}
