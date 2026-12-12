//! The Notes panel: the open map's notes above, the campaign's tree below.
//!
//! The panel is a sheet beside Maps, Tokens, Media and Settings. Its top
//! region is about the map on screen: the first note makes the map's folder,
//! every note carries the map in its frontmatter, and a row opens the note in
//! the note surface's own window. Its bottom region is the campaign's whole
//! notes tree, drawn by the same component as the Notes tab.
//!
//! # The two regions and their divider
//!
//! The regions divide the sheet's body; neither scrolls the other. The
//! divider is a visible grab handle with the row-resize cursor: dragging it
//! moves the line, a double-click puts it back where a fresh map starts, and
//! the share is remembered per map for the session. Both regions keep a
//! minimum; when the body cannot hold them, both minima stay and the sheet
//! scrolls instead of squeezing either to nothing.
//!
//! # The tree is the tab's tree
//!
//! The rows, folder tiles, list/grid switch, selection, click preference,
//! drag moves, folder menu and its confirmation are the Notes tab's own
//! component (`home/note_tree.rs`) and the same menu/confirmation surfaces.
//! The sheet is 380 px wide, so the folder control in its section header is
//! the shared category control in its icon-only form; nothing else changes.
//!
//! Closing the sheet hides it and nothing else. A note opened from it is an
//! independent session with its own autosave, so its draft never depends on
//! the panel staying open.

use super::*;
use crate::gpui_shell::home::note_tree::{
    note_new_folder_button, NoteLine, NoteTreeSnapshot, NoteTreeSurface,
};
use crate::gpui_shell::home::panes::{
    menu_item, menu_origin, menu_panel, menu_separator, section_header,
};
use crate::NotesPanelMenu;

/// The divider's visible handle.
const NOTES_DIVIDER_HANDLE: f32 = 44.0;

/// Open a note from the panel's top region in the note surface's own window.
fn open_map_note(model: &mut Model, index: usize, cx: &mut Context<Model>) {
    let entity = cx.entity();
    match model.app.notes_panel_open_map_note(index) {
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

/// Open a tree row's note in the note surface's own window.
fn open_tree_note(model: &mut Model, index: usize, cx: &mut Context<Model>) {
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

impl DmView {
    pub(crate) fn notes_panel(
        &mut self,
        model: &Entity<Model>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // A click on a note row asks for its window, because the window is the
        // shell's to open; the request is taken here, before layout, so the
        // panel never draws a row whose press was ignored.
        let pending = model.update(cx, |model, _| model.app.notes_panel.pending_open.take());
        if let Some(index) = pending {
            let entity = model.clone();
            model.update(cx, |model, cx| {
                match model.app.notes_panel_open_row(index) {
                    Ok((campaign, loaded)) => {
                        if let Err(error) = super::super::note_window::open_loaded_note_window(
                            cx, &entity, campaign, loaded,
                        ) {
                            model.app.notes_panel.error = Some(error);
                        }
                    }
                    Err(error) => model.app.notes_panel.error = Some(error),
                }
                cx.notify();
            });
        }
        let (has_campaign, map_name, map_notes, error, map_error, state) = {
            let model = model.read(cx);
            let app = &model.app;
            let notes: Vec<(usize, NoteLine)> = (0..app.notes_panel.map_note_count())
                .filter_map(|index| {
                    app.notes_panel
                        .map_note(index)
                        .map(|entry| (index, NoteLine::from_entry(entry)))
                })
                .collect();
            (
                app.notes_panel.campaign.is_some(),
                app.map_path
                    .as_ref()
                    .and_then(|path| path.file_name())
                    .map(|name| name.to_string_lossy().into_owned()),
                notes,
                app.notes_panel.error.clone(),
                app.notes_panel
                    .index
                    .errors
                    .first()
                    .map(|error| error.to_string()),
                app.notes_panel.clone(),
            )
        };

        let available = notes_panel_body_height(model.read(cx).last_logical.1);
        let split = model.read(cx).app.notes_panel_split(available);
        let body_height = if split.fits { available } else { split.total() };

        // No gap here: the two regions and the divider are given exact
        // heights, and a gap would push the tree past the sheet's foot.
        let mut body = div().flex().flex_col();

        if let Some(error) = &error {
            body = body.child(panel_status(StatusTone::Error, error.clone(), cx));
        }
        if let Some(error) = &map_error {
            body = body.child(panel_status(StatusTone::Error, error.clone(), cx));
        }

        if !has_campaign {
            body = body.child(panel_empty(
                "icons/notebook-text.svg",
                pw_i18n::t("notes.panel.empty.campaign"),
                pw_i18n::t("notes.panel.empty.campaign.body"),
                cx,
            ));
        } else {
            body = body
                .child(self.notes_panel_top(model, map_name.as_deref(), &map_notes, split.top, cx))
                .child(self.notes_divider(model, cx))
                .child(self.notes_panel_tree(model, &state, split.bottom, cx));
        }

        let body = div()
            .flex()
            .flex_col()
            .w_full()
            .h(px(body_height))
            .flex_shrink_0()
            .child(body.into_any_element());
        self.panel_card(
            Panel::Notes,
            pw_i18n::t("panel.notes.title"),
            body.into_any_element(),
            None,
            cx,
        )
    }

    /// The map's notes: the section, its New note and one row per note.
    fn notes_panel_top(
        &mut self,
        model: &Entity<Model>,
        map_name: Option<&str>,
        map_notes: &[(usize, NoteLine)],
        height: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let new_model = model.clone();
        let new = Button::new("pw-notes-new")
            .outline()
            .h(px(30.0))
            .icon(
                Icon::default()
                    .path("icons/notebook-pen.svg")
                    .w(px(14.0))
                    .h(px(14.0)),
            )
            .label(pw_i18n::t("notes.panel.new"))
            .tooltip(pw_i18n::t("notes.panel.new.tooltip"))
            .accessibility_label(pw_i18n::t("notes.panel.new"))
            .disabled(map_name.is_none())
            .on_click(move |_, _, cx| {
                new_model.update(cx, |model, cx| {
                    let model_entity = cx.entity();
                    match model.app.new_map_note() {
                        Ok((campaign, loaded)) => {
                            if let Err(error) = super::super::note_window::open_loaded_note_window(
                                cx,
                                &model_entity,
                                campaign,
                                loaded,
                            ) {
                                model.app.notes_panel.error = Some(error);
                            }
                        }
                        Err(error) => model.app.notes_panel.error = Some(error),
                    }
                    cx.notify();
                });
            })
            .into_any_element();

        let mut section = div().flex().flex_col().flex_shrink_0().gap(px(8.0));
        section = section.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .id("pw-notes-map-heading")
                        .aria_level(3)
                        .role(gpui_kit::Role::Heading)
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(cx.theme().foreground)
                        .truncate()
                        .child(match map_name {
                            Some(name) => {
                                pw_i18n::t_args("notes.panel.map.section", &[("name", name)])
                            }
                            None => pw_i18n::t("notes.panel.map.section_no_map").to_string(),
                        }),
                )
                .child(new),
        );
        if map_name.is_some() {
            section = section.child(
                div()
                    .text_size(px(11.0))
                    .line_height(relative(1.35))
                    .text_color(cx.theme().muted_foreground)
                    .truncate()
                    .child(pw_i18n::t("notes.panel.rename_hint")),
            );
        }

        let open = model.read(cx).app.note_open();
        let mut rows = div()
            .id("pw-notes-map-rows")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.notes_map_scroll)
            .flex()
            .flex_col()
            .gap(px(2.0));
        if map_notes.is_empty() {
            rows = rows.child(panel_empty(
                "icons/notebook-text.svg",
                pw_i18n::t("notes.panel.empty.map"),
                pw_i18n::t("notes.panel.empty.map.body"),
                cx,
            ));
        }
        for (index, note) in map_notes {
            let open_model = model.clone();
            let index = *index;
            let folder = note
                .relative_path
                .rsplit_once('/')
                .map(|(folder, _)| folder.to_string());
            let place = match &folder {
                Some(folder) => pw_i18n::t_args("notes.panel.row.folder", &[("folder", folder)]),
                None => pw_i18n::t("notes.panel.row.top").to_string(),
            };
            rows = rows.child(
                div()
                    .id(("pw-notes-map-row", index))
                    .h(px(38.0))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .px(px(8.0))
                    .rounded(px(6.0))
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .cursor_pointer()
                    .role(gpui_kit::Role::ListItem)
                    .aria_label(pw_i18n::t_args(
                        "notes.panel.row.open",
                        &[("name", &note.title)],
                    ))
                    .on_click(move |event, _, cx| {
                        if !open.opens_on(event.click_count()) {
                            return;
                        }
                        open_model.update(cx, |model, cx| {
                            open_map_note(model, index, cx);
                        });
                    })
                    .child(
                        Icon::default()
                            .path("icons/notebook-text.svg")
                            .w(px(14.0))
                            .h(px(14.0))
                            .text_color(cx.theme().muted_foreground),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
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
                                    .text_color(cx.theme().muted_foreground)
                                    .truncate()
                                    .child(format!("{place} · {}", note.date)),
                            ),
                    ),
            );
        }
        div()
            .id("pw-notes-map-section")
            .debug_selector(|| "pw-notes-map-section".into())
            .h(px(height.max(NOTES_SPLIT_TOP_MIN)))
            .flex_shrink_0()
            .overflow_hidden()
            .child(section.child(rows))
            .into_any_element()
    }

    /// The divider: a visible grab handle that drags with the pointer and
    /// resets on a double-click.
    fn notes_divider(&self, model: &Entity<Model>, cx: &mut Context<Self>) -> AnyElement {
        let dragging = model.read(cx).app.notes_panel_dragging_split();
        let down_model = model.clone();
        let up_model = model.clone();
        let reset_model = model.clone();
        let handle = div()
            .w(px(NOTES_DIVIDER_HANDLE))
            .h(px(if dragging { 4.0 } else { 3.0 }))
            .rounded(px(2.0))
            .bg(if dragging {
                cx.theme().primary
            } else {
                cx.theme().muted_foreground
            })
            .into_any_element();
        div()
            .id("pw-notes-divider")
            .debug_selector(|| "pw-notes-divider".into())
            .w_full()
            .h(px(NOTES_SPLIT_DIVIDER))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .cursor_row_resize()
            .role(gpui_kit::Role::Splitter)
            .aria_label(pw_i18n::t("notes.panel.divider.label"))
            .hover(|style| style.bg(cx.theme().muted))
            .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                cx.stop_propagation();
                let y = event.position.y.as_f32();
                down_model.update(cx, |model, cx| {
                    model.app.notes_panel_begin_split_drag(y);
                    cx.notify();
                });
            })
            .on_mouse_up(MouseButton::Left, move |_, _, cx| {
                up_model.update(cx, |model, cx| {
                    model.app.notes_panel_end_split_drag();
                    cx.notify();
                });
            })
            .on_click(move |event, _, cx| {
                if event.click_count() < 2 {
                    return;
                }
                reset_model.update(cx, |model, cx| {
                    model.app.notes_panel_reset_split();
                    cx.notify();
                });
            })
            // The sheet is an occluding surface, so a move handler on the
            // window root is never hovered over it. The drag gesture is what
            // hears the pointer after it leaves the divider's own row.
            .on_drag(super::NotesDividerDrag, |_, _, _, cx| {
                cx.new(|_| super::NotesDividerGhost)
            })
            .child(handle)
            .into_any_element()
    }

    /// The campaign's whole notes tree, with the Notes tab's header and the
    /// same rows, tiles, menus and drag moves.
    fn notes_panel_tree(
        &mut self,
        model: &Entity<Model>,
        state: &crate::NotesPanelState,
        height: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let new_model = model.clone();
        let new = Button::new("pw-notes-tree-new-note")
            .outline()
            .h(px(30.0))
            .tab_stop(false)
            .icon(
                Icon::default()
                    .path("icons/notebook-pen.svg")
                    .w(px(14.0))
                    .h(px(14.0)),
            )
            .label(pw_i18n::t("home.note.new"))
            .tooltip(pw_i18n::t("home.note.new.tooltip"))
            .accessibility_label(pw_i18n::t("home.note.new"))
            .on_click(move |_, _, cx| {
                new_model.update(cx, |model, cx| {
                    let entity = cx.entity();
                    match model.app.notes_panel_new_note() {
                        Ok((campaign, loaded)) => {
                            if let Err(error) = super::super::note_window::open_loaded_note_window(
                                cx, &entity, campaign, loaded,
                            ) {
                                model.app.notes_panel.error = Some(error);
                            }
                        }
                        Err(error) => model.app.notes_panel.error = Some(error),
                    }
                    cx.notify();
                });
            })
            .into_any_element();
        let folders = note_new_folder_button(
            NoteTreeSurface::Panel,
            model.clone(),
            // The sheet is 380 px wide: the shared control folds its word
            // away and keeps its icon, tooltip and accessible name.
            true,
            self.focus.clone(),
        );
        let header = section_header(
            new,
            Some(self.note_tree_view_toggle(state.view, NoteTreeSurface::Panel, cx)),
            folders,
        );
        let tree = NoteTreeSnapshot {
            surface: NoteTreeSurface::Panel,
            folder: state.folder.clone(),
            rows: state.rows.clone(),
            notes: state.index.notes.iter().map(NoteLine::from_entry).collect(),
            selection: state.selection,
            moving: state.moving.clone(),
            new_folder: state.new_folder.clone(),
            folder_error: state.folder_error.clone(),
            errors: state.index.errors.len(),
            view: state.view,
            tree_height: None,
        };
        div()
            .id("pw-notes-tree-section")
            .debug_selector(|| "pw-notes-tree-section".into())
            .h(px(height.max(NOTES_SPLIT_BOTTOM_MIN)))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .overflow_hidden()
            .child(header)
            .child(self.note_tree(&tree, &self.notes_tree_scroll, cx))
            .into_any_element()
    }

    /// The tree's overflow menu, on the same surface as the start screen's.
    pub(crate) fn notes_menu_layer(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(menu) = self.model.read(cx).app.notes_panel.menu else {
            return div().into_any_element();
        };
        let window = self.model.read(cx).last_logical;
        let at = self.model.read(cx).app.notes_panel.menu_at;
        let (left, top) = menu_origin(at, (window.0 * 0.5, window.1 * 0.5), window, (240.0, 340.0));
        let body = match menu {
            NotesPanelMenu::Note { index } => self.notes_menu_note(index, cx),
            NotesPanelMenu::Folder { row } => self.notes_menu_folder(row, cx),
        };
        let dismiss_model = self.model.clone();
        let dismiss = div()
            .id("pw-notes-menu-scrim")
            .absolute()
            .left(px(0.0))
            .top(px(0.0))
            .w_full()
            .h_full()
            .occlude()
            .on_click(move |_, _, cx| {
                dismiss_model.update(cx, |model, cx| {
                    model.app.notes_panel_close_menu();
                    cx.notify();
                });
            });
        div()
            .absolute()
            .left(px(0.0))
            .top(px(0.0))
            .w_full()
            .h_full()
            .child(dismiss)
            .child(div().absolute().left(px(left)).top(px(top)).child(body))
            .into_any_element()
    }

    fn notes_menu_note(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let (title, relative_path, folders) = {
            let app = &self.model.read(cx).app;
            let Some(entry) = app.notes_panel.index.notes.get(index) else {
                return div().into_any_element();
            };
            (
                entry.note.title.clone(),
                entry.relative_path.clone(),
                app.notes_panel.index.folders.clone(),
            )
        };
        let open_model = self.model.clone();
        let open = menu_item(
            ("pw-notes-menu-open-note", index),
            "icons/notebook-text.svg",
            pw_i18n::t("home.note.menu.open"),
            Some(pw_i18n::t("home.note.menu.open.tooltip").to_string()),
            false,
            cx,
            move |_, _, cx| {
                open_model.update(cx, |model, cx| {
                    model.app.notes_panel_close_menu();
                    open_tree_note(model, index, cx);
                });
            },
        );
        let rename_model = self.model.clone();
        let rename_input = self.note_folder_input.clone();
        let rename_title = title.clone();
        let rename = menu_item(
            ("pw-notes-menu-rename-note", index),
            "icons/pencil.svg",
            pw_i18n::t("home.note.menu.rename"),
            Some(pw_i18n::t("home.note.menu.rename.tooltip").to_string()),
            false,
            cx,
            move |_, window, cx| {
                rename_model.update(cx, |model, cx| {
                    model.app.notes_panel_begin_rename_note(index);
                    cx.notify();
                });
                rename_input.update(cx, |state, cx| {
                    state.set_value(rename_title.clone(), window, cx);
                });
                let handle = rename_input.read(cx).presentation().focus_handle().clone();
                window.focus(&handle, cx);
            },
        );
        let current_folder = relative_path
            .rsplit_once('/')
            .map(|(folder, _)| folder.to_string())
            .unwrap_or_default();
        let mut moves = Vec::new();
        if !current_folder.is_empty() {
            let move_model = self.model.clone();
            let path = relative_path.clone();
            moves.push(menu_item(
                ("pw-notes-menu-note-move-top", index),
                "icons/layers.svg",
                pw_i18n::t("home.note.menu.move.top"),
                None,
                false,
                cx,
                move |_, _, cx| {
                    let path = path.clone();
                    move_model.update(cx, |model, cx| {
                        let _ = model.app.notes_panel_move_note_to_folder(&path, None);
                        model.app.notes_panel_close_menu();
                        cx.notify();
                    });
                },
            ));
        }
        let mut folders = folders;
        folders.sort();
        folders.dedup();
        for (folder_index, folder) in folders.iter().enumerate() {
            if folder == &current_folder {
                continue;
            }
            let move_model = self.model.clone();
            let path = relative_path.clone();
            let target = folder.clone();
            let label = pw_i18n::t_args("home.note.menu.move.to", &[("folder", folder)]);
            moves.push(menu_item(
                ("pw-notes-menu-note-move", index * 1000 + folder_index),
                "icons/folder-input.svg",
                label,
                None,
                false,
                cx,
                move |_, _, cx| {
                    let path = path.clone();
                    let target = target.clone();
                    move_model.update(cx, |model, cx| {
                        let _ = model
                            .app
                            .notes_panel_move_note_to_folder(&path, Some(&target));
                        model.app.notes_panel_close_menu();
                        cx.notify();
                    });
                },
            ));
        }
        let picker_model = self.model.clone();
        moves.push(menu_item(
            ("pw-notes-menu-note-move-picker", index),
            "icons/folder-input.svg",
            pw_i18n::t("home.note.menu.move.picker"),
            Some(pw_i18n::t("home.note.folder.move.tooltip").to_string()),
            false,
            cx,
            move |_, _, cx| {
                picker_model.update(cx, |model, cx| {
                    model.app.notes_panel_begin_move(index);
                    model.app.notes_panel_close_menu();
                    cx.notify();
                });
            },
        ));
        let delete_model = self.model.clone();
        let delete = menu_item(
            ("pw-notes-menu-delete-note", index),
            "icons/trash.svg",
            pw_i18n::t("home.note.menu.delete"),
            Some(pw_i18n::t("home.note.menu.delete.tooltip").to_string()),
            true,
            cx,
            move |_, _, cx| {
                delete_model.update(cx, |model, cx| {
                    model.app.notes_panel_confirm_delete_note(index);
                    cx.notify();
                });
            },
        );
        let mut menu = menu_panel(cx)
            .aria_label(pw_i18n::t_args("home.more_actions", &[("name", &title)]))
            .max_h(px(320.0))
            .overflow_y_scrollbar()
            .child(open)
            .child(rename);
        if !moves.is_empty() {
            menu = menu.child(menu_separator());
            for item in moves {
                menu = menu.child(item);
            }
        }
        menu.child(menu_separator())
            .child(delete)
            .into_any_element()
    }

    fn notes_menu_folder(&self, row: usize, cx: &mut Context<Self>) -> AnyElement {
        let path = {
            let app = &self.model.read(cx).app;
            match app.notes_panel.rows.get(row) {
                Some(NoteRow::Folder { path, .. }) => path.clone(),
                _ => return div().into_any_element(),
            }
        };
        let name = path.rsplit('/').next().unwrap_or(&path).to_string();
        let rename_model = self.model.clone();
        let rename_input = self.note_folder_input.clone();
        let rename_name = name.clone();
        let rename = menu_item(
            ("pw-notes-menu-rename-folder", row),
            "icons/pencil.svg",
            pw_i18n::t("home.note.folder.rename"),
            Some(pw_i18n::t("home.note.folder.rename.tooltip").to_string()),
            false,
            cx,
            move |_, window, cx| {
                rename_model.update(cx, |model, cx| {
                    model.app.notes_panel_begin_rename_folder(row);
                    cx.notify();
                });
                rename_input.update(cx, |state, cx| {
                    state.set_value(rename_name.clone(), window, cx);
                });
                let handle = rename_input.read(cx).presentation().focus_handle().clone();
                window.focus(&handle, cx);
            },
        );
        let delete_model = self.model.clone();
        let delete = menu_item(
            ("pw-notes-menu-delete-folder", row),
            "icons/trash.svg",
            pw_i18n::t("home.note.folder.delete.menu"),
            Some(pw_i18n::t_args(
                "home.note.folder.delete.tooltip_name",
                &[("name", &name)],
            )),
            true,
            cx,
            move |_, _, cx| {
                delete_model.update(cx, |model, cx| {
                    model.app.notes_panel_confirm_delete_folder(row);
                    cx.notify();
                });
            },
        );
        menu_panel(cx)
            .aria_label(pw_i18n::t_args("home.more_actions", &[("name", &name)]))
            .child(rename)
            .child(menu_separator())
            .child(delete)
            .into_any_element()
    }

    /// The tree's confirmation: the same modal the start screen's folder and
    /// note menus open, naming the item and where it goes.
    pub(crate) fn notes_confirm_layer(&self, cx: &mut Context<Self>) -> AnyElement {
        use crate::gpui_shell::home::modal::modal_frame;
        let Some(confirm) = self.model.read(cx).app.notes_panel.confirm.clone() else {
            return div().into_any_element();
        };
        let cancel_model = self.model.clone();
        let scrim = div()
            .id("pw-notes-confirm-scrim")
            .absolute()
            .left(px(0.0))
            .top(px(0.0))
            .w_full()
            .h_full()
            .bg(rgba(0x000000a8))
            .occlude()
            .on_click(move |_, _, cx| {
                cancel_model.update(cx, |model, cx| {
                    model.app.notes_panel_cancel_confirm();
                    cx.notify();
                });
            });
        let cancel = Button::new("pw-notes-confirm-cancel")
            .ghost()
            .label(pw_i18n::t("modal.cancel"))
            .on_click({
                let model = self.model.clone();
                move |_, _, cx| {
                    model.update(cx, |model, cx| {
                        model.app.notes_panel_cancel_confirm();
                        cx.notify();
                    });
                }
            });
        let model = self.model.clone();
        let confirm_button = div()
            .id("pw-notes-confirm-delete")
            .debug_selector(|| "pw-notes-confirm-delete".into())
            .flex()
            .items_center()
            .justify_center()
            .h(px(32.0))
            .px(px(14.0))
            .rounded(px(8.0))
            .text_size(px(12.0))
            .font_weight(FontWeight::MEDIUM)
            .bg(cx.theme().danger_active)
            .text_color(danger_button_ink(cx.theme()))
            .cursor_pointer()
            .hover(|style| style.bg(cx.theme().danger_hover))
            .role(gpui_kit::Role::Button)
            .child(match &confirm {
                crate::NotesPanelConfirm::Note { .. } => pw_i18n::t("modal.delete_note.button"),
                crate::NotesPanelConfirm::Folder { .. } => pw_i18n::t("modal.delete_folder.button"),
            })
            .on_click(move |_, _, cx| {
                model.update(cx, |model, cx| {
                    if let Err(error) = model.app.notes_panel_confirm_delete() {
                        model.app.notes_panel.folder_error = Some(error);
                    }
                    cx.notify();
                });
            });
        let (name, title, purpose, path_line, warning) = match &confirm {
            crate::NotesPanelConfirm::Note {
                relative_path,
                title,
            } => (
                title.clone(),
                pw_i18n::t_args("modal.delete.title", &[("name", title.as_str())]),
                pw_i18n::t("modal.delete_note.purpose").to_string(),
                pw_i18n::t_args(
                    "modal.folder",
                    &[("path", &format!("notes/{relative_path}"))],
                ),
                pw_i18n::t("modal.delete_note.warning").to_string(),
            ),
            crate::NotesPanelConfirm::Folder { path, count } => (
                path.rsplit('/').next().unwrap_or(path).to_string(),
                pw_i18n::t_args(
                    "modal.delete.title",
                    &[("name", path.rsplit('/').next().unwrap_or(path))],
                ),
                pw_i18n::t("modal.delete_folder.purpose").to_string(),
                pw_i18n::t_args("modal.folder", &[("path", &format!("notes/{path}"))]),
                pw_i18n::tn("modal.delete_folder.warning", *count as u64, &[]),
            ),
        };
        let panel = div()
            .w(px(470.0))
            .flex()
            .flex_col()
            .gap(px(14.0))
            .rounded(px(12.0))
            .bg(cx.theme().popover)
            .border_1()
            .border_color(cx.theme().border)
            .p(px(20.0))
            .shadow_lg()
            .id("pw-notes-confirm-panel")
            .debug_selector(|| "pw-notes-confirm-panel".into())
            .role(gpui_kit::Role::Alert)
            .aria_label(pw_i18n::t_args(
                "modal.delete.aria",
                &[("name", name.as_str())],
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .child(
                        div()
                            .text_size(px(19.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(cx.theme().foreground)
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(cx.theme().muted_foreground)
                            .child(purpose),
                    ),
            )
            .child(
                div()
                    .debug_selector(|| "pw-notes-confirm-path".into())
                    .text_size(px(11.0))
                    .text_color(cx.theme().foreground)
                    .child(path_line),
            )
            .child(panel_status(StatusTone::Warning, warning, cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(8.0))
                    .child(cancel)
                    .child(confirm_button),
            )
            .occlude();
        modal_frame(scrim, panel)
    }

    /// The inline rename form in front of the sheet.
    pub(crate) fn notes_rename_layer(&self, cx: &mut Context<Self>) -> AnyElement {
        use crate::gpui_shell::home::modal::modal_frame;
        let Some(rename) = self.model.read(cx).app.notes_panel.rename.clone() else {
            return div().into_any_element();
        };
        let cancel_model = self.model.clone();
        let scrim = div()
            .id("pw-notes-rename-scrim")
            .absolute()
            .left(px(0.0))
            .top(px(0.0))
            .w_full()
            .h_full()
            .bg(rgba(0x000000a8))
            .occlude()
            .on_click(move |_, _, cx| {
                cancel_model.update(cx, |model, cx| {
                    model.app.notes_panel_cancel_rename();
                    cx.notify();
                });
            });
        let cancel = Button::new("pw-notes-rename-cancel")
            .ghost()
            .label(pw_i18n::t("modal.cancel"))
            .on_click({
                let model = self.model.clone();
                move |_, _, cx| {
                    model.update(cx, |model, cx| {
                        model.app.notes_panel_cancel_rename();
                        cx.notify();
                    });
                }
            });
        let model = self.model.clone();
        let submit = Button::new("pw-notes-rename-submit")
            .primary()
            .label(pw_i18n::t("modal.rename"))
            .on_click(move |_, _, cx| {
                model.update(cx, |model, cx| {
                    let _ = model.app.notes_panel_submit_rename();
                    cx.notify();
                });
            });
        let mut panel = div()
            .w(px(470.0))
            .flex()
            .flex_col()
            .gap(px(14.0))
            .rounded(px(12.0))
            .bg(cx.theme().popover)
            .border_1()
            .border_color(cx.theme().border)
            .p(px(20.0))
            .shadow_lg()
            .id("pw-notes-rename-panel")
            .debug_selector(|| "pw-notes-rename-panel".into())
            .child(
                div()
                    .text_size(px(19.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(cx.theme().foreground)
                    .child(pw_i18n::t_args(
                        "modal.rename_item.title",
                        &[("name", &rename.relative_path)],
                    )),
            )
            .child(
                Field::new()
                    .label(pw_i18n::t("modal.name"))
                    .child(
                        div()
                            .debug_selector(|| "pw-notes-rename-name".into())
                            .child(Input::new(&self.note_folder_input)),
                    )
                    .w_full(),
            );
        if let Some(error) = &rename.error {
            panel = panel.child(panel_status(StatusTone::Error, error.clone(), cx));
        }
        let panel = panel
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(8.0))
                    .child(cancel)
                    .child(submit),
            )
            .occlude();
        modal_frame(scrim, panel)
    }
}
