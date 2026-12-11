//! The note reader and editor, independent of the window that shows them.
//!
//! One `NoteSurface` draws a note's reader, editor, toolbar, details, status
//! row and contents column. It owns only presentation state — the text fields
//! and the flags a click toggles — and reads the note's session through a
//! [`NoteView`] each frame. Saving, closing and opening another note go
//! through [`NoteOps`], which the host builds, so the floating window and a
//! real OS window run the same surface and the same save path; neither gets a
//! second editor.
//!
//! The surface never rewrites the note: the toolbar edits the text field the
//! person is typing in, exactly as their keyboard does.

use super::*;
use gpui_kit::base::text::{TextView, TextViewState};
use pw_store::notes::Heading;
use std::borrow::Cow;
use std::sync::Arc;
use uuid::Uuid;

/// The text fields the surface owns.
#[derive(Clone)]
pub(crate) struct NoteInputs {
    pub title: Entity<InputState>,
    pub tags: Entity<InputState>,
    pub body: Entity<TextareaState>,
}

/// What the surface needs to know about the note it is drawing.
///
/// Everything is borrowed for one frame; the session lives in the host (the
/// start screen's state or the OS window's own), which is what keeps one save
/// path.
pub(crate) struct NoteView<'a> {
    pub session: &'a OpenNote,
    pub render_source: &'a str,
    pub unresolved: &'a [String],
    pub backlinks: &'a [(Uuid, String)],
    pub map_choices: &'a [String],
    pub character_choices: &'a [(Uuid, String)],
}

/// What the surface asks the host to do.
///
/// A closure is the whole contract: the host owns the session and the save
/// pipeline, and the surface never guesses at either.
/// A host action with no argument.
pub(crate) type AppAction = Arc<dyn Fn(&mut App) + Send + Sync>;
/// A host action on a note id.
pub(crate) type NoteAction = Arc<dyn Fn(Uuid, &mut App) + Send + Sync>;
/// A host action on a map path.
pub(crate) type MapAction = Arc<dyn Fn(String, &mut App) + Send + Sync>;
/// A host action on a name or a written id.
pub(crate) type TextAction = Arc<dyn Fn(&str, &mut App) + Send + Sync>;

#[derive(Clone)]
pub(crate) struct NoteOps {
    pub edit: AppAction,
    pub read: AppAction,
    pub close: AppAction,
    pub reload: AppAction,
    pub overwrite: AppAction,
    pub retry: AppAction,
    pub open_note: NoteAction,
    pub open_map: MapAction,
    pub open_character: NoteAction,
    pub add_map: TextAction,
    pub remove_map: TextAction,
    pub add_character: TextAction,
    pub remove_character: TextAction,
}

/// The reader and editor's presentation state.
pub(crate) struct NoteSurface {
    pub inputs: NoteInputs,
    /// The note whose draft the inputs hold.
    loaded: Option<Uuid>,
    details_open: bool,
    outline_open: bool,
    /// The reader's parsed Markdown, kept so the outline can scroll it.
    reader_state: Option<Entity<TextViewState>>,
    /// The note id and render source that state was parsed from.
    reader_key: Option<(Uuid, String)>,
    /// The session's body as of the last frame, for the outline's offsets.
    body: String,
    /// The body the decorations were computed for, and whether a pass is
    /// waiting for the typing to stop.
    highlighted_body: String,
    highlight_pending: bool,
}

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

impl NoteSurface {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let title = cx.new(|cx| {
            InputState::new(window, cx).placeholder(pw_i18n::t("home.note.title.placeholder"))
        });
        let tags = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(pw_i18n::t("home.note.details.tags.placeholder"))
        });
        let body = cx.new(|cx| TextareaState::new(window, cx));
        Self {
            inputs: NoteInputs { title, tags, body },
            loaded: None,
            details_open: std::env::var("PLANEWEAVER_GPUI_NOTE_DETAILS").as_deref() == Ok("1"),
            outline_open: true,
            reader_state: None,
            reader_key: None,
            body: String::new(),
            highlighted_body: String::new(),
            highlight_pending: false,
        }
    }

    /// Whether one of the surface's fields owns the keyboard.
    pub(crate) fn typing(&self, window: &Window, cx: &App) -> bool {
        let focused = |state: &Entity<InputState>| {
            state
                .read(cx)
                .presentation()
                .focus_handle()
                .is_focused(window)
        };
        focused(&self.inputs.title)
            || focused(&self.inputs.tags)
            || self
                .inputs
                .body
                .read(cx)
                .presentation()
                .focus_handle()
                .is_focused(window)
    }

    /// Draw the note: reader or editor, with the details popover when open.
    pub(crate) fn render(
        &mut self,
        view: &NoteView<'_>,
        ops: &NoteOps,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.loaded != Some(view.session.note.id) {
            self.loaded = Some(view.session.note.id);
            self.details_open =
                std::env::var("PLANEWEAVER_GPUI_NOTE_DETAILS").as_deref() == Ok("1");
            self.outline_open = true;
            self.highlight_pending = false;
            self.highlighted_body.clear();
            let title = view.session.note.title.clone();
            let tags = view.session.tags_text();
            let body = view.session.note.body.clone();
            set_input(&self.inputs.title, &title, window, cx);
            set_input(&self.inputs.tags, &tags, window, cx);
            self.inputs
                .body
                .update(cx, |state, cx| state.set_value(body, window, cx));
        }
        if self.body != view.session.note.body {
            self.body = view.session.note.body.clone();
        }
        // Markdown highlighting is a decoration pass, never an edit: the
        // body is read, the ranges are set on the field, and the text, caret,
        // selection, undo and IME stay exactly as the person left them.
        if self.body != self.highlighted_body && !self.highlight_pending {
            self.schedule_highlight(cx);
        }
        if view.session.mode == NoteMode::Reader {
            let source = reader_source(view.render_source, &view.session.note.title);
            let key = (view.session.note.id, source.to_string());
            if self.reader_key.as_ref() != Some(&key) {
                self.reader_state = Some(cx.new(|cx| TextViewState::markdown(&source, cx)));
                self.reader_key = Some(key);
            }
        }
        if view.session.mode == NoteMode::Reader {
            self.details_open = false;
        }
        let card = match view.session.mode {
            NoteMode::Reader => self.reader(view, ops, cx),
            NoteMode::Editor => self.editor(view, ops, window, cx),
        };
        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(card)
            .into_any_element()
    }

    fn reader(&self, view: &NoteView<'_>, ops: &NoteOps, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let open = view.session;
        let updated = note_updated(&open.path);
        let header = div()
            .h(px(48.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(10.0))
            .px(px(16.0))
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(1.0))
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
                            .truncate()
                            .child(if updated.is_empty() {
                                pw_i18n::t("home.note.updated.unknown").to_string()
                            } else {
                                pw_i18n::t_args("home.note.updated", &[("date", &updated)])
                            }),
                    ),
            )
            .when_some(self.save_chip(open, cx), |header, chip| header.child(chip))
            .child(self.mode_control(view, ops, cx));
        let mut children: Vec<AnyElement> = vec![header.into_any_element()];
        if let Some(failure) = self.save_failure(open, ops, cx) {
            children.push(failure);
        }
        let mut meta = self.meta(view, ops, cx);
        if !meta.is_empty() {
            children.push(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(4.0))
                    .px(px(16.0))
                    .py(px(6.0))
                    .min_h(px(20.0))
                    .children(meta.drain(..))
                    .into_any_element(),
            );
        }
        if !view.unresolved.is_empty() {
            children.push(
                div()
                    .px(px(16.0))
                    .py(px(4.0))
                    .child(panel_status(
                        StatusTone::Warning,
                        pw_i18n::tn(
                            "home.note.unresolved",
                            view.unresolved.len() as u64,
                            &[("targets", &view.unresolved.join(", "))],
                        ),
                        cx,
                    ))
                    .into_any_element(),
            );
        }

        let Some(reader_state) = self.reader_state.clone() else {
            return div().into_any_element();
        };
        let link_ops = ops.clone();
        let body =
            TextView::new(&reader_state)
                .scrollable(true)
                .on_link_click(move |url, _, _, cx| {
                    route_note_link(url.as_str(), &link_ops, cx);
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

        if !view.backlinks.is_empty() {
            let mut rows = div()
                .id("pw-note-backlink-rows")
                .flex()
                .flex_col()
                .gap(px(1.0))
                .max_h(px(26.0 * 3.0))
                .overflow_y_scroll();
            for (id, title) in view.backlinks {
                let open_ops = ops.open_note.clone();
                let id = *id;
                rows = rows.child(
                    Button::new(format!("pw-note-backlink-{id}"))
                        .ghost()
                        .h(px(26.0))
                        .icon(
                            Icon::default()
                                .path("icons/corner-down-right.svg")
                                .w(px(13.0))
                                .h(px(13.0))
                                .text_color(theme.muted_foreground),
                        )
                        .label(title.clone())
                        .on_click(move |_, _, cx| (open_ops)(id, cx)),
                );
            }
            children.push(
                div()
                    .flex_shrink_0()
                    .px(px(16.0))
                    .py(px(6.0))
                    .border_t_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.muted_foreground)
                                    .child(
                                        Icon::default()
                                            .path("icons/link-2.svg")
                                            .w(px(12.0))
                                            .h(px(12.0))
                                            .text_color(theme.muted_foreground),
                                    )
                                    .child(pw_i18n::t("home.note.backlinks.title")),
                            )
                            .child(rows),
                    )
                    .into_any_element(),
            );
        }
        self.card(children)
    }

    fn editor(
        &mut self,
        view: &NoteView<'_>,
        ops: &NoteOps,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let open = view.session;
        let header = div()
            .h(px(48.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(10.0))
            .px(px(16.0))
            .border_b_1()
            .border_color(theme.border)
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(&self.inputs.title)
                        .appearance(false)
                        .bordered(false)
                        .text_size(px(19.0))
                        .font_weight(FontWeight::SEMIBOLD),
                ),
            )
            .when_some(self.save_chip(open, cx), |header, chip| header.child(chip))
            .child(self.mode_control(view, ops, cx));

        let details_open = self.details_open;
        let view_entity = cx.entity();
        let details_label = pw_i18n::t("home.note.details");
        let details_button = Button::new("pw-note-details-toggle")
            .outline()
            .h(px(28.0))
            .selected(details_open)
            .icon(
                Icon::default()
                    .path("icons/info.svg")
                    .w(px(14.0))
                    .h(px(14.0)),
            )
            .label(details_label)
            .tooltip(details_label)
            .accessibility_label(details_label)
            .on_click(move |_, _, cx| {
                view_entity.update(cx, |surface, cx| {
                    surface.details_open = !surface.details_open;
                    cx.notify();
                });
            });
        let toolbar = self.toolbar(cx);
        let body = Textarea::new(&self.inputs.body)
            .appearance(false)
            .bordered(false)
            .h_full()
            .aria_label(pw_i18n::t("home.note.body.aria"));
        let mut children = vec![
            header.into_any_element(),
            div()
                .h(px(36.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(px(6.0))
                .px(px(16.0))
                .border_b_1()
                .border_color(theme.border)
                .child(toolbar)
                .child(div().flex_1())
                .child(details_button)
                .into_any_element(),
        ];
        if let Some(failure) = self.save_failure(open, ops, cx) {
            children.push(failure);
        }
        let mut body_area = div()
            .relative()
            .flex_1()
            .min_h_0()
            .child(div().size_full().px(px(16.0)).py(px(8.0)).child(body));
        if details_open {
            let close_view = cx.entity();
            body_area = body_area
                .child(div().absolute().inset_0().occlude().on_mouse_down(
                    MouseButton::Left,
                    move |_, _, cx| {
                        close_view.update(cx, |surface, cx| {
                            surface.details_open = false;
                            cx.notify();
                        });
                        cx.stop_propagation();
                    },
                ))
                .child(
                    div()
                        .absolute()
                        .top(px(6.0))
                        .right(px(16.0))
                        .w(px(340.0))
                        .rounded(px(10.0))
                        .bg(theme.popover)
                        .border_1()
                        .border_color(theme.border)
                        .shadow_md()
                        .child(self.details(view, ops, cx)),
                );
        }
        children.push(body_area.into_any_element());
        let view_entity = cx.entity();
        div()
            .size_full()
            .on_key_down(move |event, window, cx| {
                if event.keystroke.key.eq_ignore_ascii_case("escape") {
                    let mut closed = false;
                    view_entity.update(cx, |surface, cx| {
                        if surface.details_open {
                            surface.details_open = false;
                            closed = true;
                            cx.notify();
                        }
                    });
                    if closed {
                        cx.stop_propagation();
                    }
                    return;
                }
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
                    view_entity.update(cx, |surface, cx| surface.command(command, window, cx));
                    cx.stop_propagation();
                }
            })
            .child(self.card(children))
            .into_any_element()
    }

    /// The Read/Edit switch: one pair, in one place, in both modes.
    ///
    /// The held segment takes the `muted` fill and the primary ink, the shape
    /// the Notes tab's list/grid pair uses, so the current mode is visible
    /// without reading colour alone: the filled segment is the page you are on.
    fn mode_control(
        &self,
        view: &NoteView<'_>,
        ops: &NoteOps,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let editing = view.session.mode == NoteMode::Editor;
        let mut row = div().flex().items_center().gap(px(2.0));
        for (edit, icon, key) in [
            (false, "icons/book-open.svg", "home.note.read.read"),
            (true, "icons/pencil.svg", "home.note.read.edit"),
        ] {
            let held = editing == edit;
            let action = if edit {
                ops.edit.clone()
            } else {
                ops.read.clone()
            };
            let label = pw_i18n::t(key);
            let mut button = Button::new(format!("pw-note-mode-{key}"))
                .h(px(28.0))
                .tab_stop(!held)
                .toggled(held)
                .when(held, |button| button.bg(theme.muted))
                .icon(
                    Icon::default()
                        .path(icon)
                        .w(px(14.0))
                        .h(px(14.0))
                        .text_color(if held {
                            theme.primary
                        } else {
                            theme.muted_foreground
                        }),
                )
                .label(label)
                .accessibility_label(label)
                .on_click(move |_, _, cx| {
                    if !held {
                        (action)(cx);
                    }
                });
            button = button.ghost();
            row = row.child(button);
        }
        row.into_any_element()
    }

    /// The save state, next to the note's identity and before the mode switch.
    ///
    /// A failure is not squeezed in here: [`Self::save_failure`] gives it a row
    /// of its own, with the actions that recover from it, so the header keeps
    /// one height at every state.
    fn save_chip(&self, open: &OpenNote, cx: &App) -> Option<AnyElement> {
        let theme = cx.theme();
        let (icon, text) = match &open.save {
            NoteSave::Saved => ("icons/circle-check.svg", pw_i18n::t("home.note.save.saved")),
            NoteSave::Saving => (
                "icons/loader-circle.svg",
                pw_i18n::t("home.note.save.saving"),
            ),
            NoteSave::Unsaved => (
                "icons/circle-dashed.svg",
                pw_i18n::t("home.note.save.unsaved"),
            ),
            _ => return None,
        };
        Some(
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(px(4.0))
                .text_size(px(11.0))
                .text_color(theme.muted_foreground)
                .child(
                    Icon::default()
                        .path(icon)
                        .w(px(12.0))
                        .h(px(12.0))
                        .text_color(theme.muted_foreground),
                )
                .child(text)
                .into_any_element(),
        )
    }

    /// A refused save, with its whole sentence and the actions that recover it.
    ///
    /// It sits under the header as a panel status row, the same row every other
    /// panel uses, so the text has room to be read and the buttons are not
    /// crammed into 48 px.
    fn save_failure(&self, open: &OpenNote, ops: &NoteOps, cx: &App) -> Option<AnyElement> {
        let (tone, text) = match &open.save {
            NoteSave::Saved | NoteSave::Saving | NoteSave::Unsaved => return None,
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
            NoteSave::Deleted => (
                StatusTone::Error,
                pw_i18n::t("home.note.save.deleted").to_string(),
            ),
            NoteSave::FolderGone => (
                StatusTone::Error,
                pw_i18n::t("home.note.save.folder_gone").to_string(),
            ),
        };
        let mut actions = div().flex().flex_shrink_0().items_center().gap(px(4.0));
        if open.save == NoteSave::ChangedOnDisk {
            let reload = ops.reload.clone();
            let overwrite = ops.overwrite.clone();
            actions = actions
                .child(
                    Button::new("pw-note-reload")
                        .outline()
                        .h(px(28.0))
                        .icon(
                            Icon::default()
                                .path("icons/refresh-cw.svg")
                                .w(px(13.0))
                                .h(px(13.0)),
                        )
                        .label(pw_i18n::t("home.note.save.reload"))
                        .on_click(move |_, _, cx| (reload)(cx)),
                )
                .child(
                    Button::new("pw-note-overwrite")
                        .danger()
                        .h(px(28.0))
                        .icon(
                            Icon::default()
                                .path("icons/replace.svg")
                                .w(px(13.0))
                                .h(px(13.0)),
                        )
                        .label(pw_i18n::t("home.note.save.overwrite"))
                        .on_click(move |_, _, cx| (overwrite)(cx)),
                );
        } else {
            let retry = ops.retry.clone();
            actions = actions.child(
                Button::new("pw-note-retry")
                    .outline()
                    .h(px(28.0))
                    .icon(
                        Icon::default()
                            .path("icons/rotate-ccw.svg")
                            .w(px(13.0))
                            .h(px(13.0)),
                    )
                    .label(pw_i18n::t("home.note.save.retry"))
                    .on_click(move |_, _, cx| (retry)(cx)),
            );
        }
        Some(
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(px(6.0))
                .px(px(16.0))
                .py(px(6.0))
                .border_b_1()
                .border_color(cx.theme().border)
                .child(div().flex_1().min_w_0().child(panel_status(tone, text, cx)))
                .child(actions)
                .into_any_element(),
        )
    }

    fn toolbar(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let view = cx.entity();
        let inline = [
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
        ];
        let block = [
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
        let group = |buttons: &[(NoteCommand, &'static str, &'static str)]| {
            let mut row = div().flex().items_center().gap(px(2.0));
            for (command, icon, key) in buttons {
                let view = view.clone();
                let command = *command;
                row = row.child(
                    Button::new(format!("pw-note-tool-{key}"))
                        .ghost()
                        .h(px(28.0))
                        .w(px(28.0))
                        .tab_stop(false)
                        .icon(
                            Icon::default()
                                .path(*icon)
                                .w(px(14.0))
                                .h(px(14.0))
                                .text_color(theme.muted_foreground),
                        )
                        .tooltip(pw_i18n::t(key))
                        .accessibility_label(pw_i18n::t(key))
                        .on_click(move |_, window, cx| {
                            view.update(cx, |surface, cx| surface.command(command, window, cx));
                        }),
                );
            }
            row
        };
        div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(group(&inline))
            .child(div().w(px(1.0)).h(px(16.0)).bg(theme.border))
            .child(group(&block))
            .into_any_element()
    }

    /// The note's metadata, as a popover under its own control.
    ///
    /// Attached things and available things are two different sets: a chip
    /// with an `x` is on the note and leaves it when pressed, a chip with a
    /// `+` is not on it yet and joins it. Each field is a label above its
    /// controls, so a long map path never squeezes what the field is.
    fn details(&self, view: &NoteView<'_>, ops: &NoteOps, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let mut panel = div()
            .id("pw-note-details")
            .flex()
            .flex_col()
            .gap(px(10.0))
            .px(px(12.0))
            .py(px(10.0))
            .max_h(px(320.0))
            .overflow_y_scroll();
        panel = panel.child(
            self.details_field(
                "home.note.details.tags",
                div()
                    .child(Input::new(&self.inputs.tags))
                    .into_any_element(),
                cx,
            ),
        );

        let maps = view.session.maps();
        let mut map_chips = div().flex().flex_wrap().gap(px(4.0));
        for map in &maps {
            let remove = ops.remove_map.clone();
            let map_owned = (*map).clone();
            map_chips = map_chips.child(
                Button::new(format!("pw-note-map-{map}"))
                    .ghost()
                    .h(px(22.0))
                    .icon(
                        Icon::default()
                            .path("icons/x.svg")
                            .w(px(12.0))
                            .h(px(12.0))
                            .text_color(theme.muted_foreground),
                    )
                    .label((*map).clone())
                    .tooltip(pw_i18n::t_args(
                        "home.note.details.remove",
                        &[("name", map.as_str())],
                    ))
                    .accessibility_label(pw_i18n::t_args(
                        "home.note.details.remove",
                        &[("name", map.as_str())],
                    ))
                    .on_click(move |_, _, cx| (remove)(&map_owned, cx)),
            );
        }
        for map in view
            .map_choices
            .iter()
            .filter(|choice| !maps.contains(choice))
        {
            let add_map = ops.add_map.clone();
            let map_owned = map.clone();
            map_chips = map_chips.child(
                Button::new(format!("pw-note-add-map-{map}"))
                    .outline()
                    .h(px(22.0))
                    .icon(
                        Icon::default()
                            .path("icons/plus.svg")
                            .w(px(12.0))
                            .h(px(12.0))
                            .text_color(theme.muted_foreground),
                    )
                    .label(map.clone())
                    .tooltip(pw_i18n::t_args(
                        "home.note.details.add",
                        &[("name", map.as_str())],
                    ))
                    .accessibility_label(pw_i18n::t_args(
                        "home.note.details.add",
                        &[("name", map.as_str())],
                    ))
                    .on_click(move |_, _, cx| (add_map)(&map_owned, cx)),
            );
        }
        panel = panel.child(self.details_field(
            "home.note.details.maps",
            map_chips.into_any_element(),
            cx,
        ));

        let characters = view.session.characters();
        let mut character_chips = div().flex().flex_wrap().gap(px(4.0));
        for character in &characters {
            let remove = ops.remove_character.clone();
            let character_owned = character.clone();
            character_chips = character_chips.child(
                Button::new(format!("pw-note-character-{character}"))
                    .ghost()
                    .h(px(22.0))
                    .icon(
                        Icon::default()
                            .path("icons/x.svg")
                            .w(px(12.0))
                            .h(px(12.0))
                            .text_color(theme.muted_foreground),
                    )
                    .label(character.clone())
                    .tooltip(pw_i18n::t_args(
                        "home.note.details.remove",
                        &[("name", character.as_str())],
                    ))
                    .accessibility_label(pw_i18n::t_args(
                        "home.note.details.remove",
                        &[("name", character.as_str())],
                    ))
                    .on_click(move |_, _, cx| (remove)(&character_owned, cx)),
            );
        }
        for (id, name) in view.character_choices.iter().filter(|(id, name)| {
            !characters.iter().any(|attached| {
                attached.eq_ignore_ascii_case(name)
                    || attached.eq_ignore_ascii_case(&id.to_string())
            })
        }) {
            let add_character = ops.add_character.clone();
            let id = id.to_string();
            character_chips = character_chips.child(
                Button::new(format!("pw-note-add-character-{id}"))
                    .outline()
                    .h(px(22.0))
                    .icon(
                        Icon::default()
                            .path("icons/plus.svg")
                            .w(px(12.0))
                            .h(px(12.0))
                            .text_color(theme.muted_foreground),
                    )
                    .label(name.clone())
                    .tooltip(pw_i18n::t_args(
                        "home.note.details.add",
                        &[("name", name.as_str())],
                    ))
                    .accessibility_label(pw_i18n::t_args(
                        "home.note.details.add",
                        &[("name", name.as_str())],
                    ))
                    .on_click(move |_, _, cx| (add_character)(&id, cx)),
            );
        }
        panel
            .child(self.details_field(
                "home.note.details.characters",
                character_chips.into_any_element(),
                cx,
            ))
            .into_any_element()
    }

    /// One Details field: its label, then its controls.
    fn details_field(&self, key: &str, control: AnyElement, cx: &App) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                div()
                    .text_size(px(11.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(cx.theme().muted_foreground)
                    .child(pw_i18n::t(key)),
            )
            .child(control)
            .into_any_element()
    }

    fn meta(&self, view: &NoteView<'_>, ops: &NoteOps, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = cx.theme().clone();
        let choices = view.character_choices.to_vec();
        let mut chips = Vec::new();
        for map in view.session.maps() {
            let open = ops.open_map.clone();
            let map_path = map.clone();
            chips.push(
                Button::new(format!("pw-note-meta-map-{map}"))
                    .ghost()
                    .h(px(24.0))
                    .icon(
                        Icon::default()
                            .path("icons/map.svg")
                            .w(px(13.0))
                            .h(px(13.0))
                            .text_color(theme.muted_foreground),
                    )
                    .label(map.clone())
                    .on_click(move |_, _, cx| (open)(map_path.clone(), cx))
                    .into_any_element(),
            );
        }
        for character in view.session.characters() {
            let open = ops.open_character.clone();
            let character_owned = character.clone();
            let choices = choices.clone();
            chips.push(
                Button::new(format!("pw-note-meta-character-{character}"))
                    .ghost()
                    .h(px(24.0))
                    .icon(
                        Icon::default()
                            .path("icons/user-round.svg")
                            .w(px(13.0))
                            .h(px(13.0))
                            .text_color(theme.muted_foreground),
                    )
                    .label(character.clone())
                    .on_click(move |_, _, cx| {
                        if let Ok(id) = Uuid::parse_str(&character_owned) {
                            (open)(id, cx);
                        } else if let Some((id, _)) = choices
                            .iter()
                            .find(|(_, name)| name.eq_ignore_ascii_case(&character_owned))
                        {
                            (open)(*id, cx);
                        }
                    })
                    .into_any_element(),
            );
        }
        for tag in view.session.note.frontmatter.tags() {
            chips.push(
                div()
                    .h(px(24.0))
                    .px(px(6.0))
                    .rounded(px(6.0))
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

    /// Whether the contents column has anything to show.
    ///
    /// A leading heading that repeats the note's title is the title, not a
    /// section; a note whose only heading is that one has no contents.
    pub(crate) fn has_outline(&self, title: &str, headings: &[Heading]) -> bool {
        headings.iter().enumerate().any(|(index, heading)| {
            heading.line.is_some() && !(index == 0 && heading_is_title(heading, title))
        })
    }

    /// The note's headings as a column, in read and edit mode.
    pub(crate) fn outline(
        &self,
        title: &str,
        headings: &[Heading],
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.has_outline(title, headings) {
            return None;
        }
        let theme = cx.theme().clone();
        let hover_bg = theme.muted;
        let view_entity = cx.entity();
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
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .text_size(px(11.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.muted_foreground)
                    .child(
                        Icon::default()
                            .path("icons/table-of-contents.svg")
                            .w(px(12.0))
                            .h(px(12.0))
                            .text_color(theme.muted_foreground),
                    )
                    .child(pw_i18n::t("home.note.outline.title")),
            );
        for (index, heading) in headings.iter().enumerate() {
            if index == 0 && heading_is_title(heading, title) {
                continue;
            }
            let Some(line) = heading.line else {
                continue;
            };
            let indent = f32::from(heading.depth.saturating_sub(1)) * 10.0;
            let label = heading.text.clone();
            let row_view = view_entity.clone();
            column = column.child(
                div()
                    .id(("pw-note-outline-row", index))
                    .h(px(26.0))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .pl(px(6.0 + indent))
                    .pr(px(4.0))
                    .rounded(px(6.0))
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
                        row_view.update(cx, |surface, cx| {
                            surface.jump_to_line(line, window, cx);
                        });
                    }),
            );
        }
        Some(column.into_any_element())
    }

    /// Scroll the note to a body line.
    ///
    /// The reader is scrolled through its parsed text, so the line's start
    /// offset is computed on the render source (rewrites never add or remove
    /// line breaks). The editor gets the caret on the line and its own scroll
    /// set from the display row the line wraps into.
    pub(crate) fn outline_open(&self) -> bool {
        self.outline_open
    }

    pub(crate) fn toggle_outline(&mut self, cx: &mut Context<Self>) {
        self.outline_open = !self.outline_open;
        cx.notify();
    }

    pub(crate) fn jump_to_line(
        &mut self,
        line: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((_, source)) = self.reader_key.clone() {
            if let Some(state) = self.reader_state.clone() {
                if let Some(offset) = line_start_offset(&source, line) {
                    state.update(cx, |state, cx| {
                        let _ = state.reveal_range(offset..offset, cx);
                    });
                }
            }
        }
        if let Some(offset) = line_start_offset(&self.body, line) {
            let input = self.inputs.body.clone();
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
    }

    fn command(&mut self, command: NoteCommand, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.inputs.body.clone();
        input.update(cx, |state, cx| {
            let selected = state.selected_range();
            let text = state.value().to_string();
            match command {
                NoteCommand::Bold => wrap_selection(state, &text, selected, "**", "**", window, cx),
                NoteCommand::Italic => wrap_selection(state, &text, selected, "*", "*", window, cx),
                NoteCommand::Code => wrap_selection(state, &text, selected, "`", "`", window, cx),
                NoteCommand::Link => wrap_selection(state, &text, selected, "[[", "]]", window, cx),
                NoteCommand::Heading => line_prefix(state, &text, selected, "## ", window, cx),
                NoteCommand::List => line_prefix(state, &text, selected, "- ", window, cx),
                NoteCommand::Task => line_prefix(state, &text, selected, "- [ ] ", window, cx),
                NoteCommand::Quote => line_prefix(state, &text, selected, "> ", window, cx),
                NoteCommand::Block => {
                    wrap_selection(state, &text, selected, "```\n", "\n```", window, cx)
                }
            }
        });
    }

    /// Run the decoration pass 150 ms after the last change.
    ///
    /// The parse is the expensive half on a long note (43 ms for 100 KB in a
    /// release build), so it runs on the background executor; the UI thread
    /// only installs the ranges. A keystroke never pays for either: the pass
    /// starts when typing has stopped.
    fn schedule_highlight(&mut self, cx: &mut Context<Self>) {
        self.highlight_pending = true;
        let generation = self.loaded;
        let body = self.body.clone();
        let palette = super::note_highlight::Palette {
            foreground: cx.theme().foreground,
            muted: cx.theme().muted_foreground,
            code: cx.theme().muted,
            link: cx.theme().primary,
        };
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(150))
                .await;
            let decorations = cx
                .background_executor()
                .spawn(async move { super::note_highlight::markdown_decorations(&body, &palette) })
                .await;
            let _ = this.update(cx, |surface, cx| {
                if surface.loaded == generation {
                    surface.highlight_pending = false;
                    surface.install_highlight(decorations, cx);
                }
            });
        })
        .detach();
    }

    fn install_highlight(
        &mut self,
        decorations: Vec<gpui_kit::base::input::TextDecoration>,
        cx: &mut Context<Self>,
    ) {
        let input = self.inputs.body.clone();
        input.update(cx, |state, cx| state.set_decorations(decorations, cx));
        self.highlighted_body = self.body.clone();
        cx.notify();
    }

    fn card(&self, children: Vec<AnyElement>) -> AnyElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .min_h_0()
            .children(children)
            .into_any_element()
    }
}

fn set_input(input: &Entity<InputState>, value: &str, window: &mut Window, cx: &mut App) {
    input.update(cx, |state, cx| state.set_value(value, window, cx));
}

/// Whether a heading is the note's title written again as its first heading.
fn heading_is_title(heading: &Heading, title: &str) -> bool {
    heading.depth == 1 && heading.text.trim().eq_ignore_ascii_case(title.trim())
}

/// The reader's source without a leading heading that repeats the title.
///
/// A note is usually written with `# <its title>` as its first line, and the
/// surface already draws the title at 19 / 600 above the prose; drawing it a
/// second time is the same words twice. The heading is blanked, not removed:
/// its line break stays, so every later line keeps the number the body and
/// the contents column address.
pub(crate) fn reader_source<'a>(source: &'a str, title: &str) -> Cow<'a, str> {
    let title = title.trim();
    if title.is_empty() {
        return Cow::Borrowed(source);
    }
    let mut offset = 0;
    for line in source.split_inclusive('\n') {
        let text = line.trim();
        if text.is_empty() {
            offset += line.len();
            continue;
        }
        let hashes = text
            .chars()
            .take_while(|character| *character == '#')
            .count();
        if hashes != 1 || !text[hashes..].trim().eq_ignore_ascii_case(title) {
            break;
        }
        let mut blanked = String::with_capacity(source.len());
        blanked.push_str(&source[..offset]);
        if line.ends_with('\n') {
            blanked.push('\n');
        }
        blanked.push_str(&source[offset + line.len()..]);
        return Cow::Owned(blanked);
    }
    Cow::Borrowed(source)
}

/// Wrap the selection, or the caret, in a pair of marks.
fn wrap_selection(
    state: &mut TextareaState,
    text: &str,
    selected: std::ops::Range<usize>,
    before: &str,
    after: &str,
    _window: &mut Window,
    cx: &mut Context<TextareaState>,
) {
    let selected_text = text.get(selected.clone()).unwrap_or_default().to_string();
    let replacement = format!("{before}{selected_text}{after}");
    state.replace(replacement, _window, cx);
    let start = selected.start + before.len();
    let end = start + selected_text.len();
    state.set_selected_range(start..end, cx);
}

/// Put a Markdown prefix at the start of the caret's line, or remove it.
fn line_prefix(
    state: &mut TextareaState,
    text: &str,
    selected: std::ops::Range<usize>,
    prefix: &str,
    window: &mut Window,
    cx: &mut Context<TextareaState>,
) {
    let line_start = text[..selected.start]
        .rfind('\n')
        .map(|index| index + 1)
        .unwrap_or(0);
    let line_end = text[line_start..]
        .find('\n')
        .map(|index| line_start + index)
        .unwrap_or(text.len());
    let line = &text[line_start..line_end];
    let trimmed = line.trim_start();
    let indent = line.len() - trimmed.len();
    let prefix_start = line_start + indent;
    if trimmed.starts_with(prefix) {
        let start = prefix_start;
        let end = prefix_start + prefix.len();
        state.set_selected_range(start..end, cx);
        state.replace("", window, cx);
    } else {
        let caret = prefix_start + prefix.len();
        state.set_selected_range(prefix_start..prefix_start, cx);
        state.replace(prefix, window, cx);
        state.set_selected_range(caret..caret, cx);
    }
}

/// Open a `pw:` route from the reader.
fn route_note_link(url: &str, ops: &NoteOps, cx: &mut App) {
    let Some(rest) = url.strip_prefix("pw:") else {
        return;
    };
    let Some((kind, target)) = rest.split_once('/') else {
        return;
    };
    let target = percent_decode(target);
    match kind {
        "note" => {
            let (id, _heading) = target.split_once('#').unwrap_or((&target, ""));
            if let Ok(id) = Uuid::parse_str(id) {
                (ops.open_note)(id, cx);
            }
        }
        "map" => (ops.open_map)(target, cx),
        "character" => {
            if let Ok(id) = Uuid::parse_str(&target) {
                (ops.open_character)(id, cx);
            }
        }
        _ => {}
    }
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let high = (bytes[index + 1] as char).to_digit(16);
            let low = (bytes[index + 2] as char).to_digit(16);
            if let (Some(high), Some(low)) = (high, low) {
                decoded.push((high * 16 + low) as u8);
                index += 3;
                continue;
            }
        }
        decoded.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&decoded).into_owned()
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
    fn a_leading_heading_that_repeats_the_title_is_blanked() {
        // The body the store hands over starts after the frontmatter, so the
        // first line is often empty.
        let source = "\n# The Gate\n\nThe gate is watched.\n";
        let reader = reader_source(source, "The Gate");
        assert_eq!(reader, "\n\n\nThe gate is watched.\n");
        // Every later line keeps its number, so the contents column still
        // scrolls to the prose it names (the byte offsets are the reader's
        // own, which is the string it parses).
        let line = line_start_offset(&reader, 4).unwrap();
        assert_eq!(&reader[line..], "The gate is watched.\n");
        let line = line_start_offset(source, 4).unwrap();
        assert_eq!(&source[line..], "The gate is watched.\n");
        // A different title, a deeper heading or a different line stays.
        assert_eq!(reader_source(source, "The Keep"), source);
        assert_eq!(reader_source("## The Gate\n", "The Gate"), "## The Gate\n");
        assert_eq!(
            reader_source("Text\n# The Gate\n", "The Gate"),
            "Text\n# The Gate\n"
        );
        // The comparison is case-insensitive and keeps a heading-only note.
        assert_eq!(reader_source("# the gate\n", "The Gate"), "\n");
        assert_eq!(reader_source("# \n", "The Gate"), "# \n");
        assert_eq!(reader_source("", "The Gate"), "");
    }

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
}
