//! The map library panel.
//!
//! When the open map belongs to a campaign, the panel manages that campaign:
//! its maps as the start screen's own preview cards, grouped by category and
//! foldable, an add that copies images in, a delete that moves a map to the
//! campaign's trash, a restore, the display order and the folders a map can
//! be filed in. It reads the campaign from the shared `App`, so the home page
//! and the editor list the same maps in the same order.
//!
//! When no campaign owns the open map, the panel offers the way out (open
//! another map) and keeps the maps this session has used, in order. The map
//! folder and every `--maps` directory are still listed below them, because
//! that is what those flags meant before campaigns existed.
//!
//! The panel is built from the shared anatomy in `chrome/panel.rs`: sections
//! 16 px apart, status rows for the panel's own notice and error, a status
//! row rather than coloured text, and one primary — the selected map's Open.

use super::panel::*;
use super::*;
use crate::gpui_shell::home::modal::modal_frame;
use crate::gpui_shell::home::panes::{
    category_header, category_tools, map_card, map_category_group, map_meta, menu_item,
    menu_item_enabled, menu_origin, menu_panel, menu_separator, section_header, CategoryEdit,
    CategoryHeader, CategoryKind, MapCardFace, MapCardView,
};

/// One map card in the sheet: the panel body's own width and a preview a
/// little taller than the tab's, because the sheet lays its maps in one
/// column. The card itself is the tab's.
/// The gap between the sheet's two card columns: the tab's own 14 points.
const SHEET_MAP_GAP: f32 = 14.0;

/// One map card in the sheet: two columns fill the panel's 338 points, so the
/// tab's 200 point card becomes 162 and its 104 point preview becomes 84, the
/// same proportion the tab uses at the minimum window.
const SHEET_MAP_CARD_WIDTH: f32 = (PANEL_FIELD_WIDTH - SHEET_MAP_GAP) / 2.0;
const SHEET_MAP_PREVIEW_HEIGHT: f32 = 84.0;

/// Why the selected map's Delete does nothing, or nothing when it does.
///
/// The reason is drawn as a hint under the action row: a tooltip is not
/// reachable with a finger, and a disabled button that does not say why is a
/// dead end.
fn delete_reason(is_open: bool) -> Option<&'static str> {
    is_open.then_some(pw_i18n::t("library.delete.open_reason"))
}

/// The Maps sheet's groups in display order: the top-level "All maps" group,
/// then each category folder in the campaign's own order. Each group carries
/// the indices of its maps in the campaign's flat order, so a card's index,
/// its selection and its open state are the same numbers the tab uses.
///
/// The tab filters the same campaign by the same folder name; this function
/// is the sheet's half of that one rule, and its test pins the grouping.
pub(crate) fn campaign_groups(
    campaign: &pw_store::library::Campaign,
) -> Vec<(Option<String>, Vec<usize>)> {
    let folders = pw_app::home::ordered_folders(campaign);
    let mut groups = Vec::with_capacity(folders.len() + 1);
    groups.push((
        None,
        campaign
            .maps
            .iter()
            .enumerate()
            .filter(|(_, map)| map.folder.is_none())
            .map(|(index, _)| index)
            .collect(),
    ));
    for folder in folders {
        let indices = campaign
            .maps
            .iter()
            .enumerate()
            .filter(|(_, map)| map.folder.as_deref() == Some(folder.as_str()))
            .map(|(index, _)| index)
            .collect();
        groups.push((Some(folder), indices));
    }
    groups
}

/// What a map card's menu offers, before it is drawn.
///
/// The moves are the tab's own rule: All maps only when the map is filed,
/// then every category but the one it is in, in the campaign's order. Delete
/// is absent for the open map, whose document would outlive the file.
pub(crate) struct LibraryMenuPlan {
    /// `None` is All maps; `Some` is a category folder.
    pub(crate) moves: Vec<Option<String>>,
    /// Whether Delete is enabled.
    pub(crate) delete: bool,
}

/// Build the plan for one map's card menu.
pub(crate) fn map_menu_plan(
    campaign: &pw_store::library::Campaign,
    path: &std::path::Path,
    open_path: Option<&std::path::Path>,
) -> Option<LibraryMenuPlan> {
    let map = campaign
        .maps
        .iter()
        .find(|map| same_path(&map.path, path))?;
    let current = map.folder.clone();
    let mut moves = Vec::new();
    if current.is_some() {
        moves.push(None);
    }
    for folder in pw_app::home::ordered_folders(campaign) {
        if current.as_deref() == Some(folder.as_str()) {
            continue;
        }
        moves.push(Some(folder));
    }
    Some(LibraryMenuPlan {
        moves,
        delete: !open_path.is_some_and(|open| same_path(open, path)),
    })
}

impl DmView {
    pub(crate) fn library_panel(
        &mut self,
        model: &Entity<Model>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (campaign, selection, error) = {
            let model = model.read(cx);
            let app = &model.app;
            (
                app.library_campaign.clone(),
                app.library_selection,
                app.library_error.clone(),
            )
        };
        // A failure stays beside the controls; a success has already become a
        // toast, so the panel body is not pushed down by a sentence the DM
        // has read.
        let mut body = div().flex().flex_col().gap(px(PANEL_SECTION_GAP));
        if let Some(error) = error {
            body = body.child(panel_status(StatusTone::Error, error, cx));
        }
        let public_body = match campaign {
            Some(campaign) => self.library_campaign_body(model, &campaign, selection, cx),
            None => self.library_no_campaign_body(model, selection, cx),
        };
        body = body.child(public_body);
        self.panel_card(
            Panel::Library,
            pw_i18n::t("panel.library.title"),
            body.into_any_element(),
            None,
            cx,
        )
    }

    /// The map's 320 px preview, decoded once per path.
    ///
    /// The same cache, the same decoder and the same card as the start
    /// screen's Maps tab, so a map's picture cannot differ between the two
    /// surfaces.
    fn library_thumb(
        &mut self,
        map: &pw_store::library::MapEntry,
        cx: &App,
    ) -> Option<Arc<RenderImage>> {
        if let Some(cached) = self.home_thumbs.get(&map.path) {
            return cached.clone();
        }
        let image = {
            let model = self.model.read(cx);
            model
                .app
                .campaign_library
                .as_ref()
                .and_then(|library| library.thumbnail(map).ok())
                .and_then(|thumbnail| decode_preview(&thumbnail.path))
        };
        self.home_thumbs.insert(map.path.clone(), image.clone());
        image
    }

    /// The panel for a campaign: its maps as the tab's own cards, two to a
    /// row, and the category controls the tab uses.
    fn library_campaign_body(
        &mut self,
        model: &Entity<Model>,
        campaign: &pw_store::library::Campaign,
        selection: usize,
        cx: &mut Context<Self>,
    ) -> Div {
        let editing = model.read(cx).app.library_categories_editing();
        let new_category_open = model.read(cx).app.library_new_category_open();
        let kind = match campaign.kind {
            pw_store::library::CampaignKind::Campaign => pw_i18n::t("library.campaign"),
            pw_store::library::CampaignKind::LooseFolder => pw_i18n::t("library.loose_folder"),
        };
        let map_word = pw_i18n::tn("library.map_count", campaign.maps.len() as u64, &[]);
        let mut body = div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap(px(PANEL_SECTION_GAP));

        // The campaign, then one header row: Add maps at the left and the
        // shared category controls at the right, the tab's own anatomy. The
        // sheet's 338 points cannot hold the labelled pair beside the add, so
        // the same control is drawn icon-only.
        let add_model = model.clone();
        let add_start = campaign.path.clone();
        let add = Button::new("pw-library-add-maps")
            .outline()
            .h(px(30.0))
            .icon(
                Icon::default()
                    .path("icons/folder-open.svg")
                    .w(px(15.0))
                    .h(px(15.0)),
            )
            .child(chrome_text(pw_i18n::t("library.add_maps")))
            .tooltip(pw_i18n::t("library.add_maps.tooltip"))
            .accessibility_label(pw_i18n::t("library.add_maps.label"))
            .on_click(move |_, _, cx| {
                let add_model = add_model.clone();
                let start = add_start.clone();
                add_model.update(cx, |model, cx| {
                    model.open_library_add_dialog(start, cx);
                });
            })
            .into_any_element();
        body = body.child(panel_section(
            pw_i18n::t("library.campaign.section"),
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(cx.theme().foreground)
                                .child(campaign.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(cx.theme().muted_foreground)
                                .child(pw_i18n::t_args(
                                    "library.campaign.summary",
                                    &[("kind", kind), ("maps", &map_word)],
                                )),
                        ),
                )
                .child(section_header(
                    add,
                    None,
                    self.library_category_tools(model, editing, cx),
                ))
                .into_any_element(),
            cx,
        ));
        if new_category_open {
            body = body.child(self.library_new_category_form(model));
        }

        // The campaign's maps exactly as the start screen's Maps tab draws
        // them: one "All maps" group and one per category, each folding away,
        // with the same card. Two 162 point cards and the tab's 14 point gap
        // fill the sheet's 338 points, so the list keeps the tab's rhythm.
        if campaign.maps.is_empty() {
            body = body.child(panel_empty(
                "icons/map.svg",
                pw_i18n::t("library.empty.title"),
                pw_i18n::t("library.empty.description"),
                cx,
            ));
        } else {
            for (group_index, (folder, indices)) in
                campaign_groups(campaign).into_iter().enumerate()
            {
                let folder = folder.as_deref();
                let label = match folder {
                    Some(folder) => folder.to_string(),
                    None => pw_i18n::t("home.categories.all").to_string(),
                };
                let folded = model.read(cx).app.library_category_collapsed(folder);
                let edit = folder.and_then(|folder| {
                    editing.then(|| {
                        let reorder_model = model.clone();
                        let delete_model = model.clone();
                        let delete_folder = folder.to_string();
                        CategoryEdit {
                            id: "pw-library-category",
                            index: group_index - 1,
                            on_reorder: std::rc::Rc::new(move |from, to, cx| {
                                reorder_model.update(cx, |model, cx| {
                                    if let Err(error) =
                                        model.app.library_reorder_categories(from, to)
                                    {
                                        model.app.library_error = Some(error);
                                    }
                                    cx.notify();
                                });
                            }),
                            on_delete: std::rc::Rc::new(move |cx: &mut App| {
                                delete_model.update(cx, |model, cx| {
                                    if let Err(error) =
                                        model.app.library_delete_category(&delete_folder)
                                    {
                                        model.app.library_error = Some(error);
                                    }
                                    cx.notify();
                                });
                            }),
                        }
                    })
                });
                let header = category_header(
                    CategoryHeader {
                        kind: CategoryKind::Maps,
                        id: match folder {
                            Some(folder) => format!("pw-library-category-{folder}"),
                            None => "pw-library-category-all".to_string(),
                        },
                        folder,
                        label: &label,
                        count: indices.len(),
                        collapsed: folded,
                        edit,
                        menu: None,
                        on_toggle: {
                            let toggle_model = model.clone();
                            let toggle_folder = folder.map(str::to_string);
                            std::rc::Rc::new(move |cx: &mut App| {
                                toggle_model.update(cx, |model, cx| {
                                    model.app.library_toggle_category(toggle_folder.as_deref());
                                    cx.notify();
                                });
                            })
                        },
                    },
                    cx,
                );
                let mut cards = Vec::with_capacity(indices.len());
                for index in indices {
                    let map = &campaign.maps[index];
                    let image = self.library_thumb(map, cx);
                    let click_model = model.clone();
                    let target = map.path.clone();
                    let context_model = model.clone();
                    let context_target = map.path.clone();
                    let face = MapCardFace {
                        index,
                        name: map.name.clone(),
                        meta: map_meta(map),
                        accessible: pw_i18n::t_args("home.map.open_label", &[("name", &map.name)]),
                    };
                    cards.push(map_card(
                        MapCardView {
                            face: &face,
                            image,
                            width: SHEET_MAP_CARD_WIDTH,
                            preview_height: SHEET_MAP_PREVIEW_HEIGHT,
                            selected: index == selection,
                            trailing: None,
                            on_click: std::rc::Rc::new(move |cx: &mut App| {
                                click_model.update(cx, |model, cx| {
                                    model.app.library_selection = index;
                                    model.request_open_map(target.clone(), false, cx);
                                });
                            }),
                            on_context: Some(std::rc::Rc::new(move |at, cx: &mut App| {
                                context_model.update(cx, |model, cx| {
                                    model.app.library_selection = index;
                                    model.app.library_open_menu_at(&context_target, at);
                                    cx.notify();
                                });
                            })),
                        },
                        cx,
                    ));
                }
                let empty = div()
                    .py(px(8.0))
                    .text_size(px(11.0))
                    .text_color(cx.theme().muted_foreground)
                    .child(pw_i18n::t("home.categories.empty"))
                    .into_any_element();
                body = body.child(map_category_group(header, folded, cards, empty));
            }
        }

        // The campaign's trash. Every delete is recoverable here; nothing
        // leaves the campaign for the platform's own trash.
        let trash = model.read(cx).app.library_trash();
        if !trash.is_empty() {
            let mut list = div().flex().flex_col().gap(px(2.0));
            for (index, entry) in trash.into_iter().enumerate() {
                let restore_model = model.clone();
                let id = entry.id.clone();
                let entry_name = entry.name();
                let restore_name = entry_name.clone();
                list = list.child(
                    ListItem::new(("pw-library-trash", index))
                        .min_h(px(32.0))
                        .accessibility_label(pw_i18n::t_args(
                            "library.trash.row",
                            &[("name", &entry_name)],
                        ))
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(cx.theme().foreground)
                                .child(entry_name),
                        )
                        .suffix(move |_, _| {
                            let restore_model = restore_model.clone();
                            let id = id.clone();
                            Button::new(("pw-library-restore", index))
                                .ghost()
                                .child(chrome_text(pw_i18n::t("library.restore")))
                                .accessibility_label(pw_i18n::t_args(
                                    "library.restore.label",
                                    &[("name", &restore_name)],
                                ))
                                .on_click(move |_, _, cx| {
                                    let restore_model = restore_model.clone();
                                    let id = id.clone();
                                    restore_model.update(cx, |model, cx| {
                                        if let Err(error) = model.app.library_restore(&id) {
                                            model.app.library_error = Some(error);
                                        }
                                        cx.notify();
                                    });
                                })
                                .into_any_element()
                        }),
                );
            }
            body = body.child(panel_section(
                pw_i18n::t("library.recently_deleted"),
                list.into_any_element(),
                cx,
            ));
        }

        body
    }

    /// The shared category controls, wired to the sheet's own state.
    fn library_category_tools(&self, model: &Entity<Model>, editing: bool, cx: &App) -> AnyElement {
        let edit_model = model.clone();
        let new_model = model.clone();
        category_tools(
            CategoryKind::Maps,
            editing,
            true,
            std::rc::Rc::new(move |cx: &mut App| {
                edit_model.update(cx, |model, cx| {
                    let editing = !model.app.library_categories_editing();
                    model.app.library_set_categories_editing(editing);
                    cx.notify();
                });
            }),
            std::rc::Rc::new(move |cx: &mut App| {
                new_model.update(cx, |model, cx| {
                    model.app.library_set_categories_editing(true);
                    model.app.library_set_new_category_open(true);
                    cx.notify();
                });
            }),
            cx,
        )
    }

    /// The inline new-category field, the tab's own form at the sheet's width.
    fn library_new_category_form(&self, model: &Entity<Model>) -> AnyElement {
        let create_model = model.clone();
        let input = self.library_category_input.clone();
        let create = Button::new("pw-library-category-create")
            .primary()
            .h(px(30.0))
            .label(pw_i18n::t("home.categories.create"))
            .accessibility_label(pw_i18n::t("home.categories.create"))
            .on_click(move |_, window, cx| {
                let name = input.read(cx).value().to_string();
                create_model.update(cx, |model, cx| {
                    match model.app.library_create_category(&name) {
                        Ok(_) => {
                            input.update(cx, |state, cx| state.set_value("", window, cx));
                        }
                        Err(error) => model.app.library_error = Some(error),
                    }
                    cx.notify();
                });
            });
        let cancel_model = model.clone();
        let cancel = Button::new("pw-library-category-cancel")
            .ghost()
            .h(px(30.0))
            .label(pw_i18n::t("modal.cancel"))
            .accessibility_label(pw_i18n::t("modal.cancel"))
            .on_click(move |_, _, cx| {
                cancel_model.update(cx, |model, cx| {
                    model.app.library_set_new_category_open(false);
                    cx.notify();
                });
            });
        div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&self.library_category_input)),
            )
            .child(create)
            .child(cancel)
            .into_any_element()
    }

    /// The panel when no campaign owns the open map.
    fn library_no_campaign_body(
        &mut self,
        model: &Entity<Model>,
        selection: usize,
        cx: &mut Context<Self>,
    ) -> Div {
        let (recent, open_path, directories, entries) = {
            let model = model.read(cx);
            let app = &model.app;
            (
                app.library_recent.clone(),
                app.map_path.clone(),
                app.library_directories.clone(),
                app.library_entries.clone(),
            )
        };
        let mut body = div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap(px(PANEL_SECTION_GAP));

        let mut open_start = open_path
            .as_ref()
            .and_then(|path| path.parent().map(std::path::Path::to_path_buf))
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        let mut open_button = Button::new("pw-library-open-map")
            .primary()
            .w_full()
            .icon(
                Icon::default()
                    .path("icons/file-image.svg")
                    .w(px(15.0))
                    .h(px(15.0)),
            )
            .child(chrome_text(pw_i18n::t("library.open_another")));
        if !open_start.is_dir() {
            open_start = std::env::current_dir().unwrap_or_else(|_| open_start.clone());
        }
        let open_model = model.clone();
        open_button = open_button.on_click(move |_, _, cx| {
            let open_model = open_model.clone();
            let start = open_start.clone();
            open_model.update(cx, |model, cx| model.open_library_open_dialog(start, cx));
        });
        body = body.child(panel_section(
            pw_i18n::t("library.map_section"),
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(panel_hint(pw_i18n::t("library.no_campaign.hint"), cx).into_any_element())
                .child(open_button)
                .into_any_element(),
            cx,
        ));

        if !recent.is_empty() {
            let mut list = div().flex().flex_col().gap(px(2.0));
            for (index, path) in recent.iter().enumerate() {
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string());
                let is_open = open_path.as_ref().is_some_and(|open| same_path(open, path));
                let recent_model = model.clone();
                let target = path.clone();
                list = list.child(panel_row(
                    is_open,
                    ListItem::new(("pw-library-recent", index))
                        .min_h(px(32.0))
                        .accessibility_label(pw_i18n::t_args(
                            "library.open_named",
                            &[("name", &name)],
                        ))
                        .child(
                            Icon::default()
                                .path("icons/file-image.svg")
                                .w(px(16.0))
                                .h(px(16.0))
                                .text_color(cx.theme().muted_foreground),
                        )
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(cx.theme().foreground)
                                .child(name),
                        )
                        .when(is_open, |row| {
                            row.child(
                                div()
                                    .text_size(px(10.0))
                                    .text_color(cx.theme().primary)
                                    .child(pw_i18n::t("library.row.open_badge")),
                            )
                        })
                        .on_click(move |_, _, cx| {
                            recent_model.update(cx, |model, cx| {
                                model.request_open_map(target.clone(), false, cx)
                            });
                        }),
                    cx,
                ));
            }
            body = body.child(panel_section(
                pw_i18n::t("library.used_session"),
                list.into_any_element(),
                cx,
            ));
        }

        // The pre-campaign listing: the open map's folder, its `maps/`
        // folder and every `--maps` directory.
        if !entries.is_empty() {
            let mut listed = div().flex().flex_col().gap(px(8.0));
            for directory in &directories {
                let mut group = div().flex().flex_col().gap(px(2.0)).child(
                    div()
                        .text_size(px(11.0))
                        .text_color(cx.theme().muted_foreground)
                        .truncate()
                        .child(directory.display().to_string()),
                );
                for (index, entry) in entries.iter().enumerate() {
                    if &entry.directory != directory {
                        continue;
                    }
                    let name = entry
                        .path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| entry.path.display().to_string());
                    let is_open = open_path
                        .as_ref()
                        .is_some_and(|path| same_path(path, &entry.path));
                    let row_model = model.clone();
                    let accessible = pw_i18n::t_args("library.open_named", &[("name", &name)]);
                    group = group.child(panel_row(
                        index == selection,
                        ListItem::new(("pw-library-row", index))
                            .min_h(px(32.0))
                            .accessibility_label(accessible)
                            .child(
                                Icon::default()
                                    .path("icons/file-image.svg")
                                    .w(px(16.0))
                                    .h(px(16.0))
                                    .text_color(cx.theme().muted_foreground),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(1.0))
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .text_color(cx.theme().foreground)
                                            .child(name),
                                    )
                                    .when(is_open, |row| {
                                        row.child(
                                            div()
                                                .text_size(px(10.0))
                                                .text_color(cx.theme().muted_foreground)
                                                .child(pw_i18n::t("library.row.open_badge")),
                                        )
                                    }),
                            )
                            .on_click(move |_, _, cx| {
                                row_model.update(cx, |model, cx| {
                                    model.app.library_selection = index;
                                    model.open_selected_map(cx);
                                });
                            }),
                        cx,
                    ));
                }
                listed = listed.child(group);
            }
            body = body.child(panel_section(
                pw_i18n::t("library.folders_section"),
                listed.into_any_element(),
                cx,
            ));
        }
        body
    }

    /// The map card's menu, drawn over the sheet at the press.
    ///
    /// It is the start screen's map menu in the same 240 point surface:
    /// Open map, Rename map…, Reveal in file manager, Move to All maps /
    /// Move to <category>, a separator and Delete map…. Opening, renaming,
    /// moving and deleting therefore mean the same thing on both surfaces.
    pub(crate) fn library_menu_layer(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(menu) = self.model.read(cx).app.library_menu.clone() else {
            return div().into_any_element();
        };
        let window = self.model.read(cx).last_logical;
        let (campaign, open_path) = {
            let model = self.model.read(cx);
            (
                model.app.library_campaign.clone(),
                model.app.map_path.clone(),
            )
        };
        let Some(campaign) = campaign else {
            return div().into_any_element();
        };
        let Some(index) = campaign
            .maps
            .iter()
            .position(|map| same_path(&map.path, &menu.path))
        else {
            return div().into_any_element();
        };
        let map = campaign.maps[index].clone();
        let (left, top) = menu_origin(
            Some(menu.at),
            (window.0 * 0.5, window.1 * 0.5),
            window,
            LIBRARY_MENU_SIZE,
        );

        let open_model = self.model.clone();
        let open_target = map.path.clone();
        let open = menu_item(
            ("pw-library-menu-open", index),
            "icons/folder-open.svg",
            pw_i18n::t("home.menu.open_map"),
            Some(pw_i18n::t("home.menu.open_map.tooltip").to_string()),
            false,
            cx,
            move |_, _, cx| {
                let open_model = open_model.clone();
                let target = open_target.clone();
                open_model.update(cx, |model, cx| {
                    model.app.library_selection = index;
                    model.app.library_close_menu();
                    model.request_open_map(target, false, cx);
                });
            },
        );

        let rename_model = self.model.clone();
        let rename_input = self.library_rename_input.clone();
        let rename_target = map.path.clone();
        let rename_stem = map
            .path
            .file_stem()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let rename = menu_item(
            ("pw-library-menu-rename", index),
            "icons/pencil.svg",
            pw_i18n::t("home.map.menu.rename"),
            Some(pw_i18n::t("home.map.menu.rename.tooltip").to_string()),
            false,
            cx,
            move |_, window, cx| {
                let rename_model = rename_model.clone();
                let target = rename_target.clone();
                let stem = rename_stem.clone();
                rename_model.update(cx, |model, cx| {
                    let _ = model.app.library_request_rename(&target);
                    cx.notify();
                });
                rename_input.update(cx, |state, cx| state.set_value(stem, window, cx));
                let handle = rename_input.read(cx).presentation().focus_handle().clone();
                window.focus(&handle, cx);
            },
        );

        let reveal_model = self.model.clone();
        let reveal_target = map.path.clone();
        let reveal = menu_item(
            ("pw-library-menu-reveal", index),
            "icons/folder-open.svg",
            pw_i18n::t("home.reveal"),
            Some(pw_i18n::t("home.menu.reveal_map.tooltip").to_string()),
            false,
            cx,
            move |_, _, cx| {
                let reveal_model = reveal_model.clone();
                let path = reveal_target.clone();
                reveal_model.update(cx, |model, cx| {
                    model.reveal_in_file_manager(path, cx);
                    model.app.library_close_menu();
                });
            },
        );

        let Some(plan) = map_menu_plan(&campaign, &map.path, open_path.as_deref()) else {
            return div().into_any_element();
        };
        let mut moves = Vec::new();
        for (move_index, folder) in plan.moves.into_iter().enumerate() {
            let (icon, label) = match folder.as_deref() {
                None => (
                    "icons/layers.svg",
                    pw_i18n::t("home.categories.move.all").to_string(),
                ),
                Some(folder) => (
                    "icons/folder-input.svg",
                    pw_i18n::t_args("home.categories.move.to", &[("category", folder)]),
                ),
            };
            let move_model = self.model.clone();
            let move_target = map.path.clone();
            moves.push(menu_item(
                ("pw-library-menu-move", index * 1000 + move_index),
                icon,
                label,
                None,
                false,
                cx,
                move |_, _, cx| {
                    let move_model = move_model.clone();
                    let target = move_target.clone();
                    let folder = folder.clone();
                    move_model.update(cx, |model, cx| {
                        if let Err(error) =
                            model.app.library_move_to_folder(&target, folder.as_deref())
                        {
                            model.app.library_error = Some(error);
                        }
                        model.app.library_close_menu();
                        cx.notify();
                    });
                },
            ));
        }

        let delete_model = self.model.clone();
        let delete_target = map.path.clone();
        let delete_tooltip = if plan.delete {
            pw_i18n::t("home.menu.delete_map.tooltip").to_string()
        } else {
            delete_reason(true)
                .map(str::to_string)
                .unwrap_or_else(|| pw_i18n::t("home.menu.delete_map.tooltip").to_string())
        };
        let delete = menu_item_enabled(
            ("pw-library-menu-delete", index),
            "icons/trash.svg",
            pw_i18n::t("home.menu.delete_map"),
            Some(delete_tooltip),
            true,
            plan.delete,
            cx,
            move |_, _, cx| {
                let delete_model = delete_model.clone();
                let target = delete_target.clone();
                delete_model.update(cx, |model, cx| {
                    if let Err(error) = model.app.library_request_delete(&target) {
                        model.app.library_error = Some(error);
                    }
                    cx.notify();
                });
            },
        );

        let mut panel = menu_panel(cx)
            .aria_label(pw_i18n::t_args("home.more_actions", &[("name", &map.name)]))
            .max_h(px(420.0))
            .overflow_y_scrollbar()
            .child(open)
            .child(rename)
            .child(reveal);
        if !moves.is_empty() {
            panel = panel.child(menu_separator());
            for item in moves {
                panel = panel.child(item);
            }
        }
        panel = panel.child(menu_separator()).child(delete);

        let dismiss_model = self.model.clone();
        let dismiss = div()
            .id("pw-library-menu-scrim")
            .absolute()
            .left(px(0.0))
            .top(px(0.0))
            .w_full()
            .h_full()
            .occlude()
            .on_click(move |_, _, cx| {
                dismiss_model.update(cx, |model, cx| {
                    model.app.library_close_menu();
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
            .child(div().absolute().left(px(left)).top(px(top)).child(panel))
            .into_any_element()
    }

    /// The delete confirmation in front of the sheet.
    ///
    /// The same modal the start screen's map menu opens: a map is a file on
    /// disk, so the confirmation names it and says where it goes before
    /// anything moves.
    pub(crate) fn library_delete_layer(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(delete) = self.model.read(cx).app.library_delete.clone() else {
            return div().into_any_element();
        };
        let cancel_model = self.model.clone();
        let scrim = div()
            .id("pw-library-delete-scrim")
            .absolute()
            .left(px(0.0))
            .top(px(0.0))
            .w_full()
            .h_full()
            .bg(rgba(0x000000a8))
            .occlude()
            .on_click(move |_, _, cx| {
                cancel_model.update(cx, |model, cx| {
                    model.app.library_cancel_delete();
                    cx.notify();
                });
            });
        let cancel = Button::new("pw-library-delete-cancel")
            .ghost()
            .label(pw_i18n::t("modal.cancel"))
            .on_click({
                let model = self.model.clone();
                move |_, _, cx| {
                    model.update(cx, |model, cx| {
                        model.app.library_cancel_delete();
                        cx.notify();
                    });
                }
            });
        let model = self.model.clone();
        let confirm = div()
            .id("pw-library-delete-confirm")
            .debug_selector(|| "pw-library-delete-confirm".into())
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
            .aria_label(pw_i18n::t_args(
                "modal.delete_map.aria",
                &[("name", &delete.name)],
            ))
            .child(pw_i18n::t("modal.delete_map.button"))
            .on_click(move |_, _, cx| {
                model.update(cx, |model, cx| {
                    if let Err(error) = model.app.library_confirm_delete() {
                        model.app.library_error = Some(error);
                    }
                    cx.notify();
                });
            });
        let campaign_name = delete
            .campaign
            .path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| pw_i18n::t("modal.the_campaign").to_string());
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
            .id("pw-library-delete-panel")
            .debug_selector(|| "pw-library-delete-panel".into())
            .role(gpui_kit::Role::Alert)
            .aria_label(pw_i18n::t_args(
                "modal.delete_map.aria",
                &[("name", &delete.name)],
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
                            .child(pw_i18n::t_args(
                                "modal.delete.title",
                                &[("name", &delete.name)],
                            )),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(cx.theme().muted_foreground)
                            .child(pw_i18n::t("modal.delete_map.purpose")),
                    ),
            )
            .child(
                div()
                    .debug_selector(|| "pw-library-delete-path".into())
                    .text_size(px(11.0))
                    .text_color(cx.theme().foreground)
                    .child(pw_i18n::t_args(
                        "modal.trash_folder",
                        &[("campaign", &campaign_name)],
                    )),
            )
            .child(panel_status(
                StatusTone::Warning,
                pw_i18n::t("modal.delete_map.warning").to_string(),
                cx,
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(8.0))
                    .child(cancel)
                    .child(confirm),
            )
            .occlude();
        modal_frame(scrim, panel)
    }

    /// The rename form in front of the sheet: the map file and its session.
    pub(crate) fn library_rename_layer(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(rename) = self.model.read(cx).app.library_rename.clone() else {
            return div().into_any_element();
        };
        let cancel_model = self.model.clone();
        let scrim = div()
            .id("pw-library-rename-scrim")
            .absolute()
            .left(px(0.0))
            .top(px(0.0))
            .w_full()
            .h_full()
            .bg(rgba(0x000000a8))
            .occlude()
            .on_click(move |_, _, cx| {
                cancel_model.update(cx, |model, cx| {
                    model.app.library_cancel_rename();
                    cx.notify();
                });
            });
        let cancel = Button::new("pw-library-rename-cancel")
            .ghost()
            .label(pw_i18n::t("modal.cancel"))
            .on_click({
                let model = self.model.clone();
                move |_, _, cx| {
                    model.update(cx, |model, cx| {
                        model.app.library_cancel_rename();
                        cx.notify();
                    });
                }
            });
        let model = self.model.clone();
        let submit = Button::new("pw-library-rename-submit")
            .primary()
            .label(pw_i18n::t("modal.rename"))
            .on_click(move |_, _, cx| {
                model.update(cx, |model, cx| {
                    let _ = model.app.library_submit_rename();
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
            .id("pw-library-rename-panel")
            .debug_selector(|| "pw-library-rename-panel".into())
            .child(
                div()
                    .text_size(px(19.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(cx.theme().foreground)
                    .child(pw_i18n::t_args(
                        "modal.rename_item.title",
                        &[("name", &rename.name)],
                    )),
            )
            .child(
                Field::new()
                    .label(pw_i18n::t("modal.name"))
                    .child(
                        div()
                            .debug_selector(|| "pw-library-rename-name".into())
                            .child(Input::new(&self.library_rename_input)),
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

impl Model {
    /// Open the system folder dialog and copy what it returns into the
    /// campaign.
    fn open_library_add_dialog(&mut self, start: std::path::PathBuf, cx: &mut Context<Self>) {
        let request = crate::PathRequest::new(0, crate::PathTarget::ImportIntoCampaign(0), start);
        let model = cx.entity();
        cx.spawn(async move |_this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move { super::super::dialog::choose(&request) })
                .await;
            model.update(cx, |model, cx| {
                match outcome {
                    super::super::dialog::DialogOutcome::Chosen(path) => {
                        if let Err(error) = model.app.library_import_from(&path) {
                            model.app.library_error = Some(error);
                        }
                    }
                    // A folder dialog never offers several paths; if a
                    // platform ever answers with a list, the first is the
                    // folder that was asked for.
                    super::super::dialog::DialogOutcome::ChosenMany(paths) => {
                        if let Some(path) = paths.first() {
                            if let Err(error) = model.app.library_import_from(path) {
                                model.app.library_error = Some(error);
                            }
                        }
                    }
                    super::super::dialog::DialogOutcome::Cancelled => {}
                    super::super::dialog::DialogOutcome::Unavailable(reason) => {
                        model.app.library_error = Some(reason);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Open the system file dialog and open what it returns.
    fn open_library_open_dialog(&mut self, start: std::path::PathBuf, cx: &mut Context<Self>) {
        let request = crate::PathRequest::new(0, crate::PathTarget::OpenMap, start);
        let model = cx.entity();
        cx.spawn(async move |_this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move { super::super::dialog::choose(&request) })
                .await;
            model.update(cx, |model, cx| match outcome {
                super::super::dialog::DialogOutcome::Chosen(path) => {
                    model.request_open_map(path, false, cx);
                }
                // A file dialog never offers several paths; the first is the
                // map that was asked for if one ever does.
                super::super::dialog::DialogOutcome::ChosenMany(paths) => {
                    if let Some(path) = paths.into_iter().next() {
                        model.request_open_map(path, false, cx);
                    }
                }
                super::super::dialog::DialogOutcome::Cancelled => {}
                super::super::dialog::DialogOutcome::Unavailable(reason) => {
                    model.app.library_error = Some(reason);
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{
        campaign_groups, delete_reason, map_menu_plan, SHEET_MAP_CARD_WIDTH, SHEET_MAP_GAP,
        SHEET_MAP_PREVIEW_HEIGHT,
    };
    use crate::gpui_shell::home::panes::MAP_PREVIEW_HEIGHT;
    use pw_store::library::{Campaign, CampaignKind, MapEntry};
    use std::path::PathBuf;

    fn map(name: &str, folder: Option<&str>) -> MapEntry {
        MapEntry {
            name: name.to_string(),
            path: PathBuf::from(format!("{name}.png")),
            size: 0,
            modified: None,
            has_session: false,
            has_fog: false,
            folder: folder.map(str::to_string),
            relative: PathBuf::from(format!("{name}.png")),
        }
    }

    fn campaign() -> Campaign {
        Campaign {
            name: "Vault".to_string(),
            path: PathBuf::from("/nonexistent/planeweaver-sheet-test/Vault"),
            maps_dir: PathBuf::from("/nonexistent/planeweaver-sheet-test/Vault/maps"),
            kind: CampaignKind::Campaign,
            root: PathBuf::from("/nonexistent/planeweaver-sheet-test"),
            folders: vec!["Ruins".to_string(), "Crypts".to_string()],
            maps: vec![
                map("Hall", None),
                map("Altar", Some("Ruins")),
                map("Deep", Some("Crypts")),
                map("Yard", None),
            ],
        }
    }

    #[::core::prelude::v1::test]
    fn the_sheet_groups_are_the_tabs_all_maps_and_its_categories() {
        // "All maps" first with the unfiled maps, then every category in
        // the campaign's own order, each map once and once only.
        let groups = campaign_groups(&campaign());
        assert_eq!(groups.len(), 3);
        assert_eq!(groups[0].0, None);
        assert_eq!(groups[0].1, vec![0, 3]);
        assert_eq!(groups[1].0.as_deref(), Some("Ruins"));
        assert_eq!(groups[1].1, vec![1]);
        assert_eq!(groups[2].0.as_deref(), Some("Crypts"));
        assert_eq!(groups[2].1, vec![2]);
    }

    #[::core::prelude::v1::test]
    fn the_disabled_delete_says_why_in_its_tooltip() {
        assert_eq!(delete_reason(false), None, "an unopened map deletes");
        let reason = delete_reason(true).expect("the open map cannot be deleted");
        assert!(
            reason.starts_with("The open map cannot be deleted."),
            "the hint is a sentence that names the condition: {reason}"
        );
    }

    #[::core::prelude::v1::test]
    fn two_cards_and_the_tabs_gap_fill_the_sheet() {
        // The panel's 338 point field is the sheet's content width. Two
        // 162 point cards and the tab's 14 point gap are 338 exactly, so
        // the rhythm is two per row with no horizontal slack; a third card
        // cannot fit, and the preview keeps the tab's 200:104 proportion.
        assert_eq!(SHEET_MAP_CARD_WIDTH, 162.0);
        assert_eq!(SHEET_MAP_GAP, 14.0);
        assert_eq!(SHEET_MAP_CARD_WIDTH * 2.0 + SHEET_MAP_GAP, 338.0);
        const _: () = assert!(SHEET_MAP_CARD_WIDTH * 3.0 + SHEET_MAP_GAP * 2.0 > 338.0);
        assert!(
            (SHEET_MAP_CARD_WIDTH / SHEET_MAP_PREVIEW_HEIGHT - 200.0 / MAP_PREVIEW_HEIGHT).abs()
                < 0.02,
            "the sheet's card keeps the tab's preview proportion"
        );
    }

    #[::core::prelude::v1::test]
    fn the_card_menu_offers_the_tabs_moves_and_refuses_the_open_map() {
        // A filed map can go to All maps and to every category but its own,
        // in the campaign's order: the same list the tab's card menu shows.
        let campaign = campaign();
        let filed = map_menu_plan(&campaign, &campaign.maps[1].path, None)
            .expect("the map is in the campaign");
        assert_eq!(
            filed.moves,
            vec![None, Some("Crypts".to_string())],
            "All maps, then every other category in order"
        );
        assert!(filed.delete, "a map that is not open can be deleted");

        // The top-level map has no All maps entry, only the categories.
        let top = map_menu_plan(&campaign, &campaign.maps[0].path, None).unwrap();
        assert_eq!(
            top.moves,
            vec![Some("Ruins".to_string()), Some("Crypts".to_string())]
        );

        // The open map keeps the row, disabled: its document is on screen.
        let open = map_menu_plan(
            &campaign,
            &campaign.maps[1].path,
            Some(&campaign.maps[1].path),
        )
        .unwrap();
        assert!(!open.delete, "the open map's Delete is disabled");
        assert!(
            map_menu_plan(&campaign, std::path::Path::new("/elsewhere.png"), None).is_none(),
            "a path outside the campaign has no menu"
        );
    }

    #[::core::prelude::v1::test]
    fn the_card_menu_uses_the_home_map_menus_words() {
        // The sheet's menu is the tab's menu, so every row reads from the
        // same catalogue keys; a missing one is the key itself.
        for key in [
            "home.menu.open_map",
            "home.menu.open_map.tooltip",
            "home.map.menu.rename",
            "home.map.menu.rename.tooltip",
            "home.reveal",
            "home.menu.reveal_map.tooltip",
            "home.categories.move.all",
            "home.categories.move.to",
            "home.menu.delete_map",
            "home.menu.delete_map.tooltip",
            "library.delete.open_reason",
        ] {
            let text = pw_i18n::t(key);
            assert_ne!(text.to_string(), key, "{key} is in the catalogue");
        }
    }
}
