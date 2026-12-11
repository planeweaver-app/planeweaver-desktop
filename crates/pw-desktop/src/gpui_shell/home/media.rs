//! The Media tab: a file manager over the campaign's `media/` folder.
//!
//! Folders come first, then the pictures, animations and video. The layout is
//! rows or preview cards; the breadcrumb walks back up; a drag files an item
//! into a folder; the right-click menu acts on the row under the pointer.
//! Add media copies the files the person chooses into the campaign without
//! moving or overwriting anything (the store's rule), and a still becomes a
//! lossless WebP on the way in.
//!
//! Nothing here scans or writes a file: the state and the rules are
//! [`crate::MediaState`] and `pw_store::media`; this module draws them.

use super::*;

/// The preview column's width: the 44-point thumbnail plus the room its
/// head needs. Spanish's "Vista previa" is 65 points at 11 px; English's
/// "Preview" and Chinese's "预览" fit in the same column on one line.
const MEDIA_PREVIEW_COLUMN: f32 = 68.0;
use crate::gpui_shell::home::panes::{
    home_status_line, menu_item, menu_origin, menu_panel, relative_time, HomeSnapshot, HOME_SIDEBAR,
};
use crate::{HomeFocus, MediaRow, MediaView, PathTarget};

use pw_store::media::{MediaEntry, MediaKind};

/// The surface that draws the shared media file manager.
///
/// The start screen's Media tab and the editor's Media sheet are one list with
/// one set of actions. The tab is wide and can afford the preview *and* the
/// kind and changed columns, a column head and the list/grid pair; the sheet is
/// 380 points wide, so it keeps the same 44 px rows, preview, selection, menu,
/// trash and viewer, but folds the kind and date into the row's second line and
/// draws no layout toggle. Everything else is the same code, so the two cannot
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

    fn list_id(self) -> &'static str {
        match self {
            Self::Tab => "pw-home-media-list",
            Self::Sheet => "pw-media-panel-list",
        }
    }

    /// Whether the surface has room for the kind and changed columns. The
    /// sheet folds both into the row's second line instead.
    fn has_columns(self) -> bool {
        matches!(self, Self::Tab)
    }

    /// Whether the surface offers the list/grid pair. The 380-point sheet has
    /// no room for a 180-point card, so it is always a list.
    fn has_views(self) -> bool {
        matches!(self, Self::Tab)
    }
}

/// A folder name or item name's first letters, for a card without a picture.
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

impl DmView {
    /// The open campaign's media, as a file manager.
    pub(crate) fn home_media(
        &mut self,
        _snapshot: &HomeSnapshot,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let model = self.model.clone();
        let (crumbs, rows, selected, view, notice, error, new_folder, moving, has_campaign) = {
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
                app.media.notice.clone(),
                app.media.error.clone(),
                app.media.new_folder.clone(),
                app.media.moving.clone(),
                app.media.campaign.is_some(),
            )
        };
        if !has_campaign {
            return div().into_any_element();
        }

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
            .child(self.media_breadcrumb(MediaSurface::Tab, &crumbs, cx));
        if let Some(notice) = &notice {
            list = list.child(home_status_line("pw-home-media-notice", notice, true, cx));
        }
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
            list = list.child(self.media_empty(MediaSurface::Tab, &model, cx));
        } else {
            list = list.child(self.media_list(MediaSurface::Tab, &rows, selected, view, cx));
        }
        if let Some(trash) = self.media_trash(MediaSurface::Tab, cx) {
            list = list.child(trash);
        }
        list.into_any_element()
    }

    /// The campaign's media trash, under the list, with a Restore for each
    /// item: the map library's Recently deleted, for media.
    pub(crate) fn media_trash(
        &mut self,
        surface: MediaSurface,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let trash = self.model.read(cx).app.media_trash();
        if trash.is_empty() {
            return None;
        }
        let prefix = surface.prefix();
        let mut rows = div().flex().flex_col().gap(px(2.0));
        for (index, entry) in trash.into_iter().enumerate() {
            let restore_model = self.model.clone();
            let id = entry.id.clone();
            let name = entry.name.clone();
            let label = pw_i18n::t_args("library.trash.row", &[("name", &name)]);
            let restore_label = pw_i18n::t_args("library.restore.label", &[("name", &name)]);
            rows = rows.child(
                div()
                    .id(format!("{prefix}-trash-{index}"))
                    .min_h(px(36.0))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .px(px(10.0))
                    .when(index > 0, |row| {
                        row.border_t_1().border_color(cx.theme().border)
                    })
                    .child(
                        Icon::default()
                            .path("icons/trash.svg")
                            .w(px(14.0))
                            .h(px(14.0))
                            .text_color(cx.theme().muted_foreground),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.0))
                            .text_color(cx.theme().foreground)
                            .child(label),
                    )
                    .child(
                        Button::new(format!("{prefix}-restore-{index}"))
                            .ghost()
                            .h(px(28.0))
                            .label(pw_i18n::t("library.restore"))
                            .accessibility_label(restore_label)
                            .on_click(move |_, _, cx| {
                                let id = id.clone();
                                restore_model.update(cx, |model, cx| {
                                    let _ = model.app.media_restore(&id);
                                    cx.notify();
                                });
                            }),
                    ),
            );
        }
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(cx.theme().muted_foreground)
                        .child(pw_i18n::t("library.recently_deleted")),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .rounded(px(10.0))
                        .border_1()
                        .border_color(cx.theme().border)
                        .overflow_hidden()
                        .child(rows),
                )
                .into_any_element(),
        )
    }

    /// Add media, the layout pair (on the tab) and New folder.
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
            });
        let folder_model = model.clone();
        let new_folder = Button::new(format!("{prefix}-folder-new"))
            .ghost()
            .h(px(30.0))
            .icon(
                Icon::default()
                    .path("icons/folder-plus.svg")
                    .w(px(14.0))
                    .h(px(14.0)),
            )
            .label(pw_i18n::t("home.media.folder.new"))
            .tooltip(pw_i18n::t("home.media.folder.new.tooltip"))
            .accessibility_label(pw_i18n::t("home.media.folder.new"))
            .on_click(move |_, _, cx| {
                folder_model.update(cx, |model, cx| {
                    model.app.media_open_new_folder();
                    cx.notify();
                });
            });
        // The one section header, in the others' order: the primary action,
        // then the layout pair, then the folder control at the far edge.
        // Media used to carry New folder beside Add media and the pair on the
        // far right, so the same three controls sat in two different places
        // on two tabs. The sheet has no room for the pair, so its header is
        // the same row without the middle control.
        crate::gpui_shell::home::panes::section_header(
            import.into_any_element(),
            surface
                .has_views()
                .then(|| self.media_view_toggle(surface, model, view, cx)),
            new_folder.into_any_element(),
        )
    }

    /// The rows/cards pair.
    fn media_view_toggle(
        &self,
        surface: MediaSurface,
        model: &Entity<Model>,
        view: MediaView,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let prefix = surface.prefix();
        let mut group = div()
            .id(format!("{prefix}-view"))
            .flex()
            .items_center()
            .gap(px(2.0))
            .p(px(2.0))
            .rounded(px(8.0))
            .bg(cx.theme().popover)
            .border_1()
            .border_color(cx.theme().border)
            .role(gpui_kit::Role::TabList)
            .aria_label(pw_i18n::t("home.media.view.label"));
        for (candidate, icon, key) in [
            (MediaView::List, "icons/list.svg", "home.media.view.list"),
            (
                MediaView::Grid,
                "icons/layout-grid.svg",
                "home.media.view.grid",
            ),
        ] {
            let selected = view == candidate;
            let model = model.clone();
            let focus = self.focus.clone();
            let label = pw_i18n::t(key);
            group = group.child(
                Button::new(format!("{prefix}-view-{key}"))
                    .ghost()
                    .w(px(30.0))
                    .h(px(26.0))
                    .tab_stop(false)
                    .selected(selected)
                    .icon(
                        Icon::default()
                            .path(icon)
                            .w(px(14.0))
                            .h(px(14.0))
                            .text_color(if selected {
                                cx.theme().primary
                            } else {
                                cx.theme().muted_foreground
                            }),
                    )
                    .tooltip(label)
                    .accessibility_label(label)
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        window.focus(&focus, cx);
                        model.update(cx, |model, cx| {
                            model.app.media_toggle_view();
                            cx.notify();
                        });
                    }),
            );
        }
        group.into_any_element()
    }

    /// The folder path, every segment a way back and the root a drop target.
    pub(crate) fn media_breadcrumb(
        &self,
        surface: MediaSurface,
        crumbs: &[(String, Option<String>)],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let prefix = surface.prefix();
        let drop_model = self.model.clone();
        let drop_border = cx.theme().primary;
        let mut row = div()
            .id(format!("{prefix}-crumbs"))
            .flex()
            .items_center()
            .flex_wrap()
            .gap(px(2.0))
            .debug_selector(move || format!("{prefix}-breadcrumb"))
            .drag_over::<crate::gpui_shell::MediaDrag>(move |style, _, _, _| {
                style.border_color(drop_border)
            })
            .on_drop::<crate::gpui_shell::MediaDrag>(move |drag, _, cx| {
                drop_model.update(cx, |model, cx| {
                    let _ = model.app.media_move_to(&drag.relative, None);
                    cx.notify();
                });
            });
        for (index, (label, target)) in crumbs.iter().enumerate() {
            if index > 0 {
                row = row.child(
                    Icon::default()
                        .path("icons/chevron-right.svg")
                        .w(px(12.0))
                        .h(px(12.0))
                        .text_color(cx.theme().muted_foreground),
                );
            }
            let current = index + 1 == crumbs.len();
            if current {
                row = row.child(
                    div()
                        .px(px(4.0))
                        .text_size(px(12.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(cx.theme().foreground)
                        .child(label.clone()),
                );
            } else {
                let model = self.model.clone();
                let target = target.clone();
                row = row.child(
                    Button::new(format!("{prefix}-crumb-{index}"))
                        .ghost()
                        .h(px(24.0))
                        .px(px(4.0))
                        .label(label.clone())
                        .accessibility_label(pw_i18n::t_args(
                            "media.breadcrumb.go",
                            &[("folder", label)],
                        ))
                        .on_click(move |_, _, cx| {
                            let target = target.clone();
                            model.update(cx, |model, cx| {
                                model.app.media_go_to(target.as_deref());
                                cx.notify();
                            });
                        }),
                );
            }
        }
        row.into_any_element()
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
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let prefix = surface.prefix();
        let import_model = model.clone();
        div()
            .id(format!("{prefix}-empty"))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.0))
            .py(px(28.0))
            .child(
                Icon::default()
                    .path("icons/images.svg")
                    .w(px(28.0))
                    .h(px(28.0))
                    .text_color(cx.theme().muted_foreground),
            )
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(cx.theme().foreground)
                    .child(pw_i18n::t("media.empty.title")),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(cx.theme().muted_foreground)
                    .child(pw_i18n::t("media.empty.body")),
            )
            .child(
                Button::new(format!("{prefix}-empty-import"))
                    .outline()
                    .h(px(30.0))
                    .label(pw_i18n::t("media.import"))
                    .accessibility_label(pw_i18n::t("media.import"))
                    .on_click(move |_, _, cx| {
                        import_model.update(cx, |model, cx| match surface {
                            MediaSurface::Tab => {
                                model.home_choose_path(PathTarget::ImportMedia, cx)
                            }
                            MediaSurface::Sheet => model.open_media_add_dialog(cx),
                        });
                    }),
            )
            .into_any_element()
    }

    /// The rows, or the preview cards on the tab.
    pub(crate) fn media_list(
        &mut self,
        surface: MediaSurface,
        rows: &[(usize, MediaRow, Option<MediaEntry>)],
        selected: usize,
        view: MediaView,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match view {
            MediaView::List => self.media_list_rows(surface, rows, selected, cx),
            MediaView::Grid => self.media_grid(surface, rows, selected, cx),
        }
    }

    fn media_list_rows(
        &mut self,
        surface: MediaSurface,
        rows: &[(usize, MediaRow, Option<MediaEntry>)],
        selected: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let prefix = surface.prefix();
        let mut list = div()
            .id(surface.list_id())
            .role(gpui_kit::Role::List)
            .aria_label(pw_i18n::t("media.section.items"))
            .flex()
            .flex_col()
            .rounded(px(10.0))
            .border_1()
            .border_color(cx.theme().border)
            .overflow_hidden();
        if surface.has_columns() {
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .h(px(30.0))
                    .px(px(10.0))
                    .pr(px(8.0))
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .text_size(px(11.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(cx.theme().muted_foreground)
                    .child(
                        div()
                            .w(px(MEDIA_PREVIEW_COLUMN))
                            .child(pw_i18n::t("media.column.preview")),
                    )
                    .child(div().flex_1().child(pw_i18n::t("media.column.name")))
                    .child(div().w(px(96.0)).child(pw_i18n::t("media.column.kind")))
                    .child(div().w(px(90.0)).child(pw_i18n::t("media.column.date"))),
            );
        }
        let mut rows_element = div()
            .id(format!("{prefix}-rows"))
            .debug_selector(move || format!("{prefix}-rows"))
            .flex()
            .flex_col()
            // The card's own bottom corners, given to the rows' viewport:
            // GPUI's overflow clip is rectangular, so the last row takes the
            // radius itself. Together they keep a bottom selection inside.
            .rounded_b(px(10.0))
            .overflow_hidden();
        for (index, row, entry) in rows {
            rows_element = rows_element.child(self.media_row(
                surface,
                *index,
                row,
                entry.as_ref(),
                (
                    *index == selected,
                    crate::gpui_shell::media_row_edge(*index, rows.len()),
                ),
                cx,
            ));
        }
        list = list.child(rows_element);
        list.into_any_element()
    }

    pub(crate) fn media_row(
        &mut self,
        surface: MediaSurface,
        index: usize,
        row: &MediaRow,
        entry: Option<&MediaEntry>,
        state: (bool, crate::gpui_shell::MediaRowEdge),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (selected, edge) = state;
        let prefix = surface.prefix();
        let is_folder = matches!(row, MediaRow::Folder { .. });
        let (label, meta, date) = match row {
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

        let click_model = self.model.clone();
        let menu_model = self.model.clone();
        let enter_folder = match row {
            MediaRow::Folder { name, .. } => Some(name.clone()),
            MediaRow::Item { .. } => None,
        };
        let open_relative = match row {
            MediaRow::Item { relative, .. } => Some(relative.clone()),
            MediaRow::Folder { .. } => None,
        };
        let drop_folder = match row {
            MediaRow::Folder { path, .. } => Some(path.clone()),
            MediaRow::Item { .. } => None,
        };
        let drop_model = self.model.clone();
        let drop_border = cx.theme().primary;
        let drag = match row {
            MediaRow::Item { relative, .. } => Some(crate::gpui_shell::MediaDrag {
                relative: relative.clone(),
                name: label.clone(),
            }),
            MediaRow::Folder { .. } => None,
        };
        let mut name_cell = div()
            .id(format!("{prefix}-name-{index}"))
            .flex_1()
            .min_w_0();
        name_cell = if surface.has_columns() {
            name_cell
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(cx.theme().foreground)
                .truncate()
                .tooltip(text_tooltip(label.clone()))
                .child(label)
        } else {
            // The sheet folds the tab's Kind and Changed columns into the
            // row's second line: 380 points cannot hold the two 96/90-point
            // columns and a name at once.
            name_cell
                .flex()
                .flex_col()
                .gap(px(1.0))
                .child(
                    div()
                        .id(format!("{prefix}-name-line-{index}"))
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(cx.theme().foreground)
                        .truncate()
                        .tooltip(text_tooltip(label.clone()))
                        .child(label),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(cx.theme().muted_foreground)
                        .truncate()
                        .child(if date.is_empty() {
                            meta.clone()
                        } else {
                            format!("{meta} · {date}")
                        }),
                )
        };
        let mut row_element = div()
            .id(format!("{prefix}-row-{index}"))
            .min_h(px(44.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .px(px(10.0))
            .py(px(4.0))
            .when(index > 0, |row| {
                row.border_t_1().border_color(cx.theme().border)
            })
            .when(edge.top() && !surface.has_columns(), |row| {
                // The tab's first row sits under the column head, which
                // covers the card's top corners; only the sheet's first row
                // needs to carry them itself.
                row.rounded_t(px(10.0))
            })
            .when(edge.bottom(), |row| row.rounded_b(px(10.0)))
            .when(selected, |row| row.bg(cx.theme().muted))
            .when(selected, |row| row.aria_active_descendant())
            .cursor_pointer()
            .role(gpui_kit::Role::ListItem)
            .aria_label(match row {
                MediaRow::Folder { path, .. } => {
                    pw_i18n::t_args("media.row.folder", &[("name", path)])
                }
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
            })
            .on_click(move |event, _, cx| {
                cx.stop_propagation();
                let double = event.click_count() >= 2;
                let enter_folder = enter_folder.clone();
                let open_relative = open_relative.clone();
                click_model.update(cx, |model, cx| {
                    model.app.media_select(index);
                    if surface == MediaSurface::Tab {
                        model.app.home_set_focus(HomeFocus::Cards);
                    }
                    if let Some(name) = enter_folder.as_deref() {
                        model.app.media_enter_folder(name);
                    } else if double {
                        if let Some(relative) = open_relative.as_deref() {
                            let _ = model.app.media_open_viewer(relative);
                        }
                    }
                    cx.notify();
                });
            })
            .on_mouse_down(MouseButton::Right, move |event, _, cx| {
                cx.stop_propagation();
                let at = (event.position.x.as_f32(), event.position.y.as_f32());
                menu_model.update(cx, |model, cx| {
                    model.app.media_open_menu_at(index, at);
                    if surface == MediaSurface::Tab {
                        model.app.home_set_focus(HomeFocus::Cards);
                    }
                    cx.notify();
                });
            })
            .child(
                div()
                    .w(px(MEDIA_PREVIEW_COLUMN))
                    .flex_shrink_0()
                    .child(lead),
            )
            .child(name_cell)
            .when(surface.has_columns(), |row| {
                row.child(
                    div()
                        .w(px(96.0))
                        .text_size(px(11.0))
                        .text_color(cx.theme().muted_foreground)
                        .child(meta),
                )
                .child(
                    div()
                        .w(px(90.0))
                        .text_size(px(11.0))
                        .text_color(cx.theme().muted_foreground)
                        .child(date),
                )
            });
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
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut grid = div()
            .id(format!("{}-grid", surface.prefix()))
            .flex()
            .flex_wrap()
            .gap(px(12.0));
        for (index, row, entry) in rows {
            grid = grid.child(self.media_card(
                surface,
                *index,
                row,
                entry.as_ref(),
                *index == selected,
                cx,
            ));
        }
        grid.into_any_element()
    }

    fn media_card(
        &mut self,
        surface: MediaSurface,
        index: usize,
        row: &MediaRow,
        entry: Option<&MediaEntry>,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let prefix = surface.prefix();
        let is_folder = matches!(row, MediaRow::Folder { .. });
        let (label, meta) = match row {
            MediaRow::Folder { path, .. } => (
                path.rsplit('/').next().unwrap_or(path).to_string(),
                pw_i18n::t("media.kind.folder").to_string(),
            ),
            MediaRow::Item { relative, kind } => (
                relative.rsplit('/').next().unwrap_or(relative).to_string(),
                format!(
                    "{} · {}",
                    media_kind_word(*kind),
                    entry
                        .and_then(|entry| entry.modified)
                        .map(|when| relative_time(when, std::time::SystemTime::now()))
                        .unwrap_or_default()
                ),
            ),
        };
        let thumbnail = entry.and_then(|entry| {
            (entry.kind != MediaKind::Video).then(|| self.media_thumb(entry, cx))
        });
        let mut preview = div()
            .w(px(180.0))
            .h(px(104.0))
            .rounded(px(6.0))
            .overflow_hidden()
            .bg(cx.theme().muted)
            .flex()
            .items_center()
            .justify_center();
        if is_folder {
            preview = preview.child(
                Icon::default()
                    .path("icons/folder.svg")
                    .w(px(30.0))
                    .h(px(30.0))
                    .text_color(cx.theme().muted_foreground),
            );
        } else if let Some(Some(image)) = thumbnail {
            preview = preview.child(
                img(ImageSource::Render(image))
                    .w(px(180.0))
                    .h(px(104.0))
                    .object_fit(ObjectFit::Cover),
            );
        } else if let Some(entry) = entry {
            preview = preview.child(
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
        let click_model = self.model.clone();
        let menu_model = self.model.clone();
        let enter_folder = match row {
            MediaRow::Folder { name, .. } => Some(name.clone()),
            MediaRow::Item { .. } => None,
        };
        let open_relative = match row {
            MediaRow::Item { relative, .. } => Some(relative.clone()),
            MediaRow::Folder { .. } => None,
        };
        let drop_folder = match row {
            MediaRow::Folder { path, .. } => Some(path.clone()),
            MediaRow::Item { .. } => None,
        };
        let drop_model = self.model.clone();
        let drop_border = cx.theme().primary;
        let drag = match row {
            MediaRow::Item { relative, .. } => Some(crate::gpui_shell::MediaDrag {
                relative: relative.clone(),
                name: label.clone(),
            }),
            MediaRow::Folder { .. } => None,
        };
        let mut card = div()
            .id(format!("{prefix}-card-{index}"))
            .w(px(180.0))
            .flex()
            .flex_col()
            .gap(px(5.0))
            .p(px(6.0))
            .rounded(px(10.0))
            .border_1()
            .border_color(if selected {
                cx.theme().primary
            } else {
                cx.theme().background
            })
            .when(selected, |card| card.bg(cx.theme().muted))
            .when(selected, |card| card.aria_active_descendant())
            .cursor_pointer()
            .role(gpui_kit::Role::ListItem)
            .aria_label(match row {
                MediaRow::Folder { path, .. } => {
                    pw_i18n::t_args("media.row.folder", &[("name", path)])
                }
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
            })
            .on_click(move |event, _, cx| {
                cx.stop_propagation();
                let double = event.click_count() >= 2;
                let enter_folder = enter_folder.clone();
                let open_relative = open_relative.clone();
                click_model.update(cx, |model, cx| {
                    model.app.media_select(index);
                    model.app.home_set_focus(HomeFocus::Cards);
                    if let Some(name) = enter_folder.as_deref() {
                        model.app.media_enter_folder(name);
                    } else if double {
                        if let Some(relative) = open_relative.as_deref() {
                            let _ = model.app.media_open_viewer(relative);
                        }
                    }
                    cx.notify();
                });
            })
            .on_mouse_down(MouseButton::Right, move |event, _, cx| {
                cx.stop_propagation();
                let at = (event.position.x.as_f32(), event.position.y.as_f32());
                menu_model.update(cx, |model, cx| {
                    model.app.media_open_menu_at(index, at);
                    model.app.home_set_focus(HomeFocus::Cards);
                    cx.notify();
                });
            })
            .child(preview)
            .child(
                div()
                    .id(format!("{prefix}-card-name-{index}"))
                    .text_size(px(12.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(cx.theme().foreground)
                    .truncate()
                    .tooltip(text_tooltip(label.clone()))
                    .child(label),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(cx.theme().muted_foreground)
                    .truncate()
                    .child(meta),
            );
        if let Some(folder) = drop_folder {
            card = card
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
        if let Some(drag) = drag {
            card = card.on_drag(drag, |drag, _, _, cx| {
                cx.new(|_| crate::gpui_shell::MediaDragPreview {
                    name: drag.name.clone(),
                })
            });
        }
        card.into_any_element()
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
