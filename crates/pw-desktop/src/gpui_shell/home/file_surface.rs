//! The one file-manager surface the Notes and Media screens draw.
//!
//! Both sections are a folder view over a campaign: a path row, a layout
//! switch, New folder, rows or tiles, a selection, a row menu, drag moves, an
//! empty state and — where the campaign keeps a trash — the deleted items with
//! Restore. This module owns that anatomy. `note_tree.rs` and `media.rs` are
//! the adapters: they say what an entry is called, which lead it draws and
//! which action a click means, and they attach their own drag payload.
//!
//! The adapter hands in a [`FileActionHandler`]; every press becomes one
//! [`FileAction`], so the row code never grows a second copy of a folder rule
//! or a second menu anchor.

use super::*;
use std::rc::Rc;

/// A row's height, shared by notes and media.
pub(crate) const FILE_ROW_HEIGHT: f32 = 40.0;

/// The preview slot at the left of a row: the 44 px tile plus its headroom.
pub(crate) const FILE_PREVIEW_COLUMN: f32 = 68.0;

/// One trailing control's square.
pub(crate) const FILE_ACTION: f32 = 24.0;

/// The gap between a row's parts.
pub(crate) const FILE_ROW_GAP: f32 = 8.0;

/// The gap between tiles.
pub(crate) const FILE_GRID_GAP: f32 = 12.0;

/// The narrowest a tile may be before the grid asks for another row.
pub(crate) const FILE_GRID_MIN_TILE: f32 = 150.0;

/// A tile's height, shared by notes and media.
pub(crate) const FILE_TILE_HEIGHT: f32 = 180.0;

/// The width the vertical scrollbar takes inside a scrolling body.
///
/// The grid is measured against the panel's content width minus this strip,
/// so a tile never paints under the bar when the list is long enough to show
/// one.
pub(crate) const FILE_SCROLLBAR: f32 = 18.0;

/// The start screen's sidebar and page padding, as `panes.rs` draws them.
const HOME_SIDEBAR: f32 = 296.0;
const HOME_PAD: f32 = 24.0;

/// The content width a tab body has, with the scrollbar's strip reserved.
pub(crate) fn home_grid_width(logical_width: f32) -> f32 {
    (logical_width - HOME_SIDEBAR - 2.0 * HOME_PAD - FILE_SCROLLBAR).max(1.0)
}

/// The content width a 380 px sheet's body has, with the scrollbar's strip
/// reserved. The sheet is 380 including its two 1 px borders, inset 18 left
/// and 16 right, and its body reserves 18 for the bar.
pub(crate) fn panel_grid_width() -> f32 {
    let width: f32 = 380.0 - 2.0 - 18.0 - 16.0 - 18.0;
    width.max(1.0)
}

/// A grid that fits the width it is given.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct GridMetrics {
    pub(crate) columns: usize,
    pub(crate) tile_width: f32,
}

impl GridMetrics {
    /// How wide the whole grid is: the tiles plus the gaps between them.
    #[cfg(test)]
    pub(crate) fn width(self) -> f32 {
        self.tile_width * self.columns as f32
            + FILE_GRID_GAP * self.columns.saturating_sub(1) as f32
    }
}

/// Choose whole columns and a tile width that fit `available`.
pub(crate) fn grid_metrics(available: f32, min_tile: f32) -> GridMetrics {
    let available = available.max(1.0);
    let columns =
        (((available + FILE_GRID_GAP) / (min_tile + FILE_GRID_GAP)).floor() as usize).clamp(1, 64);
    let gaps = FILE_GRID_GAP * columns.saturating_sub(1) as f32;
    // The frame's border is drawn around the tile's width in GPUI, so a
    // column of exactly `(available - gaps) / columns` can round one pixel
    // past the body and wrap a tile that should have fitted. Two points of
    // slack per column keep the whole row inside the measured width.
    let tile_width = (((available - gaps) / columns as f32) - 2.0)
        .floor()
        .max(1.0);
    GridMetrics {
        columns,
        tile_width,
    }
}

/// What a press on the shared surface asks its adapter to do.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum FileAction {
    /// Go to the parent of the folder being shown.
    Back,
    /// Show a folder path, or the top level for `None`.
    Navigate(Option<String>),
    /// Select a row and, when `double`, open its item.
    Activate { index: usize, double: bool },
    /// Open the row menu at the pointer, when there was one.
    Menu {
        index: usize,
        at: Option<(f32, f32)>,
    },
    /// Open the internal path picker for a note.
    Move { index: usize },
    /// Open the new-folder field.
    NewFolder,
    /// Switch between rows and tiles.
    ToggleView,
    /// Put one trashed item back.
    RestoreTrash(String),
}

/// The adapter's one entry point for a press.
pub(crate) type FileActionHandler = Rc<dyn Fn(FileAction, &mut Window, &mut App)>;

/// The trailing controls a row or tile carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FileActions {
    pub(crate) menu: bool,
    pub(crate) move_: bool,
    /// Reserve the move control's square without drawing it. A folder is a
    /// drop target, not a draggable note, so it keeps the slot the notes use
    /// without offering a control that would move it.
    pub(crate) reserve_move: bool,
}

impl FileActions {
    pub(crate) const MENU: Self = Self {
        menu: true,
        move_: false,
        reserve_move: false,
    };
    pub(crate) const MENU_AND_MOVE: Self = Self {
        menu: true,
        move_: true,
        reserve_move: true,
    };
    pub(crate) const MENU_IN_MOVE_SLOT: Self = Self {
        menu: true,
        move_: false,
        reserve_move: true,
    };

    /// The fixed width the controls reserve after the changed column.
    pub(crate) fn width(self) -> f32 {
        let count = u8::from(self.menu) + u8::from(self.move_ || self.reserve_move);
        if count == 0 {
            0.0
        } else {
            count as f32 * FILE_ACTION + (count.saturating_sub(1)) as f32 * FILE_ROW_GAP
        }
    }
}

/// One list row's content, as its adapter describes it.
pub(crate) struct FileRowView {
    pub(crate) index: usize,
    pub(crate) label: String,
    pub(crate) kind: String,
    pub(crate) date: String,
    /// The second line in a narrow sheet: `Kind · date`.
    pub(crate) detail: String,
    pub(crate) aria_label: String,
    pub(crate) lead: AnyElement,
    pub(crate) actions: FileActions,
}

/// One tile's content, as its adapter describes it.
pub(crate) struct FileTileView {
    pub(crate) index: usize,
    pub(crate) label: String,
    pub(crate) detail: String,
    pub(crate) aria_label: String,
    /// The picture, folder or excerpt that fills the tile's page.
    pub(crate) lead: AnyElement,
    /// The small line at the foot's left, such as a folder's count.
    pub(crate) foot: AnyElement,
    pub(crate) actions: FileActions,
}

/// The 2 px primary rule a selected row carries, in the row's left slot.
fn selection_rule(selected: bool, theme: &Theme) -> AnyElement {
    div()
        .debug_selector(|| "pw-file-selection-rule".into())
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

/// The `…` and move controls at the end of a row or tile.
fn action_slot(
    prefix: &str,
    index: usize,
    name: &str,
    actions: FileActions,
    selected: bool,
    handler: &FileActionHandler,
    cx: &App,
) -> AnyElement {
    let mut slot = div()
        .w(px(actions.width()))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_end()
        .gap(px(FILE_ROW_GAP));
    if actions.menu {
        let menu = handler.clone();
        let label = pw_i18n::t_args("home.more_actions", &[("name", name)]);
        slot = slot.child(
            Button::new(format!("{prefix}-more-{index}"))
                .ghost()
                .w(px(FILE_ACTION))
                .h(px(FILE_ACTION))
                .tab_stop(false)
                .when(selected, |button| button.bg(cx.theme().popover))
                .icon(
                    Icon::default()
                        .path("icons/ellipsis.svg")
                        .w(px(13.0))
                        .h(px(13.0))
                        .text_color(cx.theme().muted_foreground),
                )
                .tooltip(label.clone())
                .accessibility_label(label)
                .on_click(move |event, window, cx| {
                    cx.stop_propagation();
                    let at = event.position();
                    menu(
                        FileAction::Menu {
                            index,
                            at: Some((at.x.as_f32(), at.y.as_f32())),
                        },
                        window,
                        cx,
                    );
                }),
        );
    }
    if actions.move_ {
        let move_ = handler.clone();
        slot = slot.child(
            Button::new(format!("{prefix}-move-{index}"))
                .ghost()
                .w(px(FILE_ACTION))
                .h(px(FILE_ACTION))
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
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    move_(FileAction::Move { index }, window, cx);
                }),
        );
    }
    slot.into_any_element()
}

/// One row of the file manager.
pub(crate) fn file_row(
    prefix: &str,
    view: FileRowView,
    selected: bool,
    first: bool,
    columns: bool,
    handler: &FileActionHandler,
    cx: &mut Context<DmView>,
) -> gpui_kit::Stateful<Div> {
    let theme = cx.theme().clone();
    let click = handler.clone();
    let right = handler.clone();
    let index = view.index;
    let mut name_cell = div()
        .id(format!("{prefix}-name-{index}"))
        .flex_1()
        .min_w_0();
    name_cell = if columns {
        name_cell
            .text_size(px(13.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme.foreground)
            .truncate()
            .child(view.label.clone())
    } else {
        name_cell
            .flex()
            .flex_col()
            .gap(px(1.0))
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.foreground)
                    .truncate()
                    .child(view.label.clone()),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(theme.muted_foreground)
                    .truncate()
                    .child(view.detail.clone()),
            )
    };
    let mut row = div()
        .id(format!("{prefix}-row-{index}"))
        .min_h(px(FILE_ROW_HEIGHT))
        .flex()
        .items_center()
        .gap(px(FILE_ROW_GAP))
        .px(px(10.0))
        .py(px(4.0))
        .when(!first, |row| row.border_t_1().border_color(theme.border))
        .when(selected, |row| row.bg(theme.muted))
        .when(selected, |row| row.aria_active_descendant())
        .cursor_pointer()
        .role(gpui_kit::Role::ListItem)
        .aria_label(view.aria_label.clone())
        .on_click(move |event, window, cx| {
            cx.stop_propagation();
            click(
                FileAction::Activate {
                    index,
                    double: event.click_count() >= 2,
                },
                window,
                cx,
            );
        })
        .on_mouse_down(MouseButton::Right, move |event, window, cx| {
            cx.stop_propagation();
            let at = (event.position.x.as_f32(), event.position.y.as_f32());
            right(
                FileAction::Menu {
                    index,
                    at: Some(at),
                },
                window,
                cx,
            );
        })
        .child(selection_rule(selected, &theme))
        .child(
            div()
                .w(px(FILE_PREVIEW_COLUMN))
                .flex_shrink_0()
                .child(view.lead),
        )
        .child(name_cell);
    if columns {
        row = row
            .child(
                div()
                    .w(px(96.0))
                    .flex_shrink_0()
                    .text_size(px(11.0))
                    .text_color(theme.muted_foreground)
                    .truncate()
                    .child(view.kind.clone()),
            )
            .child(
                div()
                    .w(px(90.0))
                    .flex_shrink_0()
                    .text_size(px(11.0))
                    .text_color(theme.muted_foreground)
                    .truncate()
                    .child(view.date.clone()),
            );
    }
    row.child(action_slot(
        prefix,
        index,
        &view.label,
        view.actions,
        selected,
        handler,
        cx,
    ))
}

/// The column head above a row list, in the same geometry as the rows.
pub(crate) fn file_head(
    actions: FileActions,
    kind: bool,
    labels: (&'static str, &'static str, &'static str, &'static str),
    cx: &App,
) -> AnyElement {
    let (preview, name, kind_label, changed) = labels;
    let mut head = div()
        .h(px(30.0))
        .flex()
        .items_center()
        .gap(px(FILE_ROW_GAP))
        .px(px(12.0))
        .pr(px(8.0))
        .border_b_1()
        .border_color(cx.theme().border)
        .text_size(px(11.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(cx.theme().muted_foreground)
        .child(div().w(px(FILE_PREVIEW_COLUMN)).child(preview))
        .child(div().flex_1().child(name));
    if kind {
        head = head
            .child(div().w(px(96.0)).flex_shrink_0().child(kind_label))
            .child(div().w(px(90.0)).flex_shrink_0().child(changed));
    } else {
        head = head.child(div().w(px(90.0)).flex_shrink_0().child(changed));
    }
    head.child(div().w(px(actions.width())).flex_shrink_0())
        .into_any_element()
}

/// The card around a column head and its rows.
pub(crate) fn file_list(
    prefix: &str,
    head: Option<AnyElement>,
    rows: Vec<AnyElement>,
    cx: &App,
) -> AnyElement {
    let mut card = div()
        .id(format!("{prefix}-list"))
        .w_full()
        .flex()
        .flex_col()
        .rounded(px(12.0))
        .bg(cx.theme().popover)
        .border_1()
        .border_color(cx.theme().border)
        .shadow_sm()
        .overflow_hidden()
        .role(gpui_kit::Role::List)
        .aria_label(pw_i18n::t("file.list.label"));
    if let Some(head) = head {
        card = card.child(head);
    }
    let mut body = div()
        .id(format!("{prefix}-rows"))
        .debug_selector({
            let prefix = prefix.to_string();
            move || format!("{prefix}-rows")
        })
        .flex()
        .flex_col();
    for row in rows {
        body = body.child(row);
    }
    card.child(body).into_any_element()
}

/// One tile of the file manager.
pub(crate) fn file_tile(
    prefix: &str,
    view: FileTileView,
    width: f32,
    selected: bool,
    handler: &FileActionHandler,
    cx: &mut Context<DmView>,
) -> gpui_kit::Stateful<Div> {
    let theme = cx.theme().clone();
    let click = handler.clone();
    let right = handler.clone();
    let index = view.index;
    div()
        .id(format!("{prefix}-tile-{index}"))
        .w(px(width))
        .h(px(FILE_TILE_HEIGHT))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap(px(5.0))
        .p(px(6.0))
        .rounded(px(10.0))
        .bg(theme.popover)
        .border_1()
        .border_color(if selected {
            theme.primary
        } else {
            theme.border
        })
        .shadow_sm()
        .when(selected, |tile| tile.aria_active_descendant())
        .cursor_pointer()
        .role(gpui_kit::Role::ListItem)
        .aria_label(view.aria_label.clone())
        .on_click(move |event, window, cx| {
            cx.stop_propagation();
            click(
                FileAction::Activate {
                    index,
                    double: event.click_count() >= 2,
                },
                window,
                cx,
            );
        })
        .on_mouse_down(MouseButton::Right, move |event, window, cx| {
            cx.stop_propagation();
            let at = (event.position.x.as_f32(), event.position.y.as_f32());
            right(
                FileAction::Menu {
                    index,
                    at: Some(at),
                },
                window,
                cx,
            );
        })
        .child(
            div()
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.foreground)
                .truncate()
                .child(view.label.clone()),
        )
        .child(
            div()
                .text_size(px(10.0))
                .text_color(theme.muted_foreground)
                .truncate()
                .child(view.detail.clone()),
        )
        .child(
            div()
                .flex_1()
                .min_h_0()
                .rounded(px(6.0))
                .overflow_hidden()
                .child(view.lead),
        )
        .child(
            div()
                .h(px(22.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .child(div().min_w_0().flex_1().child(view.foot))
                .child(action_slot(
                    prefix,
                    index,
                    &view.label,
                    view.actions,
                    selected,
                    handler,
                    cx,
                )),
        )
}

/// The wrapping container the tiles sit in.
pub(crate) fn file_grid(
    prefix: &str,
    tiles: Vec<AnyElement>,
    tile_width: f32,
    columns: usize,
    _cx: &App,
) -> AnyElement {
    let mut grid = div()
        .id(format!("{prefix}-grid"))
        .w(px(
            tile_width * columns as f32 + FILE_GRID_GAP * columns.saturating_sub(1) as f32
        ))
        .max_w_full()
        .min_w_0()
        .flex()
        .flex_wrap()
        .gap(px(FILE_GRID_GAP))
        .role(gpui_kit::Role::List)
        .aria_label(pw_i18n::t("file.grid.label"));
    for tile in tiles {
        grid = grid.child(tile);
    }
    grid.into_any_element()
}

/// The path row: Back, the section's mark, the root and every folder down to
/// the one being shown.
pub(crate) fn file_breadcrumb(
    prefix: &str,
    icon: &'static str,
    root_label: &str,
    crumbs: &[String],
    handler: &FileActionHandler,
    cx: &App,
) -> gpui_kit::Stateful<Div> {
    let back = handler.clone();
    let can_go_back = !crumbs.is_empty();
    let mut row = div()
        .id(format!("{prefix}-breadcrumb-bar"))
        .flex()
        .items_center()
        .flex_wrap()
        .gap(px(4.0))
        .min_h(px(26.0))
        .debug_selector({
            let prefix = prefix.to_string();
            move || format!("{prefix}-breadcrumb")
        })
        .role(gpui_kit::Role::Navigation)
        .aria_label(pw_i18n::t("file.path.label"))
        .child(
            Button::new(format!("{prefix}-back"))
                .ghost()
                .w(px(24.0))
                .h(px(24.0))
                .tab_stop(false)
                .disabled(!can_go_back)
                .icon(
                    Icon::default()
                        .path("icons/arrow-left.svg")
                        .w(px(14.0))
                        .h(px(14.0))
                        .text_color(if can_go_back {
                            cx.theme().muted_foreground
                        } else {
                            cx.theme().border
                        }),
                )
                .tooltip(pw_i18n::t("file.back.tooltip"))
                .accessibility_label(pw_i18n::t("file.back"))
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    back(FileAction::Back, window, cx);
                }),
        )
        .child(
            Icon::default()
                .path(icon)
                .w(px(13.0))
                .h(px(13.0))
                .text_color(cx.theme().muted_foreground),
        );
    row = row.child(root_crumb(
        prefix,
        root_label,
        crumbs.is_empty(),
        handler,
        cx,
    ));
    let mut target = String::new();
    for (index, segment) in crumbs.iter().enumerate() {
        if !target.is_empty() {
            target.push('/');
        }
        target.push_str(segment);
        row = row
            .child(
                Icon::default()
                    .path("icons/chevron-right.svg")
                    .w(px(11.0))
                    .h(px(11.0))
                    .text_color(cx.theme().muted_foreground),
            )
            .child(crumb(
                prefix,
                index,
                segment,
                &target,
                index + 1 == crumbs.len(),
                handler,
                cx,
            ));
    }
    row
}

fn root_crumb(
    prefix: &str,
    label: &str,
    current: bool,
    handler: &FileActionHandler,
    cx: &App,
) -> AnyElement {
    if current {
        return div()
            .px(px(4.0))
            .text_size(px(12.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(cx.theme().foreground)
            .child(label.to_string())
            .into_any_element();
    }
    let go = handler.clone();
    Button::new(format!("{prefix}-crumb-root"))
        .ghost()
        .h(px(24.0))
        .px(px(4.0))
        .label(label.to_string())
        .accessibility_label(pw_i18n::t_args("file.crumb.go", &[("folder", label)]))
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            go(FileAction::Navigate(None), window, cx);
        })
        .into_any_element()
}

fn crumb(
    prefix: &str,
    index: usize,
    label: &str,
    target: &str,
    current: bool,
    handler: &FileActionHandler,
    cx: &App,
) -> AnyElement {
    if current {
        return div()
            .px(px(4.0))
            .text_size(px(12.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(cx.theme().foreground)
            .child(label.to_string())
            .into_any_element();
    }
    let go = handler.clone();
    let target = target.to_string();
    Button::new(format!("{prefix}-crumb-{index}"))
        .ghost()
        .h(px(24.0))
        .px(px(4.0))
        .label(label.to_string())
        .accessibility_label(pw_i18n::t_args("file.crumb.go", &[("folder", label)]))
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            go(FileAction::Navigate(Some(target.clone())), window, cx);
        })
        .into_any_element()
}

/// The one New folder control, wide or folded to its icon.
pub(crate) fn new_folder_button(
    prefix: &str,
    compact: bool,
    handler: &FileActionHandler,
) -> AnyElement {
    let new_folder = handler.clone();
    let mut button = Button::new(format!("{prefix}-folder-new"))
        .ghost()
        .h(px(30.0))
        .icon(
            Icon::default()
                .path("icons/folder-plus.svg")
                .w(px(14.0))
                .h(px(14.0)),
        )
        .tooltip(pw_i18n::t("file.new_folder.tooltip"))
        .accessibility_label(pw_i18n::t("file.new_folder"))
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            new_folder(FileAction::NewFolder, window, cx);
        });
    if compact {
        button = button.w(px(30.0));
    } else {
        button = button.label(pw_i18n::t("file.new_folder"));
    }
    button.into_any_element()
}

/// The rows/cards pair, shared by both sections and every host.
pub(crate) fn file_view_toggle(
    prefix: &str,
    grid: bool,
    handler: &FileActionHandler,
    focus: &FocusHandle,
    cx: &App,
) -> AnyElement {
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
        .aria_label(pw_i18n::t("file.view.label"));
    for (candidate_grid, icon, key) in [
        (false, "icons/list.svg", "file.view.list"),
        (true, "icons/layout-grid.svg", "file.view.grid"),
    ] {
        let selected = grid == candidate_grid;
        let toggle = handler.clone();
        let focus = focus.clone();
        let label = pw_i18n::t(key);
        group = group.child(
            Button::new(format!("{prefix}-view-{key}"))
                .ghost()
                .w(px(28.0))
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
                    toggle(FileAction::ToggleView, window, cx);
                }),
        );
    }
    group.into_any_element()
}

/// A folder with nothing in it, and what to do about it.
pub(crate) fn empty_state(
    prefix: &str,
    icon: &'static str,
    title: String,
    body: String,
    action: Option<AnyElement>,
    cx: &App,
) -> AnyElement {
    let mut empty = div()
        .id(format!("{prefix}-empty"))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(8.0))
        .py(px(28.0))
        .child(
            Icon::default()
                .path(icon)
                .w(px(28.0))
                .h(px(28.0))
                .text_color(cx.theme().muted_foreground),
        )
        .child(
            div()
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(cx.theme().foreground)
                .child(title),
        )
        .child(
            div()
                .text_size(px(11.0))
                .text_color(cx.theme().muted_foreground)
                .child(body),
        );
    if let Some(action) = action {
        empty = empty.child(action);
    }
    empty.into_any_element()
}

/// The deleted items a campaign keeps, with Restore on each.
pub(crate) fn trash_section(
    prefix: &str,
    title: String,
    entries: Vec<(String, String, String)>,
    handler: &FileActionHandler,
    cx: &App,
) -> AnyElement {
    let mut rows = div().flex().flex_col().gap(px(2.0));
    for (index, (id, label, restore_label)) in entries.into_iter().enumerate() {
        let restore = handler.clone();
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
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            restore(FileAction::RestoreTrash(id.clone()), window, cx);
                        }),
                ),
        );
    }
    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .text_size(px(11.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(cx.theme().muted_foreground)
                .child(title),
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
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn the_grid_never_crosses_the_width_it_was_given() {
        for available in [326.0, 638.0, 918.0, 150.0, 1.0] {
            let metrics = grid_metrics(available, FILE_GRID_MIN_TILE);
            assert!(metrics.columns >= 1);
            assert!(
                metrics.width() <= available.max(FILE_GRID_GAP),
                "{available}: {} columns of {} = {}",
                metrics.columns,
                metrics.tile_width,
                metrics.width()
            );
        }
    }

    #[::core::prelude::v1::test]
    fn the_two_supported_windows_keep_their_column_counts() {
        let wide = grid_metrics(home_grid_width(1280.0), FILE_GRID_MIN_TILE);
        let narrow = grid_metrics(home_grid_width(1000.0), FILE_GRID_MIN_TILE);
        let sheet = grid_metrics(panel_grid_width(), FILE_GRID_MIN_TILE);
        assert_eq!(wide.columns, 5);
        assert_eq!(narrow.columns, 4);
        assert_eq!(sheet.columns, 2);
        assert!(sheet.width() <= panel_grid_width());
    }

    #[::core::prelude::v1::test]
    fn a_tile_measured_with_the_scrollbar_keeps_its_right_edge_inside() {
        for width in [1000.0, 1280.0] {
            let available = home_grid_width(width);
            let metrics = grid_metrics(available, FILE_GRID_MIN_TILE);
            let left = HOME_SIDEBAR + HOME_PAD;
            assert!(
                left + metrics.width() <= width - HOME_PAD - FILE_SCROLLBAR + 0.5,
                "{width}: the grid ends past the panel"
            );
        }
    }
}
