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
use gpui_kit::base::text::{TextView, TextViewState};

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
    /// The floating note window: the reader or the editor in a panel over the
    /// start screen.
    ///
    /// The list, the tabs and the rail stay where they were; the panel is not
    /// a modal, so the campaign is still the screen underneath. Maximize
    /// fills the app window and restore returns to the floating rectangle.
    pub(crate) fn home_note_window(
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
            // A note closed from the keyboard (Escape) never passes through a
            // close button, so the panel's own state is reset here.
            self.note_loaded = None;
            self.note_maximized = false;
            return div().into_any_element();
        };
        let theme = cx.theme().clone();
        let viewport = window.viewport_size();
        let (left, top, width, height) = note_window_rect(
            viewport.width.as_f32(),
            viewport.height.as_f32(),
            self.note_maximized,
        );
        let title = open.note.title.clone();
        let view = cx.entity();
        let maximize_icon = if self.note_maximized {
            "icons/minimize-2.svg"
        } else {
            "icons/maximize-2.svg"
        };
        let maximize_label = if self.note_maximized {
            pw_i18n::t("home.note.window.restore")
        } else {
            pw_i18n::t("home.note.window.maximize")
        };
        let close_model = self.model.clone();
        let close_label = pw_i18n::t("home.note.window.close");
        let headings = self
            .model
            .read(cx)
            .app
            .home()
            .map(HomeState::note_headings)
            .unwrap_or_default();
        let title_bar = div()
            .h(px(40.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(8.0))
            .px(px(12.0))
            .border_b_1()
            .border_color(theme.border)
            .child(
                Icon::default()
                    .path("icons/notebook-text.svg")
                    .w(px(14.0))
                    .h(px(14.0))
                    .text_color(theme.muted_foreground),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.foreground)
                    .truncate()
                    .child(title),
            )
            .child({
                let view = view.clone();
                let outline_label = pw_i18n::t("home.note.outline.title");
                let mut toggle = Button::new("pw-note-window-contents")
                    .ghost()
                    .w(px(28.0))
                    .h(px(28.0))
                    .icon(
                        Icon::default()
                            .path("icons/table-of-contents.svg")
                            .w(px(15.0))
                            .h(px(15.0))
                            .text_color(if self.note_outline_open {
                                cx.theme().primary
                            } else {
                                cx.theme().muted_foreground
                            }),
                    )
                    .tooltip(outline_label)
                    .accessibility_label(outline_label)
                    .on_click(move |_, _, cx| {
                        view.update(cx, |view, cx| {
                            view.note_outline_open = !view.note_outline_open;
                            cx.notify();
                        });
                    });
                if headings.is_empty() {
                    toggle = toggle.disabled(true);
                }
                toggle
            })
            .child(
                Button::new("pw-note-window-maximize")
                    .ghost()
                    .w(px(28.0))
                    .h(px(28.0))
                    .icon(Icon::default().path(maximize_icon).w(px(14.0)).h(px(14.0)))
                    .tooltip(maximize_label)
                    .accessibility_label(maximize_label)
                    .on_click(move |_, _, cx| {
                        view.update(cx, |view, cx| {
                            view.note_maximized = !view.note_maximized;
                            cx.notify();
                        });
                    }),
            )
            .child(
                Button::new("pw-note-window-close")
                    .ghost()
                    .w(px(28.0))
                    .h(px(28.0))
                    .icon(Icon::default().path("icons/x.svg").w(px(15.0)).h(px(15.0)))
                    .tooltip(close_label)
                    .accessibility_label(close_label)
                    .on_click(move |_, _, cx| {
                        close_model.update(cx, |model, cx| {
                            model.app.home_close_note();
                            cx.notify();
                        });
                    }),
            );
        div()
            .id("pw-note-window")
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(width))
            .h(px(height))
            .occlude()
            .flex()
            .flex_col()
            .rounded(px(12.0))
            .bg(theme.popover)
            .border_1()
            .border_color(theme.border)
            .shadow_lg()
            .child(title_bar)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(if self.note_outline_open && !headings.is_empty() {
                        self.note_outline(&headings, cx)
                    } else {
                        div().into_any_element()
                    })
                    .child(self.home_note_surface(window, cx)),
            )
            .into_any_element()
    }

    /// The note's headings as a column, in read and edit mode.
    ///
    /// A row is the heading's text at 12 px, indented by its rank; pressing it
    /// scrolls the reader to the heading, or puts the editor's caret on the
    /// heading's line and focuses the body. Headings come from the index, so
    /// while the editor is typing the list is at most one autosave behind.
    fn note_outline(
        &self,
        headings: &[pw_store::notes::Heading],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let hover_bg = theme.muted;
        let view = cx.entity();
        let mut column = div()
            .id("pw-note-outline")
            .w(px(180.0))
            .h_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap(px(1.0))
            .py(px(8.0))
            .px(px(6.0))
            .border_r_1()
            .border_color(theme.border)
            .overflow_y_scroll()
            .role(gpui_kit::Role::List)
            .aria_label(pw_i18n::t("home.note.outline.title"))
            .child(
                div()
                    .px(px(6.0))
                    .pb(px(4.0))
                    .text_size(px(11.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.muted_foreground)
                    .child(pw_i18n::t("home.note.outline.title")),
            );
        for (index, heading) in headings.iter().enumerate() {
            let Some(line) = heading.line else {
                continue;
            };
            let indent = f32::from(heading.depth.saturating_sub(1)) * 10.0;
            let label = heading.text.clone();
            let row_view = view.clone();
            column = column.child(
                div()
                    .id(("pw-note-outline-row", index))
                    .h(px(26.0))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .pl(px(6.0 + indent))
                    .pr(px(4.0))
                    .rounded(px(5.0))
                    .cursor_pointer()
                    .hover(move |row| row.bg(hover_bg))
                    .role(gpui_kit::Role::ListItem)
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(if heading.depth == 1 {
                                theme.foreground
                            } else {
                                theme.muted_foreground
                            })
                            .truncate()
                            .child(label),
                    )
                    .on_click(move |_, window, cx| {
                        row_view.update(cx, |view, cx| {
                            view.note_jump_to_line(line, window, cx);
                        });
                    }),
            );
        }
        column.into_any_element()
    }

    /// Scroll the note to a body line.
    ///
    /// The reader is scrolled through its parsed text, so the line's start
    /// offset is computed on the render source (rewrites never add or remove
    /// line breaks). The editor gets the caret on the line and its own scroll
    /// set from the display row the line wraps into.
    fn note_jump_to_line(&mut self, line: usize, window: &mut Window, cx: &mut Context<Self>) {
        let mode = self
            .model
            .read(cx)
            .app
            .home()
            .and_then(HomeState::note)
            .map(|note| note.mode);
        match mode {
            Some(NoteMode::Reader) => {
                let Some((_, source)) = self.note_reader_key.as_ref() else {
                    return;
                };
                let Some(offset) = line_start_offset(source, line) else {
                    return;
                };
                if let Some(state) = self.note_reader_state.clone() {
                    state.update(cx, |state, cx| {
                        let _ = state.reveal_range(offset..offset, cx);
                    });
                }
            }
            Some(NoteMode::Editor) => {
                let body = self
                    .model
                    .read(cx)
                    .app
                    .home()
                    .and_then(HomeState::note)
                    .map(|note| note.note.body.clone())
                    .unwrap_or_default();
                let Some(offset) = line_start_offset(&body, line) else {
                    return;
                };
                let input = self.note_body_input.clone();
                input.update(cx, |state, cx| {
                    state.set_selected_range(offset..offset, cx);
                    let row = state
                        .display_map()
                        .buffer_line_to_display_row(line.saturating_sub(1));
                    if let Some(height) = state.line_height() {
                        state.set_scroll_y_f64(-(row as f64) * f64::from(f32::from(height)), cx);
                    }
                    state.focus(window, cx);
                });
            }
            None => {}
        }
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
            self.note_outline_open = true;
            self.set_input_value(&self.note_title_input, &open.note.title, window, cx);
            self.set_input_value(&self.note_tags_input, &open.tags_text(), window, cx);
            let body = open.note.body.clone();
            let input = self.note_body_input.clone();
            input.update(cx, |state, cx| state.set_value(body, window, cx));
        }
        if open.mode == NoteMode::Reader {
            // The outline scrolls the reader, so the parsed view is an entity
            // this view owns rather than one `TextView::markdown` creates and
            // drops inside the frame.
            let source = self
                .model
                .read(cx)
                .app
                .home()
                .map(HomeState::note_render_source)
                .unwrap_or_default();
            let key = (open.note.id, source.clone());
            if self.note_reader_key.as_ref() != Some(&key) {
                self.note_reader_state = Some(cx.new(|cx| TextViewState::markdown(&source, cx)));
                self.note_reader_key = Some(key);
            }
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

    /// The reader's or editor's content, without the window chrome: the
    /// floating panel owns the surface, the border and the shadow.
    fn note_card(&self, children: Vec<AnyElement>) -> AnyElement {
        div()
            .size_full()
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

        let link_model = self.model.clone();
        let Some(reader_state) = self.note_reader_state.clone() else {
            return div().into_any_element();
        };
        let body =
            TextView::new(&reader_state)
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
        self.note_card(children)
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
            .child(self.note_card(children))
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

/// The byte offset where a 1-based line starts.
///
/// A heading's `line` is 1-based and refers to the body; the reader's render
/// source keeps the body's line breaks (references are rewritten inside a
/// line), so the same line number addresses both.
fn line_start_offset(text: &str, line: usize) -> Option<usize> {
    if line == 0 {
        return None;
    }
    if line == 1 {
        return Some(0);
    }
    let mut seen = 1usize;
    for (index, character) in text.char_indices() {
        if character == '\n' {
            seen += 1;
            if seen == line {
                return Some(index + 1);
            }
        }
    }
    None
}

/// The floating note window's rectangle inside an app window.
///
/// It is 760 x 520, centred, with at least 48 px of the app window visible
/// around it on each axis; a smaller window shrinks it rather than letting it
/// hang off the edge. Maximized it is the app window exactly.
pub(crate) fn note_window_rect(width: f32, height: f32, maximized: bool) -> (f32, f32, f32, f32) {
    if maximized {
        return (0.0, 0.0, width, height);
    }
    let panel_width = 760.0_f32.min((width - 96.0).max(360.0));
    let panel_height = 520.0_f32.min((height - 96.0).max(240.0));
    let left = ((width - panel_width) / 2.0).max(0.0);
    let top = ((height - panel_height) / 2.0).max(0.0);
    (left, top, panel_width, panel_height)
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
    fn a_heading_line_is_found_in_the_body_and_the_render_source() {
        let text = "# One\n\nText\n\n## Two\n\nMore\n";
        assert_eq!(line_start_offset(text, 1), Some(0));
        assert_eq!(line_start_offset(text, 2), Some(6));
        assert_eq!(line_start_offset(text, 5), Some(13));
        assert_eq!(line_start_offset(text, 7), Some(21));
        // The trailing newline opens an empty eighth line at the end.
        assert_eq!(line_start_offset(text, 8), Some(26));
        assert_eq!(line_start_offset(text, 0), None);
        assert_eq!(line_start_offset("", 1), Some(0));
    }

    #[::core::prelude::v1::test]
    fn the_floating_window_fits_the_minimum_and_the_design_window() {
        // The tab underneath keeps its own width: 1000 − 248 rail − 48
        // padding = 704; the note itself floats at 760 x 520 over it.
        let tab_width = 1000.0 - 248.0 - 2.0 * 24.0;
        assert_eq!(tab_width, 704.0);

        let (left, top, width, height) = note_window_rect(1000.0, 620.0, false);
        assert_eq!((width, height), (760.0, 520.0));
        assert!(left >= 48.0 && top >= 48.0);
        assert!(left + width <= 1000.0 - 48.0);
        assert!(top + height <= 620.0 - 48.0);

        let (left, top, width, height) = note_window_rect(1280.0, 720.0, false);
        assert_eq!((width, height), (760.0, 520.0));
        assert_eq!((left, top), (260.0, 100.0));

        assert_eq!(
            note_window_rect(1000.0, 620.0, true),
            (0.0, 0.0, 1000.0, 620.0)
        );

        // A window smaller than the design still contains the panel, and the
        // panel never grows past the space it has.
        let (left, top, width, height) = note_window_rect(800.0, 500.0, false);
        assert!(width <= 800.0 - 96.0 + 0.5 && height <= 500.0 - 96.0 + 0.5);
        assert!(left + width <= 800.0 && top + height <= 500.0);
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
