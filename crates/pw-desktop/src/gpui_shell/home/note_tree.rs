//! The campaign's notes tree, drawn the same way on both surfaces.
//!
//! The Notes tab and the map's Notes panel are two host screens around one
//! component: this module owns the breadcrumb, the rows, the folder field,
//! the internal path picker, dragging and the list/grid choice. The anatomy
//! itself is [`super::file_surface`], shared with Media; [`NoteTreeSurface`]
//! says which host owns the session, so the tree calls the tab's actions on
//! the start screen and the panel's in the editor; nothing else differs.
//!
//! A folder advances on a single click, as a file manager's does: the rows
//! below become that folder's own children and the path row says where the
//! tree stands. Back, the crumbs and the keyboard's Left/Right walk the same
//! path. A note keeps the Settings single/double-click rule.

use super::file_surface::{
    empty_state, file_breadcrumb, file_grid, file_head, file_list, file_row, file_tile,
    file_view_toggle, grid_metrics, home_grid_width, new_folder_button, panel_grid_width,
    FileAction, FileActionHandler, FileActions, FileRowView, FileTileView, FILE_GRID_MIN_TILE,
};
use super::note_surface::note_updated;
use super::*;
use crate::{HomeFocus, NoteMove, NoteRow, NoteView};
use std::rc::Rc;

/// One note row.
#[derive(Clone)]
pub(crate) struct NoteLine {
    pub(crate) title: String,
    pub(crate) excerpt: String,
    /// The note's path under `notes/`, for the drag payload.
    pub(crate) relative_path: String,
    /// The file's date, for the grid card's foot.
    pub(crate) date: String,
}

impl NoteLine {
    /// One note from the campaign's index, as the tree draws it.
    pub(crate) fn from_entry(entry: &pw_store::notes::NoteEntry) -> Self {
        Self {
            title: entry.note.title.clone(),
            excerpt: note_excerpt(&entry.note.title, &entry.note.body),
            relative_path: entry.relative_path.clone(),
            date: note_updated(&entry.path),
        }
    }
}

/// A note being dragged onto a folder header.
struct NoteDrag {
    relative_path: String,
    title: String,
}

/// The small card that follows the pointer while a note is dragged.
struct NoteDragPreview {
    title: String,
}

impl Render for NoteDragPreview {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(10.0))
            .py(px(6.0))
            .rounded(px(8.0))
            .bg(cx.theme().popover)
            .border_1()
            .border_color(cx.theme().primary)
            .shadow_lg()
            .text_size(px(12.0))
            .text_color(cx.theme().foreground)
            .child(self.title.clone())
    }
}

/// Which host screen owns the tree's session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NoteTreeSurface {
    /// The campaign's Notes tab on the start screen.
    Home,
    /// The Notes sheet over the map.
    Panel,
}

impl NoteTreeSurface {
    /// The one debug selector both hosts draw, so a capture and a test can
    /// find the same component on either screen.
    pub(crate) fn tree_selector(self) -> &'static str {
        "pw-note-tree"
    }

    /// Both hosts, in one list for the test that proves the selector is one.
    #[cfg(test)]
    pub(crate) const ALL: [Self; 2] = [Self::Home, Self::Panel];

    /// The id prefix this host's controls carry.
    fn prefix(self) -> &'static str {
        match self {
            Self::Home => "pw-note",
            Self::Panel => "pw-notes-panel",
        }
    }
}

/// Everything the tree draws, read once per frame by its host.
pub(crate) struct NoteTreeSnapshot {
    pub(crate) surface: NoteTreeSurface,
    /// The folder being shown, relative to `notes/`; `None` is the top.
    pub(crate) folder: Option<String>,
    pub(crate) rows: Vec<NoteRow>,
    pub(crate) notes: Vec<NoteLine>,
    pub(crate) selection: usize,
    pub(crate) moving: Option<NoteMove>,
    pub(crate) new_folder: Option<String>,
    pub(crate) folder_error: Option<String>,
    pub(crate) errors: usize,
    pub(crate) view: NoteView,
    /// `Some` pins the tree to that height with its own scroll, for a panel
    /// that also has a region above it; `None` lets it fill its column.
    pub(crate) tree_height: Option<f32>,
}

/// One line under a note's title: its first written line, without the
/// heading marks. A leading heading that repeats the title is skipped, so a
/// note that starts with `# The Gate` says something new on this row.
pub(crate) fn note_excerpt(title: &str, body: &str) -> String {
    let mut lines = body.lines().map(str::trim).filter(|line| !line.is_empty());
    let first = lines.next();
    let line = match first {
        Some(line)
            if line
                .trim_start_matches('#')
                .trim()
                .eq_ignore_ascii_case(title) =>
        {
            lines.next()
        }
        other => other,
    };
    line.map(plain_excerpt)
        .filter(|line| !line.is_empty())
        .unwrap_or_else(|| pw_i18n::t("home.note.no_text").to_string())
}

/// A note's first line as it reads, without the Markdown that would only
/// make noise in a one-line preview.
///
/// `[[Rowan|the captain]]` becomes `the captain`, `[[The Keep]]` becomes
/// `The Keep`, and emphasis marks fall away. Anything else is left alone:
/// this is a preview, not a renderer.
pub(crate) fn plain_excerpt(line: &str) -> String {
    let line = line.trim_start_matches('#').trim();
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(start) = rest.find("[[") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find("]]") else {
            out.push_str(&rest[start..]);
            rest = "";
            break;
        };
        let inner = &after[..end];
        let label = inner
            .split_once('|')
            .map(|(_, label)| label)
            .unwrap_or_else(|| inner.split('#').next().unwrap_or(inner));
        out.push_str(label.trim());
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    out.replace("**", "").replace("__", "")
}

/// The row at `index`, as this host holds it.
fn note_row_at(model: &Model, surface: NoteTreeSurface, index: usize) -> Option<NoteRow> {
    match surface {
        NoteTreeSurface::Home => model
            .app
            .home()
            .and_then(|home| home.note_rows().get(index).cloned()),
        NoteTreeSurface::Panel => model.app.notes_panel.rows.get(index).cloned(),
    }
}

/// The adapter's press handler for one host.
fn note_tree_handler(
    surface: NoteTreeSurface,
    model: Entity<Model>,
    focus: FocusHandle,
) -> FileActionHandler {
    Rc::new(move |action, window, cx| {
        match action {
            FileAction::Back => {
                model.update(cx, |model, cx| {
                    match surface {
                        NoteTreeSurface::Home => {
                            if let Some(home) = model.app.home_mut() {
                                home.note_go_up();
                            }
                        }
                        NoteTreeSurface::Panel => model.app.notes_panel_go_up(),
                    }
                    cx.notify();
                });
            }
            FileAction::Navigate(folder) => {
                model.update(cx, |model, cx| {
                    match surface {
                        NoteTreeSurface::Home => model.app.home_note_go_to(folder.as_deref()),
                        NoteTreeSurface::Panel => model.app.notes_panel_go_to(folder.as_deref()),
                    }
                    cx.notify();
                });
            }
            FileAction::Activate { index, double } => {
                model.update(cx, |model, cx| {
                    match surface {
                        NoteTreeSurface::Home => {
                            model.app.home_select_note_row(index);
                            model.app.home_set_focus(HomeFocus::Cards);
                            match note_row_at(model, surface, index) {
                                Some(NoteRow::Folder { path, .. }) => {
                                    model.app.home_note_enter_folder(&path);
                                }
                                Some(NoteRow::Note { index: note, .. }) => {
                                    let presses = if double { 2 } else { 1 };
                                    if model.app.note_open().opens_on(presses) {
                                        let _ = model.app.home_open_note(note);
                                    }
                                }
                                None => {}
                            }
                        }
                        NoteTreeSurface::Panel => {
                            model.app.notes_panel_select_row(index);
                            match note_row_at(model, surface, index) {
                                Some(NoteRow::Folder { path, .. }) => {
                                    model.app.notes_panel_enter_folder(&path);
                                }
                                Some(NoteRow::Note { index: note, .. }) => {
                                    model.app.notes_panel_select_note(note);
                                    let presses = if double { 2 } else { 1 };
                                    if model.app.note_open().opens_on(presses) {
                                        model.app.notes_panel.pending_open = Some(note);
                                    }
                                }
                                None => {}
                            }
                        }
                    }
                    cx.notify();
                });
            }
            FileAction::Menu { index, at } => {
                let at = at.unwrap_or((0.0, 0.0));
                model.update(cx, |model, cx| {
                    match (surface, note_row_at(model, surface, index)) {
                        (NoteTreeSurface::Home, Some(NoteRow::Folder { .. })) => {
                            model.app.home_open_folder_menu_at(index, at);
                        }
                        (NoteTreeSurface::Home, Some(NoteRow::Note { index: note, .. })) => {
                            model.app.home_open_note_menu_at(note, at);
                        }
                        (NoteTreeSurface::Panel, Some(NoteRow::Folder { .. })) => {
                            model.app.notes_panel_open_folder_menu_at(index, at);
                        }
                        (NoteTreeSurface::Panel, Some(NoteRow::Note { index: note, .. })) => {
                            model.app.notes_panel_open_note_menu_at(note, at);
                        }
                        _ => {}
                    }
                    cx.notify();
                });
            }
            FileAction::Move { index } => {
                model.update(cx, |model, cx| {
                    if let Some(NoteRow::Note { index: note, .. }) =
                        note_row_at(model, surface, index)
                    {
                        match surface {
                            NoteTreeSurface::Home => {
                                model.app.home_begin_note_move_for(note);
                            }
                            NoteTreeSurface::Panel => {
                                model.app.notes_panel_begin_move(note);
                            }
                        }
                    }
                    cx.notify();
                });
            }
            FileAction::NewFolder => {
                model.update(cx, |model, cx| {
                    match surface {
                        NoteTreeSurface::Home => model.app.home_open_note_folder_field(),
                        NoteTreeSurface::Panel => model.app.notes_panel_open_folder_field(),
                    }
                    cx.notify();
                });
            }
            FileAction::ToggleView => {
                model.update(cx, |model, cx| {
                    match surface {
                        NoteTreeSurface::Home => {
                            if let Some(home) = model.app.home_mut() {
                                home.set_note_view(home.note_view().toggled());
                            }
                        }
                        NoteTreeSurface::Panel => {
                            model.app.notes_panel.view = model.app.notes_panel.view.toggled();
                        }
                    }
                    cx.notify();
                });
                window.focus(&focus, cx);
            }
            FileAction::RestoreTrash(_) => {
                // The notes campaign keeps deleted notes in its own trash,
                // not in this list; the media adapter uses this arm.
            }
        }
    })
}

impl DmView {
    /// The notes tree: the path row, the open fields, and the list or grid.
    pub(crate) fn note_tree(
        &self,
        snapshot: &NoteTreeSnapshot,
        scroll: &ScrollHandle,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let surface = snapshot.surface;
        let prefix = surface.prefix();
        let handler = note_tree_handler(surface, self.model.clone(), self.focus.clone());
        let mut list = div()
            .id(format!(
                "{}-scroll-{:?}",
                surface.tree_selector(),
                snapshot.surface
            ))
            .debug_selector({
                let selector = snapshot.surface.tree_selector();
                move || selector.into()
            })
            .overflow_y_scroll()
            .track_scroll(scroll)
            .flex()
            .flex_col()
            .gap(px(10.0));
        list = match snapshot.tree_height {
            Some(height) => list.h(px(height)).flex_shrink_0(),
            None => list.flex_1().min_h_0(),
        };
        if let Some(error) = &snapshot.folder_error {
            list = list.child(panel_status(StatusTone::Error, error.clone(), cx));
        }
        if let Some(draft) = &snapshot.new_folder {
            list = list.child(self.note_tree_folder_field(draft, surface, cx));
        }
        if let Some(moving) = &snapshot.moving {
            list = list.child(self.note_tree_move_field(moving, surface, cx));
        }
        if snapshot.errors > 0 {
            list = list.child(panel_status(
                StatusTone::Warning,
                pw_i18n::tn("home.note.errors", snapshot.errors as u64, &[]),
                cx,
            ));
        }
        let body = if snapshot.rows.is_empty() {
            empty_state(
                prefix,
                "icons/notebook-text.svg",
                pw_i18n::t("home.note.folder.empty").to_string(),
                pw_i18n::t("home.note.folder.empty.body").to_string(),
                None,
                cx,
            )
        } else {
            match snapshot.view {
                NoteView::List => self.note_tree_list(snapshot, &handler, cx),
                NoteView::Grid => self.note_tree_grid(snapshot, &handler, cx),
            }
        };
        let drop_model = self.model.clone();
        let drop_border = cx.theme().primary;
        let drop_folder = snapshot.folder.clone();
        let breadcrumb = file_breadcrumb(
            prefix,
            "icons/notebook-text.svg",
            pw_i18n::t("home.section.notes"),
            &folder_segments(snapshot.folder.as_deref()),
            &handler,
            cx,
        )
        .drag_over::<NoteDrag>(move |style, _, _, _| style.border_color(drop_border))
        .on_drop::<NoteDrag>(move |drag, _, cx| {
            let folder = drop_folder.clone();
            drop_model.update(cx, |model, cx| {
                match surface {
                    NoteTreeSurface::Home => {
                        let _ = model
                            .app
                            .home_move_note_to_folder(&drag.relative_path, folder.as_deref());
                    }
                    NoteTreeSurface::Panel => {
                        let _ = model.app.notes_panel_move_note_to_folder(
                            &drag.relative_path,
                            folder.as_deref(),
                        );
                    }
                }
                cx.notify();
            });
        });
        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .flex_1()
            .min_h_0()
            .child(breadcrumb)
            .child(list.child(body))
            .into_any_element()
    }

    /// The list/grid pair beside the Notes host's New note control.
    pub(crate) fn note_tree_view_toggle(
        &self,
        view: NoteView,
        surface: NoteTreeSurface,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let handler = note_tree_handler(surface, self.model.clone(), self.focus.clone());
        file_view_toggle(
            surface.prefix(),
            view == NoteView::Grid,
            &handler,
            &self.focus,
            cx,
        )
    }

    /// The inline new-folder field: a name, Create and Cancel.
    fn note_tree_folder_field(
        &self,
        draft: &str,
        surface: NoteTreeSurface,
        _cx: &mut Context<Self>,
    ) -> AnyElement {
        let create_model = self.model.clone();
        let input = self.note_folder_input.clone();
        let create = Button::new("pw-note-folder-create")
            .primary()
            .h(px(30.0))
            .label(pw_i18n::t("home.note.folder.create"))
            .accessibility_label(pw_i18n::t("home.note.folder.create"))
            .on_click(move |_, _, cx| {
                let _ = &input;
                create_model.update(cx, |model, cx| {
                    match surface {
                        NoteTreeSurface::Home => {
                            let _ = model.app.home_create_note_folder();
                        }
                        NoteTreeSurface::Panel => {
                            let _ = model.app.notes_panel_create_folder();
                        }
                    }
                    cx.notify();
                });
            })
            .into_any_element();
        let cancel_model = self.model.clone();
        let cancel = Button::new("pw-note-folder-cancel")
            .ghost()
            .h(px(30.0))
            .label(pw_i18n::t("modal.cancel"))
            .accessibility_label(pw_i18n::t("modal.cancel"))
            .on_click(move |_, _, cx| {
                cancel_model.update(cx, |model, cx| {
                    match surface {
                        NoteTreeSurface::Home => model.app.home_close_note_folder_field(),
                        NoteTreeSurface::Panel => model.app.notes_panel_close_folder_field(),
                    }
                    cx.notify();
                });
            })
            .into_any_element();
        let _ = draft;
        div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .w(px(240.0))
                    .child(Input::new(&self.note_folder_input).into_any_element()),
            )
            .child(create)
            .child(cancel)
            .into_any_element()
    }

    /// The internal path picker: the whole destination under `notes/`.
    fn note_tree_move_field(
        &self,
        moving: &NoteMove,
        surface: NoteTreeSurface,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let submit_model = self.model.clone();
        let submit = Button::new("pw-note-move-submit")
            .primary()
            .h(px(30.0))
            .label(pw_i18n::t("home.note.folder.move"))
            .accessibility_label(pw_i18n::t("home.note.folder.move"))
            .on_click(move |_, _, cx| {
                submit_model.update(cx, |model, cx| {
                    match surface {
                        NoteTreeSurface::Home => {
                            let _ = model.app.home_submit_note_move();
                        }
                        NoteTreeSurface::Panel => {
                            let _ = model.app.notes_panel_submit_move();
                        }
                    }
                    cx.notify();
                });
            })
            .into_any_element();
        let cancel_model = self.model.clone();
        let cancel = Button::new("pw-note-move-cancel")
            .ghost()
            .h(px(30.0))
            .label(pw_i18n::t("modal.cancel"))
            .accessibility_label(pw_i18n::t("modal.cancel"))
            .on_click(move |_, _, cx| {
                cancel_model.update(cx, |model, cx| {
                    match surface {
                        NoteTreeSurface::Home => model.app.home_cancel_note_move(),
                        NoteTreeSurface::Panel => model.app.notes_panel_cancel_move(),
                    }
                    cx.notify();
                });
            })
            .into_any_element();
        let mut bar = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(cx.theme().muted_foreground)
                    .child(pw_i18n::t_args(
                        "home.note.folder.move_label",
                        &[("name", &moving.title)],
                    )),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(200.0))
                    .child(Input::new(&self.note_move_input).into_any_element()),
            )
            .child(submit)
            .child(cancel);
        if let Some(error) = &moving.error {
            bar = bar.child(
                div()
                    .text_size(px(11.0))
                    .text_color(cx.theme().danger)
                    .child(error.clone()),
            );
        }
        bar.into_any_element()
    }

    /// The notes as one card of rows, folders included, with a column head.
    fn note_tree_list(
        &self,
        snapshot: &NoteTreeSnapshot,
        handler: &FileActionHandler,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let prefix = snapshot.surface.prefix();
        let columns = matches!(snapshot.surface, NoteTreeSurface::Home);
        let head = columns.then(|| {
            file_head(
                FileActions::MENU_AND_MOVE,
                true,
                (
                    pw_i18n::t("media.column.preview"),
                    pw_i18n::t("home.note.column.name"),
                    pw_i18n::t("media.column.kind"),
                    pw_i18n::t("home.note.column.changed"),
                ),
                cx,
            )
        });
        let mut rows = Vec::new();
        for (row_index, row) in snapshot.rows.iter().enumerate() {
            let selected = row_index == snapshot.selection;
            match row {
                NoteRow::Folder { path, count, .. } => {
                    rows.push(self.note_folder_row(
                        path, *count, row_index, selected, snapshot, handler, columns, cx,
                    ));
                }
                NoteRow::Note { index, .. } => {
                    let Some(note) = snapshot.notes.get(*index) else {
                        continue;
                    };
                    rows.push(self.note_row_view(
                        note, *index, row_index, selected, snapshot, handler, columns, cx,
                    ));
                }
            }
        }
        file_list(prefix, head, rows, cx)
    }

    /// One folder row: the shared anatomy, with the folder's count as its
    /// changed value and the same `…` the notes and the campaign rail carry.
    #[allow(clippy::too_many_arguments)]
    fn note_folder_row(
        &self,
        path: &str,
        count: usize,
        row_index: usize,
        selected: bool,
        snapshot: &NoteTreeSnapshot,
        handler: &FileActionHandler,
        columns: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let prefix = snapshot.surface.prefix();
        let label = path.rsplit('/').next().unwrap_or(path).to_string();
        let count_text = pw_i18n::tn("home.note.folder.count", count as u64, &[]);
        let drop_border = cx.theme().primary;
        let drop_folder = path.to_string();
        let surface = snapshot.surface;
        let lead = div()
            .w(px(44.0))
            .h(px(32.0))
            .flex_shrink_0()
            .rounded(px(4.0))
            .bg(cx.theme().muted)
            .flex()
            .items_center()
            .justify_center()
            .child(
                Icon::default()
                    .path("icons/folder.svg")
                    .w(px(16.0))
                    .h(px(16.0))
                    .text_color(cx.theme().muted_foreground),
            )
            .into_any_element();
        let row = file_row(
            prefix,
            FileRowView {
                index: row_index,
                label: label.clone(),
                kind: pw_i18n::t("home.note.kind.folder").to_string(),
                date: count_text.clone(),
                detail: format!("{} · {}", pw_i18n::t("home.note.kind.folder"), count_text),
                aria_label: pw_i18n::t_args(
                    "home.note.folder.label",
                    &[("name", &label), ("count", &count_text)],
                ),
                lead,
                actions: FileActions::MENU_IN_MOVE_SLOT,
            },
            selected,
            row_index == 0,
            columns,
            handler,
            cx,
        );
        let model = self.model.clone();
        row.drag_over::<NoteDrag>(move |style, _, _, _| style.border_color(drop_border))
            .on_drop::<NoteDrag>(move |drag, _, cx| {
                let folder = drop_folder.clone();
                model.update(cx, |model, cx| {
                    match surface {
                        NoteTreeSurface::Home => {
                            let _ = model
                                .app
                                .home_move_note_to_folder(&drag.relative_path, Some(&folder));
                        }
                        NoteTreeSurface::Panel => {
                            let _ = model.app.notes_panel_move_note_to_folder(
                                &drag.relative_path,
                                Some(&folder),
                            );
                        }
                    }
                    cx.notify();
                });
            })
            .into_any_element()
    }

    /// One note row, with the note's date as its changed value.
    #[allow(clippy::too_many_arguments)]
    fn note_row_view(
        &self,
        note: &NoteLine,
        note_index: usize,
        row_index: usize,
        selected: bool,
        snapshot: &NoteTreeSnapshot,
        handler: &FileActionHandler,
        columns: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let prefix = snapshot.surface.prefix();
        let lead = div()
            .w(px(44.0))
            .h(px(32.0))
            .flex_shrink_0()
            .rounded(px(4.0))
            .bg(cx.theme().muted)
            .flex()
            .items_center()
            .justify_center()
            .child(
                Icon::default()
                    .path("icons/notebook-text.svg")
                    .w(px(15.0))
                    .h(px(15.0))
                    .text_color(cx.theme().muted_foreground),
            )
            .into_any_element();
        let row = file_row(
            prefix,
            FileRowView {
                index: row_index,
                label: note.title.clone(),
                kind: pw_i18n::t("home.note.kind.note").to_string(),
                date: note.date.clone(),
                detail: format!("{} · {}", pw_i18n::t("home.note.kind.note"), note.date),
                aria_label: pw_i18n::t_args(
                    "home.note.row.label",
                    &[("name", &note.title), ("date", &note.date)],
                ),
                lead,
                actions: FileActions::MENU_AND_MOVE,
            },
            selected,
            row_index == 0,
            columns,
            handler,
            cx,
        );
        let _ = note_index;
        row.on_drag(
            NoteDrag {
                relative_path: note.relative_path.clone(),
                title: note.title.clone(),
            },
            |drag, _, _, cx| {
                cx.new(|_| NoteDragPreview {
                    title: drag.title.clone(),
                })
            },
        )
        .into_any_element()
    }

    /// The notes and their folders as preview tiles, in the list's order.
    fn note_tree_grid(
        &self,
        snapshot: &NoteTreeSnapshot,
        handler: &FileActionHandler,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let prefix = snapshot.surface.prefix();
        let available = match snapshot.surface {
            NoteTreeSurface::Home => home_grid_width(self.model.read(cx).last_logical.0),
            NoteTreeSurface::Panel => panel_grid_width(),
        };
        let metrics = grid_metrics(available, FILE_GRID_MIN_TILE);
        let mut tiles = Vec::new();
        for (row_index, row) in snapshot.rows.iter().enumerate() {
            let selected = row_index == snapshot.selection;
            match row {
                NoteRow::Folder { path, count, .. } => {
                    tiles.push(self.note_folder_tile(
                        path,
                        *count,
                        row_index,
                        selected,
                        snapshot,
                        handler,
                        metrics.tile_width,
                        cx,
                    ));
                }
                NoteRow::Note { index, .. } => {
                    let Some(note) = snapshot.notes.get(*index) else {
                        continue;
                    };
                    tiles.push(self.note_tile(
                        note,
                        row_index,
                        selected,
                        snapshot,
                        handler,
                        metrics.tile_width,
                        cx,
                    ));
                }
            }
        }
        file_grid(prefix, tiles, metrics.tile_width, metrics.columns, cx)
    }

    /// One folder tile: the shared frame with a folder page and its count.
    #[allow(clippy::too_many_arguments)]
    fn note_folder_tile(
        &self,
        path: &str,
        count: usize,
        row_index: usize,
        selected: bool,
        snapshot: &NoteTreeSnapshot,
        handler: &FileActionHandler,
        width: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let prefix = snapshot.surface.prefix();
        let label = path.rsplit('/').next().unwrap_or(path).to_string();
        let count_text = pw_i18n::tn("home.note.folder.count", count as u64, &[]);
        let lead = div()
            .w_full()
            .h_full()
            .bg(cx.theme().background)
            .border_1()
            .border_color(cx.theme().border)
            .rounded(px(7.0))
            .flex()
            .items_center()
            .justify_center()
            .child(
                Icon::default()
                    .path("icons/folder.svg")
                    .w(px(28.0))
                    .h(px(28.0))
                    .text_color(if selected {
                        cx.theme().primary
                    } else {
                        cx.theme().muted_foreground
                    }),
            )
            .into_any_element();
        let foot = div()
            .flex()
            .items_center()
            .gap(px(5.0))
            .child(
                Icon::default()
                    .path("icons/chevron-right.svg")
                    .w(px(12.0))
                    .h(px(12.0))
                    .text_color(cx.theme().muted_foreground),
            )
            .child(
                div()
                    .text_size(px(10.0))
                    .text_color(cx.theme().muted_foreground)
                    .child(count_text.clone()),
            )
            .into_any_element();
        let tile = file_tile(
            prefix,
            FileTileView {
                index: row_index,
                label: label.clone(),
                detail: pw_i18n::t("home.note.kind.folder").to_string(),
                aria_label: pw_i18n::t_args(
                    "home.note.folder.label",
                    &[("name", &label), ("count", &count_text)],
                ),
                lead,
                foot,
                actions: FileActions::MENU_IN_MOVE_SLOT,
            },
            width,
            selected,
            handler,
            cx,
        );
        let drop_model = self.model.clone();
        let drop_folder = path.to_string();
        let drop_border = cx.theme().primary;
        let surface = snapshot.surface;
        tile.drag_over::<NoteDrag>(move |style, _, _, _| style.border_color(drop_border))
            .on_drop::<NoteDrag>(move |drag, _, cx| {
                let folder = drop_folder.clone();
                drop_model.update(cx, |model, cx| {
                    match surface {
                        NoteTreeSurface::Home => {
                            let _ = model
                                .app
                                .home_move_note_to_folder(&drag.relative_path, Some(&folder));
                        }
                        NoteTreeSurface::Panel => {
                            let _ = model.app.notes_panel_move_note_to_folder(
                                &drag.relative_path,
                                Some(&folder),
                            );
                        }
                    }
                    cx.notify();
                });
            })
            .into_any_element()
    }

    /// One preview card: the shared frame with the note's excerpt page.
    #[allow(clippy::too_many_arguments)]
    fn note_tile(
        &self,
        note: &NoteLine,
        row_index: usize,
        selected: bool,
        snapshot: &NoteTreeSnapshot,
        handler: &FileActionHandler,
        width: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let prefix = snapshot.surface.prefix();
        let lead = div()
            .w_full()
            .h_full()
            .bg(cx.theme().background)
            .border_1()
            .border_color(cx.theme().border)
            .rounded(px(7.0))
            .p(px(10.0))
            .flex()
            .flex_col()
            .child(
                div()
                    .text_size(px(11.0))
                    .line_height(relative(1.35))
                    .text_color(cx.theme().muted_foreground)
                    .line_clamp(4)
                    .child(note.excerpt.clone()),
            )
            .into_any_element();
        let foot = div()
            .flex()
            .items_center()
            .gap(px(5.0))
            .child(
                Icon::default()
                    .path("icons/notebook-text.svg")
                    .w(px(12.0))
                    .h(px(12.0))
                    .text_color(cx.theme().muted_foreground),
            )
            .child(
                div()
                    .text_size(px(10.0))
                    .text_color(cx.theme().muted_foreground)
                    .child(note.date.clone()),
            )
            .into_any_element();
        let tile = file_tile(
            prefix,
            FileTileView {
                index: row_index,
                label: note.title.clone(),
                detail: pw_i18n::t("home.note.kind.note").to_string(),
                aria_label: pw_i18n::t_args(
                    "home.note.row.label",
                    &[("name", &note.title), ("date", &note.date)],
                ),
                lead,
                foot,
                actions: FileActions::MENU_AND_MOVE,
            },
            width,
            selected,
            handler,
            cx,
        );
        tile.on_drag(
            NoteDrag {
                relative_path: note.relative_path.clone(),
                title: note.title.clone(),
            },
            |drag, _, _, cx| {
                cx.new(|_| NoteDragPreview {
                    title: drag.title.clone(),
                })
            },
        )
        .into_any_element()
    }
}

/// The path under the root, one segment per breadcrumb.
pub(crate) fn folder_segments(folder: Option<&str>) -> Vec<String> {
    folder
        .unwrap_or_default()
        .split('/')
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect()
}

/// The New folder control both hosts draw.
pub(crate) fn note_new_folder_button(
    surface: NoteTreeSurface,
    model: Entity<Model>,
    compact: bool,
    focus: FocusHandle,
) -> AnyElement {
    let handler = note_tree_handler(surface, model, focus);
    new_folder_button(surface.prefix(), compact, &handler)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn both_surfaces_draw_the_one_tree_component() {
        assert_eq!(
            NoteTreeSurface::Home.tree_selector(),
            NoteTreeSurface::Panel.tree_selector(),
            "the tab and the panel name the same tree, not two copies"
        );
        let selectors: std::collections::BTreeSet<_> = NoteTreeSurface::ALL
            .into_iter()
            .map(NoteTreeSurface::tree_selector)
            .collect();
        assert_eq!(selectors.len(), 1);
        assert_eq!(
            NoteTreeSurface::ALL.len(),
            2,
            "every host that draws a notes tree is in the list"
        );
    }

    #[::core::prelude::v1::test]
    fn a_path_becomes_one_crumb_per_folder() {
        assert_eq!(folder_segments(None), Vec::<String>::new());
        assert_eq!(
            folder_segments(Some("lore/npcs")),
            vec!["lore".to_string(), "npcs".to_string()]
        );
    }
}
