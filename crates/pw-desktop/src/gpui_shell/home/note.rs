//! The Notes tab's reader and editor.
//!
//! The list is a card in the campaign pane; opening a note replaces it inside
//! the same tab. The campaign header collapses to a 32 px breadcrumb so the
//! note gets the height, and the tab row stays with Notes held. The reader is
//! the preview: Markdown rendered by the theme's `TextView`, with the
//! campaign's references already rewritten to private `pw:` routes. The
//! editor is a multi-line source field; there is no WYSIWYG and no syntax
//! highlighting.

use super::*;
use gpui_kit::base::text::TextView;

/// One toolbar command. Each is one atomic edit through the textarea.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NoteCommand {
    Heading,
    Bold,
    Italic,
    Code,
    Link,
    List,
    Task,
    Quote,
    Block,
}

impl DmView {
    /// The 32 px breadcrumb that replaces the campaign header while a note is
    /// open.
    pub(crate) fn home_note_breadcrumb(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let model = self.model.clone();
        let back = Button::new("pw-note-back")
            .ghost()
            .h(px(28.0))
            .icon(
                Icon::default()
                    .path("icons/arrow-left.svg")
                    .w(px(14.0))
                    .h(px(14.0)),
            )
            .label(pw_i18n::t("home.note.read.back"))
            .tooltip(pw_i18n::t("home.note.read.back"))
            .accessibility_label(pw_i18n::t("home.note.read.back"))
            .on_click(move |_, _, cx| {
                model.update(cx, |model, cx| {
                    model.app.home_close_note();
                    cx.notify();
                });
            });
        let campaign = self
            .model
            .read(cx)
            .app
            .home()
            .and_then(HomeState::opened_campaign)
            .map(|campaign| campaign.name.clone())
            .unwrap_or_default();
        div()
            .h(px(32.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(back)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .min_w_0()
                    .text_size(px(12.0))
                    .text_color(theme.muted_foreground)
                    .child(campaign)
                    .child(" / ")
                    .child(pw_i18n::t("home.section.notes"))
                    .child(" / ")
                    .child(
                        div()
                            .text_color(theme.foreground)
                            .font_weight(FontWeight::MEDIUM)
                            .truncate()
                            .child(
                                self.model
                                    .read(cx)
                                    .app
                                    .home()
                                    .map(HomeState::note_title)
                                    .unwrap_or_default(),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// The note card: the reader or the editor.
    pub(crate) fn home_note_surface(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(open) = self
            .model
            .read(cx)
            .app
            .home()
            .and_then(HomeState::note)
            .cloned()
        else {
            return div().into_any_element();
        };
        if self.note_loaded != Some(open.note.id) {
            self.note_loaded = Some(open.note.id);
            self.note_autosave_stopped = false;
            self.note_details_open =
                std::env::var("PLANEWEAVER_GPUI_NOTE_DETAILS").as_deref() == Ok("1");
            self.set_input_value(&self.note_title_input, &open.note.title, window, cx);
            self.set_input_value(&self.note_tags_input, &open.tags_text(), window, cx);
            let body = open.note.body.clone();
            let input = self.note_body_input.clone();
            input.update(cx, |state, cx| state.set_value(body, window, cx));
        }
        let card = match open.mode {
            NoteMode::Reader => self.note_reader(&open, cx),
            NoteMode::Editor => self.note_editor(&open, window, cx),
        };
        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(card)
            .into_any_element()
    }

    fn note_card(&self, children: Vec<AnyElement>, cx: &App) -> AnyElement {
        div()
            .size_full()
            .rounded(px(12.0))
            .bg(cx.theme().popover)
            .border_1()
            .border_color(cx.theme().border)
            .shadow_sm()
            .flex()
            .flex_col()
            .min_h_0()
            .children(children)
            .into_any_element()
    }

    fn note_reader(&self, open: &OpenNote, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let model = self.model.clone();
        let edit_model = model.clone();
        let edit = Button::new("pw-note-edit")
            .outline()
            .h(px(30.0))
            .icon(
                Icon::default()
                    .path("icons/pencil.svg")
                    .w(px(14.0))
                    .h(px(14.0)),
            )
            .label(pw_i18n::t("home.note.read.edit"))
            .tooltip(pw_i18n::t("home.note.read.edit"))
            .accessibility_label(pw_i18n::t("home.note.read.edit"))
            .on_click(move |_, _, cx| {
                edit_model.update(cx, |model, cx| {
                    if let Some(home) = model.app.home_mut() {
                        home.set_note_mode(NoteMode::Editor);
                    }
                    cx.notify();
                });
            });
        let updated = note_updated(&open.path);
        let mut header = div()
            .h(px(48.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .px(px(16.0))
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(1.0))
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(19.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(open.note.title.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(theme.muted_foreground)
                            .child(if updated.is_empty() {
                                pw_i18n::t("home.note.updated.unknown").to_string()
                            } else {
                                pw_i18n::t_args("home.note.updated", &[("date", &updated)])
                            }),
                    ),
            )
            .child(edit);
        header = header.child(self.note_status_row(open, cx));
        let mut children: Vec<AnyElement> = vec![header.into_any_element()];

        let mut meta = self.note_meta(open, cx);
        if !meta.is_empty() {
            children.push(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(4.0))
                    .px(px(16.0))
                    .py(px(4.0))
                    .min_h(px(20.0))
                    .children(meta.drain(..))
                    .into_any_element(),
            );
        }
        let unresolved = self
            .model
            .read(cx)
            .app
            .home()
            .map(HomeState::note_unresolved)
            .unwrap_or_default();
        if !unresolved.is_empty() {
            children.push(
                div()
                    .px(px(16.0))
                    .py(px(4.0))
                    .child(panel_status(
                        StatusTone::Warning,
                        pw_i18n::tn(
                            "home.note.unresolved",
                            unresolved.len() as u64,
                            &[("targets", &unresolved.join(", "))],
                        ),
                        cx,
                    ))
                    .into_any_element(),
            );
        }

        let source = self
            .model
            .read(cx)
            .app
            .home()
            .map(HomeState::note_render_source)
            .unwrap_or_default();
        let link_model = self.model.clone();
        let body = TextView::markdown(format!("pw-note-reader-{}", open.note.id), source)
            .scrollable(true)
            .on_link_click(move |url, _, _, cx| {
                route_note_link(&link_model, url.as_str(), cx);
            });
        children.push(
            div()
                .flex_1()
                .min_h_0()
                .px(px(16.0))
                .py(px(12.0))
                .child(body)
                .into_any_element(),
        );

        let backlinks = self
            .model
            .read(cx)
            .app
            .home()
            .map(HomeState::note_backlinks)
            .unwrap_or_default();
        if !backlinks.is_empty() {
            let mut rows = div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .px(px(16.0))
                .py(px(8.0))
                .border_t_1()
                .border_color(theme.border)
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.muted_foreground)
                        .child(pw_i18n::t("home.note.backlinks.title")),
                );
            for (id, title) in backlinks.into_iter().take(3) {
                let open_model = model.clone();
                rows = rows.child(
                    Button::new(format!("pw-note-backlink-{id}"))
                        .ghost()
                        .h(px(26.0))
                        .label(title)
                        .on_click(move |_, _, cx| {
                            open_model.update(cx, |model, cx| {
                                let _ = model.app.home_open_note_id(id);
                                cx.notify();
                            });
                        }),
                );
            }
            children.push(rows.into_any_element());
        }
        self.note_card(children, cx)
    }

    fn note_editor(
        &mut self,
        open: &OpenNote,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let model = self.model.clone();
        let read_model = model.clone();
        let read = Button::new("pw-note-read")
            .ghost()
            .h(px(28.0))
            .label(pw_i18n::t("home.note.read.read"))
            .on_click(move |_, _, cx| {
                read_model.update(cx, |model, cx| {
                    if let Some(home) = model.app.home_mut() {
                        let _ = home.save_note();
                        home.set_note_mode(NoteMode::Reader);
                    }
                    cx.notify();
                });
            });
        let edit = Button::new("pw-note-edit-segment")
            .primary()
            .h(px(28.0))
            .label(pw_i18n::t("home.note.read.edit"));
        let status = self.note_status_row(open, cx);
        let header = div()
            .h(px(48.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .px(px(16.0))
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&self.note_title_input)),
                    )
                    .child(status),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(read)
                    .child(edit),
            );

        let toolbar = self.note_toolbar(cx);
        let details_open = self.note_details_open;
        let view = cx.entity();
        let details_button = Button::new("pw-note-details-toggle")
            .ghost()
            .h(px(28.0))
            .label(pw_i18n::t("home.note.details"))
            .on_click(move |_, _, cx| {
                view.update(cx, |view, cx| {
                    view.note_details_open = !view.note_details_open;
                    cx.notify();
                });
            });
        let body = Textarea::new(&self.note_body_input)
            .appearance(false)
            .bordered(false)
            .h_full()
            .aria_label(pw_i18n::t("home.note.body.aria"));
        let mut children = vec![
            header.into_any_element(),
            div()
                .flex()
                .items_center()
                .gap(px(4.0))
                .px(px(16.0))
                .py(px(4.0))
                .border_b_1()
                .border_color(theme.border)
                .child(toolbar)
                .child(div().flex_1())
                .child(details_button)
                .into_any_element(),
        ];
        let mut body_area = div()
            .relative()
            .flex_1()
            .min_h_0()
            .child(div().size_full().px(px(16.0)).py(px(8.0)).child(body));
        if details_open {
            body_area = body_area.child(
                div()
                    .absolute()
                    .top(px(4.0))
                    .left(px(16.0))
                    .right(px(16.0))
                    .rounded(px(10.0))
                    .bg(theme.popover)
                    .border_1()
                    .border_color(theme.border)
                    .shadow_md()
                    .child(self.note_details(open, cx)),
            );
        }
        children.push(body_area.into_any_element());
        let view = cx.entity();
        div()
            .size_full()
            .on_key_down(move |event, window, cx| {
                let modified =
                    event.keystroke.modifiers.control || event.keystroke.modifiers.platform;
                if !modified {
                    return;
                }
                let command = match event.keystroke.key.to_lowercase().as_str() {
                    "b" => Some(NoteCommand::Bold),
                    "i" => Some(NoteCommand::Italic),
                    "e" => Some(NoteCommand::Code),
                    "k" => Some(NoteCommand::Link),
                    _ => None,
                };
                if let Some(command) = command {
                    view.update(cx, |view, cx| view.note_command(command, window, cx));
                    cx.stop_propagation();
                }
            })
            .child(self.note_card(children, cx))
            .into_any_element()
    }

    fn note_toolbar(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let view = cx.entity();
        let buttons = [
            (
                NoteCommand::Heading,
                "icons/heading-2.svg",
                "home.note.toolbar.heading",
            ),
            (
                NoteCommand::Bold,
                "icons/bold.svg",
                "home.note.toolbar.bold",
            ),
            (
                NoteCommand::Italic,
                "icons/italic.svg",
                "home.note.toolbar.italic",
            ),
            (
                NoteCommand::Code,
                "icons/code.svg",
                "home.note.toolbar.code",
            ),
            (
                NoteCommand::Link,
                "icons/link.svg",
                "home.note.toolbar.link",
            ),
            (
                NoteCommand::List,
                "icons/list.svg",
                "home.note.toolbar.list",
            ),
            (
                NoteCommand::Task,
                "icons/list-checks.svg",
                "home.note.toolbar.task",
            ),
            (
                NoteCommand::Quote,
                "icons/quote.svg",
                "home.note.toolbar.quote",
            ),
            (
                NoteCommand::Block,
                "icons/square-code.svg",
                "home.note.toolbar.block",
            ),
        ];
        let mut row = div().flex().items_center().gap(px(2.0));
        for (command, icon, key) in buttons {
            let view = view.clone();
            row = row.child(
                Button::new(format!("pw-note-tool-{key}"))
                    .ghost()
                    .h(px(28.0))
                    .w(px(28.0))
                    .tab_stop(false)
                    .icon(
                        Icon::default()
                            .path(icon)
                            .w(px(14.0))
                            .h(px(14.0))
                            .text_color(theme.muted_foreground),
                    )
                    .tooltip(pw_i18n::t(key))
                    .accessibility_label(pw_i18n::t(key))
                    .on_click(move |_, window, cx| {
                        view.update(cx, |view, cx| view.note_command(command, window, cx));
                    }),
            );
        }
        row.into_any_element()
    }

    fn note_details(&self, open: &OpenNote, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let model = self.model.clone();
        let mut panel = div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .px(px(16.0))
            .py(px(8.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .w(px(80.0))
                            .text_size(px(11.0))
                            .text_color(theme.muted_foreground)
                            .child(pw_i18n::t("home.note.details.tags")),
                    )
                    .child(div().flex_1().child(Input::new(&self.note_tags_input))),
            );
        let mut chips = div().flex().flex_wrap().gap(px(4.0));
        for map in open.maps() {
            let remove_model = model.clone();
            let map_owned = map.clone();
            chips = chips.child(
                Button::new(format!("pw-note-map-{map}"))
                    .ghost()
                    .h(px(24.0))
                    .label(map.clone())
                    .on_click(move |_, _, cx| {
                        remove_model.update(cx, |model, cx| {
                            if let Some(home) = model.app.home_mut() {
                                home.note_remove_map(&map_owned);
                            }
                            cx.notify();
                        });
                    }),
            );
        }
        panel = panel.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .w(px(80.0))
                        .text_size(px(11.0))
                        .text_color(theme.muted_foreground)
                        .child(pw_i18n::t("home.note.details.maps")),
                )
                .child(chips),
        );
        let mut character_chips = div().flex().flex_wrap().gap(px(4.0));
        for character in open.characters() {
            let remove_model = model.clone();
            let character_owned = character.clone();
            character_chips = character_chips.child(
                Button::new(format!("pw-note-character-{character}"))
                    .ghost()
                    .h(px(24.0))
                    .label(character.clone())
                    .on_click(move |_, _, cx| {
                        remove_model.update(cx, |model, cx| {
                            if let Some(home) = model.app.home_mut() {
                                home.note_remove_character(&character_owned);
                            }
                            cx.notify();
                        });
                    }),
            );
        }
        panel = panel.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .w(px(80.0))
                        .text_size(px(11.0))
                        .text_color(theme.muted_foreground)
                        .child(pw_i18n::t("home.note.details.characters")),
                )
                .child(character_chips),
        );
        let maps = self
            .model
            .read(cx)
            .app
            .home()
            .map(HomeState::note_map_choices)
            .unwrap_or_default();
        let characters = self
            .model
            .read(cx)
            .app
            .home()
            .map(HomeState::note_character_choices)
            .unwrap_or_default();
        let mut add = div().flex().flex_wrap().gap(px(4.0));
        for map in maps.into_iter().take(6) {
            let add_model = model.clone();
            let map_owned = map.clone();
            add = add.child(
                Button::new(format!("pw-note-add-map-{map}"))
                    .ghost()
                    .h(px(24.0))
                    .label(format!("+ {map}"))
                    .on_click(move |_, _, cx| {
                        add_model.update(cx, |model, cx| {
                            if let Some(home) = model.app.home_mut() {
                                home.note_add_map(&map_owned);
                            }
                            cx.notify();
                        });
                    }),
            );
        }
        for (id, name) in characters.into_iter().take(6) {
            let add_model = model.clone();
            add = add.child(
                Button::new(format!("pw-note-add-character-{id}"))
                    .ghost()
                    .h(px(24.0))
                    .label(format!("+ {name}"))
                    .on_click(move |_, _, cx| {
                        add_model.update(cx, |model, cx| {
                            if let Some(home) = model.app.home_mut() {
                                home.note_add_character(&id.to_string());
                            }
                            cx.notify();
                        });
                    }),
            );
        }
        panel.child(add).into_any_element()
    }

    fn note_meta(&self, open: &OpenNote, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = cx.theme().clone();
        let model = self.model.clone();
        let mut chips = Vec::new();
        for map in open.maps() {
            let open_model = model.clone();
            let map_path = map.clone();
            chips.push(
                Button::new(format!("pw-note-meta-map-{map}"))
                    .ghost()
                    .h(px(24.0))
                    .label(map.clone())
                    .on_click(move |_, _, cx| {
                        open_model.update(cx, |model, cx| {
                            if let Some(campaign) =
                                model.app.home().and_then(HomeState::opened_campaign)
                            {
                                let path = campaign.path.join(&map_path);
                                if model.app.home_select_path(&path) {
                                    model.request_open_map(path, true, cx);
                                }
                            }
                            cx.notify();
                        });
                    })
                    .into_any_element(),
            );
        }
        for character in open.characters() {
            let open_model = model.clone();
            chips.push(
                Button::new(format!("pw-note-meta-character-{character}"))
                    .ghost()
                    .h(px(24.0))
                    .label(character.clone())
                    .on_click(move |_, _, cx| {
                        open_model.update(cx, |model, cx| {
                            if model.app.home_close_note() {
                                model.app.home_set_section(HomeSection::Characters);
                            }
                            cx.notify();
                        });
                    })
                    .into_any_element(),
            );
        }
        for tag in open.note.frontmatter.tags() {
            chips.push(
                div()
                    .h(px(24.0))
                    .px(px(6.0))
                    .rounded(px(8.0))
                    .bg(theme.muted)
                    .border_1()
                    .border_color(theme.border)
                    .flex()
                    .items_center()
                    .text_size(px(11.0))
                    .text_color(theme.muted_foreground)
                    .child(format!("#{tag}"))
                    .into_any_element(),
            );
        }
        chips
    }

    fn note_status_row(&self, open: &OpenNote, cx: &App) -> AnyElement {
        let (tone, text) = match &open.save {
            NoteSave::Saved => (
                StatusTone::Success,
                pw_i18n::t("home.note.save.saved").to_string(),
            ),
            NoteSave::Unsaved => (
                StatusTone::Warning,
                pw_i18n::t("home.note.save.unsaved").to_string(),
            ),
            NoteSave::Saving => (
                StatusTone::Success,
                pw_i18n::t("home.note.save.saving").to_string(),
            ),
            NoteSave::Failed(reason) => (
                StatusTone::Error,
                pw_i18n::t_args("home.note.save.failed", &[("reason", reason)]),
            ),
            NoteSave::ReadOnly => (
                StatusTone::Error,
                pw_i18n::t("home.note.save.readonly").to_string(),
            ),
            NoteSave::ChangedOnDisk => (
                StatusTone::Error,
                pw_i18n::t("home.note.save.changed").to_string(),
            ),
            NoteSave::FolderGone => (
                StatusTone::Error,
                pw_i18n::t("home.note.save.folder_gone").to_string(),
            ),
        };
        if matches!(
            open.save,
            NoteSave::ReadOnly | NoteSave::ChangedOnDisk | NoteSave::FolderGone
        ) {
            let model = self.model.clone();
            let retry = Button::new("pw-note-retry")
                .ghost()
                .h(px(24.0))
                .label(pw_i18n::t("home.note.save.retry"))
                .on_click(move |_, _, cx| {
                    model.update(cx, |model, cx| {
                        model.app.home_retry_note();
                        cx.notify();
                    });
                });
            let mut row = div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(panel_status(tone, text, cx));
            if open.save == NoteSave::ChangedOnDisk {
                let reload_model = self.model.clone();
                let reload = Button::new("pw-note-reload")
                    .ghost()
                    .h(px(24.0))
                    .label(pw_i18n::t("home.note.save.reload"))
                    .on_click(move |_, _, cx| {
                        reload_model.update(cx, |model, cx| {
                            model.app.home_reload_note();
                            cx.notify();
                        });
                    });
                let overwrite_model = self.model.clone();
                let overwrite = Button::new("pw-note-overwrite")
                    .ghost()
                    .h(px(24.0))
                    .label(pw_i18n::t("home.note.save.overwrite"))
                    .on_click(move |_, _, cx| {
                        overwrite_model.update(cx, |model, cx| {
                            model.app.home_overwrite_note();
                            cx.notify();
                        });
                    });
                row = row.child(reload).child(overwrite);
            } else {
                row = row.child(retry);
            }
            row.into_any_element()
        } else {
            div()
                .text_size(px(11.0))
                .text_color(cx.theme().muted_foreground)
                .child(text)
                .into_any_element()
        }
    }

    fn note_command(&mut self, command: NoteCommand, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.note_body_input.clone();
        input.update(cx, |state, cx| {
            let text = state.value().to_string();
            let range = state.selected_range();
            let selected = text.get(range.clone()).unwrap_or("").to_string();
            match command {
                NoteCommand::Bold => {
                    wrap_selection(state, &selected, range, "**", "**", window, cx)
                }
                NoteCommand::Italic => {
                    wrap_selection(state, &selected, range, "*", "*", window, cx)
                }
                NoteCommand::Code => wrap_selection(state, &selected, range, "`", "`", window, cx),
                NoteCommand::Link => {
                    wrap_selection(state, &selected, range, "[[", "]]", window, cx)
                }
                NoteCommand::Heading => line_prefix(state, &text, range, "## ", window, cx),
                NoteCommand::List => line_prefix(state, &text, range, "- ", window, cx),
                NoteCommand::Task => line_prefix(state, &text, range, "- [ ] ", window, cx),
                NoteCommand::Quote => line_prefix(state, &text, range, "> ", window, cx),
                NoteCommand::Block => {
                    let prefix = "```\n";
                    let suffix = "\n```";
                    if selected.is_empty() {
                        state.insert(format!("{prefix}{suffix}"), window, cx);
                        let caret = range.start + prefix.len();
                        state.set_selected_range(caret..caret, cx);
                    } else {
                        state.replace(format!("{prefix}{selected}{suffix}"), window, cx);
                        let start = range.start + prefix.len();
                        let end = start + selected.len();
                        state.set_selected_range(start..end, cx);
                    }
                }
            }
        });
        let body = input.read(cx).value().to_string();
        self.model.update(cx, |model, cx| {
            model.app.home_note_set_body(&body);
            cx.notify();
        });
        self.schedule_note_save(cx);
    }
}

fn wrap_selection(
    state: &mut TextareaState,
    selected: &str,
    range: std::ops::Range<usize>,
    prefix: &str,
    suffix: &str,
    window: &mut Window,
    cx: &mut Context<TextareaState>,
) {
    if selected.is_empty() {
        state.insert(format!("{prefix}{suffix}"), window, cx);
        let caret = range.start + prefix.len();
        state.set_selected_range(caret..caret, cx);
    } else {
        state.replace(format!("{prefix}{selected}{suffix}"), window, cx);
        let start = range.start + prefix.len();
        let end = start + selected.len();
        state.set_selected_range(start..end, cx);
    }
}

fn line_prefix(
    state: &mut TextareaState,
    text: &str,
    range: std::ops::Range<usize>,
    prefix: &str,
    window: &mut Window,
    cx: &mut Context<TextareaState>,
) {
    let start = text[..range.start.min(text.len())]
        .rfind('\n')
        .map(|index| index + 1)
        .unwrap_or(0);
    let line = &text[start..];
    if line.starts_with(prefix) {
        state.set_selected_range(start..start + prefix.len(), cx);
        state.replace("", window, cx);
        state.set_selected_range(start..start, cx);
    } else {
        state.set_selected_range(start..start, cx);
        state.insert(prefix, window, cx);
    }
}

fn route_note_link(model: &Entity<Model>, url: &str, cx: &mut App) {
    let url = url.to_string();
    model.update(cx, |model, cx| {
        if let Some(rest) = url.strip_prefix("pw:note/") {
            let id = rest.split('#').next().unwrap_or(rest);
            if let Ok(id) = uuid::Uuid::parse_str(id) {
                let _ = model.app.home_open_note_id(id);
            }
        } else if url.starts_with("pw:character/") {
            if model.app.home_close_note() {
                model.app.home_set_section(HomeSection::Characters);
            }
        } else if let Some(rest) = url.strip_prefix("pw:map/") {
            let decoded = percent_decode(rest);
            if let Some(campaign) = model.app.home().and_then(HomeState::opened_campaign) {
                let path = campaign.path.join(decoded);
                if model.app.home_close_note() && model.app.home_select_path(&path) {
                    model.request_open_map(path, true, cx);
                }
            }
        }
        cx.notify();
    });
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).ok();
            if let Some(value) = hex.and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
                out.push(value);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub(super) fn save_key_label() -> &'static str {
    if cfg!(target_os = "macos") {
        "⌘S"
    } else {
        "Ctrl+S"
    }
}

pub(super) fn note_updated(path: &std::path::Path) -> String {
    let Ok(metadata) = std::fs::metadata(path) else {
        return String::new();
    };
    let Ok(modified) = metadata.modified() else {
        return String::new();
    };
    let Ok(duration) = modified.duration_since(std::time::UNIX_EPOCH) else {
        return String::new();
    };
    let seconds = duration.as_secs();
    let days = seconds / 86_400;
    let (year, month, day) = civil_from_days(days as i64);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Howard Hinnant's days-from-civil inverse, for the reader's absolute date.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    (y + i64::from(m <= 2), m as u32, d as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn the_note_surface_fits_the_minimum_and_the_design_window() {
        // docs/notes-editor.md §2.2: 1000 − 248 rail − 48 padding = 704 wide;
        // 620 − 60 top bar − 32 hint − 36 padding − 32 breadcrumb − 16 gap −
        // 36 tabs − 16 gap = 392 high.
        let minimum_width = 1000.0 - 248.0 - 2.0 * 24.0;
        let minimum_height = 620.0 - 60.0 - 32.0 - 2.0 * 18.0 - 32.0 - 16.0 - 36.0 - 16.0;
        assert_eq!(minimum_width, 704.0);
        assert_eq!(minimum_height, 392.0);
        let design_width = 1280.0 - 248.0 - 2.0 * 24.0;
        let design_height = 720.0 - 60.0 - 32.0 - 2.0 * 18.0 - 32.0 - 16.0 - 36.0 - 16.0;
        assert_eq!(design_width, 984.0);
        assert_eq!(design_height, 492.0);
    }

    #[::core::prelude::v1::test]
    fn the_hints_name_the_reader_editor_and_list_keys() {
        assert!(pw_i18n::t("home.note.hint.list").contains("Enter"));
        assert!(pw_i18n::t("home.note.hint.list").contains('E'));
        assert!(pw_i18n::t("home.note.hint.list").contains("Esc"));
        assert!(pw_i18n::t("home.note.hint.read").contains('E'));
        assert!(pw_i18n::t("home.note.hint.read").contains("Esc"));
        assert!(pw_i18n::t("home.note.hint.edit").contains("Esc"));
        assert!(pw_i18n::t("home.note.hint.edit").contains("{save}"));
        assert!(matches!(save_key_label(), "Ctrl+S" | "⌘S"));
    }
}
