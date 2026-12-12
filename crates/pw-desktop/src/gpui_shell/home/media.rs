//! The Media tab: a file manager over the campaign's `media/` folder.
//!
//! Folders come first, then the pictures, animations and video. The layout is
//! rows or preview tiles; the path row walks back up; a drag files an item
//! into a folder; the right-click menu acts on the row under the pointer.
//! Add media copies the files the person chooses into the campaign without
//! moving or overwriting anything (the store's rule), and a still becomes a
//! lossless WebP on the way in.
//!
//! The path row, New folder, row and tile anatomy, selection, menu, drag to
//! move, layout switch, empty state and trash are the one file-manager surface
//! in `file_surface.rs`, shared with the Notes screens. This module is the
//! media adapter: what an entry is called, which preview it draws, and which
//! store action a press means. Nothing here scans or writes a file: the state
//! and the rules are [`crate::MediaState`] and `pw_store::media`.

use super::file_surface::{
    empty_state, file_breadcrumb, file_grid, file_head, file_list, file_row, file_tile,
    file_view_toggle, grid_metrics, home_grid_width, new_folder_button, panel_grid_width,
    trash_section, FileAction, FileActionHandler, FileActions, FileRowView, FileTileView,
    FILE_GRID_MIN_TILE,
};
use super::*;
use crate::gpui_shell::home::panes::{
    home_status_line, menu_item, menu_origin, menu_panel, relative_time, HomeSnapshot, HOME_SIDEBAR,
};
use crate::{HomeFocus, MediaRow, MediaView, PathTarget};
use pw_store::media::{MediaEntry, MediaKind};
use std::rc::Rc;

/// Where the shared surface is being drawn.
///
/// The start screen's Media tab and the editor's Media sheet are one library
/// with one set of actions. The tab is wide and can afford the kind and
/// changed columns; the sheet is 380 points wide, so it folds them into the
/// row's second line. Everything else is the same code, so the two cannot
/// drift apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MediaSurface {
    Tab,
    Sheet,
}

impl MediaSurface {
    /// The id prefix every control on the surface carries. The tab and the
    /// sheet can be open at different times but share one menu and one
    /// selection, so the prefix is what a test or a capture names.
    fn prefix(self) -> &'static str {
        match self {
            Self::Tab => "pw-home-media",
            Self::Sheet => "pw-media",
        }
    }

    /// Whether the surface has room for the kind and changed columns. The
    /// sheet folds both into the row's second line instead.
    fn has_columns(self) -> bool {
        matches!(self, Self::Tab)
    }

    /// Whether the surface can draw the shared layout pair. Both can: the
    /// 380-point sheet is why the tile width is measured rather than fixed.
    fn has_views(self) -> bool {
        true
    }

    /// The content width a grid has on this surface.
    fn grid_width(self, logical_width: f32) -> f32 {
        match self {
            Self::Tab => home_grid_width(logical_width),
            Self::Sheet => panel_grid_width(),
        }
    }
}

/// A folder name or item name's first letters, for a tile without a picture.
fn media_initials(name: &str) -> String {
    let mut letters = name
        .split_whitespace()
        .filter_map(|word| word.chars().next());
    match (letters.next(), letters.next_back()) {
        (Some(first), Some(last)) => format!("{}{}", first.to_uppercase(), last.to_uppercase()),
        (Some(only), None) => only.to_uppercase().to_string(),
        _ => "?".to_string(),
    }
}

fn media_kind_word(kind: MediaKind) -> String {
    match kind {
        MediaKind::Image => pw_i18n::t("media.kind.image").to_string(),
        MediaKind::Animation => pw_i18n::t("media.kind.animation").to_string(),
        MediaKind::Video => pw_i18n::t("media.kind.video").to_string(),
    }
}

fn media_kind_icon(kind: MediaKind) -> &'static str {
    match kind {
        MediaKind::Image => "icons/image.svg",
        MediaKind::Animation => "icons/image-play.svg",
        MediaKind::Video => "icons/film.svg",
    }
}

/// The adapter's one press handler for the media library.
pub(crate) fn media_handler(
    surface: MediaSurface,
    model: Entity<Model>,
    focus: FocusHandle,
) -> FileActionHandler {
    Rc::new(move |action, window, cx| match action {
        FileAction::Back => {
            model.update(cx, |model, cx| {
                model.app.media_go_up();
                cx.notify();
            });
        }
        FileAction::Navigate(folder) => {
            model.update(cx, |model, cx| {
                model.app.media_go_to(folder.as_deref());
                cx.notify();
            });
        }
        FileAction::Activate { index, double } => {
            model.update(cx, |model, cx| {
                model.app.media_select(index);
                if surface == MediaSurface::Tab {
                    model.app.home_set_focus(HomeFocus::Cards);
                }
                match model.app.media.rows.get(index).cloned() {
                    Some(MediaRow::Folder { name, .. }) => {
                        model.app.media_enter_folder(&name);
                    }
                    Some(MediaRow::Item { relative, .. }) if double => {
                        let _ = model.app.media_open_viewer(&relative);
                    }
                    _ => {}
                }
                cx.notify();
            });
        }
        FileAction::Menu { index, at } => {
            let at = at.unwrap_or((0.0, 0.0));
            model.update(cx, |model, cx| {
                model.app.media_open_menu_at(index, at);
                if surface == MediaSurface::Tab {
                    model.app.home_set_focus(HomeFocus::Cards);
                }
                cx.notify();
            });
        }
        FileAction::Move { index } => {
            model.update(cx, |model, cx| {
                if let Some(MediaRow::Item { relative, .. }) =
                    model.app.media.rows.get(index).cloned()
                {
                    model.app.media_begin_move(&relative);
                }
                cx.notify();
            });
        }
        FileAction::NewFolder => {
            model.update(cx, |model, cx| {
                model.app.media_open_new_folder();
                cx.notify();
            });
        }
        FileAction::ToggleView => {
            model.update(cx, |model, cx| {
                model.app.media_toggle_view();
                cx.notify();
            });
            window.focus(&focus, cx);
        }
        FileAction::RestoreTrash(id) => {
            model.update(cx, |model, cx| {
                let _ = model.app.media_restore(&id);
                cx.notify();
            });
        }
    })
}

impl DmView {
    /// The open campaign's media, as a file manager.
    pub(crate) fn home_media(
        &mut self,
        _snapshot: &HomeSnapshot,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let model = self.model.clone();
        let (crumbs, rows, selected, view, error, new_folder, moving, has_campaign) = {
            let model = self.model.read(cx);
            let app = &model.app;
            let rows: Vec<(usize, MediaRow, Option<MediaEntry>)> = app
                .media
                .rows
                .iter()
                .enumerate()
                .map(|(index, row)| {
                    let entry = match row {
                        MediaRow::Item { relative, .. } => app.media.entry(relative).cloned(),
                        MediaRow::Folder { .. } => None,
                    };
                    (index, row.clone(), entry)
                })
                .collect();
            (
                app.media.breadcrumb(),
                rows,
                app.media.selection,
                app.media.view,
                app.media.error.clone(),
                app.media.new_folder.clone(),
                app.media.moving.clone(),
                app.media.campaign.is_some(),
            )
        };
        if !has_campaign {
            return div().into_any_element();
        }
        let handler = media_handler(MediaSurface::Tab, self.model.clone(), self.focus.clone());
        let mut list = div()
            .id("pw-home-media-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.home_scroll)
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(self.media_header(MediaSurface::Tab, &model, view, cx))
            .child(self.media_breadcrumb(MediaSurface::Tab, &crumbs, &handler, cx));
        if let Some(error) = &error {
            list = list.child(home_status_line("pw-home-media-error", error, false, cx));
        }
        if let Some(draft) = &new_folder {
            list = list.child(self.home_media_folder_field(draft, cx));
        }
        if let Some(moving) = &moving {
            list = list.child(self.home_media_move_field(moving, cx));
        }
        if rows.is_empty() {
            list = list.child(self.media_empty(MediaSurface::Tab, &model, view, &handler, cx));
        } else {
            list =
                list.child(self.media_list(MediaSurface::Tab, &rows, selected, view, &handler, cx));
        }
        if let Some(trash) = self.media_trash(MediaSurface::Tab, &handler, cx) {
            list = list.child(trash);
        }
        list.into_any_element()
    }

    /// The campaign's media trash, under the list, with a Restore for each
    /// item: the map library's Recently deleted, for media.
    pub(crate) fn media_trash(
        &mut self,
        surface: MediaSurface,
        handler: &FileActionHandler,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let trash = self.model.read(cx).app.media_trash();
        if trash.is_empty() {
            return None;
        }
        let prefix = surface.prefix();
        let entries = trash
            .into_iter()
            .map(|entry| {
                (
                    entry.id,
                    pw_i18n::t_args("library.trash.row", &[("name", &entry.name)]),
                    pw_i18n::t_args("library.restore.label", &[("name", &entry.name)]),
                )
            })
            .collect();
        Some(trash_section(
            prefix,
            pw_i18n::t("library.recently_deleted").to_string(),
            entries,
            handler,
            cx,
        ))
    }

    /// Add media, the layout pair and New folder.
    pub(crate) fn media_header(
        &self,
        surface: MediaSurface,
        model: &Entity<Model>,
        view: MediaView,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let prefix = surface.prefix();
        let import_model = model.clone();
        let import = Button::new(format!("{prefix}-import"))
            .outline()
            .h(px(30.0))
            .icon(
                Icon::default()
                    .path("icons/image-plus.svg")
                    .w(px(14.0))
                    .h(px(14.0)),
            )
            .label(pw_i18n::t("media.import"))
            .tooltip(pw_i18n::t("media.import.tooltip"))
            .accessibility_label(pw_i18n::t("media.import"))
            .on_click(move |_, _, cx| {
                import_model.update(cx, |model, cx| match surface {
                    MediaSurface::Tab => model.home_choose_path(PathTarget::ImportMedia, cx),
                    MediaSurface::Sheet => model.open_media_add_dialog(cx),
                });
            })
            .into_any_element();
        let handler = media_handler(surface, model.clone(), self.focus.clone());
        crate::gpui_shell::home::panes::section_header(
            import,
            surface.has_views().then(|| {
                file_view_toggle(prefix, view == MediaView::Grid, &handler, &self.focus, cx)
            }),
            new_folder_button(prefix, !surface.has_columns(), &handler),
        )
    }

    /// The folder path, every segment a way back and the current folder a
    /// drop target for a dragged item.
    pub(crate) fn media_breadcrumb(
        &self,
        surface: MediaSurface,
        crumbs: &[(String, Option<String>)],
        handler: &FileActionHandler,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let prefix = surface.prefix();
        let segments: Vec<String> = crumbs
            .iter()
            .skip(1)
            .map(|(label, _)| label.clone())
            .collect();
        let drop_model = self.model.clone();
        let drop_border = cx.theme().primary;
        let current = self.model.read(cx).app.media.folder.clone();
        file_breadcrumb(
            prefix,
            "icons/images.svg",
            pw_i18n::t("home.media.root"),
            &segments,
            handler,
            cx,
        )
        .drag_over::<crate::gpui_shell::MediaDrag>(move |style, _, _, _| {
            style.border_color(drop_border)
        })
        .on_drop::<crate::gpui_shell::MediaDrag>(move |drag, _, cx| {
            let folder = current.clone();
            drop_model.update(cx, |model, cx| {
                let _ = model.app.media_move_to(&drag.relative, folder.as_deref());
                cx.notify();
            });
        })
        .into_any_element()
    }

    fn home_media_folder_field(&self, _draft: &str, _cx: &mut Context<Self>) -> AnyElement {
        let create_model = self.model.clone();
        let cancel_model = self.model.clone();
        div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(
                div()
                    .flex_1()
                    .min_w(px(180.0))
                    .child(Input::new(&self.media_folder_input).into_any_element()),
            )
            .child(
                Button::new("pw-home-media-folder-create")
                    .primary()
                    .h(px(30.0))
                    .label(pw_i18n::t("home.media.folder.create"))
                    .accessibility_label(pw_i18n::t("home.media.folder.create"))
                    .on_click(move |_, _, cx| {
                        create_model.update(cx, |model, cx| {
                            let _ = model.app.media_commit_new_folder();
                            cx.notify();
                        });
                    }),
            )
            .child(
                Button::new("pw-home-media-folder-cancel")
                    .ghost()
                    .h(px(30.0))
                    .label(pw_i18n::t("modal.cancel"))
                    .accessibility_label(pw_i18n::t("modal.cancel"))
                    .on_click(move |_, _, cx| {
                        cancel_model.update(cx, |model, cx| {
                            model.app.media_cancel_new_folder();
                            cx.notify();
                        });
                    }),
            )
            .into_any_element()
    }

    fn home_media_move_field(
        &self,
        moving: &crate::MediaMove,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let move_model = self.model.clone();
        let cancel_model = self.model.clone();
        div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(cx.theme().muted_foreground)
                    .child(pw_i18n::t_args(
                        "home.media.folder.move_label",
                        &[("name", &moving.name)],
                    )),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(180.0))
                    .child(Input::new(&self.media_move_input).into_any_element()),
            )
            .child(
                Button::new("pw-home-media-move-submit")
                    .primary()
                    .h(px(30.0))
                    .label(pw_i18n::t("home.media.folder.move"))
                    .accessibility_label(pw_i18n::t("home.media.folder.move"))
                    .on_click(move |_, _, cx| {
                        move_model.update(cx, |model, cx| {
                            let _ = model.app.media_commit_move();
                            cx.notify();
                        });
                    }),
            )
            .child(
                Button::new("pw-home-media-move-cancel")
                    .ghost()
                    .h(px(30.0))
                    .label(pw_i18n::t("modal.cancel"))
                    .accessibility_label(pw_i18n::t("modal.cancel"))
                    .on_click(move |_, _, cx| {
                        cancel_model.update(cx, |model, cx| {
                            model.app.media_cancel_move();
                            cx.notify();
                        });
                    }),
            )
            .into_any_element()
    }

    pub(crate) fn media_empty(
        &self,
        surface: MediaSurface,
        model: &Entity<Model>,
        view: MediaView,
        handler: &FileActionHandler,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let prefix = surface.prefix();
        let import_model = model.clone();
        let action = Button::new(format!("{prefix}-empty-import"))
            .outline()
            .h(px(30.0))
            .label(pw_i18n::t("media.import"))
            .accessibility_label(pw_i18n::t("media.import"))
            .on_click(move |_, _, cx| {
                import_model.update(cx, |model, cx| match surface {
                    MediaSurface::Tab => model.home_choose_path(PathTarget::ImportMedia, cx),
                    MediaSurface::Sheet => model.open_media_add_dialog(cx),
                });
            })
            .into_any_element();
        let _ = view;
        let _ = handler;
        empty_state(
            prefix,
            "icons/images.svg",
            pw_i18n::t("media.folder.empty").to_string(),
            pw_i18n::t("media.folder.empty.body").to_string(),
            Some(action),
            cx,
        )
    }

    /// The rows, or the preview tiles on the surface.
    pub(crate) fn media_list(
        &mut self,
        surface: MediaSurface,
        rows: &[(usize, MediaRow, Option<MediaEntry>)],
        selected: usize,
        view: MediaView,
        handler: &FileActionHandler,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match view {
            MediaView::List => self.media_list_rows(surface, rows, selected, handler, cx),
            MediaView::Grid => self.media_grid(surface, rows, selected, handler, cx),
        }
    }

    fn media_list_rows(
        &mut self,
        surface: MediaSurface,
        rows: &[(usize, MediaRow, Option<MediaEntry>)],
        selected: usize,
        handler: &FileActionHandler,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let prefix = surface.prefix();
        let head = surface.has_columns().then(|| {
            file_head(
                FileActions::MENU,
                true,
                (
                    pw_i18n::t("media.column.preview"),
                    pw_i18n::t("media.column.name"),
                    pw_i18n::t("media.column.kind"),
                    pw_i18n::t("media.column.date"),
                ),
                cx,
            )
        });
        let mut elements = Vec::new();
        for (index, row, entry) in rows {
            elements.push(self.media_row(
                surface,
                *index,
                row,
                entry.as_ref(),
                *index == selected,
                handler,
                cx,
            ));
        }
        file_list(prefix, head, elements, cx)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn media_row(
        &mut self,
        surface: MediaSurface,
        index: usize,
        row: &MediaRow,
        entry: Option<&MediaEntry>,
        selected: bool,
        handler: &FileActionHandler,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let prefix = surface.prefix();
        let is_folder = matches!(row, MediaRow::Folder { .. });
        let (label, kind, date) = match row {
            MediaRow::Folder { path, .. } => (
                path.rsplit('/').next().unwrap_or(path).to_string(),
                pw_i18n::t("media.kind.folder").to_string(),
                String::new(),
            ),
            MediaRow::Item { relative, kind } => (
                relative.rsplit('/').next().unwrap_or(relative).to_string(),
                media_kind_word(*kind),
                entry
                    .and_then(|entry| entry.modified)
                    .map(|when| relative_time(when, std::time::SystemTime::now()))
                    .unwrap_or_default(),
            ),
        };
        let thumbnail = entry.and_then(|entry| {
            (entry.kind != MediaKind::Video).then(|| self.media_thumb(entry, cx))
        });
        let mut lead = div()
            .w(px(44.0))
            .h(px(32.0))
            .flex_shrink_0()
            .rounded(px(4.0))
            .overflow_hidden()
            .bg(cx.theme().muted)
            .flex()
            .items_center()
            .justify_center();
        if is_folder {
            lead = lead.child(
                Icon::default()
                    .path("icons/folder.svg")
                    .w(px(16.0))
                    .h(px(16.0))
                    .text_color(cx.theme().muted_foreground),
            );
        } else if let Some(Some(image)) = thumbnail {
            lead = lead.child(
                img(ImageSource::Render(image))
                    .w(px(44.0))
                    .h(px(32.0))
                    .object_fit(ObjectFit::Cover),
            );
        } else {
            lead = lead.child(
                Icon::default()
                    .path(match row {
                        MediaRow::Item { kind, .. } => media_kind_icon(*kind),
                        MediaRow::Folder { .. } => "icons/folder.svg",
                    })
                    .w(px(16.0))
                    .h(px(16.0))
                    .text_color(cx.theme().muted_foreground),
            );
        }
        let detail = if date.is_empty() {
            kind.clone()
        } else {
            format!("{kind} · {date}")
        };
        let aria_label = match row {
            MediaRow::Folder { path, .. } => pw_i18n::t_args("media.row.folder", &[("name", path)]),
            MediaRow::Item { relative, kind } => {
                let kind_word = media_kind_word(*kind);
                pw_i18n::t_args(
                    "media.row.item",
                    &[
                        ("name", relative.rsplit('/').next().unwrap_or(relative)),
                        ("kind", &kind_word),
                    ],
                )
            }
        };
        let row_element = file_row(
            prefix,
            FileRowView {
                index,
                label,
                kind,
                date,
                detail,
                aria_label,
                lead: lead.into_any_element(),
                actions: FileActions::MENU,
            },
            selected,
            index == 0,
            surface.has_columns(),
            handler,
            cx,
        );
        let drop_folder = match row {
            MediaRow::Folder { path, .. } => Some(path.clone()),
            MediaRow::Item { .. } => None,
        };
        let drop_model = self.model.clone();
        let drop_border = cx.theme().primary;
        let mut row_element = row_element;
        if let Some(folder) = drop_folder {
            row_element = row_element
                .drag_over::<crate::gpui_shell::MediaDrag>(move |style, _, _, _| {
                    style.border_color(drop_border)
                })
                .on_drop::<crate::gpui_shell::MediaDrag>(move |drag, _, cx| {
                    let folder = folder.clone();
                    drop_model.update(cx, |model, cx| {
                        let _ = model.app.media_move_to(&drag.relative, Some(&folder));
                        cx.notify();
                    });
                });
        }
        let drag = match row {
            MediaRow::Item { relative, .. } => Some(crate::gpui_shell::MediaDrag {
                relative: relative.clone(),
                name: label_for_drag(row),
            }),
            MediaRow::Folder { .. } => None,
        };
        if let Some(drag) = drag {
            row_element = row_element.on_drag(drag, |drag, _, _, cx| {
                cx.new(|_| crate::gpui_shell::MediaDragPreview {
                    name: drag.name.clone(),
                })
            });
        }
        row_element.into_any_element()
    }

    fn media_grid(
        &mut self,
        surface: MediaSurface,
        rows: &[(usize, MediaRow, Option<MediaEntry>)],
        selected: usize,
        handler: &FileActionHandler,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let prefix = surface.prefix();
        let available = surface.grid_width(self.model.read(cx).last_logical.0);
        let metrics = grid_metrics(available, FILE_GRID_MIN_TILE);
        let mut tiles = Vec::new();
        for (index, row, entry) in rows {
            tiles.push(self.media_tile(
                surface,
                *index,
                row,
                entry.as_ref(),
                *index == selected,
                metrics.tile_width,
                handler,
                cx,
            ));
        }
        file_grid(prefix, tiles, metrics.tile_width, metrics.columns, cx)
    }

    #[allow(clippy::too_many_arguments)]
    fn media_tile(
        &mut self,
        surface: MediaSurface,
        index: usize,
        row: &MediaRow,
        entry: Option<&MediaEntry>,
        selected: bool,
        width: f32,
        handler: &FileActionHandler,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let prefix = surface.prefix();
        let is_folder = matches!(row, MediaRow::Folder { .. });
        let (label, kind, date) = match row {
            MediaRow::Folder { path, .. } => (
                path.rsplit('/').next().unwrap_or(path).to_string(),
                pw_i18n::t("media.kind.folder").to_string(),
                String::new(),
            ),
            MediaRow::Item { relative, kind } => (
                relative.rsplit('/').next().unwrap_or(relative).to_string(),
                media_kind_word(*kind),
                entry
                    .and_then(|entry| entry.modified)
                    .map(|when| relative_time(when, std::time::SystemTime::now()))
                    .unwrap_or_default(),
            ),
        };
        let detail = if date.is_empty() {
            kind.clone()
        } else {
            format!("{kind} · {date}")
        };
        let aria_label = match row {
            MediaRow::Folder { path, .. } => pw_i18n::t_args("media.row.folder", &[("name", path)]),
            MediaRow::Item { relative, kind } => {
                let kind_word = media_kind_word(*kind);
                pw_i18n::t_args(
                    "media.row.item",
                    &[
                        ("name", relative.rsplit('/').next().unwrap_or(relative)),
                        ("kind", &kind_word),
                    ],
                )
            }
        };
        let thumbnail = entry.and_then(|entry| {
            (entry.kind != MediaKind::Video).then(|| self.media_thumb(entry, cx))
        });
        let mut page = div()
            .w_full()
            .h_full()
            .rounded(px(6.0))
            .overflow_hidden()
            .bg(cx.theme().muted)
            .flex()
            .items_center()
            .justify_center();
        if is_folder {
            page = page.child(
                Icon::default()
                    .path("icons/folder.svg")
                    .w(px(30.0))
                    .h(px(30.0))
                    .text_color(cx.theme().muted_foreground),
            );
        } else if let Some(Some(image)) = thumbnail {
            page = page.child(
                img(ImageSource::Render(image))
                    .size_full()
                    .object_fit(ObjectFit::Cover),
            );
        } else if let Some(entry) = entry {
            page = page.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(4.0))
                    .child(
                        Icon::default()
                            .path(media_kind_icon(entry.kind))
                            .w(px(26.0))
                            .h(px(26.0))
                            .text_color(cx.theme().muted_foreground),
                    )
                    .child(
                        div()
                            .text_size(px(10.0))
                            .text_color(cx.theme().muted_foreground)
                            .child(media_initials(&label)),
                    ),
            );
        }
        let foot = div()
            .text_size(px(10.0))
            .text_color(cx.theme().muted_foreground)
            .truncate()
            .child(date.clone())
            .into_any_element();
        let tile = file_tile(
            prefix,
            FileTileView {
                index,
                label,
                detail,
                aria_label,
                lead: page.into_any_element(),
                foot,
                actions: FileActions::MENU,
            },
            width,
            selected,
            handler,
            cx,
        );
        let drop_folder = match row {
            MediaRow::Folder { path, .. } => Some(path.clone()),
            MediaRow::Item { .. } => None,
        };
        let drop_model = self.model.clone();
        let drop_border = cx.theme().primary;
        let mut tile = tile;
        if let Some(folder) = drop_folder {
            tile = tile
                .drag_over::<crate::gpui_shell::MediaDrag>(move |style, _, _, _| {
                    style.border_color(drop_border)
                })
                .on_drop::<crate::gpui_shell::MediaDrag>(move |drag, _, cx| {
                    let folder = folder.clone();
                    drop_model.update(cx, |model, cx| {
                        let _ = model.app.media_move_to(&drag.relative, Some(&folder));
                        cx.notify();
                    });
                });
        }
        let drag = match row {
            MediaRow::Item { relative, .. } => Some(crate::gpui_shell::MediaDrag {
                relative: relative.clone(),
                name: label_for_drag(row),
            }),
            MediaRow::Folder { .. } => None,
        };
        if let Some(drag) = drag {
            tile = tile.on_drag(drag, |drag, _, _, cx| {
                cx.new(|_| crate::gpui_shell::MediaDragPreview {
                    name: drag.name.clone(),
                })
            });
        }
        tile.into_any_element()
    }

    /// The right-click menu over a media row.
    pub(crate) fn media_menu_layer(
        &self,
        surface: MediaSurface,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(menu) = self.model.read(cx).app.media.menu else {
            return div().into_any_element();
        };
        let prefix = surface.prefix();
        let close_model = self.model.clone();
        let dismiss = div()
            .id(format!("{prefix}-menu-dismiss"))
            .absolute()
            .left(px(0.0))
            .top(px(0.0))
            .w_full()
            .h_full()
            .occlude()
            .on_click(move |_, _, cx| {
                close_model.update(cx, |model, cx| {
                    model.app.media_close_menu();
                    cx.notify();
                });
            });
        let window = self.model.read(cx).last_logical;
        // A keyboard-opened menu has no pointer position. On the tab it opens
        // near the list; on the sheet it opens inside the sheet, under the
        // row it acts on, so the 240-point card is never drawn off the edge.
        let fallback = match surface {
            MediaSurface::Tab => (HOME_SIDEBAR + 140.0, 260.0),
            MediaSurface::Sheet => {
                let layout = crate::gpui_shell::chrome_layout(
                    window.0,
                    window.1,
                    self.model.read(cx).chrome_input(),
                );
                layout
                    .panel
                    .map(|panel| (panel.x + 20.0, panel.y + 96.0))
                    .unwrap_or((window.0 - 260.0, 120.0))
            }
        };
        let (left, top) = menu_origin(
            menu.at,
            fallback,
            window,
            crate::gpui_shell::MEDIA_MENU_SIZE,
        );
        let ids = match surface {
            MediaSurface::Tab => [
                "pw-home-media-menu-open",
                "pw-home-media-menu-delete-folder",
                "pw-home-media-menu-open-item",
                "pw-home-media-menu-move",
                "pw-home-media-menu-delete-item",
            ],
            MediaSurface::Sheet => [
                "pw-media-menu-open",
                "pw-media-menu-delete-folder",
                "pw-media-menu-open-item",
                "pw-media-menu-move",
                "pw-media-menu-delete-item",
            ],
        };
        let mut items = Vec::new();
        if let Some(path) = self
            .model
            .read(cx)
            .app
            .media_menu_folder()
            .map(str::to_string)
        {
            let open_model = self.model.clone();
            let open_path = path.clone();
            let name = path.rsplit('/').next().unwrap_or(&path).to_string();
            items.push(menu_item(
                (ids[0], menu.row),
                "icons/folder-open.svg",
                pw_i18n::t_args("media.menu.open_folder", &[("name", &name)]),
                None,
                false,
                cx,
                move |_, _, cx| {
                    let path = open_path.clone();
                    open_model.update(cx, |model, cx| {
                        model.app.media_go_to(Some(&path));
                        cx.notify();
                    });
                },
            ));
            let delete_model = self.model.clone();
            let delete_label = pw_i18n::t_args("media.menu.delete_folder", &[("name", &name)]);
            items.push(menu_item(
                (ids[1], menu.row),
                "icons/trash.svg",
                pw_i18n::t("home.media.folder.delete"),
                Some(delete_label),
                true,
                cx,
                move |_, _, cx| {
                    delete_model.update(cx, |model, cx| {
                        let _ = model.app.media_delete_folder(&path);
                        cx.notify();
                    });
                },
            ));
        } else if let Some(entry) = self.model.read(cx).app.media_menu_entry() {
            let relative = entry.relative_path();
            let name = entry.name.clone();
            let open_model = self.model.clone();
            let open_relative = relative.clone();
            let open_label = pw_i18n::t_args("media.open.label", &[("name", &name)]);
            items.push(menu_item(
                (ids[2], menu.row),
                "icons/play.svg",
                pw_i18n::t("media.open"),
                Some(open_label),
                false,
                cx,
                move |_, _, cx| {
                    let relative = open_relative.clone();
                    open_model.update(cx, |model, cx| {
                        let _ = model.app.media_open_viewer(&relative);
                        model.app.media_close_menu();
                        cx.notify();
                    });
                },
            ));
            let move_model = self.model.clone();
            let move_relative = relative.clone();
            items.push(menu_item(
                (ids[3], menu.row),
                "icons/folder-input.svg",
                pw_i18n::t("home.media.folder.move"),
                Some(pw_i18n::t_args(
                    "home.media.folder.move.tooltip",
                    &[("name", &name)],
                )),
                false,
                cx,
                move |_, _, cx| {
                    let target = move_relative.clone();
                    move_model.update(cx, |model, cx| {
                        model.app.media_begin_move(&target);
                        cx.notify();
                    });
                },
            ));
            let delete_model = self.model.clone();
            let delete_relative = relative.clone();
            let delete_label = pw_i18n::t_args("media.menu.delete_item", &[("name", &name)]);
            items.push(menu_item(
                (ids[4], menu.row),
                "icons/trash.svg",
                pw_i18n::t("media.delete"),
                Some(delete_label),
                true,
                cx,
                move |_, _, cx| {
                    let relative = delete_relative.clone();
                    delete_model.update(cx, |model, cx| {
                        model.app.media_request_delete(&relative);
                        cx.notify();
                    });
                },
            ));
        }
        if items.is_empty() {
            return div().into_any_element();
        }
        div()
            .absolute()
            .left(px(0.0))
            .top(px(0.0))
            .w_full()
            .h_full()
            .child(dismiss)
            .child(
                div()
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .child(menu_panel(cx).children(items)),
            )
            .into_any_element()
    }
}

/// The name a dragged item's preview shows.
fn label_for_drag(row: &MediaRow) -> String {
    match row {
        MediaRow::Folder { path, .. } => path.rsplit('/').next().unwrap_or(path).to_string(),
        MediaRow::Item { relative, .. } => {
            relative.rsplit('/').next().unwrap_or(relative).to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn a_grid_on_the_sheet_fits_its_380_points() {
        let metrics = grid_metrics(panel_grid_width(), FILE_GRID_MIN_TILE);
        assert!(metrics.width() <= panel_grid_width());
        assert!(metrics.columns >= 1);
    }
}
