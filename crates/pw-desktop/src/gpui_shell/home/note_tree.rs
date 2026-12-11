//! The campaign's notes tree, drawn the same way on both surfaces.
//!
//! The Notes tab and the map's Notes panel are two host screens around one
//! component: this module owns the breadcrumb, the rows, the folder field,
//! the internal path picker, folding, dragging and the list/grid choice.
//! [`NoteTreeSurface`] says which host owns the session, so the tree calls the
//! tab's actions on the start screen and the panel's in the editor; nothing
//! else differs.
//!
//! Keeping one component is deliberate. A file manager is a set of small
//! behaviours that only work together — a folder header that folds and is a
//! drop target, a row that is a drag source and a menu anchor, a path field
//! that moves the note it names — and a second copy would drift on the first
//! fix.

use super::note_surface::note_updated;
use super::*;
use crate::{NoteMove, NoteRow, NoteView};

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

    /// The width the trailing controls reserve after the changed column.
    ///
    /// Both hosts draw the same pair, the `…` menu and the move control, so
    /// every row — a folder's pair as much as a note's — reserves the same
    /// width and the changed column ends on one line in the head, the folders
    /// and the notes. A 380 px sheet is wide enough for the two 24 px
    /// controls; the panel therefore keeps the tab's controls rather than a
    /// second, narrower row.
    fn actions_width(self) -> f32 {
        NOTE_ACTION + ROW_GAP + NOTE_ACTION
    }
}

/// The changed column, the trailing control slot and the row's gap.
const NOTE_CHANGED: f32 = 96.0;
const NOTE_ACTION: f32 = 24.0;
const ROW_GAP: f32 = 8.0;

/// The 2 px primary rule a selected row carries, in the row's left slot.
///
/// The slot is drawn on every row — transparent when the row is not the
/// selected one — and the row's left padding starts after it, so a click
/// moves neither the chevron nor the note icon. A rule drawn as a border
/// instead took the row's own divider colour with it and pulled the row's
/// contents two pixels right, which is what made a selected row look broken.
fn note_selection_rule(selected: bool, theme: &Theme) -> AnyElement {
    div()
        .debug_selector(|| "pw-note-selection-rule".into())
        .w(px(2.0))
        .h_full()
        .flex_shrink_0()
        .bg(if selected {
            theme.primary
        } else {
            gpui_kit::transparent_black()
        })
        .into_any_element()
}

/// Everything the tree draws, read once per frame by its host.
pub(crate) struct NoteTreeSnapshot {
    pub(crate) surface: NoteTreeSurface,
    pub(crate) rows: Vec<NoteRow>,
    pub(crate) notes: Vec<NoteLine>,
    pub(crate) collapsed: Vec<String>,
    pub(crate) selection: usize,
    pub(crate) moving: Option<NoteMove>,
    pub(crate) new_folder: Option<String>,
    pub(crate) folder_error: Option<String>,
    pub(crate) errors: usize,
    pub(crate) view: NoteView,
    /// How many presses a note opens on, from the Notes preferences.
    pub(crate) open: crate::NoteOpen,
    /// `Some` pins the tree to that height with its own scroll, for a panel
    /// that also has a region above it; `None` lets it fill its column.
    pub(crate) tree_height: Option<f32>,
}

impl NoteTreeSnapshot {
    /// The folder the highlighted row lives in, for the breadcrumb.
    fn folder_of_selection(&self) -> String {
        match self.rows.get(self.selection) {
            Some(NoteRow::Folder { path, .. }) => path.clone(),
            Some(NoteRow::Note { index, .. }) => self
                .notes
                .get(*index)
                .map(|note| {
                    note.relative_path
                        .rsplit_once('/')
                        .map(|(folder, _)| folder.to_string())
                        .unwrap_or_default()
                })
                .unwrap_or_default(),
            None => String::new(),
        }
    }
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

impl DmView {
    /// The notes tree: breadcrumb, the open fields, and the list or grid.
    pub(crate) fn note_tree(
        &self,
        snapshot: &NoteTreeSnapshot,
        scroll: &ScrollHandle,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let surface = snapshot.surface;
        let mut list = div()
            .id(format!(
                "{}-scroll-{:?}",
                snapshot.surface.tree_selector(),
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
        let body = match snapshot.view {
            NoteView::List => self.note_tree_list(snapshot, cx),
            NoteView::Grid => self.note_tree_grid(snapshot, cx),
        };
        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .flex_1()
            .min_h_0()
            .child(self.note_tree_breadcrumb(snapshot, cx))
            .child(list.child(body))
            .into_any_element()
    }

    /// The path of the highlighted row: `Notes / lore / npcs`.
    pub(crate) fn note_tree_breadcrumb(
        &self,
        snapshot: &NoteTreeSnapshot,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let folder = snapshot.folder_of_selection();
        let mut trail = div()
            .id(format!("pw-note-breadcrumb-{:?}", snapshot.surface))
            .flex()
            .items_center()
            .gap(px(5.0))
            .h(px(26.0))
            .debug_selector(|| "pw-note-breadcrumb".into())
            .role(gpui_kit::Role::Navigation)
            .aria_label(pw_i18n::t("home.note.breadcrumb.label"))
            .child(
                Icon::default()
                    .path("icons/notebook-text.svg")
                    .w(px(13.0))
                    .h(px(13.0))
                    .text_color(cx.theme().muted_foreground),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(cx.theme().foreground)
                    .child(pw_i18n::t("home.section.notes")),
            );
        for segment in folder.split('/').filter(|part| !part.is_empty()) {
            trail = trail
                .child(
                    Icon::default()
                        .path("icons/chevron-right.svg")
                        .w(px(11.0))
                        .h(px(11.0))
                        .text_color(cx.theme().muted_foreground),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(cx.theme().muted_foreground)
                        .child(segment.to_string()),
                );
        }
        trail.into_any_element()
    }

    /// The list/grid pair beside the Notes tab's New note control.
    pub(crate) fn note_tree_view_toggle(
        &self,
        view: NoteView,
        surface: NoteTreeSurface,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut group = div()
            .id(format!("pw-note-view-{surface:?}"))
            .flex()
            .items_center()
            .gap(px(2.0))
            .p(px(2.0))
            .rounded(px(8.0))
            .bg(cx.theme().popover)
            .border_1()
            .border_color(cx.theme().border)
            .role(gpui_kit::Role::TabList)
            .aria_label(pw_i18n::t("home.note.view.label"));
        for (choice, icon, key) in [
            (NoteView::List, "icons/list.svg", "home.note.view.list"),
            (
                NoteView::Grid,
                "icons/layout-grid.svg",
                "home.note.view.grid",
            ),
        ] {
            let selected = view == choice;
            let model = self.model.clone();
            let focus = self.focus.clone();
            let label = pw_i18n::t(key);
            group = group.child(
                div()
                    .id(format!("pw-note-view-{choice:?}-{surface:?}"))
                    .w(px(28.0))
                    .h(px(28.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.0))
                    .when(selected, |slot| slot.bg(cx.theme().muted))
                    .cursor_pointer()
                    .role(gpui_kit::Role::Tab)
                    .aria_selected(selected)
                    .aria_label(label)
                    .on_click(move |_, window, cx| {
                        model.update(cx, |model, cx| {
                            match surface {
                                NoteTreeSurface::Home => {
                                    if let Some(home) = model.app.home_mut() {
                                        home.set_note_view(choice);
                                    }
                                }
                                NoteTreeSurface::Panel => {
                                    model.app.notes_panel.view = choice;
                                }
                            }
                            cx.notify();
                        });
                        window.focus(&focus, cx);
                    })
                    .child(
                        Icon::default()
                            .path(icon)
                            .w(px(15.0))
                            .h(px(15.0))
                            .text_color(if selected {
                                cx.theme().primary
                            } else {
                                cx.theme().muted_foreground
                            }),
                    ),
            );
        }
        group.into_any_element()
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

    /// One folder row: the selection rule, chevron, folder icon, name, count,
    /// and the `…` menu. It is the file manager's folder line, not a map
    /// group.
    ///
    /// The tab carries the same `…` the notes and the campaign rail carry, so
    /// a folder's Rename and Delete are in one menu instead of a lone trash
    /// button beside the name. The map's panel keeps its single trash control:
    /// its narrow tree has no menu host, and the panel is about reading.
    fn note_tree_folder_row(
        &self,
        path: &str,
        depth: usize,
        count: usize,
        snapshot: &NoteTreeSnapshot,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let surface = snapshot.surface;
        let collapsed = snapshot.collapsed.iter().any(|folder| folder == path);
        let label = path.rsplit('/').next().unwrap_or(path).to_string();
        let select_model = self.model.clone();
        let toggle_path = path.to_string();
        let menu_model = self.model.clone();
        let right_model = self.model.clone();
        let right_path = path.to_string();
        let drop_folder = Some(path.to_string());
        let drop_model = self.model.clone();
        let drop_border = theme.primary;
        let row_index = snapshot
            .rows
            .iter()
            .position(
                |row| matches!(row, NoteRow::Folder { path: candidate, .. } if candidate == path),
            )
            .unwrap_or(0);
        let selected = row_index == snapshot.selection;
        let mut row = div()
            .id(format!("pw-note-folder-{surface:?}-{path}"))
            .h(px(36.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(8.0))
            .pl(px(depth as f32 * 14.0))
            .pr(px(8.0))
            .border_b_1()
            .border_color(theme.border)
            .when(selected, |row| row.bg(theme.muted))
            .when(selected, |row| row.aria_active_descendant())
            .cursor_pointer()
            .role(gpui_kit::Role::Button)
            .aria_label(pw_i18n::t_args(
                "home.note.folder.toggle",
                &[("name", &label)],
            ))
            .aria_expanded(!collapsed)
            .on_click(move |_, _, cx| {
                let path = toggle_path.clone();
                select_model.update(cx, |model, cx| {
                    match surface {
                        NoteTreeSurface::Home => {
                            model.app.home_select_note_row(row_index);
                            model.app.home_toggle_note_folder(&path);
                        }
                        NoteTreeSurface::Panel => {
                            model.app.notes_panel_select_row(row_index);
                            model.app.notes_panel_toggle_folder(&path);
                        }
                    }
                    cx.notify();
                });
            });
        // A right-click on the row is the row's own menu, at the pointer, on
        // both hosts.
        row = row.on_mouse_down(MouseButton::Right, move |event, _, cx| {
            cx.stop_propagation();
            let at = (event.position.x.as_f32(), event.position.y.as_f32());
            let path = right_path.clone();
            right_model.update(cx, |model, cx| {
                let row = match surface {
                    NoteTreeSurface::Home => model
                        .app
                        .home()
                        .map(|home| home.note_rows())
                        .and_then(|rows| {
                            rows.iter().position(|line| {
                                matches!(line, crate::NoteRow::Folder { path: candidate, .. } if candidate == &path)
                            })
                        }),
                    NoteTreeSurface::Panel => model
                        .app
                        .notes_panel
                        .rows
                        .iter()
                        .position(|line| {
                            matches!(line, crate::NoteRow::Folder { path: candidate, .. } if candidate == &path)
                        }),
                }
                .unwrap_or(0);
                match surface {
                    NoteTreeSurface::Home => {
                        model.app.home_open_folder_menu_at(row, at);
                    }
                    NoteTreeSurface::Panel => {
                        model.app.notes_panel_open_folder_menu_at(row, at);
                    }
                }
                cx.notify();
            });
        });
        row = row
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
        // The rule's slot is in every row, empty unless selected, so the
        // chevron sits where it sat before the click.
        row = row.child(note_selection_rule(selected, &theme));
        row = row
            .child(
                Icon::default()
                    .path(if collapsed {
                        "icons/chevron-right.svg"
                    } else {
                        "icons/chevron-down.svg"
                    })
                    .w(px(14.0))
                    .h(px(14.0))
                    .text_color(theme.muted_foreground),
            )
            .child(
                Icon::default()
                    .path("icons/folder.svg")
                    .w(px(15.0))
                    .h(px(15.0))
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
                    .child(label.clone()),
            )
            .child(
                div()
                    .w(px(NOTE_CHANGED))
                    .flex_shrink_0()
                    .text_right()
                    .text_size(px(11.0))
                    .text_color(theme.muted_foreground)
                    .child(pw_i18n::tn("home.note.folder.count", count as u64, &[])),
            );
        // A folder's options sit in the slot the notes' trailing controls
        // occupy, so its count and their dates end on the same line. Both
        // hosts draw the same `…`: the menu is the one place a folder's
        // rename and delete live, and the deletion asks first.
        let options: AnyElement = Button::new(format!("pw-note-folder-more-{surface:?}-{path}"))
            .ghost()
            .w(px(NOTE_ACTION))
            .h(px(NOTE_ACTION))
            .tab_stop(false)
            .when(selected, |button| button.bg(theme.popover))
            .icon(
                Icon::default()
                    .path("icons/ellipsis.svg")
                    .w(px(13.0))
                    .h(px(13.0))
                    .text_color(theme.muted_foreground),
            )
            .tooltip(pw_i18n::t_args("home.more_actions", &[("name", &label)]))
            .accessibility_label(pw_i18n::t_args("home.more_actions", &[("name", &label)]))
            .on_click(move |event, _, cx| {
                cx.stop_propagation();
                let at = event.position();
                let at = (at.x.as_f32(), at.y.as_f32());
                menu_model.update(cx, |model, cx| {
                    match surface {
                        NoteTreeSurface::Home => {
                            model.app.home_open_folder_menu_at(row_index, at);
                        }
                        NoteTreeSurface::Panel => {
                            model.app.notes_panel_open_folder_menu_at(row_index, at);
                        }
                    }
                    cx.notify();
                });
            })
            .into_any_element();
        row = row.child(
            div()
                .w(px(surface.actions_width()))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_end()
                .gap(px(ROW_GAP))
                .child(
                    // A folder's row keeps the move control's place empty:
                    // the folder is the drop target, not a draggable note.
                    div().w(px(NOTE_ACTION)).h(px(NOTE_ACTION)),
                )
                .child(options),
        );
        row.into_any_element()
    }

    /// One note row in the list: the name in the name column and the
    /// changed date in the changed column, the way a file manager reads.
    fn note_tree_note_row(
        &self,
        index: usize,
        note: &NoteLine,
        depth: usize,
        row_index: usize,
        snapshot: &NoteTreeSnapshot,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let surface = snapshot.surface;
        let selected = row_index == snapshot.selection;
        let open = snapshot.open;
        let select_model = self.model.clone();
        let menu_model = self.model.clone();
        let right_model = self.model.clone();
        let move_model = self.model.clone();
        let drag = NoteDrag {
            relative_path: note.relative_path.clone(),
            title: note.title.clone(),
        };
        let mut row = div()
            .id(format!("pw-note-{surface:?}-{index}"))
            .h(px(36.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .pl(px(depth as f32 * 14.0))
            .pr(px(8.0))
            .border_b_1()
            .border_color(cx.theme().border)
            .when(selected, |row| row.bg(cx.theme().muted))
            .when(selected, |row| row.aria_active_descendant())
            .cursor_pointer()
            .role(gpui_kit::Role::ListItem)
            .aria_label(pw_i18n::t_args(
                "home.note.row.label",
                &[("name", &note.title), ("date", &note.date)],
            ))
            .on_drag(drag, |drag, _, _, cx| {
                cx.new(|_| NoteDragPreview {
                    title: drag.title.clone(),
                })
            })
            .on_click(move |event, _, cx| {
                let open = open.opens_on(event.click_count());
                select_model.update(cx, |model, cx| {
                    match surface {
                        NoteTreeSurface::Home => {
                            model.app.home_select_note_row(row_index);
                            if open {
                                let _ = model.app.home_open_note(index);
                            }
                        }
                        NoteTreeSurface::Panel => {
                            model.app.notes_panel_select_row(row_index);
                            if open {
                                open_panel_note(model, index, cx);
                            }
                        }
                    }
                    cx.notify();
                });
            });
        row = row.on_mouse_down(MouseButton::Right, move |event, _, cx| {
            cx.stop_propagation();
            let at = (event.position.x.as_f32(), event.position.y.as_f32());
            right_model.update(cx, |model, cx| {
                match surface {
                    NoteTreeSurface::Home => {
                        model.app.home_open_note_menu_at(index, at);
                    }
                    NoteTreeSurface::Panel => {
                        model.app.notes_panel_open_note_menu_at(index, at);
                    }
                }
                cx.notify();
            });
        });
        row = row
            .child(note_selection_rule(selected, cx.theme()))
            .child(
                Icon::default()
                    .path("icons/notebook-text.svg")
                    .w(px(15.0))
                    .h(px(15.0))
                    .text_color(cx.theme().muted_foreground),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(cx.theme().foreground)
                    .truncate()
                    .child(note.title.clone()),
            )
            .child(
                div()
                    .w(px(NOTE_CHANGED))
                    .flex_shrink_0()
                    .text_right()
                    .text_size(px(11.0))
                    .text_color(cx.theme().muted_foreground)
                    .child(note.date.clone()),
            );
        let menu = Button::new(format!("pw-note-more-{surface:?}-{index}"))
            .ghost()
            .w(px(NOTE_ACTION))
            .h(px(NOTE_ACTION))
            .tab_stop(false)
            .when(selected, |button| button.bg(cx.theme().popover))
            .icon(
                Icon::default()
                    .path("icons/ellipsis.svg")
                    .w(px(13.0))
                    .h(px(13.0))
                    .text_color(cx.theme().muted_foreground),
            )
            .tooltip(pw_i18n::t_args(
                "home.more_actions",
                &[("name", &note.title)],
            ))
            .accessibility_label(pw_i18n::t_args(
                "home.more_actions",
                &[("name", &note.title)],
            ))
            .on_click(move |event, _, cx| {
                cx.stop_propagation();
                let at = event.position();
                let at = (at.x.as_f32(), at.y.as_f32());
                menu_model.update(cx, |model, cx| {
                    match surface {
                        NoteTreeSurface::Home => {
                            model.app.home_open_note_menu_at(index, at);
                        }
                        NoteTreeSurface::Panel => {
                            model.app.notes_panel_open_note_menu_at(index, at);
                        }
                    }
                    cx.notify();
                });
            })
            .into_any_element();
        let move_note = Button::new(format!("pw-note-move-{surface:?}-{index}"))
            .ghost()
            .w(px(NOTE_ACTION))
            .h(px(NOTE_ACTION))
            .tab_stop(false)
            .when(selected, |button| button.bg(cx.theme().popover))
            .icon(
                Icon::default()
                    .path("icons/folder-input.svg")
                    .w(px(13.0))
                    .h(px(13.0))
                    .text_color(cx.theme().muted_foreground),
            )
            .tooltip(pw_i18n::t("home.note.folder.move.tooltip"))
            .accessibility_label(pw_i18n::t("home.note.folder.move.tooltip"))
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                move_model.update(cx, |model, cx| {
                    match surface {
                        NoteTreeSurface::Home => model.app.home_begin_note_move_for(index),
                        NoteTreeSurface::Panel => model.app.notes_panel_begin_move(index),
                    }
                    cx.notify();
                });
            })
            .into_any_element();
        // The changed column ends where it does in every row: the actions
        // live in their own fixed slot whether a note has one control or two.
        let mut actions = div()
            .w(px(surface.actions_width()))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_end()
            .gap(px(ROW_GAP));
        actions = actions.child(menu);
        row = row.child(actions.child(move_note));
        row.into_any_element()
    }

    /// The notes as one card of rows, folders included, with a column head.
    fn note_tree_list(&self, snapshot: &NoteTreeSnapshot, cx: &mut Context<Self>) -> AnyElement {
        let head = div()
            .h(px(30.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .pl(px(10.0))
            .pr(px(8.0))
            .border_b_1()
            .border_color(cx.theme().border)
            .child(div().w(px(15.0)))
            .child(
                div()
                    .flex_1()
                    .text_size(px(11.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(cx.theme().muted_foreground)
                    .child(pw_i18n::t("home.note.column.name")),
            )
            .child(
                div()
                    .w(px(NOTE_CHANGED))
                    .flex_shrink_0()
                    .text_right()
                    .text_size(px(11.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(cx.theme().muted_foreground)
                    .child(pw_i18n::t("home.note.column.changed")),
            )
            .child(
                div()
                    .w(px(snapshot.surface.actions_width()))
                    .flex_shrink_0(),
            );
        let mut card = div()
            .id(format!("pw-note-list-{:?}", snapshot.surface))
            .w_full()
            .max_w(px(720.0))
            .rounded(px(12.0))
            .bg(cx.theme().popover)
            .border_1()
            .border_color(cx.theme().border)
            .shadow_sm()
            .overflow_hidden()
            .role(gpui_kit::Role::List)
            .aria_label(pw_i18n::t("home.section.notes"))
            .child(head);
        for (row_index, row) in snapshot.rows.iter().enumerate() {
            match row {
                NoteRow::Folder { path, depth, count } => {
                    card =
                        card.child(self.note_tree_folder_row(path, *depth, *count, snapshot, cx));
                }
                NoteRow::Note { index, depth } => {
                    let Some(note) = snapshot.notes.get(*index) else {
                        continue;
                    };
                    card = card.child(
                        self.note_tree_note_row(*index, note, *depth, row_index, snapshot, cx),
                    );
                }
            }
        }
        card.into_any_element()
    }

    /// The notes and their folders as preview tiles, in the list's order.
    ///
    /// Folders used to be full-width headers here, so the grid had no folder
    /// to click and no count to read. They are tiles now, in the same flat
    /// order the list draws — folders first at every level, then the notes of
    /// that level — so the two views say the same thing in the same order.
    fn note_tree_grid(&self, snapshot: &NoteTreeSnapshot, cx: &mut Context<Self>) -> AnyElement {
        let mut grid = div()
            .id(format!("pw-note-grid-{:?}", snapshot.surface))
            .w_full()
            .flex()
            .flex_wrap()
            .gap(px(12.0))
            .role(gpui_kit::Role::List)
            .aria_label(pw_i18n::t("home.section.notes"));
        for (row_index, row) in snapshot.rows.iter().enumerate() {
            let selected = row_index == snapshot.selection;
            match row {
                NoteRow::Folder { path, depth, count } => {
                    grid = grid.child(self.note_tree_folder_card(
                        row_index, path, *depth, *count, selected, snapshot, cx,
                    ));
                }
                NoteRow::Note { index, .. } => {
                    let Some(note) = snapshot.notes.get(*index) else {
                        continue;
                    };
                    grid = grid.child(self.note_tree_card(
                        *index,
                        note,
                        selected,
                        snapshot.open,
                        snapshot.surface,
                        cx,
                    ));
                }
            }
        }
        grid.into_any_element()
    }

    /// One folder tile: a page like a note card, with the folder's name, the
    /// place it sits in, its note count and its `…` menu.
    ///
    /// It selects and folds exactly as the folder's row does, and it is a
    /// drop target for a dragged note, so the grid is not a second, weaker
    /// way to use the tree.
    #[allow(clippy::too_many_arguments)]
    fn note_tree_folder_card(
        &self,
        row_index: usize,
        path: &str,
        depth: usize,
        count: usize,
        selected: bool,
        snapshot: &NoteTreeSnapshot,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let surface = snapshot.surface;
        let collapsed = snapshot.collapsed.iter().any(|folder| folder == path);
        let label = path.rsplit('/').next().unwrap_or(path).to_string();
        let place = path
            .rsplit_once('/')
            .map(|(parent, _)| parent.to_string())
            .unwrap_or_default();
        let select_model = self.model.clone();
        let toggle_path = path.to_string();
        let menu_model = self.model.clone();
        let drop_folder = Some(path.to_string());
        let drop_model = self.model.clone();
        let drop_border = cx.theme().primary;
        let count_text = pw_i18n::tn("home.note.folder.count", count as u64, &[]);
        let mut card = div()
            .id(("pw-note-folder-card", row_index))
            .w(px(220.0))
            .h(px(160.0))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .rounded(px(10.0))
            .bg(cx.theme().popover)
            .border_1()
            .border_color(if selected {
                cx.theme().primary
            } else {
                cx.theme().border
            })
            .shadow_sm()
            .cursor_pointer()
            .role(gpui_kit::Role::ListItem)
            .aria_label(pw_i18n::t_args(
                "home.note.folder.label",
                &[("name", &label), ("count", &count_text)],
            ))
            .aria_expanded(!collapsed)
            .when(selected, |card| card.aria_active_descendant())
            .on_click(move |_, _, cx| {
                let path = toggle_path.clone();
                select_model.update(cx, |model, cx| {
                    match surface {
                        NoteTreeSurface::Home => {
                            model.app.home_select_note_row(row_index);
                            model.app.home_toggle_note_folder(&path);
                        }
                        NoteTreeSurface::Panel => {
                            model.app.notes_panel_select_row(row_index);
                            model.app.notes_panel_toggle_folder(&path);
                        }
                    }
                    cx.notify();
                });
            })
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
            })
            .child(
                div()
                    .flex_1()
                    .m(px(6.0))
                    .mb(px(0.0))
                    .min_h_0()
                    .rounded(px(7.0))
                    .bg(cx.theme().background)
                    .border_1()
                    .border_color(cx.theme().border)
                    .p(px(10.0))
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        Icon::default()
                            .path("icons/folder.svg")
                            .w(px(20.0))
                            .h(px(20.0))
                            .text_color(if selected {
                                cx.theme().primary
                            } else {
                                cx.theme().muted_foreground
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(cx.theme().foreground)
                            .truncate()
                            .child(label.clone()),
                    )
                    .when(depth > 0, |panel| {
                        panel.child(
                            div()
                                .text_size(px(11.0))
                                .text_color(cx.theme().muted_foreground)
                                .truncate()
                                .child(place.clone()),
                        )
                    }),
            );
        let mut foot = div()
            .h(px(28.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(6.0))
            .px(px(10.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .child(
                        Icon::default()
                            .path(if collapsed {
                                "icons/chevron-right.svg"
                            } else {
                                "icons/chevron-down.svg"
                            })
                            .w(px(12.0))
                            .h(px(12.0))
                            .text_color(cx.theme().muted_foreground),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(cx.theme().muted_foreground)
                            .child(count_text),
                    ),
            );
        // The tile carries the same `…` the row does, on both hosts.
        foot = foot.child(
            Button::new(format!("pw-note-folder-card-more-{surface:?}-{row_index}"))
                .ghost()
                .w(px(22.0))
                .h(px(22.0))
                .tab_stop(false)
                .icon(
                    Icon::default()
                        .path("icons/ellipsis.svg")
                        .w(px(12.0))
                        .h(px(12.0))
                        .text_color(cx.theme().muted_foreground),
                )
                .tooltip(pw_i18n::t_args("home.more_actions", &[("name", &label)]))
                .accessibility_label(pw_i18n::t_args("home.more_actions", &[("name", &label)]))
                .on_click(move |event, _, cx| {
                    cx.stop_propagation();
                    let at = event.position();
                    let at = (at.x.as_f32(), at.y.as_f32());
                    menu_model.update(cx, |model, cx| {
                        match surface {
                            NoteTreeSurface::Home => {
                                model.app.home_open_folder_menu_at(row_index, at);
                            }
                            NoteTreeSurface::Panel => {
                                model.app.notes_panel_open_folder_menu_at(row_index, at);
                            }
                        }
                        cx.notify();
                    });
                }),
        );
        card = card.child(foot);
        card.into_any_element()
    }

    /// One preview card.
    fn note_tree_card(
        &self,
        index: usize,
        note: &NoteLine,
        selected: bool,
        open: crate::NoteOpen,
        surface: NoteTreeSurface,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let select_model = self.model.clone();
        let menu_model = self.model.clone();
        let right_model = self.model.clone();
        let drag = NoteDrag {
            relative_path: note.relative_path.clone(),
            title: note.title.clone(),
        };
        div()
            .id(("pw-note-card", index))
            .w(px(220.0))
            .h(px(160.0))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .rounded(px(10.0))
            .bg(cx.theme().popover)
            .border_1()
            .border_color(if selected {
                cx.theme().primary
            } else {
                cx.theme().border
            })
            .shadow_sm()
            .cursor_pointer()
            .role(gpui_kit::Role::ListItem)
            .when(selected, |card| card.aria_active_descendant())
            .on_drag(drag, |drag, _, _, cx| {
                cx.new(|_| NoteDragPreview {
                    title: drag.title.clone(),
                })
            })
            .on_click(move |event, _, cx| {
                let opens_now = open.opens_on(event.click_count());
                select_model.update(cx, |model, cx| {
                    match surface {
                        NoteTreeSurface::Home => {
                            if opens_now {
                                let _ = model.app.home_open_note(index);
                            } else {
                                model.app.home_select_note_row(
                                    model
                                        .app
                                        .home()
                                        .and_then(|home| {
                                            home.note_rows().iter().position(|row| {
                                                matches!(row, crate::NoteRow::Note { index: candidate, .. } if *candidate == index)
                                            })
                                        })
                                        .unwrap_or(0),
                                );
                            }
                        }
                        NoteTreeSurface::Panel => {
                            model.app.notes_panel_select_note(index);
                            if opens_now {
                                open_panel_note(model, index, cx);
                            }
                        }
                    }
                    cx.notify();
                });
            })
            .on_mouse_down(MouseButton::Right, move |event, _, cx| {
                cx.stop_propagation();
                let at = (event.position.x.as_f32(), event.position.y.as_f32());
                right_model.update(cx, |model, cx| {
                    match surface {
                        NoteTreeSurface::Home => {
                            model.app.home_open_note_menu_at(index, at);
                        }
                        NoteTreeSurface::Panel => {
                            model.app.notes_panel_open_note_menu_at(index, at);
                        }
                    }
                    cx.notify();
                });
            })
            .child(
                div()
                    .flex_1()
                    .m(px(6.0))
                    .mb(px(0.0))
                    .min_h_0()
                    .rounded(px(7.0))
                    .bg(cx.theme().background)
                    .border_1()
                    .border_color(cx.theme().border)
                    .p(px(10.0))
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(cx.theme().foreground)
                            .truncate()
                            .child(note.title.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .line_height(relative(1.35))
                            .text_color(cx.theme().muted_foreground)
                            .line_clamp(4)
                            .child(note.excerpt.clone()),
                    ),
            )
            .child(
                div()
                    .h(px(28.0))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .px(px(10.0))
                    .child(
                        Icon::default()
                            .path("icons/notebook-text.svg")
                            .w(px(12.0))
                            .h(px(12.0))
                            .text_color(cx.theme().muted_foreground),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(cx.theme().muted_foreground)
                            .child(note.date.clone()),
                    )
                    .child(
                        Button::new(format!("pw-note-card-more-{surface:?}-{index}"))
                            .ghost()
                            .w(px(22.0))
                            .h(px(22.0))
                            .tab_stop(false)
                            .icon(
                                Icon::default()
                                    .path("icons/ellipsis.svg")
                                    .w(px(12.0))
                                    .h(px(12.0))
                                    .text_color(cx.theme().muted_foreground),
                            )
                            .tooltip(pw_i18n::t_args(
                                "home.more_actions",
                                &[("name", &note.title)],
                            ))
                            .accessibility_label(pw_i18n::t_args(
                                "home.more_actions",
                                &[("name", &note.title)],
                            ))
                            .on_click(move |event, _, cx| {
                                cx.stop_propagation();
                                let at = event.position();
                                let at = (at.x.as_f32(), at.y.as_f32());
                                menu_model.update(cx, |model, cx| {
                                    match surface {
                                        NoteTreeSurface::Home => {
                                            model.app.home_open_note_menu_at(index, at);
                                        }
                                        NoteTreeSurface::Panel => {
                                            model.app.notes_panel_open_note_menu_at(index, at);
                                        }
                                    }
                                    cx.notify();
                                });
                            }),
                    ),
            )
            .into_any_element()
    }
}

/// Open a note from the panel in the note surface's own window.
///
/// The window loads from disk and owns its own session, so closing the panel
/// cannot lose the draft; the tree only asks for it.
fn open_panel_note(model: &mut Model, index: usize, cx: &mut Context<Model>) {
    let entity = cx.entity();
    match model.app.notes_panel_open_row(index) {
        Ok((campaign, loaded)) => {
            if let Err(error) =
                super::super::note_window::open_loaded_note_window(cx, &entity, campaign, loaded)
            {
                model.app.notes_panel.error = Some(error);
            }
        }
        Err(error) => model.app.notes_panel.error = Some(error),
    }
    cx.notify();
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
}
