//! The start screen's drawing: the campaign list, the open campaign's
//! header and tabs, its maps, characters and notes, and the bottom hint.
//!
//! It reads one [`super::HomeSnapshot`] per frame and draws it with the
//! theme's own tokens. Every control is labelled for assistive technology,
//! and every essential action also has a key (Tab, the arrows, Enter, N, O,
//! I, Escape), because the screen keeps one focus handle and moves a group
//! between the list, the tabs and the cards.

use super::note_surface::note_updated;
use super::*;
use crate::{CampaignForm, HomeFocus, HomeSection, PathRequest, PathTarget};
use std::path::PathBuf;

/// One campaign as the list on the left draws it.
struct CampaignLine {
    name: String,
    meta: String,
    kind: pw_store::library::CampaignKind,
    /// The scan could not find this campaign's folder. The row is a memory
    /// of what was open, drawn greyed with a warning icon.
    missing: bool,
    /// The campaign's icon, when it has one on disk.
    icon: Option<PathBuf>,
}

/// One map card of the open campaign.
struct MapLine {
    /// The map's place in the flat, ordered list the keyboard moves through.
    index: usize,
    row: crate::HomeRow,
    name: String,
    meta: String,
    /// The category folder the map is filed in, if any.
    folder: Option<String>,
}

/// One character row.
struct CharacterLine {
    name: String,
    initials: String,
    detail: String,
    folder: Option<String>,
}

/// One note row.
struct NoteLine {
    title: String,
    excerpt: String,
    /// The note's path under `notes/`, for the drag payload.
    relative_path: String,
    /// The file's date, for the grid card's foot.
    date: String,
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

/// The open campaign's identity and counts, for its header.
struct OpenedLine {
    name: String,
    kind: &'static str,
    maps: usize,
    characters: usize,
    notes: usize,
}

/// The campaign whose folder the last scan could not find.
struct MissingLine {
    name: String,
    folder: String,
}

/// One trashed map, for the Recently deleted section.
struct TrashLine {
    id: String,
    name: String,
}

/// The campaign the list is pointing at, as the no-campaign pane previews it.
struct CampaignPreview {
    /// Where the campaign sits in the library's list.
    index: usize,
    name: String,
    meta: String,
    maps: usize,
    /// The campaign's first map, for the picture; `None` when it has none.
    row: Option<crate::HomeRow>,
}

/// One campaign in the no-campaign pane's recent list.
struct RecentCampaignLine {
    index: usize,
    name: String,
    kind: pw_store::library::CampaignKind,
    maps: usize,
    changed: String,
    icon: Option<PathBuf>,
}

/// One map in the no-campaign pane's recently changed list.
struct RecentMapLine {
    row: crate::HomeRow,
    name: String,
    campaign: String,
    changed: String,
}

/// Everything the start screen draws, read from the model once per frame.
///
/// The note and character lists are flattened to the few strings a row
/// shows: a note's body can be long, and cloning every body into the frame
/// would be work for nothing.
pub(crate) struct HomeSnapshot {
    campaigns: Vec<CampaignLine>,
    opened: Option<usize>,
    selection: usize,
    section: HomeSection,
    focus: HomeFocus,
    maps: Vec<MapLine>,
    map_selection: usize,
    characters: Vec<CharacterLine>,
    notes: Vec<NoteLine>,
    /// How many items the open campaign's media library holds.
    media: usize,
    opened_line: Option<OpenedLine>,
    preview: Option<CampaignPreview>,
    /// The open campaign's folder is gone: the pane says so instead of
    /// falling back to the welcome preview.
    missing: Option<MissingLine>,
    /// The open campaign's trash, newest first.
    trash: Vec<TrashLine>,
    roots: Vec<PathBuf>,
    scan_errors: Vec<pw_store::library::ScanFailure>,
    error: Option<String>,
    form_open: bool,
    path: Option<PathRequest>,
    form: CampaignForm,
    /// Which overflow menu is open, and on what.
    menu: Option<crate::HomeMenu>,
    /// Where the pointer was when the menu opened, when it had one.
    menu_at: Option<(f32, f32)>,
    /// The confirmation in front, when one is.
    confirm: Option<crate::HomeConfirm>,
    /// The rename form's draft, when it is in front.
    rename: Option<crate::CampaignRename>,
    /// A character's or a note's rename form.
    item_rename: Option<crate::ItemRename>,
    /// The campaign whose icon dialog is in front.
    icon_picker: Option<usize>,
    /// Why a preset could not be written, inside the dialog.
    icon_picker_error: Option<String>,
    /// Which top-bar action the keyboard is on.
    action: usize,
    /// The map cards' preview height, shorter at the minimum window.
    preview_height: f32,
    /// The open campaign's category folders, in display order.
    folders: Vec<String>,
    /// The character category folders, sorted.
    character_folders: Vec<String>,
    /// Whether the Maps tab is in category-edit mode.
    categories_editing: bool,
    /// Whether the top-level group is folded away.
    all_maps_collapsed: bool,
    /// The category folders folded away.
    collapsed: Vec<String>,
    /// The character category folders folded away.
    character_collapsed: Vec<String>,
    /// Whether the Characters tab is in category-edit mode.
    character_categories_editing: bool,
    /// Whether the new character-category field is showing.
    new_character_category_open: bool,
    /// Whether the new-category field is showing.
    new_category_open: bool,
    /// Campaigns with the newest map changes, newest first.
    recent_campaigns: Vec<RecentCampaignLine>,
    /// Maps with the newest changes across the library, newest first.
    recent_maps: Vec<RecentMapLine>,
    /// Whether the Notes tab shows rows or preview cards.
    note_view: NoteView,
    /// The Notes tab's rows: folder headers and notes.
    note_rows: Vec<NoteRow>,
    /// The note being moved by the internal path picker.
    note_move: Option<NoteMove>,
    /// The new-folder field's draft.
    note_new_folder: Option<String>,
    /// Why the last folder or move action failed.
    note_folder_error: Option<String>,
    /// The note folders folded away.
    collapsed_note_folders: Vec<String>,
    /// The note the list is pointing at.
    note_selection: usize,
    /// The folder that row lives in, for the breadcrumb.
    note_folder_of_selection: String,
    /// Notes the index could not read.
    note_errors: usize,
    /// Every note folder on disk, for a note's Move to menu.
    note_folders: Vec<String>,
}

/// The sidebar's width, the page's padding and the corner gap.
pub(crate) const HOME_SIDEBAR: f32 = 248.0;
const HOME_PAD: f32 = 24.0;
const HOME_GAP: f32 = 16.0;
/// One map card: the library's preview in a 200-wide card.
const MAP_CARD_WIDTH: f32 = 200.0;
const MAP_PREVIEW_HEIGHT: f32 = 104.0;
/// At the 1000 x 620 minimum the grid is shorter, so a second row of cards
/// fits whole instead of being cut through its caption.
const MAP_PREVIEW_HEIGHT_SHORT: f32 = 84.0;

/// How a map's own state is worded under its name.
fn map_meta(map: &pw_store::library::MapEntry) -> String {
    let state = if map.has_saved_state() {
        pw_i18n::t("home.map.saved_session")
    } else {
        pw_i18n::t("home.map.new")
    };
    match &map.folder {
        Some(folder) => pw_i18n::t_args("home.map.meta", &[("folder", folder), ("state", state)]),
        None => state.to_string(),
    }
}

/// `1 map`, `4 maps`: the count in the words a person would say.
fn count_label(count: usize, base: &str) -> String {
    pw_i18n::tn(base, count as u64, &[])
}

/// The two letters an avatar stands for.
fn initials(name: &str) -> String {
    let mut letters = name
        .split_whitespace()
        .filter_map(|word| word.chars().next());
    match (letters.next(), letters.next_back()) {
        (Some(first), Some(last)) => {
            format!("{}{}", first.to_uppercase(), last.to_uppercase())
        }
        (Some(first), None) => first.to_uppercase().to_string(),
        _ => String::new(),
    }
}

/// One line under a note's title: its first written line, without the
/// heading marks. A leading heading that repeats the title is skipped, so a
/// note that starts with `# The Gate` says something new on this row.
fn note_excerpt(title: &str, body: &str) -> String {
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
fn plain_excerpt(line: &str) -> String {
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

/// An attribute's value as a person reads it.
fn attribute_text(value: &pw_core::character::AttributeValue) -> String {
    match value {
        pw_core::character::AttributeValue::Text(text) => text.clone(),
        pw_core::character::AttributeValue::Number(number) => {
            if number.fract() == 0.0 {
                format!("{number:.0}")
            } else {
                format!("{number}")
            }
        }
    }
}

/// A character's first few attributes, in one quiet line.
fn character_detail(character: &pw_core::character::Character) -> String {
    if character.attributes().is_empty() {
        return pw_i18n::t("home.character.no_details").to_string();
    }
    character
        .attributes()
        .iter()
        .take(3)
        .map(|attribute| format!("{} {}", attribute.key, attribute_text(&attribute.value)))
        .collect::<Vec<_>>()
        .join(" · ")
}

/// One row of a start-screen overflow menu.
///
/// The menu's danger row keeps its words in `foreground`: Default Light's
/// danger ink is 3.8:1 on the popover, below the 4.5:1 body-text floor. The
/// icon carries the red and the trash shape carries the meaning.
pub(crate) fn menu_item(
    id: impl Into<gpui_kit::ElementId>,
    icon: &'static str,
    label: impl Into<SharedString>,
    tooltip: Option<String>,
    danger: bool,
    cx: &App,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let label = label.into();
    let mut button = Button::new(id)
        .ghost()
        .justify_start()
        .w_full()
        .h(px(30.0))
        .icon(
            Icon::default()
                .path(icon)
                .w(px(15.0))
                .h(px(15.0))
                .text_color(if danger {
                    cx.theme().danger
                } else {
                    cx.theme().muted_foreground
                }),
        )
        .child(
            div()
                .text_size(px(12.0))
                .text_color(cx.theme().foreground)
                .child(label.clone()),
        )
        .accessibility_label(label)
        .on_click(on_click);
    if let Some(tooltip) = tooltip {
        button = button.tooltip(tooltip);
    }
    button.into_any_element()
}

/// The surface every start-screen menu sits on.
pub(crate) fn menu_panel(cx: &App) -> gpui_kit::Stateful<Div> {
    div()
        .id("pw-home-menu-surface")
        .flex()
        .flex_col()
        .gap(px(2.0))
        .w(px(240.0))
        .p(px(4.0))
        .rounded(px(8.0))
        .bg(cx.theme().popover)
        .border_1()
        .border_color(cx.theme().border)
        .shadow_lg()
        .debug_selector(|| "pw-home-menu".into())
        .role(gpui_kit::Role::List)
        .occlude()
}

/// The one rule a menu has, between its safe and destructive halves.
fn menu_separator() -> AnyElement {
    div()
        .py(px(3.0))
        .child(Separator::horizontal())
        .into_any_element()
}

/// The one category control shared by Maps, Characters and Notes folders.
///
/// Maps and Characters had grown slightly different headers: one carried a
/// border and a hover, the other did not, and the New action only appeared
/// inside edit mode. The three lists now build the same control from the same
/// padding, icons and states, and New is always there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CategoryKind {
    Maps,
    Characters,
    Notes,
}

/// The right-hand group of a section header: edit (where the list has an
/// order to change) and New.
fn category_tools(
    kind: CategoryKind,
    editing: bool,
    model: &Entity<Model>,
    cx: &App,
) -> AnyElement {
    let edit_model = model.clone();
    let edit = Button::new(match kind {
        CategoryKind::Maps => "pw-home-categories-edit",
        CategoryKind::Characters => "pw-home-character-categories-edit",
        CategoryKind::Notes => "pw-home-note-categories-edit",
    })
    .ghost()
    .h(px(30.0))
    .icon(
        Icon::default()
            .path(if editing {
                "icons/check.svg"
            } else {
                "icons/pencil.svg"
            })
            .w(px(13.0))
            .h(px(13.0))
            .text_color(cx.theme().muted_foreground),
    )
    .label(if editing {
        pw_i18n::t("home.categories.done")
    } else {
        pw_i18n::t("home.categories.edit")
    })
    .tooltip(if editing {
        pw_i18n::t("home.categories.done")
    } else {
        pw_i18n::t("home.categories.edit")
    })
    .accessibility_label(if editing {
        pw_i18n::t("home.categories.done")
    } else {
        pw_i18n::t("home.categories.edit")
    })
    .on_click(move |_, _, cx| {
        edit_model.update(cx, |model, cx| {
            let Some(home) = model.app.home_mut() else {
                return;
            };
            match kind {
                CategoryKind::Maps => home.set_categories_editing(!editing),
                CategoryKind::Characters => {
                    home.set_character_categories_editing(!editing);
                }
                CategoryKind::Notes => {}
            }
            cx.notify();
        });
    });
    let new_model = model.clone();
    let new_label = match kind {
        CategoryKind::Notes => pw_i18n::t("home.note.folder.new"),
        _ => pw_i18n::t("home.categories.new"),
    };
    let new = Button::new(match kind {
        CategoryKind::Maps => "pw-home-categories-new",
        CategoryKind::Characters => "pw-home-character-categories-new",
        CategoryKind::Notes => "pw-home-new-note-folder",
    })
    .ghost()
    .h(px(30.0))
    .icon(
        Icon::default()
            .path(if kind == CategoryKind::Notes {
                "icons/folder-plus.svg"
            } else {
                "icons/plus.svg"
            })
            .w(px(13.0))
            .h(px(13.0))
            .text_color(cx.theme().muted_foreground),
    )
    .label(new_label)
    .tooltip(new_label)
    .accessibility_label(new_label)
    .on_click(move |_, _, cx| {
        new_model.update(cx, |model, cx| {
            let Some(home) = model.app.home_mut() else {
                return;
            };
            match kind {
                CategoryKind::Maps => {
                    home.set_categories_editing(true);
                    home.set_new_category_open(true);
                }
                CategoryKind::Characters => {
                    home.set_character_categories_editing(true);
                    home.set_new_character_category_open(true);
                }
                CategoryKind::Notes => {
                    model.app.home_open_note_folder_field();
                }
            }
            cx.notify();
        });
    });
    let mut group = div().flex().items_center().gap(px(6.0));
    if kind != CategoryKind::Notes {
        group = group.child(edit);
    }
    group.child(new).into_any_element()
}

/// The one section header: the primary action, any layout control, and the
/// category controls at the far edge. Every collection uses this anatomy, so
/// moving between Maps, Characters and Notes never moves the New control.
fn section_header(
    primary: AnyElement,
    layout: Option<AnyElement>,
    categories: AnyElement,
) -> AnyElement {
    let mut left = div().flex().items_center().gap(px(8.0)).child(primary);
    if let Some(layout) = layout {
        left = left.child(layout);
    }
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(left)
        .child(categories)
        .into_any_element()
}

/// The one collapsible category header, for Maps and Characters.
fn category_header(
    kind: CategoryKind,
    folder: Option<String>,
    label: String,
    count: usize,
    collapsed: bool,
    model: &Entity<Model>,
    cx: &App,
) -> gpui_kit::Stateful<Div> {
    let toggle_model = model.clone();
    let toggle_folder = folder.clone();
    div()
        .id(match (&folder, kind) {
            (Some(folder), CategoryKind::Maps) => format!("pw-home-category-{folder}"),
            (None, CategoryKind::Maps) => "pw-home-category-all".to_string(),
            (Some(folder), CategoryKind::Characters) => {
                format!("pw-home-character-category-{folder}")
            }
            (None, CategoryKind::Characters) => "pw-home-character-category-all".to_string(),
            _ => "pw-home-note-category".to_string(),
        })
        .h(px(34.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .px(px(4.0))
        .rounded(px(6.0))
        .border_1()
        .border_color(cx.theme().background)
        .cursor_pointer()
        .debug_selector(move || match kind {
            CategoryKind::Maps => "pw-home-category-header".to_string(),
            CategoryKind::Characters => "pw-home-character-category-header".to_string(),
            CategoryKind::Notes => "pw-home-note-category-header".to_string(),
        })
        .hover(|style| style.border_color(cx.theme().muted_foreground))
        .role(gpui_kit::Role::Button)
        .aria_label(pw_i18n::t_args(
            "home.categories.toggle",
            &[("category", &label)],
        ))
        .aria_expanded(!collapsed)
        .on_click(move |_, _, cx| {
            let folder = toggle_folder.clone();
            toggle_model.update(cx, |model, cx| {
                let Some(home) = model.app.home_mut() else {
                    return;
                };
                match kind {
                    CategoryKind::Maps => home.toggle_category(folder.as_deref()),
                    CategoryKind::Characters => {
                        home.toggle_character_category(folder.as_deref());
                    }
                    CategoryKind::Notes => {}
                }
                cx.notify();
            });
        })
        .child(
            Icon::default()
                .path(if collapsed {
                    "icons/chevron-right.svg"
                } else {
                    "icons/chevron-down.svg"
                })
                .w(px(14.0))
                .h(px(14.0))
                .text_color(cx.theme().muted_foreground),
        )
        .child(
            Icon::default()
                .path(if folder.is_some() {
                    "icons/folder.svg"
                } else {
                    "icons/layers.svg"
                })
                .w(px(15.0))
                .h(px(15.0))
                .text_color(cx.theme().muted_foreground),
        )
        .child(
            div()
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(cx.theme().foreground)
                .child(label.clone()),
        )
        .child(
            div()
                .text_size(px(11.0))
                .text_color(cx.theme().muted_foreground)
                .child(count.to_string()),
        )
}

/// One of the welcome screen's two ways in: the button and one line about
/// what it does.
fn home_action_column(button: AnyElement, description: &'static str, cx: &App) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .w(px(268.0))
        .child(button)
        .child(
            div()
                .text_size(px(11.0))
                .text_color(cx.theme().muted_foreground)
                .child(description),
        )
        .into_any_element()
}

/// A one-line report above the tabs: an icon, a word and the message.
///
/// It is a status, so it is never colour alone: the icon's shape and the
/// sentence both say what happened. The ink is the theme's foreground in both
/// states — Default Light's success is 2.28:1 and its warning 1.92:1 on the
/// popover, so no status colour can carry a 14 px icon there either. The
/// shape carries the state; the word carries the meaning.
pub(crate) fn home_status_line(id: &'static str, message: &str, ok: bool, cx: &App) -> AnyElement {
    let icon = if ok {
        "icons/circle-check.svg"
    } else {
        "icons/triangle-alert.svg"
    };
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(8.0))
        .h(px(32.0))
        .px(px(10.0))
        .rounded(px(8.0))
        .bg(cx.theme().popover)
        .border_1()
        .border_color(cx.theme().border)
        .role(gpui_kit::Role::Alert)
        .aria_label(message.to_string())
        .child(
            Icon::default()
                .path(icon)
                .w(px(14.0))
                .h(px(14.0))
                .flex_shrink_0()
                .text_color(cx.theme().foreground),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(12.0))
                .text_color(cx.theme().foreground)
                .truncate()
                .child(message.to_string()),
        )
        .into_any_element()
}

/// The payload a category header drags: its name and its place in the order.
#[derive(Clone)]
struct CategoryDrag {
    name: String,
    from: usize,
}

/// The small card that follows the pointer while a category is dragged.
struct CategoryDragPreview {
    name: String,
}

impl Render for CategoryDragPreview {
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
            .child(self.name.clone())
    }
}

/// The maps whose files changed most recently, across every campaign.
///
/// This is the only "recent" the app can honestly claim on a cold start: the
/// scan already reads each map's modification time, and no usage log is kept.
fn recent_maps(
    campaigns: &[pw_store::library::Campaign],
    limit: usize,
) -> Vec<(crate::HomeRow, std::time::SystemTime)> {
    let mut rows: Vec<(crate::HomeRow, std::time::SystemTime)> = campaigns
        .iter()
        .enumerate()
        .flat_map(|(campaign, entry)| {
            entry
                .maps
                .iter()
                .enumerate()
                .filter_map(move |(map, item)| {
                    item.modified
                        .map(|when| (crate::HomeRow { campaign, map }, when))
                })
        })
        .collect();
    rows.sort_by_key(|row| std::cmp::Reverse(row.1));
    rows.truncate(limit);
    rows
}

/// The campaigns holding the most recently changed maps.
fn recent_campaigns(
    campaigns: &[pw_store::library::Campaign],
    limit: usize,
) -> Vec<(usize, std::time::SystemTime)> {
    let mut rows: Vec<(usize, std::time::SystemTime)> = campaigns
        .iter()
        .enumerate()
        .filter_map(|(index, campaign)| {
            campaign
                .maps
                .iter()
                .filter_map(|map| map.modified)
                .max()
                .map(|when| (index, when))
        })
        .collect();
    rows.sort_by_key(|row| std::cmp::Reverse(row.1));
    rows.truncate(limit);
    rows
}

/// How long ago a file changed, in the words a person uses.
pub(crate) fn relative_time(when: std::time::SystemTime, now: std::time::SystemTime) -> String {
    let seconds = now.duration_since(when).unwrap_or_default().as_secs();
    if seconds < 60 {
        pw_i18n::t("home.recent.just_now").to_string()
    } else if seconds < 3_600 {
        pw_i18n::t_args(
            "home.recent.minutes",
            &[("count", &(seconds / 60).to_string())],
        )
    } else if seconds < 86_400 {
        pw_i18n::t_args(
            "home.recent.hours",
            &[("count", &(seconds / 3_600).to_string())],
        )
    } else {
        pw_i18n::t_args(
            "home.recent.days",
            &[("count", &(seconds / 86_400).to_string())],
        )
    }
}

/// Where a menu opens: at the pointer when it has one, else at the anchor the
/// keyboard gives it, kept inside the window.
///
/// A context menu belongs where the press happened. The menu is 240 wide and
/// at most 220 high (the campaign menu is the taller of the two), so the
/// clamp keeps every row reachable even for a press in the last few pixels of
/// the window.
pub(crate) fn menu_origin(
    at: Option<(f32, f32)>,
    fallback: (f32, f32),
    window: (f32, f32),
    size: (f32, f32),
) -> (f32, f32) {
    const MARGIN: f32 = 8.0;
    let (x, y) = at.unwrap_or(fallback);
    let left = x.min(window.0 - size.0 - MARGIN).max(MARGIN);
    let top = y.min(window.1 - size.1 - MARGIN).max(MARGIN);
    (left, top)
}

impl DmView {
    /// Draw the start screen.
    ///
    /// It fills the window with the theme's background instead of the map:
    /// no fog is built, no chrome is drawn, and the only interactive things
    /// are the campaign list, the tabs, the map cards, the actions and the
    /// modal in front.
    pub(crate) fn home_screen(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let model = self.model.clone();
        model.update(cx, |model, cx| model.launch_home_dialog(cx));
        // The panel sheet lays itself out against this size, and the editor
        // path is what normally records it. The start screen records its own.
        let viewport = window.viewport_size();
        self.model.update(cx, |model, _| {
            model.last_logical = (viewport.width.as_f32(), viewport.height.as_f32());
        });

        let snapshot = {
            let model = self.model.read(cx);
            let Some(home) = model.app.home() else {
                return div()
                    .size_full()
                    .bg(cx.theme().background)
                    .into_any_element();
            };
            HomeSnapshot {
                campaigns: {
                    let mut lines: Vec<CampaignLine> = home
                        .campaigns()
                        .iter()
                        .map(|campaign| {
                            let maps = campaign.maps.len();
                            let count = if maps == 0 {
                                pw_i18n::t("home.no_maps").to_string()
                            } else {
                                count_label(maps, "home.count.map")
                            };
                            let meta = match campaign.kind {
                                pw_store::library::CampaignKind::Campaign => count,
                                pw_store::library::CampaignKind::LooseFolder => pw_i18n::t_args(
                                    "home.campaign.meta",
                                    &[
                                        ("kind", pw_i18n::t("home.kind.loose_folder")),
                                        ("count", &count),
                                    ],
                                ),
                            };
                            CampaignLine {
                                name: campaign.name.clone(),
                                meta,
                                kind: campaign.kind,
                                missing: false,
                                icon: pw_app::home::has_icon(campaign)
                                    .then(|| pw_app::home::icon_path(campaign)),
                            }
                        })
                        .collect();
                    // The campaign whose folder disappeared keeps a row, so
                    // the DM can see which one went missing rather than
                    // watching it vanish from the list.
                    if let Some(path) = home.missing_campaign.as_ref() {
                        lines.push(CampaignLine {
                            name: path
                                .file_name()
                                .map(|name| name.to_string_lossy().into_owned())
                                .unwrap_or_else(|| pw_i18n::t("home.menu.a_campaign").to_string()),
                            meta: pw_i18n::t("home.campaign.folder_gone").to_string(),
                            kind: pw_store::library::CampaignKind::Campaign,
                            missing: true,
                            icon: None,
                        });
                    }
                    lines
                },
                opened: home.opened_index(),
                selection: home.campaign_selection,
                section: home.section(),
                focus: home.focus(),
                maps: home
                    .rows
                    .iter()
                    .enumerate()
                    .filter_map(|(index, row)| {
                        home.map(*row).map(|map| MapLine {
                            index,
                            row: *row,
                            name: map.name.clone(),
                            meta: map_meta(map),
                            folder: map.folder.clone(),
                        })
                    })
                    .collect(),
                map_selection: home.selection,
                characters: home
                    .characters()
                    .iter()
                    .map(|entry| CharacterLine {
                        name: entry.character.name().to_string(),
                        initials: initials(entry.character.name()),
                        detail: character_detail(&entry.character),
                        folder: entry.folder.clone(),
                    })
                    .collect(),
                media: model.app.media.index.entries.len(),
                notes: home
                    .notes()
                    .iter()
                    .map(|entry| NoteLine {
                        title: entry.note.title.clone(),
                        excerpt: note_excerpt(&entry.note.title, &entry.note.body),
                        relative_path: entry.relative_path.clone(),
                        date: note_updated(&entry.path),
                    })
                    .collect(),
                preview: home
                    .opened_index()
                    .is_none()
                    .then(|| home.selected_campaign())
                    .flatten()
                    .map(|campaign| CampaignPreview {
                        index: home.campaign_selection,
                        name: campaign.name.clone(),
                        maps: campaign.maps.len(),
                        meta: pw_i18n::t_args(
                            "home.campaign.meta",
                            &[
                                (
                                    "kind",
                                    match campaign.kind {
                                        pw_store::library::CampaignKind::Campaign => {
                                            pw_i18n::t("home.kind.campaign")
                                        }
                                        pw_store::library::CampaignKind::LooseFolder => {
                                            pw_i18n::t("home.kind.loose_folder")
                                        }
                                    },
                                ),
                                ("count", &count_label(campaign.maps.len(), "home.count.map")),
                            ],
                        ),
                        row: (!campaign.maps.is_empty()).then_some(crate::HomeRow {
                            campaign: home.campaign_selection,
                            map: 0,
                        }),
                    }),
                opened_line: home.opened_campaign().map(|campaign| OpenedLine {
                    name: campaign.name.clone(),
                    kind: match campaign.kind {
                        pw_store::library::CampaignKind::Campaign => {
                            pw_i18n::t("home.kind.campaign")
                        }
                        pw_store::library::CampaignKind::LooseFolder => {
                            pw_i18n::t("home.kind.loose_folder")
                        }
                    },
                    maps: campaign.maps.len(),
                    characters: home.characters().len(),
                    notes: home.notes().len(),
                }),
                missing: home.missing_campaign.as_ref().map(|path| MissingLine {
                    name: path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| pw_i18n::t("home.menu.this_campaign").to_string()),
                    folder: folder_label(path),
                }),
                trash: home
                    .opened_campaign()
                    .map(|campaign| {
                        home.library
                            .trash(campaign)
                            .into_iter()
                            .map(|entry| {
                                let name = entry.name();
                                TrashLine { id: entry.id, name }
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                roots: home.roots().to_vec(),
                scan_errors: home.index.errors.clone(),
                error: home.error.clone(),
                form_open: home.form_is_open(),
                path: home.path().cloned(),
                form: home.form.clone(),
                menu: home.menu,
                menu_at: home.menu_at,
                confirm: home.confirm.clone(),
                rename: home.rename.clone(),
                item_rename: home.item_rename.clone(),
                icon_picker: home.icon_picker,
                icon_picker_error: home.icon_picker_error.clone(),
                action: home.action(),
                preview_height: if window.viewport_size().height < px(700.0) {
                    MAP_PREVIEW_HEIGHT_SHORT
                } else {
                    MAP_PREVIEW_HEIGHT
                },
                folders: home.ordered_folders(),
                character_folders: home.character_folders().to_vec(),
                character_collapsed: home.character_collapsed.clone(),
                character_categories_editing: home.character_categories_editing,
                new_character_category_open: home.new_character_category_open,
                categories_editing: home.categories_editing,
                all_maps_collapsed: home.all_maps_collapsed,
                collapsed: home.collapsed_categories.clone(),
                new_category_open: home.new_category_open,
                note_view: home.note_view(),
                note_rows: home.note_rows(),
                note_move: home.note_move.clone(),
                note_new_folder: home.note_new_folder.clone(),
                note_folder_error: home.note_folder_error.clone(),
                collapsed_note_folders: home.collapsed_note_folders.clone(),
                note_selection: home.note_selection(),
                note_folder_of_selection: home.note_selected_folder(),
                note_errors: home
                    .note_index
                    .as_ref()
                    .map(|index| index.errors.len())
                    .unwrap_or(0),
                note_folders: home
                    .note_index
                    .as_ref()
                    .map(|index| index.folders.clone())
                    .unwrap_or_default(),
                recent_campaigns: {
                    let now = std::time::SystemTime::now();
                    recent_campaigns(home.campaigns(), 4)
                        .into_iter()
                        .map(|(index, when)| {
                            let campaign = &home.campaigns()[index];
                            RecentCampaignLine {
                                index,
                                name: campaign.name.clone(),
                                kind: campaign.kind,
                                maps: campaign.maps.len(),
                                changed: relative_time(when, now),
                                icon: pw_app::home::has_icon(campaign)
                                    .then(|| pw_app::home::icon_path(campaign)),
                            }
                        })
                        .collect()
                },
                recent_maps: {
                    let now = std::time::SystemTime::now();
                    recent_maps(home.campaigns(), 6)
                        .into_iter()
                        .map(|(row, when)| {
                            let campaign = &home.campaigns()[row.campaign];
                            let map = &campaign.maps[row.map];
                            RecentMapLine {
                                row,
                                name: map.name.clone(),
                                campaign: campaign.name.clone(),
                                changed: relative_time(when, now),
                            }
                        })
                        .collect()
                },
            }
        };
        if snapshot.icon_picker.is_some() {
            self.ensure_preset_icons();
        }
        let fallback = snapshot
            .path
            .as_ref()
            .is_some_and(crate::PathRequest::is_unavailable);

        // Proof hook: a capture of the no-campaign pane's lower part. Off
        // unless asked for; the pane keeps the offset while the run lasts.
        if let Some(offset) = std::env::var("PLANEWEAVER_GPUI_HOME_SCROLL")
            .ok()
            .and_then(|value| value.parse::<f32>().ok())
        {
            self.home_welcome_scroll
                .set_offset(gpui_kit::point(px(0.0), px(-offset)));
        }

        let body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .child(self.home_sidebar(&snapshot, cx))
            .child(self.home_main(&snapshot, cx));

        let note_window = self.home_note_window(window, cx);
        let mut root = div()
            .size_full()
            .flex()
            .flex_col()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .track_focus(&self.focus)
            .child(self.home_top_bar(&snapshot, cx))
            .child(body)
            .child(self.home_hint(&snapshot, cx))
            .child(note_window);

        // Focus follows the modal, not every frame: a field the DM clicked
        // keeps the keyboard until the modal changes.
        let shown = if fallback {
            Some(HomeModalShown::Fallback)
        } else if snapshot.form_open {
            Some(HomeModalShown::Form)
        } else if snapshot.confirm.is_some() {
            Some(HomeModalShown::Confirm)
        } else if snapshot.rename.is_some() {
            Some(HomeModalShown::Rename)
        } else if snapshot.item_rename.is_some() {
            Some(HomeModalShown::ItemRename)
        } else if snapshot.icon_picker.is_some() {
            Some(HomeModalShown::IconPicker)
        } else {
            None
        };
        if self.home_modal_shown != shown {
            match shown {
                Some(HomeModalShown::Form) => {
                    let name = snapshot.form.name.clone();
                    self.home_campaign_name_input.update(cx, |state, cx| {
                        state.set_value(name, window, cx);
                    });
                    let handle = self
                        .home_campaign_name_input
                        .read(cx)
                        .presentation()
                        .focus_handle()
                        .clone();
                    window.focus(&handle, cx);
                }
                Some(HomeModalShown::Fallback) => {
                    let typed = snapshot
                        .path
                        .as_ref()
                        .map(|path| path.state.typed().to_string())
                        .unwrap_or_default();
                    self.home_path_input.update(cx, |state, cx| {
                        state.set_value(typed, window, cx);
                    });
                    let handle = self
                        .home_path_input
                        .read(cx)
                        .presentation()
                        .focus_handle()
                        .clone();
                    window.focus(&handle, cx);
                }
                Some(HomeModalShown::Confirm) => {
                    let typed = snapshot
                        .confirm
                        .as_ref()
                        .map(|confirm| confirm.typed().to_string())
                        .unwrap_or_default();
                    self.home_confirm_input.update(cx, |state, cx| {
                        state.set_value(typed, window, cx);
                    });
                    let handle = self
                        .home_confirm_input
                        .read(cx)
                        .presentation()
                        .focus_handle()
                        .clone();
                    window.focus(&handle, cx);
                }
                Some(HomeModalShown::Rename) => {
                    let name = snapshot
                        .rename
                        .as_ref()
                        .map(|rename| rename.name.clone())
                        .unwrap_or_default();
                    self.home_rename_input.update(cx, |state, cx| {
                        state.set_value(name, window, cx);
                    });
                    let handle = self
                        .home_rename_input
                        .read(cx)
                        .presentation()
                        .focus_handle()
                        .clone();
                    window.focus(&handle, cx);
                }
                Some(HomeModalShown::IconPicker) => {
                    window.focus(&self.focus, cx);
                }
                Some(HomeModalShown::ItemRename) => {
                    let name = snapshot
                        .item_rename
                        .as_ref()
                        .map(|rename| rename.name.clone())
                        .unwrap_or_default();
                    self.home_item_rename_input.update(cx, |state, cx| {
                        state.set_value(name, window, cx);
                    });
                    let handle = self
                        .home_item_rename_input
                        .read(cx)
                        .presentation()
                        .focus_handle()
                        .clone();
                    window.focus(&handle, cx);
                }
                None => window.focus(&self.focus, cx),
            }
            self.home_modal_shown = shown;
        }

        // The new-category field is not a modal: it is focused and cleared
        // once when it opens, and a press elsewhere may take the keyboard
        // back without the field being stolen again.
        let modal = snapshot.form_open
            || fallback
            || snapshot.confirm.is_some()
            || snapshot.rename.is_some()
            || snapshot.item_rename.is_some()
            || snapshot.icon_picker.is_some();
        if !modal {
            if snapshot.new_category_open {
                if !self.home_category_shown {
                    self.home_category_shown = true;
                    self.home_category_input.update(cx, |state, cx| {
                        state.set_value("", window, cx);
                    });
                    let handle = self
                        .home_category_input
                        .read(cx)
                        .presentation()
                        .focus_handle()
                        .clone();
                    window.focus(&handle, cx);
                }
            } else {
                if self.home_category_shown {
                    window.focus(&self.focus, cx);
                }
                self.home_category_shown = false;
            }
            // The two Notes fields follow the same rule: focused and cleared
            // once when they open, never stolen back on every frame.
            if snapshot.note_new_folder.is_some() {
                if !self.note_folder_shown {
                    self.note_folder_shown = true;
                    self.note_folder_input.update(cx, |state, cx| {
                        state.set_value("", window, cx);
                    });
                    let handle = self
                        .note_folder_input
                        .read(cx)
                        .presentation()
                        .focus_handle()
                        .clone();
                    window.focus(&handle, cx);
                }
            } else {
                if self.note_folder_shown {
                    window.focus(&self.focus, cx);
                }
                self.note_folder_shown = false;
            }
            if let Some(moving) = &snapshot.note_move {
                if !self.note_move_shown {
                    self.note_move_shown = true;
                    let draft = moving.draft.clone();
                    self.note_move_input.update(cx, |state, cx| {
                        state.set_value(draft, window, cx);
                    });
                    let handle = self
                        .note_move_input
                        .read(cx)
                        .presentation()
                        .focus_handle()
                        .clone();
                    window.focus(&handle, cx);
                }
            } else {
                if self.note_move_shown {
                    window.focus(&self.focus, cx);
                }
                self.note_move_shown = false;
            }
        }

        self.sync_media_field_focus(window, cx);

        if snapshot.form_open
            || fallback
            || snapshot.confirm.is_some()
            || snapshot.rename.is_some()
            || snapshot.item_rename.is_some()
            || snapshot.icon_picker.is_some()
        {
            root = root.child(self.home_modal_layer(
                &super::modal::HomeModalState {
                    form_open: snapshot.form_open,
                    path: snapshot.path.as_ref(),
                    form: &snapshot.form,
                    confirm: snapshot.confirm.as_ref(),
                    rename: snapshot.rename.as_ref(),
                    item_rename: snapshot.item_rename.as_ref(),
                    icon_picker: snapshot.icon_picker,
                    icon_picker_error: snapshot.icon_picker_error.as_deref(),
                },
                cx,
            ));
        }
        if snapshot.menu.is_some() {
            root = root.child(self.home_menu_layer(&snapshot, cx));
        }
        if self.model.read(cx).app.media.menu.is_some() {
            root = root.child(self.home_media_menu_layer(cx));
        }

        let inputs = self.text_inputs(cx);
        // The note surface owns its own fields; a focused field owns every
        // printable key, or `q` would quit the app in the middle of a
        // sentence.
        let note_surface = self.note_surface.clone();
        let content_scroll = self.home_scroll.clone();
        let campaign_scroll = self.home_campaign_scroll.clone();
        let model = self.model.clone();
        root.on_key_down(move |event, window, cx| {
            let typing = inputs.iter().any(|input| {
                input
                    .read(cx)
                    .presentation()
                    .focus_handle()
                    .is_focused(window)
            }) || note_surface
                .as_ref()
                .is_some_and(|surface| surface.read(cx).typing(window, cx));
            let event = event.clone();
            model.update(cx, |model, cx| {
                let before = model
                    .app
                    .home()
                    .map(|home| (home.focus(), home.campaign_selection, home.selection));
                model.key(&event, typing, cx);
                let Some(after) = model
                    .app
                    .home()
                    .map(|home| (home.focus(), home.campaign_selection, home.selection))
                else {
                    return;
                };
                // An arrow that leaves the visible part brings the row it
                // landed on into view instead of moving an unseen highlight.
                match (before, after) {
                    (Some(before), after) if before.0 == after.0 => match after.0 {
                        HomeFocus::Campaigns if before.1 != after.1 => {
                            campaign_scroll.scroll_to_item(after.1)
                        }
                        HomeFocus::Cards if before.2 != after.2 => {
                            content_scroll.scroll_to_item(after.2)
                        }
                        _ => {}
                    },
                    _ => {}
                }
            });
        })
        .into_any_element()
    }

    /// The brand and the three global actions: New campaign, Open map and
    /// Settings, which sits at the far right.
    fn home_top_bar(&self, snapshot: &HomeSnapshot, cx: &mut Context<Self>) -> AnyElement {
        let model = self.model.clone();
        let focus = self.focus.clone();
        let settings_model = self.model.clone();
        let settings_focus = self.focus.clone();
        let settings_selected = snapshot.focus == HomeFocus::Actions && snapshot.action == 2;
        let settings = Button::new("pw-home-settings")
            .ghost()
            .w(px(32.0))
            .h(px(32.0))
            .tab_stop(false)
            .icon(
                Icon::default()
                    .path("icons/settings.svg")
                    .w(px(16.0))
                    .h(px(16.0))
                    .text_color(if settings_selected {
                        cx.theme().primary
                    } else {
                        cx.theme().muted_foreground
                    }),
            )
            .tooltip(pw_i18n::t("home.settings.tooltip"))
            .accessibility_label(pw_i18n::t("panel.settings.title"))
            .on_click(move |_, window, cx| {
                settings_model.update(cx, |model, cx| {
                    model.app.home_open_settings();
                    cx.notify();
                });
                window.focus(&settings_focus, cx);
            })
            .into_any_element();
        let new_selected = snapshot.focus == HomeFocus::Actions && snapshot.action == 0;
        let new_campaign = Button::new("pw-home-new-campaign")
            .outline()
            .h(px(32.0))
            .tab_stop(false)
            .icon(
                Icon::default()
                    .path("icons/plus.svg")
                    .w(px(15.0))
                    .h(px(15.0)),
            )
            .label(pw_i18n::t("home.new_campaign"))
            .tooltip(pw_i18n::t("home.new_campaign.tooltip"))
            .accessibility_label(pw_i18n::t("home.new_campaign"))
            .on_click(move |_, window, cx| {
                model.update(cx, |model, cx| model.home_new_campaign(cx));
                window.focus(&focus, cx);
            })
            .into_any_element();
        let open_model = self.model.clone();
        let open_focus = self.focus.clone();
        let open_selected = snapshot.focus == HomeFocus::Actions && snapshot.action == 1;
        let open_map = Button::new("pw-home-topbar-open-map")
            .outline()
            .h(px(32.0))
            .tab_stop(false)
            .icon(
                Icon::default()
                    .path("icons/file-image.svg")
                    .w(px(15.0))
                    .h(px(15.0)),
            )
            .label(pw_i18n::t("home.open_map"))
            .tooltip(pw_i18n::t("home.open_map.tooltip"))
            .accessibility_label(pw_i18n::t("home.open_map.label"))
            .on_click(move |_, window, cx| {
                open_model.update(cx, |model, cx| {
                    model.home_choose_path(PathTarget::OpenMap, cx)
                });
                window.focus(&open_focus, cx);
            })
            .into_any_element();

        let selected_slot = |selected: bool, theme: &Theme, child: AnyElement| {
            div()
                .when(selected, |slot: Div| {
                    slot.rounded(px(7.0)).border_1().border_color(theme.primary)
                })
                .child(child)
                .into_any_element()
        };

        div()
            .h(px(60.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_between()
            .px(px(20.0))
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(self.brand_mark(30.0))
                    .child(
                        div()
                            .text_size(px(16.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(cx.theme().foreground)
                            .child(pw_i18n::t("app.name")),
                    ),
            )
            .child(
                div()
                    // The group, not each control, carries the keyboard's
                    // focus border, the way the tab group does.
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .p(px(3.0))
                    .rounded(px(9.0))
                    .border_1()
                    .border_color(if snapshot.focus == HomeFocus::Actions {
                        cx.theme().primary
                    } else {
                        cx.theme().background
                    })
                    .child(selected_slot(new_selected, cx.theme(), new_campaign))
                    .child(selected_slot(open_selected, cx.theme(), open_map))
                    .child(selected_slot(settings_selected, cx.theme(), settings)),
            )
            .into_any_element()
    }

    /// The campaigns, the open one marked, and the folder they live in.
    fn home_sidebar(&mut self, snapshot: &HomeSnapshot, cx: &mut Context<Self>) -> AnyElement {
        let refresh_model = self.model.clone();
        let refresh_focus = self.focus.clone();
        let refresh_count = self
            .model
            .read(cx)
            .app
            .home()
            .map(|home| home.refresh_count)
            .unwrap_or(0);
        let refresh_icon = Icon::default()
            .path("icons/refresh-cw.svg")
            .w(px(14.0))
            .h(px(14.0))
            .text_color(cx.theme().muted_foreground);
        let refresh_icon = if refresh_count == 0 {
            refresh_icon.into_any_element()
        } else {
            refresh_icon
                .with_animation(
                    ("pw-home-refresh-spin", refresh_count),
                    Animation::new(Duration::from_millis(600)).with_easing(gpui_kit::ease_in_out),
                    |icon, delta| icon.rotate(gpui_kit::radians(delta * std::f32::consts::TAU)),
                )
                .into_any_element()
        };
        let refresh = Button::new("pw-home-refresh")
            .ghost()
            .w(px(32.0))
            .h(px(32.0))
            .tab_stop(false)
            .child(
                div()
                    .w(px(14.0))
                    .h(px(14.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(refresh_icon),
            )
            .tooltip(pw_i18n::t("home.scan.tooltip"))
            .accessibility_label(pw_i18n::t("home.scan.tooltip"))
            .on_click(move |_, window, cx| {
                refresh_model.update(cx, |model, cx| {
                    model.app.home_refresh_pressed();
                    cx.notify();
                });
                window.focus(&refresh_focus, cx);
            })
            .into_any_element();
        let new_model = self.model.clone();
        let new_focus = self.focus.clone();
        let new_campaign = Button::new("pw-home-sidebar-new-campaign")
            .ghost()
            .w(px(32.0))
            .h(px(32.0))
            .tab_stop(false)
            .icon(
                Icon::default()
                    .path("icons/plus.svg")
                    .w(px(15.0))
                    .h(px(15.0))
                    .text_color(cx.theme().muted_foreground),
            )
            .tooltip(pw_i18n::t("home.new_campaign.tooltip"))
            .accessibility_label(pw_i18n::t("home.new_campaign"))
            .on_click(move |_, window, cx| {
                new_model.update(cx, |model, cx| model.home_new_campaign(cx));
                window.focus(&new_focus, cx);
            })
            .into_any_element();

        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .px(px(16.0))
            .pt(px(16.0))
            .pb(px(8.0))
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(cx.theme().foreground)
                            .child(pw_i18n::t("home.sidebar.campaigns")),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(cx.theme().muted_foreground)
                            .child(snapshot.campaigns.len().to_string()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.0))
                    .child(new_campaign)
                    .child(refresh),
            );

        let mut list = div()
            .id("pw-home-campaigns")
            .flex()
            .flex_col()
            .gap(px(2.0))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.home_campaign_scroll)
            .px(px(8.0))
            .role(gpui_kit::Role::Navigation)
            .aria_label(pw_i18n::t("home.sidebar.campaigns"));
        if snapshot.campaigns.is_empty() {
            // The main pane carries the explanation; the list only says it
            // is empty, so the same sentence is not on screen twice.
            list = list.child(
                div()
                    .px(px(8.0))
                    .py(px(10.0))
                    .text_size(px(11.0))
                    .text_color(cx.theme().muted_foreground)
                    .child(pw_i18n::t("home.sidebar.empty")),
            );
        } else {
            for (index, campaign) in snapshot.campaigns.iter().enumerate() {
                list = list.child(self.home_campaign_row(index, campaign, snapshot, cx));
            }
        }

        let roots = if snapshot.roots.is_empty() {
            pw_i18n::t("home.roots.none").to_string()
        } else if snapshot.roots.len() == 1 {
            folder_label(&snapshot.roots[0])
        } else {
            pw_i18n::t_args(
                "home.roots.and_more",
                &[
                    ("first", &folder_label(&snapshot.roots[0])),
                    ("count", &(snapshot.roots.len() - 1).to_string()),
                ],
            )
        };
        let change_model = self.model.clone();
        let change_focus = self.focus.clone();
        let change = Button::new("pw-home-change-roots")
            .ghost()
            .h(px(24.0))
            .icon(
                Icon::default()
                    .path("icons/folder.svg")
                    .w(px(13.0))
                    .h(px(13.0))
                    .text_color(cx.theme().muted_foreground),
            )
            .label(pw_i18n::t("home.roots.change"))
            .tooltip(pw_i18n::t("home.roots.change.tooltip"))
            .accessibility_label(pw_i18n::t("home.roots.change.label"))
            .on_click(move |_, window, cx| {
                change_model.update(cx, |model, cx| {
                    model.app.home_open_settings();
                    cx.notify();
                });
                window.focus(&change_focus, cx);
            })
            .into_any_element();
        let mut footer = div()
            .flex()
            .flex_col()
            .gap(px(3.0))
            .px(px(16.0))
            .py(px(12.0))
            .border_t_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(cx.theme().muted_foreground)
                    .child(pw_i18n::t("home.roots.looking_in")),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(11.0))
                            .text_color(cx.theme().muted_foreground)
                            .truncate()
                            .child(roots),
                    )
                    .child(change),
            );
        for (index, failure) in snapshot.scan_errors.iter().take(2).enumerate() {
            footer = footer.child(
                div()
                    .id(("pw-home-scan-error", index))
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .child(
                        Icon::default()
                            .path("icons/triangle-alert.svg")
                            .w(px(12.0))
                            .h(px(12.0))
                            .text_color(cx.theme().warning),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .text_size(px(11.0))
                            .text_color(cx.theme().foreground)
                            .truncate()
                            .child(pw_i18n::t_args(
                                "home.scan.failed",
                                &[("folder", &folder_label(&failure.root))],
                            )),
                    )
                    .role(gpui_kit::Role::Alert)
                    .aria_label(pw_i18n::t_args(
                        "home.scan.failed.reason",
                        &[
                            ("folder", &folder_label(&failure.root)),
                            ("reason", &failure.reason),
                        ],
                    )),
            );
        }

        div()
            .w(px(HOME_SIDEBAR))
            .h_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .border_r_1()
            .border_color(cx.theme().border)
            .child(header)
            .child(list)
            .child(footer)
            .into_any_element()
    }

    /// One campaign in the list: its name, its size, whether it is open, and
    /// its overflow menu.
    fn home_campaign_row(
        &mut self,
        index: usize,
        campaign: &CampaignLine,
        snapshot: &HomeSnapshot,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let model = self.model.clone();
        let hover_model = self.model.clone();
        let row_focus = self.focus.clone();
        let open = snapshot.opened == Some(index) && !campaign.missing;
        let selected = !campaign.missing && snapshot.selection == index;
        let focused = selected && snapshot.focus == HomeFocus::Campaigns;
        // Selection is a fact about which campaign the rail points at, so it
        // is drawn whether or not the rail has the keyboard. Hover lifts the
        // edge to the primary border, the same edge focus uses.
        let hover_border = cx.theme().primary;
        // The border is always one pixel so a focused row does not change
        // the list's rhythm; unfocused, it is the row's own ground. Hover
        // lifts the edge rather than the fill, because the muted fill under
        // 11 px secondary ink is below 4.5:1 in the light theme.
        let resting_border = if selected {
            cx.theme().primary
        } else if open {
            cx.theme().muted
        } else {
            cx.theme().background
        };
        let (icon, icon_color) = if campaign.missing {
            ("icons/triangle-alert.svg", cx.theme().warning)
        } else {
            match campaign.kind {
                pw_store::library::CampaignKind::Campaign => (
                    "icons/book-open.svg",
                    if open {
                        cx.theme().primary
                    } else {
                        cx.theme().muted_foreground
                    },
                ),
                pw_store::library::CampaignKind::LooseFolder => (
                    "icons/folder.svg",
                    if open {
                        cx.theme().primary
                    } else {
                        cx.theme().muted_foreground
                    },
                ),
            }
        };
        let icon_image = campaign
            .icon
            .as_ref()
            .and_then(|path| self.campaign_icon(path, cx));
        let has_icon_image = icon_image.is_some();
        let tile = div()
            .w(px(32.0))
            .h(px(32.0))
            .flex_shrink_0()
            .rounded(px(6.0))
            .overflow_hidden()
            .bg(cx.theme().muted)
            .border_1()
            .border_color(cx.theme().border)
            .flex()
            .items_center()
            .justify_center()
            .when_some(icon_image, |tile, image| {
                tile.child(
                    img(ImageSource::Render(image))
                        .object_fit(ObjectFit::Cover)
                        .size_full(),
                )
            })
            .when(!has_icon_image, |tile| {
                tile.child(
                    Icon::default()
                        .path(icon)
                        .w(px(16.0))
                        .h(px(16.0))
                        .text_color(icon_color),
                )
            });
        let label = if campaign.missing {
            pw_i18n::t_args("home.campaign.row.gone_label", &[("name", &campaign.name)])
        } else {
            pw_i18n::t_args(
                "home.campaign.row.open_label",
                &[("name", &campaign.name), ("meta", &campaign.meta)],
            )
        };
        let description = if campaign.missing {
            pw_i18n::t("home.campaign.missing.description").to_string()
        } else if open {
            pw_i18n::t("home.campaign.open.description").to_string()
        } else {
            pw_i18n::t("home.preview.description").to_string()
        };
        let mut row = div()
            .id(("pw-home-campaign", index))
            .h(px(52.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(10.0))
            .px(px(10.0))
            .rounded(px(8.0))
            .bg(if open || selected {
                cx.theme().muted
            } else {
                cx.theme().background
            })
            .border_1()
            .border_color(if focused {
                cx.theme().primary
            } else {
                resting_border
            })
            .role(gpui_kit::Role::Button)
            .aria_label(label)
            .aria_description(description)
            .when(focused, |row| row.aria_active_descendant())
            .child(tile)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(1.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if campaign.missing {
                                cx.theme().muted_foreground
                            } else {
                                cx.theme().foreground
                            })
                            .truncate()
                            .child(campaign.name.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .when(open, |line| {
                                line.child(
                                    div()
                                        .debug_selector(|| "pw-home-open-indicator".into())
                                        .child(
                                            Icon::default()
                                                .path("icons/circle-dot.svg")
                                                .w(px(11.0))
                                                .h(px(11.0))
                                                .text_color(cx.theme().primary),
                                        ),
                                )
                            })
                            .child(
                                div()
                                    .min_w_0()
                                    .text_size(px(11.0))
                                    .text_color(if open {
                                        cx.theme().foreground
                                    } else {
                                        cx.theme().muted_foreground
                                    })
                                    .truncate()
                                    .child(campaign.meta.clone()),
                            ),
                    ),
            );
        if !campaign.missing {
            // The overflow button is on every campaign row, and always
            // present for the row the keyboard is on, so its menu is never
            // pointer-only. It carries the row's selected state too: the
            // menu belongs to the campaign the rail points at, and an
            // unmarked button read as belonging to no row in particular.
            let menu_model = self.model.clone();
            let right_model = self.model.clone();
            let selected_mark = selected;
            let more = Button::new(("pw-home-campaign-more", index))
                .ghost()
                .w(px(32.0))
                .h(px(32.0))
                .tab_stop(false)
                .icon(
                    Icon::default()
                        .path("icons/ellipsis.svg")
                        .w(px(15.0))
                        .h(px(15.0))
                        .text_color(if selected_mark || open {
                            cx.theme().primary
                        } else {
                            cx.theme().muted_foreground
                        }),
                )
                .when(selected_mark, |button| {
                    button
                        .bg(cx.theme().popover)
                        .border_1()
                        .border_color(cx.theme().primary)
                        .debug_selector(|| "pw-home-campaign-more-selected".into())
                })
                .hover(|style| style.bg(cx.theme().muted))
                .tooltip(pw_i18n::t_args(
                    "home.more_actions",
                    &[("name", &campaign.name)],
                ))
                .accessibility_label(pw_i18n::t_args(
                    "home.more_actions",
                    &[("name", &campaign.name)],
                ))
                .on_click(move |event, _, cx| {
                    // The menu belongs to the row, but the press that opens it
                    // is the button's, not the row's: without this the row
                    // opens the campaign and closes the menu in the same
                    // gesture.
                    cx.stop_propagation();
                    let at = event.position();
                    let at = (at.x.as_f32(), at.y.as_f32());
                    menu_model.update(cx, |model, cx| {
                        model.app.home_open_campaign_menu_at(index, at);
                        cx.notify();
                    });
                })
                .into_any_element();
            row = row
                .child(more)
                .cursor_pointer()
                .hover(move |style| style.border_color(hover_border))
                // A right-click on the row is the row's own menu, at the
                // pointer, and never the campaign's press.
                .on_mouse_down(MouseButton::Right, move |event, _, cx| {
                    cx.stop_propagation();
                    let at = (event.position.x.as_f32(), event.position.y.as_f32());
                    right_model.update(cx, |model, cx| {
                        model.app.home_open_campaign_menu_at(index, at);
                        cx.notify();
                    });
                });
            // The pointer previews the campaign in the pane beside the list;
            // only a press opens it.
            row = row
                .on_hover(move |hovered, _, cx| {
                    if *hovered {
                        hover_model.update(cx, |model, cx| {
                            model.app.home_select_campaign(index);
                            cx.notify();
                        });
                    }
                })
                .on_click(move |_, window, cx| {
                    model.update(cx, |model, cx| {
                        model.app.home_open_campaign(index);
                        cx.notify();
                    });
                    window.focus(&row_focus, cx);
                });
        }
        row.into_any_element()
    }

    /// The open campaign, or the way into one.
    fn home_main(&mut self, snapshot: &HomeSnapshot, cx: &mut Context<Self>) -> AnyElement {
        let mut main = div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(HOME_GAP))
            .px(px(HOME_PAD))
            .pt(px(20.0))
            .pb(px(16.0));
        if let Some(missing) = &snapshot.missing {
            return main
                .child(self.home_missing_campaign(missing, cx))
                .into_any_element();
        }
        match &snapshot.opened_line {
            None => {
                main = main.child(
                    div()
                        .id("pw-home-welcome-scroll")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .track_scroll(&self.home_welcome_scroll)
                        .child(self.home_welcome(snapshot, cx)),
                );
            }
            Some(opened) => {
                // The note floats over this screen; the campaign header, the
                // tabs and the section stay exactly where they were, so the
                // list is still there when the note closes.
                main = main.child(self.home_campaign_header(opened, cx));
                if let Some(error) = &snapshot.error {
                    main = main.child(home_status_line("pw-home-error", error, false, cx));
                }
                main = main.child(self.home_tabs(snapshot, cx));
                main = match snapshot.section {
                    HomeSection::Maps => main.child(self.home_maps(snapshot, cx)),
                    HomeSection::Characters => main.child(self.home_characters(snapshot, cx)),
                    HomeSection::Notes => main.child(self.home_notes(snapshot, cx)),
                    HomeSection::Media => main.child(self.home_media(snapshot, cx)),
                };
            }
        }
        main.into_any_element()
    }

    /// The state a campaign whose folder disappeared leaves: named, with the
    /// path it was at, and one way to look again.
    fn home_missing_campaign(&self, missing: &MissingLine, cx: &mut Context<Self>) -> AnyElement {
        let model = self.model.clone();
        let focus = self.focus.clone();
        let scan = Button::new("pw-home-missing-scan")
            .outline()
            .h(px(34.0))
            .icon(
                Icon::default()
                    .path("icons/refresh-cw.svg")
                    .w(px(15.0))
                    .h(px(15.0)),
            )
            .label(pw_i18n::t("home.scan_again"))
            .tooltip(pw_i18n::t("home.scan_again.tooltip"))
            .accessibility_label(pw_i18n::t("home.scan.tooltip"))
            .on_click(move |_, window, cx| {
                model.update(cx, |model, cx| {
                    model.app.refresh_home();
                    cx.notify();
                });
                window.focus(&focus, cx);
            })
            .into_any_element();
        div()
            .id("pw-home-missing")
            .flex()
            .flex_col()
            .items_start()
            .gap(px(8.0))
            .p(px(20.0))
            .max_w(px(620.0))
            .rounded(px(12.0))
            .bg(cx.theme().popover)
            .border_1()
            .border_color(cx.theme().danger)
            .shadow_sm()
            .role(gpui_kit::Role::Alert)
            .aria_label(pw_i18n::t("home.missing.title"))
            .child(
                Icon::default()
                    .path("icons/triangle-alert.svg")
                    .w(px(20.0))
                    .h(px(20.0))
                    .text_color(cx.theme().foreground),
            )
            .child(
                div()
                    .id("pw-home-missing-title")
                    .text_size(px(15.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(cx.theme().foreground)
                    .role(gpui_kit::Role::Heading)
                    .aria_level(1)
                    .child(pw_i18n::t("home.missing.title")),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(cx.theme().foreground)
                    .child(pw_i18n::t_args(
                        "home.missing.body",
                        &[("name", &missing.name), ("folder", &missing.folder)],
                    )),
            )
            .child(div().mt(px(4.0)).child(scan))
            .into_any_element()
    }

    /// The screen with no campaign open: the selected campaign as a large
    /// preview, and the two ways to work without one.
    fn home_welcome(&mut self, snapshot: &HomeSnapshot, cx: &mut Context<Self>) -> AnyElement {
        let no_campaigns = snapshot.campaigns.is_empty();
        let title = if no_campaigns {
            pw_i18n::t("home.welcome.no_campaigns")
        } else {
            pw_i18n::t("home.welcome.choose")
        };
        let lead = if no_campaigns {
            pw_i18n::t("home.welcome.no_campaigns.lead")
        } else {
            pw_i18n::t("home.welcome.choose.lead")
        };
        let create_model = self.model.clone();
        let create_focus = self.focus.clone();
        let create = Button::new("pw-home-welcome-new")
            .primary()
            .h(px(36.0))
            .w_full()
            .tab_stop(false)
            .icon(
                Icon::default()
                    .path("icons/plus.svg")
                    .w(px(15.0))
                    .h(px(15.0)),
            )
            .label(pw_i18n::t("home.new_campaign"))
            .tooltip(pw_i18n::t("home.new_campaign.tooltip"))
            .accessibility_label(pw_i18n::t("home.new_campaign"))
            .on_click(move |_, window, cx| {
                create_model.update(cx, |model, cx| model.home_new_campaign(cx));
                window.focus(&create_focus, cx);
            })
            .into_any_element();
        let folder_model = self.model.clone();
        let folder_focus = self.focus.clone();
        let import_folder = Button::new("pw-home-welcome-import-folder")
            .outline()
            .h(px(36.0))
            .w_full()
            .tab_stop(false)
            .icon(
                Icon::default()
                    .path("icons/folder.svg")
                    .w(px(15.0))
                    .h(px(15.0)),
            )
            .label(pw_i18n::t("home.import_folder"))
            .tooltip(pw_i18n::t("home.import_folder.tooltip"))
            .accessibility_label(pw_i18n::t("home.import_folder.label"))
            .on_click(move |_, window, cx| {
                folder_model.update(cx, |model, cx| {
                    model.home_choose_path(PathTarget::ImportNewCampaign, cx)
                });
                window.focus(&folder_focus, cx);
            })
            .into_any_element();

        let mut pane = div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .id("pw-home-title")
                    .text_size(px(30.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(cx.theme().foreground)
                    .role(gpui_kit::Role::Heading)
                    .aria_level(1)
                    .child(title),
            )
            .child(
                div()
                    .text_size(px(13.0))
                    .text_color(cx.theme().muted_foreground)
                    .child(lead),
            );
        if let Some(preview) = &snapshot.preview {
            pane = pane.child(self.home_preview(preview, cx));
        }
        if !no_campaigns {
            if !snapshot.recent_campaigns.is_empty() {
                pane = pane.child(self.home_recent_campaigns(snapshot, cx));
            }
            if !snapshot.recent_maps.is_empty() {
                pane = pane.child(self.home_recent_maps(snapshot, cx));
            }
            if snapshot.recent_campaigns.is_empty() && snapshot.recent_maps.is_empty() {
                pane = pane.child(
                    div()
                        .text_size(px(11.0))
                        .text_color(cx.theme().muted_foreground)
                        .child(pw_i18n::t("home.recent.none")),
                );
            }
        }
        if no_campaigns {
            let roots = if snapshot.roots.is_empty() {
                pw_i18n::t("home.roots.none").to_string()
            } else {
                snapshot
                    .roots
                    .iter()
                    .map(|root| folder_label(root))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            return pane
                .child(
                    div()
                        .flex()
                        .items_start()
                        .gap(px(16.0))
                        .mt(px(18.0))
                        .child(home_action_column(
                            create,
                            pw_i18n::t("home.new_campaign.description"),
                            cx,
                        ))
                        .child(home_action_column(
                            import_folder,
                            pw_i18n::t("home.import_folder.description"),
                            cx,
                        )),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(cx.theme().muted_foreground)
                        .child(pw_i18n::t_args(
                            "home.roots.looking_in_named",
                            &[("roots", &roots)],
                        )),
                )
                .into_any_element();
        }
        pane.into_any_element()
    }

    /// A section in the no-campaign pane: a label, one honest line about the
    /// data, and the content.
    fn home_recent_section(
        &self,
        title: &str,
        content: AnyElement,
        show_hint: bool,
        cx: &App,
    ) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .mt(px(18.0))
            .child(
                div()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(cx.theme().foreground)
                    .child(title.to_string()),
            )
            .when(show_hint, |section| {
                section.child(
                    div()
                        .text_size(px(11.0))
                        .text_color(cx.theme().muted_foreground)
                        .child(pw_i18n::t("home.recent.hint")),
                )
            })
            .child(content)
            .into_any_element()
    }

    /// Campaigns with the newest map changes, so a DM can pick up where the
    /// files say the work is.
    fn home_recent_campaigns(
        &mut self,
        snapshot: &HomeSnapshot,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut grid = div().flex().flex_wrap().gap(px(10.0));
        for line in &snapshot.recent_campaigns {
            let icon = line
                .icon
                .as_ref()
                .and_then(|path| self.campaign_icon(path, cx));
            let has_icon = icon.is_some();
            let fallback = match line.kind {
                pw_store::library::CampaignKind::Campaign => "icons/book-open.svg",
                pw_store::library::CampaignKind::LooseFolder => "icons/folder.svg",
            };
            let tile = div()
                .w(px(32.0))
                .h(px(32.0))
                .flex_shrink_0()
                .rounded(px(6.0))
                .overflow_hidden()
                .bg(cx.theme().muted)
                .border_1()
                .border_color(cx.theme().border)
                .flex()
                .items_center()
                .justify_center()
                .when_some(icon, |tile, image| {
                    tile.child(
                        img(ImageSource::Render(image))
                            .object_fit(ObjectFit::Cover)
                            .size_full(),
                    )
                })
                .when(!has_icon, |tile| {
                    tile.child(
                        Icon::default()
                            .path(fallback)
                            .w(px(16.0))
                            .h(px(16.0))
                            .text_color(cx.theme().muted_foreground),
                    )
                });
            let model = self.model.clone();
            let focus = self.focus.clone();
            let index = line.index;
            let label = pw_i18n::t_args(
                "home.recent.open",
                &[("name", &line.name), ("changed", &line.changed)],
            );
            grid = grid.child(
                div()
                    .id(("pw-home-recent-campaign", index))
                    .w(px(300.0))
                    .h(px(52.0))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .px(px(10.0))
                    .rounded(px(8.0))
                    .bg(cx.theme().popover)
                    .border_1()
                    .border_color(cx.theme().border)
                    .cursor_pointer()
                    .hover(|style| style.border_color(cx.theme().muted_foreground))
                    .role(gpui_kit::Role::Button)
                    .aria_label(label)
                    .debug_selector(|| "pw-home-recent-campaign".into())
                    .on_click(move |_, window, cx| {
                        model.update(cx, |model, cx| {
                            model.app.home_open_campaign(index);
                            cx.notify();
                        });
                        window.focus(&focus, cx);
                    })
                    .child(tile)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(1.0))
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(cx.theme().foreground)
                                    .truncate()
                                    .child(line.name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(cx.theme().muted_foreground)
                                    .truncate()
                                    .child(format!(
                                        "{} · {}",
                                        count_label(line.maps, "home.count.map"),
                                        line.changed
                                    )),
                            ),
                    ),
            );
        }
        self.home_recent_section(
            pw_i18n::t("home.recent.title"),
            grid.into_any_element(),
            true,
            cx,
        )
    }

    /// Maps whose files changed most recently, across the whole library.
    fn home_recent_maps(&mut self, snapshot: &HomeSnapshot, cx: &mut Context<Self>) -> AnyElement {
        let mut grid = div().flex().flex_wrap().gap(px(14.0));
        for line in &snapshot.recent_maps {
            let image = self.home_thumb(line.row, cx);
            let has_image = image.is_some();
            let model = self.model.clone();
            let row = line.row;
            let label = pw_i18n::t_args(
                "home.recent.map",
                &[
                    ("name", &line.name),
                    ("campaign", &line.campaign),
                    ("changed", &line.changed),
                ],
            );
            grid = grid.child(
                div()
                    .id(("pw-home-recent-map", row.campaign * 1000 + row.map))
                    .w(px(MAP_CARD_WIDTH))
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .rounded(px(12.0))
                    .bg(cx.theme().popover)
                    .border_1()
                    .border_color(cx.theme().border)
                    .shadow_sm()
                    .cursor_pointer()
                    .hover(|style| style.border_color(cx.theme().muted_foreground))
                    .role(gpui_kit::Role::Button)
                    .aria_label(label)
                    .debug_selector(|| "pw-home-recent-map".into())
                    .on_click(move |_, _, cx| {
                        model.update(cx, |model, cx| {
                            model.app.home_open_campaign(row.campaign);
                            model.app.home_select_row(row);
                            model.home_open(cx);
                        });
                    })
                    .child(
                        div().p(px(8.0)).pb(px(0.0)).child(
                            div()
                                .w_full()
                                .h(px(MAP_PREVIEW_HEIGHT_SHORT))
                                .rounded(px(6.0))
                                .overflow_hidden()
                                .bg(cx.theme().muted)
                                .flex()
                                .items_center()
                                .justify_center()
                                .when_some(image, |preview, image| {
                                    preview.child(
                                        img(ImageSource::Render(image))
                                            .object_fit(ObjectFit::Cover)
                                            .size_full(),
                                    )
                                })
                                .when(!has_image, |preview| {
                                    preview.child(
                                        Icon::default()
                                            .path("icons/file-image.svg")
                                            .w(px(22.0))
                                            .h(px(22.0))
                                            .text_color(cx.theme().muted_foreground),
                                    )
                                }),
                        ),
                    )
                    .child(
                        div()
                            .px(px(10.0))
                            .pt(px(8.0))
                            .text_size(px(13.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(cx.theme().foreground)
                            .truncate()
                            .child(line.name.clone()),
                    )
                    .child(
                        div()
                            .px(px(10.0))
                            .pt(px(2.0))
                            .pb(px(8.0))
                            .text_size(px(11.0))
                            .text_color(cx.theme().muted_foreground)
                            .truncate()
                            .child(format!("{} · {}", line.campaign, line.changed)),
                    ),
            );
        }
        self.home_recent_section(
            pw_i18n::t("home.recent.maps"),
            grid.into_any_element(),
            false,
            cx,
        )
    }

    /// The campaign the list points at: its first map, its name and one
    /// button. The whole card opens it, so a DM can aim at the picture.
    fn home_preview(&mut self, preview: &CampaignPreview, cx: &mut Context<Self>) -> AnyElement {
        let image = preview.row.and_then(|row| self.home_thumb(row, cx));
        let has_image = image.is_some();
        let model = self.model.clone();
        let focus = self.focus.clone();
        let index = preview.index;
        let label = pw_i18n::tn(
            "home.preview.open_label",
            preview.maps as u64,
            &[("name", &preview.name)],
        );
        div()
            .id("pw-home-preview")
            .w_full()
            .max_w(px(720.0))
            .mt(px(10.0))
            .p(px(12.0))
            .flex()
            .items_center()
            .gap(px(16.0))
            .rounded(px(12.0))
            .bg(cx.theme().popover)
            .border_1()
            .border_color(cx.theme().border)
            .shadow_sm()
            .cursor_pointer()
            .hover(|style| style.border_color(cx.theme().muted_foreground))
            .role(gpui_kit::Role::Button)
            .aria_label(label)
            .aria_description(pw_i18n::t("home.preview.description"))
            .on_click(move |_, window, cx| {
                model.update(cx, |model, cx| {
                    model.app.home_open_campaign(index);
                    cx.notify();
                });
                window.focus(&focus, cx);
            })
            .child(
                div()
                    .w(px(240.0))
                    .h(px(135.0))
                    .flex_shrink_0()
                    .rounded(px(8.0))
                    .overflow_hidden()
                    .bg(cx.theme().muted)
                    .flex()
                    .items_center()
                    .justify_center()
                    .when_some(image, |picture, image| {
                        picture.child(
                            img(ImageSource::Render(image))
                                .object_fit(ObjectFit::Cover)
                                .size_full(),
                        )
                    })
                    .when(!has_image, |picture| {
                        picture.child(
                            Icon::default()
                                .path("icons/file-image.svg")
                                .w(px(22.0))
                                .h(px(22.0))
                                .text_color(cx.theme().muted_foreground),
                        )
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h(px(135.0))
                    .flex()
                    .flex_col()
                    .justify_between()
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
                                    .truncate()
                                    .child(preview.name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(cx.theme().muted_foreground)
                                    .truncate()
                                    .child(preview.meta.clone()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .self_end()
                            .h(px(32.0))
                            .px(px(12.0))
                            .rounded(px(8.0))
                            .bg(cx.theme().primary)
                            .text_size(px(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(cx.theme().primary_foreground)
                            .child(pw_i18n::t("home.preview.open"))
                            .child(
                                Icon::default()
                                    .path("icons/chevron-right.svg")
                                    .w(px(14.0))
                                    .h(px(14.0))
                                    .text_color(cx.theme().primary_foreground),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// The open campaign's name, its size and its one action: close the
    /// campaign. Adding a map belongs to the Maps section's own header.
    fn home_campaign_header(&self, opened: &OpenedLine, cx: &mut Context<Self>) -> AnyElement {
        let meta = pw_i18n::t_args(
            "home.campaign.header.meta",
            &[
                ("kind", opened.kind),
                ("maps", &count_label(opened.maps, "home.count.map")),
                (
                    "characters",
                    &count_label(opened.characters, "home.count.character"),
                ),
                ("notes", &count_label(opened.notes, "home.count.note")),
            ],
        );
        let close_model = self.model.clone();
        let close_focus = self.focus.clone();
        let close = Button::new("pw-home-close-campaign")
            .ghost()
            .w(px(34.0))
            .h(px(34.0))
            .tab_stop(false)
            .icon(
                Icon::default()
                    .path("icons/book-x.svg")
                    .w(px(15.0))
                    .h(px(15.0))
                    .text_color(cx.theme().muted_foreground),
            )
            .tooltip(pw_i18n::t("home.close_campaign.tooltip"))
            .accessibility_label(pw_i18n::t("home.close_campaign.label"))
            .on_click(move |_, window, cx| {
                close_model.update(cx, |model, cx| model.home_close_campaign(cx));
                window.focus(&close_focus, cx);
            })
            .into_any_element();
        div()
            .flex()
            .items_start()
            .justify_between()
            .gap(px(16.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(px(2.0))
                    .child(
                        div()
                            .id("pw-home-campaign-title")
                            .text_size(px(30.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(cx.theme().foreground)
                            .truncate()
                            .role(gpui_kit::Role::Heading)
                            .aria_level(1)
                            .child(opened.name.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(cx.theme().muted_foreground)
                            .truncate()
                            .child(meta),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .flex_shrink_0()
                    .child(close),
            )
            .into_any_element()
    }

    /// Maps / Characters / Notes, with how much each one holds.
    fn home_tabs(&self, snapshot: &HomeSnapshot, cx: &mut Context<Self>) -> AnyElement {
        let counts = [
            (HomeSection::Maps, "icons/map.svg", snapshot.maps.len()),
            (
                HomeSection::Characters,
                "icons/users.svg",
                snapshot.characters.len(),
            ),
            (
                HomeSection::Notes,
                "icons/notebook-text.svg",
                snapshot.notes.len(),
            ),
            (HomeSection::Media, "icons/images.svg", snapshot.media),
        ];
        let mut segments = Vec::new();
        for (index, (section, icon, count)) in counts.into_iter().enumerate() {
            segments.push(self.home_tab(index, section, icon, count, snapshot, cx));
        }
        div()
            .id("pw-home-tabs")
            .self_start()
            .flex()
            .items_center()
            .gap(px(4.0))
            .p(px(3.0))
            .rounded(px(10.0))
            .bg(cx.theme().popover)
            .border_1()
            .border_color(if snapshot.focus == HomeFocus::Sections {
                cx.theme().primary
            } else {
                cx.theme().border
            })
            .role(gpui_kit::Role::TabList)
            .aria_label(pw_i18n::t("home.sections.label"))
            .child(div().flex().items_center().gap(px(4.0)).children(segments))
            .into_any_element()
    }

    /// One tab.
    fn home_tab(
        &self,
        index: usize,
        section: HomeSection,
        icon: &'static str,
        count: usize,
        snapshot: &HomeSnapshot,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let model = self.model.clone();
        let tab_focus = self.focus.clone();
        let active = snapshot.section == section;
        let focused = snapshot.focus == HomeFocus::Sections && active;
        let label = pw_i18n::t_args(
            "home.tab.label",
            &[("section", section.label()), ("count", &count.to_string())],
        );
        let hover_border = if active {
            cx.theme().primary
        } else {
            cx.theme().muted_foreground
        };
        div()
            .id(("pw-home-tab", index))
            .h(px(30.0))
            .px(px(10.0))
            .flex()
            .items_center()
            .gap(px(6.0))
            .rounded(px(7.0))
            .bg(if active {
                cx.theme().primary
            } else {
                cx.theme().popover
            })
            .border_1()
            .border_color(if active {
                cx.theme().primary
            } else {
                cx.theme().popover
            })
            .cursor_pointer()
            .hover(move |style| style.border_color(hover_border))
            .role(gpui_kit::Role::Tab)
            .aria_label(label)
            .aria_selected(active)
            .when(focused, |tab| tab.aria_active_descendant())
            .on_click(move |_, window, cx| {
                model.update(cx, |model, cx| {
                    model.app.home_set_section(section);
                    model.app.home_set_focus(HomeFocus::Sections);
                    cx.notify();
                });
                window.focus(&tab_focus, cx);
            })
            .child(
                Icon::default()
                    .path(icon)
                    .w(px(14.0))
                    .h(px(14.0))
                    .text_color(if active {
                        cx.theme().primary_foreground
                    } else {
                        cx.theme().muted_foreground
                    }),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if active {
                        cx.theme().primary_foreground
                    } else {
                        cx.theme().muted_foreground
                    })
                    .child(section.label()),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(if active {
                        cx.theme().primary_foreground
                    } else {
                        cx.theme().muted_foreground
                    })
                    .child(count.to_string()),
            )
            .into_any_element()
    }

    /// The open campaign's maps as preview cards, and the campaign's trash.
    fn home_maps(&mut self, snapshot: &HomeSnapshot, cx: &mut Context<Self>) -> AnyElement {
        if snapshot.maps.is_empty() {
            let mut column = div()
                .id("pw-home-maps-column")
                .flex()
                .flex_col()
                .gap(px(12.0))
                .flex_1()
                .min_h_0()
                .child(self.home_empty_section(HomeSection::Maps, cx));
            if !snapshot.trash.is_empty() {
                column = column.child(self.home_recently_deleted(snapshot, cx));
            }
            return column.into_any_element();
        }

        let mut column = div()
            .id("pw-home-maps-column")
            .flex()
            .flex_col()
            .gap(px(10.0))
            .flex_1()
            .min_h_0()
            .child(self.home_maps_header(snapshot, cx));
        if snapshot.new_category_open {
            column = column.child(self.home_new_category_form(snapshot, cx));
        }
        let mut groups = div()
            .id("pw-home-maps")
            .flex()
            .flex_col()
            .gap(px(18.0))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.home_scroll)
            .pb(px(8.0));
        groups = groups.child(self.home_category_group(None, snapshot, cx));
        for (index, folder) in snapshot.folders.iter().enumerate() {
            groups = groups.child(self.home_category_group(
                Some((index, folder.as_str())),
                snapshot,
                cx,
            ));
        }
        column = column.child(groups);
        if !snapshot.trash.is_empty() {
            column = column.child(self.home_recently_deleted(snapshot, cx));
        }
        column.into_any_element()
    }

    /// The Maps tab's one header: Add map, and the shared category controls.
    fn home_maps_header(&self, snapshot: &HomeSnapshot, cx: &mut Context<Self>) -> AnyElement {
        let add_model = self.model.clone();
        let add_focus = self.focus.clone();
        let add = Button::new("pw-home-add-map")
            .outline()
            .h(px(30.0))
            .tab_stop(false)
            .icon(
                Icon::default()
                    .path("icons/image-plus.svg")
                    .w(px(14.0))
                    .h(px(14.0)),
            )
            .label(pw_i18n::t("home.add_map"))
            .tooltip(pw_i18n::t("home.import_into_campaign.tooltip"))
            .accessibility_label(pw_i18n::t("home.import_into_campaign.label"))
            .on_click(move |_, window, cx| {
                add_model.update(cx, |model, cx| {
                    model.home_choose_path(PathTarget::ImportImageIntoOpened, cx)
                });
                window.focus(&add_focus, cx);
            })
            .into_any_element();
        section_header(
            add,
            None,
            category_tools(
                CategoryKind::Maps,
                snapshot.categories_editing,
                &self.model,
                cx,
            ),
        )
    }

    /// The inline new-category field, shown only in edit mode.
    fn home_new_category_form(
        &self,
        _snapshot: &HomeSnapshot,
        _cx: &mut Context<Self>,
    ) -> AnyElement {
        let create_model = self.model.clone();
        let input = self.home_category_input.clone();
        let create = Button::new("pw-home-category-create")
            .primary()
            .h(px(30.0))
            .label(pw_i18n::t("home.categories.create"))
            .accessibility_label(pw_i18n::t("home.categories.create"))
            .on_click(move |_, _, cx| {
                let name = input.read(cx).value().to_string();
                create_model.update(cx, |model, cx| {
                    let _ = model.app.home_create_category(&name);
                    cx.notify();
                });
            })
            .into_any_element();
        let cancel_model = self.model.clone();
        let cancel = Button::new("pw-home-category-cancel")
            .ghost()
            .h(px(30.0))
            .label(pw_i18n::t("modal.cancel"))
            .accessibility_label(pw_i18n::t("modal.cancel"))
            .on_click(move |_, _, cx| {
                cancel_model.update(cx, |model, cx| {
                    model.app.home_set_new_category_open(false);
                    cx.notify();
                });
            })
            .into_any_element();
        div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .w(px(240.0))
                    .child(Input::new(&self.home_category_input).into_any_element()),
            )
            .child(create)
            .child(cancel)
            .into_any_element()
    }

    /// One category group: its collapsible header and, unless folded, its
    /// cards. `None` is the top-level "All maps" group.
    fn home_category_group(
        &mut self,
        category: Option<(usize, &str)>,
        snapshot: &HomeSnapshot,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let folder = category.map(|(_, name)| name);
        let label = match folder {
            Some(folder) => folder.to_string(),
            None => pw_i18n::t("home.categories.all").to_string(),
        };
        let collapsed = match folder {
            Some(folder) => snapshot.collapsed.iter().any(|name| name == folder),
            None => snapshot.all_maps_collapsed,
        };
        let maps: Vec<&MapLine> = snapshot
            .maps
            .iter()
            .filter(|map| match folder {
                Some(folder) => map.folder.as_deref() == Some(folder),
                None => map.folder.is_none(),
            })
            .collect();

        let header = category_header(
            CategoryKind::Maps,
            folder.map(str::to_string),
            label.clone(),
            maps.len(),
            collapsed,
            &self.model,
            cx,
        );

        let mut header = header;
        if let Some((index, _)) = category {
            if snapshot.categories_editing {
                let drag = CategoryDrag {
                    name: label.clone(),
                    from: index,
                };
                let grip = div()
                    .id(("pw-home-category-grip", index))
                    .w(px(22.0))
                    .h(px(22.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_grab()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        Icon::default()
                            .path("icons/grip-vertical.svg")
                            .w(px(13.0))
                            .h(px(13.0))
                            .text_color(cx.theme().muted_foreground),
                    )
                    .on_drag(drag, |drag, _, _, cx| {
                        cx.new(|_| CategoryDragPreview {
                            name: drag.name.clone(),
                        })
                    });
                header = header.child(grip);
                let drop_model = self.model.clone();
                let drop_to = index;
                let drop_border = cx.theme().primary;
                header = header
                    .drag_over::<CategoryDrag>(move |style, _, _, _| {
                        style.border_color(drop_border)
                    })
                    .on_drop::<CategoryDrag>(move |drag, _, cx| {
                        if drag.from != drop_to {
                            drop_model.update(cx, |model, cx| {
                                let _ = model.app.home_reorder_categories(drag.from, drop_to);
                                cx.notify();
                            });
                        }
                    });
                let delete_model = self.model.clone();
                let delete_folder = label.clone();
                let delete = Button::new(("pw-home-category-delete", index))
                    .ghost()
                    .w(px(24.0))
                    .h(px(24.0))
                    .tab_stop(false)
                    .icon(
                        Icon::default()
                            .path("icons/trash.svg")
                            .w(px(13.0))
                            .h(px(13.0))
                            .text_color(cx.theme().danger),
                    )
                    .tooltip(pw_i18n::t("home.categories.delete.tooltip"))
                    .accessibility_label(pw_i18n::t_args(
                        "home.categories.delete.label",
                        &[("category", &delete_folder)],
                    ))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        let folder = delete_folder.clone();
                        delete_model.update(cx, |model, cx| {
                            let _ = model.app.home_delete_category(&folder);
                            cx.notify();
                        });
                    })
                    .into_any_element();
                header = header.child(div().flex_1()).child(delete);
            }
        }

        let mut group = div()
            .flex()
            .flex_col()
            .gap(px(0.0))
            .debug_selector(|| "pw-home-category-group".into())
            .child(header);
        if !collapsed {
            let mut grid = div()
                .flex()
                .flex_wrap()
                .items_start()
                .gap(px(14.0))
                .pt(px(10.0));
            for map in &maps {
                grid = grid.child(self.home_map_card(map.index, map, snapshot, cx));
            }
            if maps.is_empty() {
                grid = grid.child(
                    div()
                        .py(px(8.0))
                        .text_size(px(11.0))
                        .text_color(cx.theme().muted_foreground)
                        .child(pw_i18n::t("home.categories.empty")),
                );
            }
            group = group.child(grid);
        }
        group.into_any_element()
    }

    /// The open campaign's trash: what a delete from this screen can undo.
    ///
    /// The section is absent when the trash is empty. Its data is the same
    /// `CampaignLibrary::trash` the editor's Map library panel reads, and
    /// Restore is the same `CampaignLibrary::restore`.
    fn home_recently_deleted(&self, snapshot: &HomeSnapshot, cx: &mut Context<Self>) -> AnyElement {
        let mut rows = div().flex().flex_col().gap(px(4.0));
        for entry in &snapshot.trash {
            let model = self.model.clone();
            let id = entry.id.clone();
            let restore = Button::new(entry.id.clone())
                .ghost()
                .h(px(26.0))
                .label(pw_i18n::t("home.restore"))
                .tooltip(pw_i18n::t_args(
                    "home.restore.tooltip",
                    &[("name", &entry.name)],
                ))
                .accessibility_label(pw_i18n::t_args(
                    "home.restore.label",
                    &[("name", &entry.name)],
                ))
                .on_click(move |_, _, cx| {
                    model.update(cx, |model, cx| {
                        let _ = model.app.home_restore_map(&id);
                        cx.notify();
                    });
                })
                .into_any_element();
            rows = rows.child(
                div()
                    .id(entry.id.clone())
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .h(px(28.0))
                    .px(px(8.0))
                    .rounded(px(6.0))
                    .bg(cx.theme().popover)
                    .border_1()
                    .border_color(cx.theme().border)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            // On the popover, the light theme's muted ink is
                            // 4.74:1, above the 4.5:1 body-text floor.
                            .text_size(px(11.0))
                            .text_color(cx.theme().muted_foreground)
                            .truncate()
                            .child(entry.name.clone()),
                    )
                    .child(restore),
            );
        }
        div()
            .id("pw-home-recently-deleted")
            .flex()
            .flex_col()
            .gap(px(6.0))
            .flex_shrink_0()
            .child(
                div()
                    .id("pw-home-recently-deleted-title")
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(cx.theme().foreground)
                    .role(gpui_kit::Role::Heading)
                    .aria_level(2)
                    .child(pw_i18n::t("library.recently_deleted")),
            )
            .child(rows)
            .into_any_element()
    }

    /// One map card, with the library's own cached preview.
    fn home_map_card(
        &mut self,
        index: usize,
        map: &MapLine,
        snapshot: &HomeSnapshot,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let image = self.home_thumb(map.row, cx);
        let has_image = image.is_some();
        let selected = snapshot.focus == HomeFocus::Cards && snapshot.map_selection == index;
        let hover_border = cx.theme().muted_foreground;
        let name_color = cx.theme().foreground;
        let model = self.model.clone();
        let right_model = self.model.clone();
        let menu_model = self.model.clone();
        let row = map.row;
        let more = Button::new(("pw-home-map-more", index))
            .ghost()
            .w(px(28.0))
            .h(px(24.0))
            .tab_stop(false)
            .icon(
                Icon::default()
                    .path("icons/ellipsis.svg")
                    .w(px(14.0))
                    .h(px(14.0))
                    .text_color(cx.theme().muted_foreground),
            )
            .tooltip(pw_i18n::t_args("home.more_actions", &[("name", &map.name)]))
            .accessibility_label(pw_i18n::t_args("home.more_actions", &[("name", &map.name)]))
            .on_click(move |event, _, cx| {
                cx.stop_propagation();
                let at = event.position();
                let at = (at.x.as_f32(), at.y.as_f32());
                menu_model.update(cx, |model, cx| {
                    model.app.home_open_map_menu_at(row, at);
                    cx.notify();
                });
            })
            .into_any_element();
        div()
            .id(("pw-home-map-card", index))
            .w(px(MAP_CARD_WIDTH))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .rounded(px(12.0))
            .bg(cx.theme().popover)
            .border_1()
            .border_color(if selected {
                cx.theme().primary
            } else {
                cx.theme().border
            })
            .shadow_sm()
            .cursor_pointer()
            .hover(move |style| style.border_color(hover_border))
            .role(gpui_kit::Role::Button)
            .aria_label(pw_i18n::t_args(
                "home.map.open_label",
                &[("name", &map.name)],
            ))
            .aria_description(map.meta.clone())
            .when(selected, |card| card.aria_active_descendant())
            .on_click(move |_, _, cx| {
                model.update(cx, |model, cx| {
                    model.app.set_home_selection(index);
                    model.home_open(cx);
                });
            })
            .on_mouse_down(MouseButton::Right, move |event, _, cx| {
                cx.stop_propagation();
                let at = (event.position.x.as_f32(), event.position.y.as_f32());
                right_model.update(cx, |model, cx| {
                    model.app.home_open_map_menu_at(row, at);
                    cx.notify();
                });
            })
            .child(
                div().p(px(8.0)).pb(px(0.0)).child(
                    div()
                        .w_full()
                        .h(px(snapshot.preview_height))
                        .rounded(px(6.0))
                        .overflow_hidden()
                        .bg(cx.theme().muted)
                        .flex()
                        .items_center()
                        .justify_center()
                        .when_some(image, |preview, image| {
                            preview.child(
                                img(ImageSource::Render(image))
                                    .object_fit(ObjectFit::Cover)
                                    .size_full(),
                            )
                        })
                        .when(!has_image, |preview| {
                            preview.child(
                                Icon::default()
                                    .path("icons/file-image.svg")
                                    .w(px(22.0))
                                    .h(px(22.0))
                                    .text_color(cx.theme().muted_foreground),
                            )
                        }),
                ),
            )
            .child(
                div()
                    .px(px(10.0))
                    .pt(px(8.0))
                    .text_size(px(13.0))
                    .font_weight(if selected {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(name_color)
                    .truncate()
                    .child(map.name.clone()),
            )
            .child(
                div()
                    .px(px(10.0))
                    .pt(px(2.0))
                    .pb(px(8.0))
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(11.0))
                            .text_color(cx.theme().muted_foreground)
                            .truncate()
                            .child(map.meta.clone()),
                    )
                    .child(more),
            )
            .into_any_element()
    }

    /// The open campaign's characters, grouped by their real folders.
    fn home_characters(&mut self, snapshot: &HomeSnapshot, cx: &mut Context<Self>) -> AnyElement {
        if snapshot.characters.is_empty() && snapshot.character_folders.is_empty() {
            return self.home_empty_section(HomeSection::Characters, cx);
        }
        let new_model = self.model.clone();
        let new_button = Button::new("pw-home-new-character")
            .outline()
            .h(px(30.0))
            .tab_stop(false)
            .icon(
                Icon::default()
                    .path("icons/user-plus.svg")
                    .w(px(14.0))
                    .h(px(14.0)),
            )
            .label(pw_i18n::t("home.character.new"))
            .tooltip(pw_i18n::t("home.character.new.tooltip"))
            .accessibility_label(pw_i18n::t("home.character.new"))
            .on_click(move |_, _, cx| {
                new_model.update(cx, |model, cx| {
                    let _ = model.app.home_new_character();
                    cx.notify();
                });
            })
            .into_any_element();
        let dicecloud = Button::new("pw-home-dicecloud-import")
            .outline()
            .h(px(30.0))
            .tab_stop(false)
            .disabled(true)
            .icon(
                Icon::default()
                    .path("icons/cloud-download.svg")
                    .w(px(14.0))
                    .h(px(14.0)),
            )
            .label(pw_i18n::t("home.dicecloud.import"))
            .tooltip(pw_i18n::t("home.dicecloud.disabled"))
            .accessibility_label(pw_i18n::t("home.dicecloud.disabled"))
            .into_any_element();
        let mut column = div()
            .id("pw-home-characters-column")
            .flex()
            .flex_col()
            .gap(px(10.0))
            .flex_1()
            .min_h_0()
            .child(section_header(
                new_button,
                Some(dicecloud),
                category_tools(
                    CategoryKind::Characters,
                    snapshot.character_categories_editing,
                    &self.model,
                    cx,
                ),
            ));
        if snapshot.new_character_category_open {
            column = column.child(self.home_new_character_category_form(snapshot, cx));
        }
        let mut groups = div()
            .id("pw-home-characters-scroll")
            .flex()
            .flex_col()
            .gap(px(14.0))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.home_scroll)
            .pb(px(8.0));
        groups = groups.child(self.home_character_group(None, snapshot, cx));
        for folder in &snapshot.character_folders {
            groups = groups.child(self.home_character_group(Some(folder.as_str()), snapshot, cx));
        }
        column.child(groups).into_any_element()
    }

    fn home_new_character_category_form(
        &self,
        _snapshot: &HomeSnapshot,
        _cx: &mut Context<Self>,
    ) -> AnyElement {
        let create_model = self.model.clone();
        let input = self.home_category_input.clone();
        let create = Button::new("pw-home-character-category-create")
            .primary()
            .h(px(30.0))
            .label(pw_i18n::t("home.categories.create"))
            .on_click(move |_, _, cx| {
                let name = input.read(cx).value().to_string();
                create_model.update(cx, |model, cx| {
                    if let Some(home) = model.app.home_mut() {
                        let _ = home.create_character_category(&name);
                    }
                    cx.notify();
                });
            });
        let cancel_model = self.model.clone();
        let cancel = Button::new("pw-home-character-category-cancel")
            .ghost()
            .h(px(30.0))
            .label(pw_i18n::t("modal.cancel"))
            .on_click(move |_, _, cx| {
                cancel_model.update(cx, |model, cx| {
                    if let Some(home) = model.app.home_mut() {
                        home.set_new_character_category_open(false);
                    }
                    cx.notify();
                });
            });
        div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .w(px(240.0))
                    .child(Input::new(&self.home_category_input).into_any_element()),
            )
            .child(create)
            .child(cancel)
            .into_any_element()
    }

    fn home_character_group(
        &mut self,
        category: Option<&str>,
        snapshot: &HomeSnapshot,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let label = category
            .map(str::to_string)
            .unwrap_or_else(|| pw_i18n::t("home.character.category.all").to_string());
        let collapsed = snapshot
            .character_collapsed
            .iter()
            .any(|name| category.is_some_and(|folder| name == folder));
        let indices: Vec<usize> = snapshot
            .characters
            .iter()
            .enumerate()
            .filter(|(_, character)| character.folder.as_deref() == category)
            .map(|(index, _)| index)
            .collect();
        let mut header = category_header(
            CategoryKind::Characters,
            category.map(str::to_string),
            label.clone(),
            indices.len(),
            collapsed,
            &self.model,
            cx,
        );
        if let Some(folder) = category {
            if snapshot.character_categories_editing {
                let delete_model = self.model.clone();
                let folder_owned = folder.to_string();
                header = header.child(div().flex_1()).child(
                    Button::new(format!("pw-home-character-category-delete-{folder}"))
                        .ghost()
                        .w(px(24.0))
                        .h(px(24.0))
                        .icon(
                            Icon::default()
                                .path("icons/trash.svg")
                                .w(px(13.0))
                                .h(px(13.0))
                                .text_color(cx.theme().danger),
                        )
                        .tooltip(pw_i18n::t("home.categories.delete.tooltip"))
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            let folder = folder_owned.clone();
                            delete_model.update(cx, |model, cx| {
                                if let Some(home) = model.app.home_mut() {
                                    let _ = home.delete_character_category(&folder);
                                }
                                cx.notify();
                            });
                        }),
                );
            }
        }
        if collapsed {
            return header.into_any_element();
        }
        let mut card = div()
            .id(match category {
                Some(folder) => format!("pw-home-character-group-{folder}"),
                None => "pw-home-character-group-all".to_string(),
            })
            .w_full()
            .max_w(px(720.0))
            .rounded(px(12.0))
            .bg(cx.theme().popover)
            .border_1()
            .border_color(cx.theme().border)
            .shadow_sm()
            .p(px(2.0))
            .role(gpui_kit::Role::List)
            .aria_label(label);
        for (row, index) in indices.iter().enumerate() {
            let character = &snapshot.characters[*index];
            card = card.child(self.home_character_row(*index, character, row > 0, snapshot, cx));
        }
        if indices.is_empty() {
            card = card.child(
                div()
                    .px(px(10.0))
                    .py(px(9.0))
                    .text_size(px(11.0))
                    .text_color(cx.theme().muted_foreground)
                    .child(pw_i18n::t("home.character.category.empty")),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(header)
            .child(card)
            .into_any_element()
    }

    fn home_character_row(
        &self,
        index: usize,
        character: &CharacterLine,
        divided: bool,
        snapshot: &HomeSnapshot,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let open_model = self.model.clone();
        let mut row = div()
            .id(("pw-home-character", index))
            .flex()
            .items_center()
            .gap(px(12.0))
            .px(px(10.0))
            .py(px(9.0))
            .cursor_pointer()
            .on_click(move |_, _, cx| {
                open_model.update(cx, |model, cx| {
                    let _ = model.app.home_open_character(index);
                    cx.notify();
                });
            })
            .when(divided, |row| {
                row.border_t_1().border_color(cx.theme().border)
            })
            .role(gpui_kit::Role::ListItem)
            .child(
                div()
                    .w(px(32.0))
                    .h(px(32.0))
                    .flex_shrink_0()
                    .rounded(px(999.0))
                    .bg(cx.theme().muted)
                    .border_1()
                    .border_color(cx.theme().border)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(cx.theme().foreground)
                    .child(character.initials.clone()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(1.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(cx.theme().foreground)
                            .truncate()
                            .child(character.name.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(cx.theme().muted_foreground)
                            .truncate()
                            .child(character.detail.clone()),
                    ),
            );
        let menu_model = self.model.clone();
        let right_model = self.model.clone();
        let more = Button::new(("pw-home-character-more", index))
            .ghost()
            .w(px(28.0))
            .h(px(24.0))
            .tab_stop(false)
            .icon(
                Icon::default()
                    .path("icons/ellipsis.svg")
                    .w(px(14.0))
                    .h(px(14.0))
                    .text_color(cx.theme().muted_foreground),
            )
            .tooltip(pw_i18n::t_args(
                "home.more_actions",
                &[("name", &character.name)],
            ))
            .accessibility_label(pw_i18n::t_args(
                "home.more_actions",
                &[("name", &character.name)],
            ))
            .on_click(move |event, _, cx| {
                cx.stop_propagation();
                let at = event.position();
                let at = (at.x.as_f32(), at.y.as_f32());
                menu_model.update(cx, |model, cx| {
                    model.app.home_open_character_menu_at(index, at);
                    cx.notify();
                });
            })
            .into_any_element();
        row = row
            .child(more)
            .on_mouse_down(MouseButton::Right, move |event, _, cx| {
                cx.stop_propagation();
                let at = (event.position.x.as_f32(), event.position.y.as_f32());
                right_model.update(cx, |model, cx| {
                    model.app.home_open_character_menu_at(index, at);
                    cx.notify();
                });
            });
        if snapshot.character_categories_editing {
            let up_model = self.model.clone();
            let down_model = self.model.clone();
            let delete_model = self.model.clone();
            let move_model = self.model.clone();
            let folders = snapshot.character_folders.clone();
            let mut controls = div().flex().items_center().gap(px(2.0));
            controls = controls
                .child(
                    Button::new(("pw-home-character-up", index))
                        .ghost()
                        .w(px(24.0))
                        .h(px(24.0))
                        .disabled(index == 0)
                        .icon(
                            Icon::default()
                                .path("icons/chevron-up.svg")
                                .w(px(12.0))
                                .h(px(12.0)),
                        )
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            up_model.update(cx, |model, cx| {
                                if let Some(home) = model.app.home_mut() {
                                    let _ = home.move_character_in_order(index, -1);
                                }
                                cx.notify();
                            });
                        }),
                )
                .child(
                    Button::new(("pw-home-character-down", index))
                        .ghost()
                        .w(px(24.0))
                        .h(px(24.0))
                        .icon(
                            Icon::default()
                                .path("icons/chevron-down.svg")
                                .w(px(12.0))
                                .h(px(12.0)),
                        )
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            down_model.update(cx, |model, cx| {
                                if let Some(home) = model.app.home_mut() {
                                    let _ = home.move_character_in_order(index, 1);
                                }
                                cx.notify();
                            });
                        }),
                )
                .child(
                    Button::new(("pw-home-character-delete", index))
                        .ghost()
                        .w(px(24.0))
                        .h(px(24.0))
                        .icon(
                            Icon::default()
                                .path("icons/trash.svg")
                                .w(px(12.0))
                                .h(px(12.0))
                                .text_color(cx.theme().danger),
                        )
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            delete_model.update(cx, |model, cx| {
                                if let Some(home) = model.app.home_mut() {
                                    home.open_delete_character_confirm(index);
                                }
                                cx.notify();
                            });
                        }),
                );
            let mut move_row = div().flex().flex_wrap().gap(px(3.0));
            for folder in std::iter::once(None).chain(folders.iter().map(Some)) {
                let label = folder
                    .map(|name| name.to_string())
                    .unwrap_or_else(|| pw_i18n::t("home.character.category.all").to_string());
                let target = folder.map(|name| name.to_string());
                let move_model = move_model.clone();
                move_row = move_row.child(
                    Button::new(format!(
                        "pw-home-character-move-{}-{}",
                        index,
                        target.clone().unwrap_or_default()
                    ))
                    .ghost()
                    .h(px(22.0))
                    .label(label)
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        let target = target.clone();
                        move_model.update(cx, |model, cx| {
                            if let Some(home) = model.app.home_mut() {
                                let _ = home.move_character_to_folder(index, target.as_deref());
                            }
                            cx.notify();
                        });
                    }),
                );
            }
            row = row.child(controls).child(move_row);
        }
        row.into_any_element()
    }

    /// The open campaign's notes, read from its `notes/` folder.
    fn home_notes(&self, snapshot: &HomeSnapshot, cx: &mut Context<Self>) -> AnyElement {
        if snapshot.note_rows.is_empty() {
            return self.home_empty_section(HomeSection::Notes, cx);
        }
        let new_model = self.model.clone();
        let new_note = Button::new("pw-home-new-note")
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
                    let _ = model.app.home_new_note();
                    cx.notify();
                });
            })
            .into_any_element();
        let header = section_header(
            new_note,
            Some(self.home_note_view_toggle(snapshot, cx)),
            category_tools(
                CategoryKind::Notes,
                snapshot.categories_editing,
                &self.model,
                cx,
            ),
        );
        // The breadcrumb is the file manager's title: where the highlighted
        // row lives, not the whole tree repeated as a root row.
        let breadcrumb = self.home_note_breadcrumb(snapshot, cx);
        // The header and the breadcrumb stay put; the list below them is the
        // one scroll region, exactly as the Maps and Characters tabs keep
        // their header above the grid.
        let mut column = div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .flex_1()
            .min_h_0()
            .child(header)
            .child(breadcrumb);
        let mut list = div()
            .id("pw-home-notes-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.home_scroll)
            .flex()
            .flex_col()
            .gap(px(10.0));
        if let Some(error) = &snapshot.note_folder_error {
            list = list.child(panel_status(StatusTone::Error, error.clone(), cx));
        }
        if let Some(draft) = &snapshot.note_new_folder {
            list = list.child(self.home_note_folder_field(draft, cx));
        }
        if let Some(moving) = &snapshot.note_move {
            list = list.child(self.home_note_move_field(moving, cx));
        }
        if snapshot.note_errors > 0 {
            list = list.child(panel_status(
                StatusTone::Warning,
                pw_i18n::tn("home.note.errors", snapshot.note_errors as u64, &[]),
                cx,
            ));
        }
        let body = match snapshot.note_view {
            NoteView::List => self.home_note_list(snapshot, cx),
            NoteView::Grid => self.home_note_grid(snapshot, cx),
        };
        column.child(list.child(body)).into_any_element()
    }

    /// The path of the highlighted Notes row: `Notes / lore / npcs`.
    fn home_note_breadcrumb(&self, snapshot: &HomeSnapshot, cx: &mut Context<Self>) -> AnyElement {
        let folder = snapshot.note_folder_of_selection.clone();
        let mut trail = div()
            .id("pw-home-note-breadcrumb")
            .flex()
            .items_center()
            .gap(px(5.0))
            .h(px(26.0))
            .debug_selector(|| "pw-home-note-breadcrumb".into())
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
    fn home_note_view_toggle(&self, snapshot: &HomeSnapshot, cx: &mut Context<Self>) -> AnyElement {
        let mut group = div()
            .id("pw-home-note-view")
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
        for (view, icon, key) in [
            (NoteView::List, "icons/list.svg", "home.note.view.list"),
            (
                NoteView::Grid,
                "icons/layout-grid.svg",
                "home.note.view.grid",
            ),
        ] {
            let selected = snapshot.note_view == view;
            let model = self.model.clone();
            let focus = self.focus.clone();
            let label = pw_i18n::t(key);
            group = group.child(
                div()
                    .id(match view {
                        NoteView::List => "pw-home-note-view-list",
                        NoteView::Grid => "pw-home-note-view-grid",
                    })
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
                            if let Some(home) = model.app.home_mut() {
                                home.set_note_view(view);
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
    fn home_note_folder_field(&self, draft: &str, _cx: &mut Context<Self>) -> AnyElement {
        let create_model = self.model.clone();
        let input = self.note_folder_input.clone();
        let create = Button::new("pw-home-note-folder-create")
            .primary()
            .h(px(30.0))
            .label(pw_i18n::t("home.note.folder.create"))
            .accessibility_label(pw_i18n::t("home.note.folder.create"))
            .on_click(move |_, _, cx| {
                let _ = &input;
                create_model.update(cx, |model, cx| {
                    let _ = model.app.home_create_note_folder();
                    cx.notify();
                });
            })
            .into_any_element();
        let cancel_model = self.model.clone();
        let cancel = Button::new("pw-home-note-folder-cancel")
            .ghost()
            .h(px(30.0))
            .label(pw_i18n::t("modal.cancel"))
            .accessibility_label(pw_i18n::t("modal.cancel"))
            .on_click(move |_, _, cx| {
                cancel_model.update(cx, |model, cx| {
                    model.app.home_close_note_folder_field();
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
    fn home_note_move_field(&self, moving: &NoteMove, cx: &mut Context<Self>) -> AnyElement {
        let move_model = self.model.clone();
        let submit = Button::new("pw-home-note-move-submit")
            .primary()
            .h(px(30.0))
            .label(pw_i18n::t("home.note.folder.move"))
            .accessibility_label(pw_i18n::t("home.note.folder.move"))
            .on_click(move |_, _, cx| {
                move_model.update(cx, |model, cx| {
                    let _ = model.app.home_submit_note_move();
                    cx.notify();
                });
            })
            .into_any_element();
        let cancel_model = self.model.clone();
        let cancel = Button::new("pw-home-note-move-cancel")
            .ghost()
            .h(px(30.0))
            .label(pw_i18n::t("modal.cancel"))
            .accessibility_label(pw_i18n::t("modal.cancel"))
            .on_click(move |_, _, cx| {
                cancel_model.update(cx, |model, cx| {
                    model.app.home_cancel_note_move();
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

    /// One folder row: chevron, folder icon, name, count, delete, and a
    /// drop target. It is the file manager's folder line, not a map group.
    fn home_note_folder_row(
        &self,
        path: &str,
        depth: usize,
        count: usize,
        snapshot: &HomeSnapshot,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let collapsed = snapshot
            .collapsed_note_folders
            .iter()
            .any(|folder| folder == path);
        let label = path.rsplit('/').next().unwrap_or(path).to_string();
        let select_model = self.model.clone();
        let toggle_path = path.to_string();
        let delete_model = self.model.clone();
        let delete_path = path.to_string();
        let drop_folder = Some(path.to_string());
        let drop_model = self.model.clone();
        let drop_border = theme.primary;
        let row_index = snapshot
            .note_rows
            .iter()
            .position(|row| matches!(row, crate::NoteRow::Folder { path: candidate, .. } if candidate == path))
            .unwrap_or(0);
        let selected = row_index == snapshot.note_selection;
        let mut row = div()
            .id(format!("pw-home-note-folder-{path}"))
            .h(px(36.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(8.0))
            .pl(px(10.0 + depth as f32 * 14.0))
            .pr(px(8.0))
            .border_b_1()
            .border_color(theme.border)
            .when(selected, |row| {
                row.bg(theme.muted).border_l_2().border_color(theme.primary)
            })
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
                    model.app.home_select_note_row(row_index);
                    model.app.home_toggle_note_folder(&path);
                    cx.notify();
                });
            })
            .drag_over::<NoteDrag>(move |style, _, _, _| style.border_color(drop_border))
            .on_drop::<NoteDrag>(move |drag, _, cx| {
                let folder = drop_folder.clone();
                drop_model.update(cx, |model, cx| {
                    let _ = model
                        .app
                        .home_move_note_to_folder(&drag.relative_path, folder.as_deref());
                    cx.notify();
                });
            })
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
                    .child(label),
            )
            .child(
                div()
                    .w(px(96.0))
                    .flex_shrink_0()
                    .text_right()
                    .text_size(px(11.0))
                    .text_color(theme.muted_foreground)
                    .child(pw_i18n::tn("home.note.folder.count", count as u64, &[])),
            );
        let delete_label = pw_i18n::t_args("home.note.folder.delete", &[("name", path)]);
        row = row.child(
            Button::new(format!("pw-home-note-folder-delete-{path}"))
                .ghost()
                .w(px(24.0))
                .h(px(24.0))
                .tab_stop(false)
                .icon(
                    Icon::default()
                        .path("icons/trash.svg")
                        .w(px(13.0))
                        .h(px(13.0))
                        .text_color(theme.danger),
                )
                .tooltip(pw_i18n::t("home.note.folder.delete.tooltip"))
                .accessibility_label(delete_label)
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    let path = delete_path.clone();
                    delete_model.update(cx, |model, cx| {
                        let _ = model.app.home_delete_note_folder(&path);
                        cx.notify();
                    });
                }),
        );
        row.into_any_element()
    }

    /// One note row in the list: the name in the name column and the
    /// changed date in the changed column, the way a file manager reads.
    fn home_note_row(
        &self,
        index: usize,
        note: &NoteLine,
        depth: usize,
        row_index: usize,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let select_model = self.model.clone();
        let menu_model = self.model.clone();
        let right_model = self.model.clone();
        let move_model = self.model.clone();
        let drag = NoteDrag {
            relative_path: note.relative_path.clone(),
            title: note.title.clone(),
        };
        div()
            .id(("pw-home-note", index))
            .h(px(36.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .pl(px(10.0 + depth as f32 * 14.0))
            .pr(px(8.0))
            .border_b_1()
            .border_color(cx.theme().border)
            .when(selected, |row| {
                row.bg(cx.theme().muted)
                    .border_l_2()
                    .border_color(cx.theme().primary)
            })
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
                let open = event.click_count() >= 2;
                select_model.update(cx, |model, cx| {
                    model.app.home_select_note_row(row_index);
                    if open {
                        let _ = model.app.home_open_note(index);
                    }
                    cx.notify();
                });
            })
            .on_mouse_down(MouseButton::Right, move |event, _, cx| {
                cx.stop_propagation();
                let at = (event.position.x.as_f32(), event.position.y.as_f32());
                right_model.update(cx, |model, cx| {
                    model.app.home_open_note_menu_at(index, at);
                    cx.notify();
                });
            })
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
                    .w(px(96.0))
                    .flex_shrink_0()
                    .text_right()
                    .text_size(px(11.0))
                    .text_color(cx.theme().muted_foreground)
                    .child(note.date.clone()),
            )
            .child(
                Button::new(format!("pw-home-note-more-{index}"))
                    .ghost()
                    .w(px(24.0))
                    .h(px(24.0))
                    .tab_stop(false)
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
                            model.app.home_open_note_menu_at(index, at);
                            cx.notify();
                        });
                    }),
            )
            .child(
                Button::new(format!("pw-home-note-move-{index}"))
                    .ghost()
                    .w(px(24.0))
                    .h(px(24.0))
                    .tab_stop(false)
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
                            model.app.home_begin_note_move_for(index);
                            cx.notify();
                        });
                    }),
            )
            .into_any_element()
    }

    /// The notes as one card of rows, folders included, with a column head.
    fn home_note_list(&self, snapshot: &HomeSnapshot, cx: &mut Context<Self>) -> AnyElement {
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
                    .w(px(96.0))
                    .flex_shrink_0()
                    .text_right()
                    .text_size(px(11.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(cx.theme().muted_foreground)
                    .child(pw_i18n::t("home.note.column.changed")),
            )
            .child(div().w(px(48.0)));
        let mut card = div()
            .id("pw-home-note-list")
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
        for (row_index, row) in snapshot.note_rows.iter().enumerate() {
            match row {
                crate::NoteRow::Folder { path, depth, count } => {
                    card =
                        card.child(self.home_note_folder_row(path, *depth, *count, snapshot, cx));
                }
                crate::NoteRow::Note { index, depth } => {
                    let Some(note) = snapshot.notes.get(*index) else {
                        continue;
                    };
                    let selected = row_index == snapshot.note_selection;
                    card = card
                        .child(self.home_note_row(*index, note, *depth, row_index, selected, cx));
                }
            }
        }
        card.into_any_element()
    }

    /// The notes as preview cards, grouped under folder headers.
    fn home_note_grid(&self, snapshot: &HomeSnapshot, cx: &mut Context<Self>) -> AnyElement {
        let mut grid = div()
            .id("pw-home-note-grid")
            .w_full()
            .flex()
            .flex_wrap()
            .gap(px(12.0))
            .role(gpui_kit::Role::List)
            .aria_label(pw_i18n::t("home.section.notes"));
        for (row_index, row) in snapshot.note_rows.iter().enumerate() {
            match row {
                crate::NoteRow::Folder { path, depth, count } => {
                    grid = grid.child(
                        div()
                            .w_full()
                            .child(self.home_note_folder_row(path, *depth, *count, snapshot, cx)),
                    );
                }
                crate::NoteRow::Note { index, .. } => {
                    let Some(note) = snapshot.notes.get(*index) else {
                        continue;
                    };
                    let selected = row_index == snapshot.note_selection;
                    grid = grid.child(self.home_note_card(
                        *index,
                        note,
                        &note.relative_path,
                        selected,
                        cx,
                    ));
                }
            }
        }
        grid.into_any_element()
    }

    /// One preview card.
    fn home_note_card(
        &self,
        index: usize,
        note: &NoteLine,
        relative_path: &str,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let select_model = self.model.clone();
        let menu_model = self.model.clone();
        let right_model = self.model.clone();
        let drag = NoteDrag {
            relative_path: relative_path.to_string(),
            title: note.title.clone(),
        };
        div()
            .id(("pw-home-note-card", index))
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
                let open = event.click_count() >= 2;
                select_model.update(cx, |model, cx| {
                    if open {
                        let _ = model.app.home_open_note(index);
                    } else {
                        model.app.home_select_note_row(
                            model
                                .app
                                .home()
                                .and_then(|home| {
                                    home.note_rows()
                                        .iter()
                                        .position(|row| {
                                            matches!(row, crate::NoteRow::Note { index: candidate, .. } if *candidate == index)
                                        })
                                })
                                .unwrap_or(0),
                        );
                    }
                    cx.notify();
                });
            })
            .on_mouse_down(MouseButton::Right, move |event, _, cx| {
                cx.stop_propagation();
                let at = (event.position.x.as_f32(), event.position.y.as_f32());
                right_model.update(cx, |model, cx| {
                    model.app.home_open_note_menu_at(index, at);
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
                        Button::new(format!("pw-home-note-card-more-{index}"))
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
                                    model.app.home_open_note_menu_at(index, at);
                                    cx.notify();
                                });
                            }),
                    ),
            )
            .into_any_element()
    }

    /// A collection with nothing in it, and what to do about it.
    fn home_empty_section(&self, section: HomeSection, cx: &mut Context<Self>) -> AnyElement {
        let (icon, title, description) = match section {
            HomeSection::Maps => (
                "icons/file-image.svg",
                pw_i18n::t("home.no_maps"),
                pw_i18n::t("home.empty.maps.description"),
            ),
            HomeSection::Characters => (
                "icons/users.svg",
                pw_i18n::t("home.empty.characters.title"),
                pw_i18n::t("home.empty.characters.description"),
            ),
            HomeSection::Notes => (
                "icons/notebook-text.svg",
                pw_i18n::t("home.empty.notes.title"),
                pw_i18n::t("home.empty.notes.description"),
            ),
            HomeSection::Media => (
                "icons/images.svg",
                pw_i18n::t("media.empty.title"),
                pw_i18n::t("media.empty.body"),
            ),
        };
        let mut panel = div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(8.0))
            .p(px(20.0))
            .max_w(px(560.0))
            .rounded(px(12.0))
            .bg(cx.theme().popover)
            .border_1()
            .border_color(cx.theme().border)
            .shadow_sm()
            .child(
                Icon::default()
                    .path(icon)
                    .w(px(20.0))
                    .h(px(20.0))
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
                    .text_size(px(12.0))
                    .text_color(cx.theme().muted_foreground)
                    .child(description),
            );
        if section == HomeSection::Notes {
            let new_model = self.model.clone();
            let new = Button::new("pw-home-empty-new-note")
                .primary()
                .h(px(34.0))
                .tab_stop(false)
                .icon(
                    Icon::default()
                        .path("icons/notebook-pen.svg")
                        .w(px(15.0))
                        .h(px(15.0)),
                )
                .label(pw_i18n::t("home.note.new"))
                .tooltip(pw_i18n::t("home.note.new.tooltip"))
                .accessibility_label(pw_i18n::t("home.note.new"))
                .on_click(move |_, _, cx| {
                    new_model.update(cx, |model, cx| {
                        let _ = model.app.home_new_note();
                        cx.notify();
                    });
                })
                .into_any_element();
            panel = panel.child(div().mt(px(4.0)).child(new));
        }
        if section == HomeSection::Characters {
            let new_model = self.model.clone();
            let new = Button::new("pw-home-empty-new-character")
                .primary()
                .h(px(34.0))
                .tab_stop(false)
                .icon(
                    Icon::default()
                        .path("icons/user-plus.svg")
                        .w(px(15.0))
                        .h(px(15.0)),
                )
                .label(pw_i18n::t("home.character.new"))
                .tooltip(pw_i18n::t("home.character.new.tooltip"))
                .accessibility_label(pw_i18n::t("home.character.new"))
                .on_click(move |_, _, cx| {
                    new_model.update(cx, |model, cx| {
                        let _ = model.app.home_new_character();
                        cx.notify();
                    });
                })
                .into_any_element();
            let dicecloud = Button::new("pw-home-empty-dicecloud")
                .outline()
                .h(px(34.0))
                .tab_stop(false)
                .disabled(true)
                .label(pw_i18n::t("home.dicecloud.import"))
                .tooltip(pw_i18n::t("home.dicecloud.disabled"))
                .accessibility_label(pw_i18n::t("home.dicecloud.disabled"))
                .into_any_element();
            panel = panel.child(
                div()
                    .mt(px(4.0))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(new)
                    .child(dicecloud),
            );
        }
        if section == HomeSection::Maps {
            let import_model = self.model.clone();
            let import_focus = self.focus.clone();
            let import = Button::new("pw-home-empty-import")
                .primary()
                .h(px(34.0))
                .tab_stop(false)
                .icon(
                    Icon::default()
                        .path("icons/image-plus.svg")
                        .w(px(15.0))
                        .h(px(15.0)),
                )
                .label(pw_i18n::t("home.add_map"))
                .tooltip(pw_i18n::t("home.empty.import.tooltip"))
                .accessibility_label(pw_i18n::t("home.import_into_campaign.label"))
                .on_click(move |_, window, cx| {
                    import_model.update(cx, |model, cx| {
                        model.home_choose_path(PathTarget::ImportImageIntoOpened, cx)
                    });
                    window.focus(&import_focus, cx);
                })
                .into_any_element();
            panel = panel.child(div().mt(px(4.0)).child(import));
        }
        panel.into_any_element()
    }

    /// The overflow menu of a campaign row or a map card.
    ///
    /// A menu is not a modal: there is no scrim, a press anywhere else
    /// dismisses it, and the row it belongs to stays visible. Its position
    /// follows the row or card it was opened from, clamped inside the window.
    fn home_menu_layer(&self, snapshot: &HomeSnapshot, cx: &mut Context<Self>) -> AnyElement {
        let Some(menu) = snapshot.menu else {
            return div().into_any_element();
        };
        let close_model = self.model.clone();
        let dismiss = div()
            .id("pw-home-menu-dismiss")
            .absolute()
            .left(px(0.0))
            .top(px(0.0))
            .w_full()
            .h_full()
            .occlude()
            .on_click(move |_, _, cx| {
                close_model.update(cx, |model, cx| {
                    model.app.home_close_menu();
                    cx.notify();
                });
            });
        let (left, top) = {
            let window = self.model.read(cx).last_logical;
            match menu {
                crate::HomeMenu::Campaign { index } => {
                    let fallback = (HOME_SIDEBAR + 4.0, 60.0 + 56.0 + index as f32 * 54.0 + 4.0);
                    menu_origin(snapshot.menu_at, fallback, window, (240.0, 360.0))
                }
                crate::HomeMenu::Character { .. } | crate::HomeMenu::Note { .. } => menu_origin(
                    snapshot.menu_at,
                    (window.0 * 0.5, window.1 * 0.4),
                    window,
                    (240.0, 240.0),
                ),
                crate::HomeMenu::Map { row } => {
                    let logical_width = window.0;
                    let content =
                        (logical_width - HOME_SIDEBAR - 2.0 * HOME_PAD).max(MAP_CARD_WIDTH);
                    let columns =
                        (((content + 14.0) / (MAP_CARD_WIDTH + 14.0)).floor() as usize).max(1);
                    let position = snapshot
                        .maps
                        .iter()
                        .position(|map| map.row == row)
                        .unwrap_or(0);
                    let fallback = (
                        HOME_SIDEBAR
                            + HOME_PAD
                            + (position % columns) as f32 * (MAP_CARD_WIDTH + 14.0),
                        60.0 + 20.0
                            + 78.0
                            + 16.0
                            + 36.0
                            + 16.0
                            + (position / columns) as f32 * 182.0,
                    );
                    menu_origin(snapshot.menu_at, fallback, window, (240.0, 420.0))
                }
            }
        };
        let body = match menu {
            crate::HomeMenu::Campaign { index } => self.campaign_menu(index, snapshot, cx),
            crate::HomeMenu::Map { row } => self.map_menu(row, snapshot, cx),
            crate::HomeMenu::Character { index } => self.character_menu(index, snapshot, cx),
            crate::HomeMenu::Note { index } => self.note_menu(index, snapshot, cx),
        };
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

    /// The campaign row's menu: open, import, reveal, rename, delete.
    fn campaign_menu(
        &self,
        index: usize,
        snapshot: &HomeSnapshot,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let model = self.model.clone();
        let open_model = model.clone();
        let import_model = model.clone();
        let reveal_model = model.clone();
        let rename_model = model.clone();
        let delete_model = model.clone();
        let close_model = model.clone();
        let (name, path) = snapshot
            .campaigns
            .get(index)
            .map(|campaign| (campaign.name.clone(), snapshot.roots.first().cloned()))
            .unwrap_or_else(|| (pw_i18n::t("home.menu.its_campaign").to_string(), None));
        let folder = self.model.read(cx).app.home_campaign_folder(index).or(path);
        let open = menu_item(
            ("pw-home-menu-open-campaign", index),
            "icons/book-open.svg",
            pw_i18n::t("home.preview.open"),
            Some(pw_i18n::t("home.preview.description").to_string()),
            false,
            cx,
            move |_, _, cx| {
                open_model.update(cx, |model, cx| {
                    model.app.home_open_campaign(index);
                    model.app.home_close_menu();
                    cx.notify();
                });
            },
        );
        let close = (snapshot.opened == Some(index)).then(|| {
            menu_item(
                ("pw-home-menu-close-campaign", index),
                "icons/x.svg",
                pw_i18n::t("home.close_campaign"),
                Some(pw_i18n::t("home.close_campaign.tooltip").to_string()),
                false,
                cx,
                move |_, _, cx| {
                    close_model.update(cx, |model, cx| {
                        model.home_close_campaign(cx);
                        cx.notify();
                    });
                },
            )
        });
        let icon = snapshot
            .campaigns
            .get(index)
            .and_then(|campaign| campaign.icon.clone());
        let choose_model = model.clone();
        let choose_icon = menu_item(
            ("pw-home-menu-choose-icon", index),
            "icons/image-plus.svg",
            if icon.is_some() {
                pw_i18n::t("home.campaign.icon.replace")
            } else {
                pw_i18n::t("home.campaign.icon.choose")
            },
            Some(if icon.is_some() {
                pw_i18n::t("home.campaign.icon.replace.tooltip").to_string()
            } else {
                pw_i18n::t("home.campaign.icon.choose.tooltip").to_string()
            }),
            false,
            cx,
            move |_, _, cx| {
                choose_model.update(cx, |model, cx| {
                    model.app.home_open_icon_picker(index);
                    model.app.home_close_menu();
                    cx.notify();
                });
            },
        );
        let remove_icon = icon.is_some().then(|| {
            let remove_model = model.clone();
            menu_item(
                ("pw-home-menu-remove-icon", index),
                "icons/image-off.svg",
                pw_i18n::t("home.campaign.icon.remove"),
                Some(pw_i18n::t("home.campaign.icon.remove.tooltip").to_string()),
                false,
                cx,
                move |_, _, cx| {
                    remove_model.update(cx, |model, cx| {
                        let _ = model.app.home_clear_campaign_icon(index);
                        model.app.home_close_menu();
                        cx.notify();
                    });
                },
            )
        });
        let import = menu_item(
            ("pw-home-menu-import", index),
            "icons/image-plus.svg",
            pw_i18n::t("home.import_image_short"),
            Some(pw_i18n::t("home.menu.import.tooltip").to_string()),
            false,
            cx,
            move |_, _, cx| {
                import_model.update(cx, |model, cx| {
                    model.home_choose_path(PathTarget::ImportIntoCampaign(index), cx);
                    model.app.home_close_menu();
                });
            },
        );
        let reveal = menu_item(
            ("pw-home-menu-reveal-campaign", index),
            "icons/folder-open.svg",
            pw_i18n::t("home.reveal"),
            Some(pw_i18n::t("home.menu.reveal_campaign.tooltip").to_string()),
            false,
            cx,
            move |_, _, cx| {
                let Some(path) = folder.clone() else {
                    return;
                };
                reveal_model.update(cx, |model, cx| {
                    model.reveal_in_file_manager(path, cx);
                    model.app.home_close_menu();
                });
            },
        );
        let rename = menu_item(
            ("pw-home-menu-rename", index),
            "icons/pencil.svg",
            pw_i18n::t("home.menu.rename"),
            Some(pw_i18n::t("home.menu.rename.tooltip").to_string()),
            false,
            cx,
            move |_, _, cx| {
                rename_model.update(cx, |model, cx| {
                    model.app.home_open_rename(index);
                    cx.notify();
                });
            },
        );
        let delete = menu_item(
            ("pw-home-menu-delete-campaign", index),
            "icons/trash.svg",
            pw_i18n::t("home.menu.delete_campaign"),
            Some(pw_i18n::t("home.menu.delete_campaign.tooltip").to_string()),
            true,
            cx,
            move |_, _, cx| {
                delete_model.update(cx, |model, cx| {
                    model.app.home_confirm_delete_campaign(index);
                    cx.notify();
                });
            },
        );
        let mut body = menu_panel(cx)
            .aria_label(pw_i18n::t_args("home.more_actions", &[("name", &name)]))
            .max_h(px(360.0))
            .overflow_y_scrollbar();
        if snapshot.opened != Some(index) {
            body = body.child(open);
        }
        if let Some(close) = close {
            body = body.child(close);
        }
        body = body.child(choose_icon);
        if let Some(remove_icon) = remove_icon {
            body = body.child(remove_icon);
        }
        body = body.child(import).child(reveal);
        body = body.child(menu_separator());
        body.child(rename).child(delete).into_any_element()
    }

    /// The map card's menu: open, reveal, delete.
    fn map_menu(
        &self,
        row: crate::HomeRow,
        snapshot: &HomeSnapshot,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let model = self.model.clone();
        let open_model = model.clone();
        let reveal_model = model.clone();
        let delete_model = model.clone();
        let name = snapshot
            .maps
            .iter()
            .find(|map| map.row == row)
            .map(|map| map.name.clone())
            .unwrap_or_else(|| pw_i18n::t("home.menu.this_map").to_string());
        let path = self.model.read(cx).app.home_map_file(row);
        let current_folder = snapshot
            .maps
            .iter()
            .find(|map| map.row == row)
            .and_then(|map| map.folder.clone());
        let mut moves = Vec::new();
        if current_folder.is_some() {
            let move_model = self.model.clone();
            let move_path = path.clone();
            moves.push(menu_item(
                ("pw-home-menu-move-top", row.map),
                "icons/layers.svg",
                pw_i18n::t("home.categories.move.all"),
                None,
                false,
                cx,
                move |_, _, cx| {
                    let Some(path) = move_path.clone() else {
                        return;
                    };
                    move_model.update(cx, |model, cx| {
                        let _ = model.app.home_move_map_to_category(&path, None);
                        model.app.home_close_menu();
                        cx.notify();
                    });
                },
            ));
        }
        for (index, folder) in snapshot.folders.iter().enumerate() {
            if current_folder.as_deref() == Some(folder.as_str()) {
                continue;
            }
            let move_model = self.model.clone();
            let move_path = path.clone();
            let folder_for_action = folder.clone();
            let label = pw_i18n::t_args("home.categories.move.to", &[("category", folder)]);
            moves.push(menu_item(
                ("pw-home-menu-move", index),
                "icons/folder-input.svg",
                label.clone(),
                None,
                false,
                cx,
                move |_, _, cx| {
                    let Some(path) = move_path.clone() else {
                        return;
                    };
                    let folder = folder_for_action.clone();
                    move_model.update(cx, |model, cx| {
                        let _ = model.app.home_move_map_to_category(&path, Some(&folder));
                        model.app.home_close_menu();
                        cx.notify();
                    });
                },
            ));
        }
        let rename_model = self.model.clone();
        let rename = menu_item(
            ("pw-home-menu-rename-map", row.map),
            "icons/pencil.svg",
            pw_i18n::t("home.map.menu.rename"),
            Some(pw_i18n::t("home.map.menu.rename.tooltip").to_string()),
            false,
            cx,
            move |_, _, cx| {
                let index = rename_model
                    .read(cx)
                    .app
                    .home()
                    .and_then(|home| home.rows.iter().position(|candidate| *candidate == row))
                    .unwrap_or(0);
                rename_model.update(cx, |model, cx| {
                    model
                        .app
                        .home_open_item_rename(crate::RenameTarget::Map, index);
                    cx.notify();
                });
            },
        );
        let open = menu_item(
            ("pw-home-menu-open-map", row.map),
            "icons/folder-open.svg",
            pw_i18n::t("home.menu.open_map"),
            Some(pw_i18n::t("home.menu.open_map.tooltip").to_string()),
            false,
            cx,
            move |_, _, cx| {
                open_model.update(cx, |model, cx| {
                    model.app.home_select_row(row);
                    model.app.home_close_menu();
                    model.home_open(cx);
                });
            },
        );
        let reveal = menu_item(
            ("pw-home-menu-reveal-map", row.map),
            "icons/folder-open.svg",
            pw_i18n::t("home.reveal"),
            Some(pw_i18n::t("home.menu.reveal_map.tooltip").to_string()),
            false,
            cx,
            move |_, _, cx| {
                let Some(path) = path.clone() else {
                    return;
                };
                reveal_model.update(cx, |model, cx| {
                    model.reveal_in_file_manager(path, cx);
                    model.app.home_close_menu();
                });
            },
        );
        let delete = menu_item(
            ("pw-home-menu-delete-map", row.map),
            "icons/trash.svg",
            pw_i18n::t("home.menu.delete_map"),
            Some(pw_i18n::t("home.menu.delete_map.tooltip").to_string()),
            true,
            cx,
            move |_, _, cx| {
                delete_model.update(cx, |model, cx| {
                    model.app.home_confirm_delete_map(row);
                    cx.notify();
                });
            },
        );
        let mut menu = menu_panel(cx)
            .aria_label(pw_i18n::t_args("home.more_actions", &[("name", &name)]))
            .max_h(px(420.0))
            .overflow_y_scrollbar()
            .child(open)
            .child(rename)
            .child(reveal);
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

    /// A character row's menu: open, rename, move to a category, delete.
    fn character_menu(
        &self,
        index: usize,
        snapshot: &HomeSnapshot,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let model = self.model.clone();
        let name = snapshot
            .characters
            .get(index)
            .map(|character| character.name.clone())
            .unwrap_or_else(|| pw_i18n::t("home.character.a_character").to_string());
        let current_folder = snapshot
            .characters
            .get(index)
            .and_then(|character| character.folder.clone());
        let open_model = model.clone();
        let open = menu_item(
            ("pw-home-menu-open-character", index),
            "icons/id-card.svg",
            pw_i18n::t("home.character.menu.open"),
            Some(pw_i18n::t("home.character.menu.open.tooltip").to_string()),
            false,
            cx,
            move |_, _, cx| {
                open_model.update(cx, |model, cx| {
                    let _ = model.app.home_open_character(index);
                    model.app.home_close_menu();
                    cx.notify();
                });
            },
        );
        let rename_model = model.clone();
        let rename = menu_item(
            ("pw-home-menu-rename-character", index),
            "icons/pencil.svg",
            pw_i18n::t("home.character.menu.rename"),
            Some(pw_i18n::t("home.character.menu.rename.tooltip").to_string()),
            false,
            cx,
            move |_, _, cx| {
                rename_model.update(cx, |model, cx| {
                    model
                        .app
                        .home_open_item_rename(crate::RenameTarget::Character, index);
                    cx.notify();
                });
            },
        );
        let mut moves = Vec::new();
        if current_folder.is_some() {
            let move_model = model.clone();
            moves.push(menu_item(
                ("pw-home-menu-character-move-top", index),
                "icons/layers.svg",
                pw_i18n::t("home.character.menu.move.all"),
                None,
                false,
                cx,
                move |_, _, cx| {
                    move_model.update(cx, |model, cx| {
                        if let Some(home) = model.app.home_mut() {
                            let _ = home.move_character_to_folder(index, None);
                        }
                        model.app.home_close_menu();
                        cx.notify();
                    });
                },
            ));
        }
        for (folder_index, folder) in snapshot.character_folders.iter().enumerate() {
            if current_folder.as_deref() == Some(folder.as_str()) {
                continue;
            }
            let move_model = model.clone();
            let target = folder.clone();
            let label = pw_i18n::t_args("home.character.menu.move.to", &[("category", folder)]);
            moves.push(menu_item(
                ("pw-home-menu-character-move", folder_index),
                "icons/folder-input.svg",
                label,
                None,
                false,
                cx,
                move |_, _, cx| {
                    let target = target.clone();
                    move_model.update(cx, |model, cx| {
                        if let Some(home) = model.app.home_mut() {
                            let _ = home.move_character_to_folder(index, Some(&target));
                        }
                        model.app.home_close_menu();
                        cx.notify();
                    });
                },
            ));
        }
        let delete_model = model.clone();
        let delete = menu_item(
            ("pw-home-menu-delete-character", index),
            "icons/trash.svg",
            pw_i18n::t("home.character.menu.delete"),
            Some(pw_i18n::t("home.character.menu.delete.tooltip").to_string()),
            true,
            cx,
            move |_, _, cx| {
                delete_model.update(cx, |model, cx| {
                    if let Some(home) = model.app.home_mut() {
                        home.open_delete_character_confirm(index);
                    }
                    cx.notify();
                });
            },
        );
        let mut menu = menu_panel(cx)
            .aria_label(pw_i18n::t_args("home.more_actions", &[("name", &name)]))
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

    /// A note row's menu: open, rename, move to a folder, delete.
    fn note_menu(
        &self,
        index: usize,
        snapshot: &HomeSnapshot,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let model = self.model.clone();
        let Some(note) = snapshot.notes.get(index) else {
            return div().into_any_element();
        };
        let name = note.title.clone();
        let relative_path = note.relative_path.clone();
        let open_model = model.clone();
        let open = menu_item(
            ("pw-home-menu-open-note", index),
            "icons/notebook-text.svg",
            pw_i18n::t("home.note.menu.open"),
            Some(pw_i18n::t("home.note.menu.open.tooltip").to_string()),
            false,
            cx,
            move |_, _, cx| {
                open_model.update(cx, |model, cx| {
                    let _ = model.app.home_open_note(index);
                    model.app.home_close_menu();
                    cx.notify();
                });
            },
        );
        let rename_model = model.clone();
        let rename = menu_item(
            ("pw-home-menu-rename-note", index),
            "icons/pencil.svg",
            pw_i18n::t("home.note.menu.rename"),
            Some(pw_i18n::t("home.note.menu.rename.tooltip").to_string()),
            false,
            cx,
            move |_, _, cx| {
                rename_model.update(cx, |model, cx| {
                    model
                        .app
                        .home_open_item_rename(crate::RenameTarget::Note, index);
                    cx.notify();
                });
            },
        );
        let mut moves = Vec::new();
        let mut folders = snapshot.note_folders.clone();
        folders.sort();
        folders.dedup();
        let current_folder = relative_path
            .rsplit_once('/')
            .map(|(parent, _)| parent.to_string())
            .unwrap_or_default();
        if !current_folder.is_empty() {
            let move_model = model.clone();
            let path = relative_path.clone();
            moves.push(menu_item(
                ("pw-home-menu-note-move-top", index),
                "icons/layers.svg",
                pw_i18n::t("home.note.menu.move.top"),
                None,
                false,
                cx,
                move |_, _, cx| {
                    let path = path.clone();
                    move_model.update(cx, |model, cx| {
                        let _ = model.app.home_move_note_to_folder(&path, None);
                        model.app.home_close_menu();
                        cx.notify();
                    });
                },
            ));
        }
        for (folder_index, folder) in folders.iter().enumerate() {
            if folder == &current_folder {
                continue;
            }
            let move_model = model.clone();
            let path = relative_path.clone();
            let target = folder.clone();
            let label = pw_i18n::t_args("home.note.menu.move.to", &[("folder", folder)]);
            moves.push(menu_item(
                ("pw-home-menu-note-move", folder_index),
                "icons/folder-input.svg",
                label,
                None,
                false,
                cx,
                move |_, _, cx| {
                    let path = path.clone();
                    let target = target.clone();
                    move_model.update(cx, |model, cx| {
                        let _ = model.app.home_move_note_to_folder(&path, Some(&target));
                        model.app.home_close_menu();
                        cx.notify();
                    });
                },
            ));
        }
        let picker_model = model.clone();
        moves.push(menu_item(
            ("pw-home-menu-note-move-picker", index),
            "icons/folder-input.svg",
            pw_i18n::t("home.note.menu.move.picker"),
            Some(pw_i18n::t("home.note.folder.move.tooltip").to_string()),
            false,
            cx,
            move |_, _, cx| {
                picker_model.update(cx, |model, cx| {
                    model.app.home_begin_note_move_for(index);
                    model.app.home_close_menu();
                    cx.notify();
                });
            },
        ));
        let delete_model = model.clone();
        let delete = menu_item(
            ("pw-home-menu-delete-note", index),
            "icons/trash.svg",
            pw_i18n::t("home.note.menu.delete"),
            Some(pw_i18n::t("home.note.menu.delete.tooltip").to_string()),
            true,
            cx,
            move |_, _, cx| {
                delete_model.update(cx, |model, cx| {
                    if let Some(home) = model.app.home_mut() {
                        home.open_delete_note_confirm(index);
                    }
                    cx.notify();
                });
            },
        );
        let mut menu = menu_panel(cx)
            .aria_label(pw_i18n::t_args("home.more_actions", &[("name", &name)]))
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

    /// The bottom row: what the pointer and keys mean right now.
    ///
    /// The shortcuts themselves live in the controls' tooltips and in the
    /// menu bar; a status bar that repeats every keycap is noise in a dim
    /// room. It keeps only the sentence that says where the DM is.
    fn home_hint(&self, snapshot: &HomeSnapshot, cx: &App) -> AnyElement {
        if let Some(note) = self.model.read(cx).app.home().and_then(HomeState::note) {
            let key = match note.mode {
                crate::NoteMode::Reader => "home.note.hint.read",
                crate::NoteMode::Editor => "home.note.hint.edit",
            };
            let save = super::note_surface::save_key_label();
            return div()
                .h(px(32.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(px(16.0))
                .px(px(20.0))
                .border_t_1()
                .border_color(cx.theme().border)
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(cx.theme().muted_foreground)
                        .child(pw_i18n::t_args(key, &[("save", save)])),
                )
                .into_any_element();
        }
        if snapshot.section == HomeSection::Notes {
            return div()
                .h(px(32.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(px(16.0))
                .px(px(20.0))
                .border_t_1()
                .border_color(cx.theme().border)
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(cx.theme().muted_foreground)
                        .child(pw_i18n::t("home.note.hint.list")),
                )
                .into_any_element();
        }
        let context = match (snapshot.opened_line.is_some(), snapshot.focus) {
            // Nothing to choose yet: the keys on the right are the whole
            // instruction, and the sentence is already in the pane.
            (false, _) if snapshot.campaigns.is_empty() => String::new(),
            (false, HomeFocus::Actions) => pw_i18n::t("home.hint.actions").to_string(),
            (false, _) => pw_i18n::t("home.hint.campaigns").to_string(),
            (true, HomeFocus::Actions) => pw_i18n::t("home.hint.actions").to_string(),
            (true, HomeFocus::Campaigns) => pw_i18n::t("home.hint.campaigns").to_string(),
            (true, HomeFocus::Sections) => pw_i18n::t_args(
                "home.hint.sections",
                &[("section", snapshot.section.label())],
            ),
            (true, HomeFocus::Cards) => pw_i18n::t("home.hint.maps").to_string(),
        };

        div()
            .h(px(32.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(16.0))
            .px(px(20.0))
            .border_t_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(cx.theme().muted_foreground)
                    .child(context),
            )
            .into_any_element()
    }

    /// Decode the shipped preset icons once, for the icon dialog.
    fn ensure_preset_icons(&mut self) {
        for preset in pw_app::home::CAMPAIGN_ICON_PRESETS {
            self.campaign_icon_presets
                .entry(preset.id)
                .or_insert_with(|| decode_bytes(preset.bytes));
        }
    }

    /// The decoded preset, when its PNG could be read.
    pub(crate) fn preset_image(&self, id: &str) -> Option<Arc<RenderImage>> {
        self.campaign_icon_presets.get(id).cloned().flatten()
    }

    /// The decoded preview of one map, from the library's 320 px cache.
    ///
    /// The first frame for a map generates or finds the cache file and
    /// decodes it; later frames read the map from this view's table. The key
    /// is the map's own path, so two campaigns can hold a `crypt.png` each.
    fn home_thumb(&mut self, row: crate::HomeRow, cx: &App) -> Option<Arc<RenderImage>> {
        let map_path = {
            let model = self.model.read(cx);
            model.app.home()?.map(row).map(|map| map.path.clone())?
        };
        if let Some(cached) = self.home_thumbs.get(&map_path) {
            return cached.clone();
        }
        let thumbnail = {
            let model = self.model.read(cx);
            model.app.home()?.thumbnail(row).ok()
        };
        let image = thumbnail.and_then(|thumbnail| decode_preview(&thumbnail.path));
        self.home_thumbs.insert(map_path, image.clone());
        image
    }
}

/// Decode an embedded PNG into the BGRA image GPUI's atlas expects.
fn decode_bytes(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    let image = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (width, height) = image.dimensions();
    let mut bgra = image.into_raw();
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let buffer = ImageBuffer::<ImageRgba<u8>, Vec<u8>>::from_raw(width, height, bgra)?;
    Some(Arc::new(RenderImage::new(vec![Frame::new(buffer)])))
}

#[cfg(test)]
mod formatting_tests {
    use super::{
        count_label, initials, menu_origin, note_excerpt, plain_excerpt, recent_campaigns,
        recent_maps, relative_time,
    };
    use pw_store::library::{Campaign, CampaignKind, MapEntry};
    use std::path::PathBuf;
    use std::time::{Duration, SystemTime};

    fn map(name: &str, modified: Option<SystemTime>) -> MapEntry {
        MapEntry {
            name: name.to_string(),
            path: PathBuf::from(format!("{name}.png")),
            size: 0,
            modified,
            has_session: false,
            has_fog: false,
            folder: None,
            relative: PathBuf::from(format!("{name}.png")),
        }
    }

    fn campaign(name: &str, maps: Vec<MapEntry>) -> Campaign {
        Campaign {
            name: name.to_string(),
            path: PathBuf::from(name),
            maps_dir: PathBuf::from(name).join("maps"),
            kind: CampaignKind::Campaign,
            root: PathBuf::from("."),
            folders: Vec::new(),
            maps,
        }
    }

    #[test]
    fn recent_means_the_newest_map_change_and_nothing_is_invented() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(10_000);
        let old = Some(now - Duration::from_secs(7_200));
        let newer = Some(now - Duration::from_secs(120));
        let newest = Some(now - Duration::from_secs(5));
        let campaigns = vec![
            campaign("Old", vec![map("a", old), map("b", None)]),
            campaign("New", vec![map("c", newer), map("d", newest)]),
        ];

        let maps = recent_maps(&campaigns, 3);
        assert_eq!(maps.len(), 3, "only maps with a modification time");
        assert_eq!(maps[0].0.campaign, 1);
        assert_eq!(maps[0].0.map, 1, "the newest change leads");
        assert_eq!(maps[1].0.map, 0);
        assert_eq!(maps[2].0.campaign, 0, "then the older campaign");

        let campaigns_recent = recent_campaigns(&campaigns, 4);
        assert_eq!(campaigns_recent[0].0, 1, "New holds the newest map");
        assert_eq!(campaigns_recent[1].0, 0);

        assert_eq!(
            relative_time(now - Duration::from_secs(10), now),
            "just now"
        );
        assert_eq!(
            relative_time(now - Duration::from_secs(120), now),
            "2 min ago"
        );
        assert_eq!(
            relative_time(now - Duration::from_secs(7_200), now),
            "2 h ago"
        );
        assert_eq!(
            relative_time(now - Duration::from_secs(3 * 86_400), now),
            "3 d ago"
        );
        assert_eq!(
            recent_maps(&[], 6).len(),
            0,
            "an empty library has no recent activity to invent"
        );
    }

    #[test]
    fn a_menu_opens_at_the_pointer_and_stays_inside_the_window() {
        let window = (1280.0, 720.0);
        let size = (240.0, 220.0);
        assert_eq!(
            menu_origin(Some((500.0, 300.0)), (0.0, 0.0), window, size),
            (500.0, 300.0),
            "a press with room opens under the pointer"
        );
        assert_eq!(
            menu_origin(None, (12.0, 34.0), window, size),
            (12.0, 34.0),
            "a keyboard menu uses the anchor it was given"
        );
        let (left, top) = menu_origin(Some((1270.0, 710.0)), (0.0, 0.0), window, size);
        assert_eq!((left, top), (1280.0 - 240.0 - 8.0, 720.0 - 220.0 - 8.0));
        let (left, top) = menu_origin(Some((1.0, 1.0)), (0.0, 0.0), window, size);
        assert_eq!((left, top), (8.0, 8.0), "the menu keeps its margin");
    }

    #[test]
    fn a_note_preview_skips_its_own_title_and_reads_wikilinks_as_words() {
        assert_eq!(
            note_excerpt(
                "The Gate",
                "# The Gate\n\nThe gate is held by [[Rowan|the captain]]."
            ),
            "The gate is held by the captain."
        );
        assert_eq!(
            note_excerpt(
                "Session 4",
                "# Session 4\n\nThe party paid **two silver**.\n"
            ),
            "The party paid two silver."
        );
        assert_eq!(note_excerpt("Empty", ""), "No text yet");
        assert_eq!(
            plain_excerpt("See [[The Keep#The stair]] now"),
            "See The Keep now"
        );
        assert_eq!(plain_excerpt("unclosed [[link"), "unclosed [[link");
    }

    #[test]
    fn counts_and_initials_say_what_a_person_would() {
        assert_eq!(count_label(0, "home.count.map"), "0 maps");
        assert_eq!(count_label(1, "home.count.map"), "1 map");
        assert_eq!(count_label(4, "home.count.note"), "4 notes");
        assert_eq!(initials("Rowan"), "R");
        assert_eq!(initials("The Hollow King"), "TK");
        assert_eq!(initials("  "), "");
    }
}

#[cfg(test)]
mod interaction_tests {
    use super::*;
    use gpui_kit::{point, size, TestAppContext};
    use std::cell::Cell;
    use std::rc::Rc;

    /// A row with an overflow button inside it, the shape the campaign row
    /// and the map card use: the row opens the thing, the button opens the
    /// menu. The button's press must not also be the row's.
    struct RowProbe {
        row_opened: Rc<Cell<bool>>,
        menu_opened: Rc<Cell<bool>>,
    }

    impl Render for RowProbe {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            let row_opened = self.row_opened.clone();
            let menu_opened = self.menu_opened.clone();
            div()
                .id("pw-probe-row")
                .w(px(300.0))
                .h(px(60.0))
                .p(px(8.0))
                .debug_selector(|| "pw-probe-row".into())
                .on_click(move |_, _, _| row_opened.set(true))
                .child(
                    Button::new("pw-probe-row-more")
                        .w(px(32.0))
                        .h(px(32.0))
                        .debug_selector(|| "pw-probe-row-more".into())
                        .label("...")
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            menu_opened.set(true);
                        }),
                )
        }
    }

    #[::core::prelude::v1::test]
    fn a_row_menu_press_does_not_open_the_row() {
        let mut app_cx = TestAppContext::single();
        app_cx.update(gpui_kit::init);
        let row_opened = Rc::new(Cell::new(false));
        let menu_opened = Rc::new(Cell::new(false));
        let (_view, cx) = app_cx.add_window_view({
            let row_opened = row_opened.clone();
            let menu_opened = menu_opened.clone();
            move |_window, _cx| RowProbe {
                row_opened,
                menu_opened,
            }
        });
        cx.simulate_resize(size(px(320.0), px(120.0)));
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
        });

        let more = cx
            .debug_bounds("pw-probe-row-more")
            .expect("the overflow button");
        cx.simulate_click(more.center(), Default::default());
        cx.run_until_parked();
        assert!(menu_opened.get(), "the overflow button opened its menu");
        assert!(
            !row_opened.get(),
            "the same press must not open the row behind it"
        );

        cx.simulate_click(point(px(4.0), px(4.0)), Default::default());
        cx.run_until_parked();
        assert!(row_opened.get(), "a press on the row still opens it");
    }
}
