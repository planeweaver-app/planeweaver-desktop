//! The Notes panel: the open map's notes above, the campaign's tree below.
//!
//! The panel is a sheet beside Maps, Tokens, Media and Settings. Its top
//! region is about the map on screen: the first note makes the map's folder,
//! every note carries the map in its frontmatter, and a row opens the note in
//! the note surface's own window. Its bottom region is the campaign's whole
//! notes tree, drawn by the same component as the Notes tab.
//!
//! Closing the sheet hides it and nothing else. A note opened from it is an
//! independent session with its own autosave, so its draft never depends on
//! the panel staying open.

use super::*;
use crate::gpui_shell::home::note_tree::{NoteLine, NoteTreeSnapshot, NoteTreeSurface};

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

impl DmView {
    pub(crate) fn notes_panel(
        &mut self,
        model: &Entity<Model>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (has_campaign, map_name, map_notes, notice, error, map_error) = {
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
                app.notes_panel.notice.clone(),
                app.notes_panel.error.clone(),
                app.notes_panel
                    .index
                    .errors
                    .first()
                    .map(|error| error.to_string()),
            )
        };

        let mut body = div().flex().flex_col().gap(px(PANEL_SECTION_GAP));

        if let Some(notice) = &notice {
            body = body.child(panel_status(StatusTone::Success, notice.clone(), cx));
        }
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
            body = body.child(self.notes_panel_top(model, map_name.as_deref(), &map_notes, cx));
            body = body.child(self.notes_panel_tree(model, cx));
        }

        let body = div()
            .flex()
            .flex_col()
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
                    .child(pw_i18n::t("notes.panel.rename_hint")),
            );
        }

        let mut rows = div()
            .id("pw-notes-map-rows")
            .max_h(px(132.0))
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
                    .on_click(move |_, _, cx| {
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
        section.child(rows).into_any_element()
    }

    /// The campaign's whole notes tree, drawn by the Notes tab's component.
    fn notes_panel_tree(&mut self, model: &Entity<Model>, cx: &mut Context<Self>) -> AnyElement {
        let (state, height) = {
            let model = model.read(cx);
            (
                model.app.notes_panel.clone(),
                (model.last_logical.1 - 380.0).clamp(150.0, 360.0),
            )
        };
        let open_folder_model = model.clone();
        let open_folder = Button::new("pw-notes-new-folder")
            .ghost()
            .h(px(28.0))
            .icon(
                Icon::default()
                    .path("icons/folder-plus.svg")
                    .w(px(14.0))
                    .h(px(14.0)),
            )
            .label(pw_i18n::t("notes.panel.new_folder"))
            .tooltip(pw_i18n::t("notes.panel.new_folder.tooltip"))
            .accessibility_label(pw_i18n::t("notes.panel.new_folder"))
            .on_click(move |_, _, cx| {
                open_folder_model.update(cx, |model, cx| {
                    model.app.notes_panel_open_folder_field();
                    cx.notify();
                });
            })
            .into_any_element();
        let toolbar = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .id("pw-notes-all-heading")
                    .aria_level(3)
                    .role(gpui_kit::Role::Heading)
                    .flex_1()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(cx.theme().foreground)
                    .child(pw_i18n::t("notes.panel.all.section")),
            )
            .child(open_folder);
        let tree = NoteTreeSnapshot {
            surface: NoteTreeSurface::Panel,
            rows: state.rows.clone(),
            notes: state.index.notes.iter().map(NoteLine::from_entry).collect(),
            collapsed: state.collapsed.clone(),
            selection: state.selection,
            moving: state.moving.clone(),
            new_folder: state.new_folder.clone(),
            folder_error: state.folder_error.clone(),
            errors: state.index.errors.len(),
            view: state.view,
            open: self.model.read(cx).app.note_open(),
            tree_height: Some(height),
        };
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(toolbar)
            .child(self.note_tree(&tree, &self.notes_tree_scroll, cx))
            .into_any_element()
    }
}
