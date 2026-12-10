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
use crate::gpui_shell::home::panes::{
    map_card, map_category_group, map_category_header, map_meta, MapCardFace, MapCardView,
};

/// One map card in the sheet: the panel body's own width and a preview a
/// little taller than the tab's, because the sheet lays its maps in one
/// column. The card itself is the tab's.
const SHEET_MAP_CARD_WIDTH: f32 =
    PANEL_WIDTH - 2.0 * PANEL_INSET - PANEL_SWITCH_CLEARANCE - PANEL_BODY_RIGHT_PAD;
const SHEET_MAP_PREVIEW_HEIGHT: f32 = 150.0;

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

    /// The panel for a campaign: its maps and the operations on them.
    fn library_campaign_body(
        &mut self,
        model: &Entity<Model>,
        campaign: &pw_store::library::Campaign,
        selection: usize,
        cx: &mut Context<Self>,
    ) -> Div {
        let open_path = model.read(cx).app.map_path.clone();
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

        // The campaign, and the one action that brings maps in. It copies: the
        // library's import never moves a source and never overwrites a name.
        let add_model = model.clone();
        let add_start = campaign.path.clone();
        let add = Button::new("pw-library-add-maps")
            .outline()
            .w_full()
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
            });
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
                .child(add)
                .into_any_element(),
            cx,
        ));

        let selected_path = campaign.maps.get(selection).map(|map| map.path.clone());

        // The campaign's maps exactly as the start screen's Maps tab draws
        // them: one "All maps" group and one per category, each folding
        // away, with the same card. The card is the tab's card, not a second
        // list; the sheet only supplies its one-column width.
        if campaign.maps.is_empty() {
            body = body.child(panel_empty(
                "icons/map.svg",
                pw_i18n::t("library.empty.title"),
                pw_i18n::t("library.empty.description"),
                cx,
            ));
        } else {
            for (folder, indices) in campaign_groups(campaign) {
                let folder = folder.as_deref();
                let label = match folder {
                    Some(folder) => folder.to_string(),
                    None => pw_i18n::t("home.categories.all").to_string(),
                };
                let folded = model.read(cx).app.library_category_collapsed(folder);
                let header = map_category_header(
                    match folder {
                        Some(folder) => format!("pw-library-category-{folder}"),
                        None => "pw-library-category-all".to_string(),
                    },
                    label,
                    folder,
                    indices.len(),
                    folded,
                    {
                        let toggle_model = model.clone();
                        let toggle_folder = folder.map(str::to_string);
                        std::rc::Rc::new(move |cx: &mut App| {
                            toggle_model.update(cx, |model, cx| {
                                model.app.library_toggle_category(toggle_folder.as_deref());
                                cx.notify();
                            });
                        })
                    },
                    cx,
                );
                let mut cards = Vec::with_capacity(indices.len());
                for index in indices {
                    let map = &campaign.maps[index];
                    let image = self.library_thumb(map, cx);
                    let click_model = model.clone();
                    let target = map.path.clone();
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
                            on_context: None,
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

        // The selected map's operations. Selecting a card never loads a map by
        // itself, so a row can be filed or deleted without opening it.
        let is_open = selected_path
            .as_ref()
            .is_some_and(|path| open_path.as_ref().is_some_and(|open| same_path(open, path)));
        if let Some(path) = selected_path.clone() {
            let name = campaign
                .maps
                .get(selection)
                .map(|map| map.name.clone())
                .unwrap_or_default();

            let open_model = model.clone();
            let open_target = path.clone();
            let open_name = name.clone();
            let mut actions = div().flex().flex_wrap().items_center().gap(px(4.0)).child(
                Button::new("pw-library-open-selected")
                    .primary()
                    .child(chrome_text(pw_i18n::t("library.open")))
                    .accessibility_label(pw_i18n::t_args(
                        "library.open_named",
                        &[("name", &open_name)],
                    ))
                    .on_click(move |_, _, cx| {
                        let open_model = open_model.clone();
                        let target = open_target.clone();
                        open_model
                            .update(cx, |model, cx| model.request_open_map(target, false, cx));
                    }),
            );

            let up_model = model.clone();
            let up_target = path.clone();
            let up_name = name.clone();
            actions = actions.child(
                Button::new("pw-library-move-up")
                    .ghost()
                    .child(chrome_text(pw_i18n::t("library.move_up")))
                    .accessibility_label(pw_i18n::t_args(
                        "library.move_up.label",
                        &[("name", &up_name)],
                    ))
                    .on_click(move |_, _, cx| {
                        let up_model = up_model.clone();
                        let target = up_target.clone();
                        up_model.update(cx, |model, cx| {
                            if let Err(error) = model.app.library_reorder(&target, -1) {
                                model.app.library_error = Some(error);
                            }
                            cx.notify();
                        });
                    }),
            );

            let down_model = model.clone();
            let down_target = path.clone();
            let down_name = name.clone();
            actions = actions.child(
                Button::new("pw-library-move-down")
                    .ghost()
                    .child(chrome_text(pw_i18n::t("library.move_down")))
                    .accessibility_label(pw_i18n::t_args(
                        "library.move_down.label",
                        &[("name", &down_name)],
                    ))
                    .on_click(move |_, _, cx| {
                        let down_model = down_model.clone();
                        let target = down_target.clone();
                        down_model.update(cx, |model, cx| {
                            if let Err(error) = model.app.library_reorder(&target, 1) {
                                model.app.library_error = Some(error);
                            }
                            cx.notify();
                        });
                    }),
            );

            // A destructive action is a ghost button whose icon takes the
            // theme's danger; the words say what happens and the campaign's
            // own trash is the confirmation, so the label promises no dialog.
            let delete_model = model.clone();
            let delete_target = path.clone();
            let delete_name = name.clone();
            actions = actions.child(
                Button::new("pw-library-delete")
                    .ghost()
                    .icon(
                        Icon::default()
                            .path("icons/trash.svg")
                            .w(px(14.0))
                            .h(px(14.0))
                            .text_color(if is_open {
                                cx.theme().muted_foreground
                            } else {
                                cx.theme().danger
                            }),
                    )
                    .child(chrome_text(pw_i18n::t("library.delete")))
                    .tooltip(pw_i18n::t("library.delete.tooltip"))
                    .accessibility_label(pw_i18n::t_args(
                        "library.delete.label",
                        &[("name", &delete_name)],
                    ))
                    .disabled(is_open)
                    .on_click(move |_, _, cx| {
                        let delete_model = delete_model.clone();
                        let target = delete_target.clone();
                        delete_model.update(cx, |model, cx| {
                            if let Err(error) = model.app.library_delete(&target) {
                                model.app.library_error = Some(error);
                            }
                            cx.notify();
                        });
                    }),
            );
            let mut selected_section = div().flex().flex_col().gap(px(8.0)).child(actions);
            if let Some(reason) = delete_reason(is_open) {
                // The reason a disabled button does nothing lives here rather
                // than only in its tooltip, which a touch user never sees.
                selected_section =
                    selected_section.child(panel_hint(reason, cx).into_any_element());
            }
            body = body.child(panel_section(
                pw_i18n::t_args("library.selected_section", &[("name", &name)]),
                selected_section.into_any_element(),
                cx,
            ));

            // Folders are a campaign's: a loose folder is a plain folder of
            // images, and filing all of its images into one subfolder would
            // stop it being a loose folder. The picked one is the segment's
            // primary, exactly like the token snaps and the fog presets.
            if matches!(campaign.kind, pw_store::library::CampaignKind::Campaign)
                && !campaign.folders.is_empty()
            {
                let mut folders = div().flex().flex_wrap().gap(px(4.0));
                let top_model = model.clone();
                let top_target = path.clone();
                let top_name = name.clone();
                let at_top = campaign
                    .maps
                    .get(selection)
                    .is_some_and(|map| map.folder.is_none());
                let mut top = Button::new("pw-library-folder-top")
                    .h(px(30.0))
                    .child(chrome_text(pw_i18n::t("library.top_level")))
                    .accessibility_label(pw_i18n::t_args(
                        "library.file_in_top",
                        &[("name", &top_name)],
                    ))
                    .on_click(move |_, _, cx| {
                        let top_model = top_model.clone();
                        let target = top_target.clone();
                        top_model.update(cx, |model, cx| {
                            if let Err(error) = model.app.library_move_to_folder(&target, None) {
                                model.app.library_error = Some(error);
                            }
                            cx.notify();
                        });
                    });
                top = if at_top { top.primary() } else { top.ghost() };
                folders = folders.child(top);
                for (index, folder) in campaign.folders.iter().enumerate() {
                    let folder_model = model.clone();
                    let folder_target = path.clone();
                    let folder_name = folder.clone();
                    let select_name = name.clone();
                    let picked = campaign
                        .maps
                        .get(selection)
                        .is_some_and(|map| map.folder.as_deref() == Some(folder.as_str()));
                    let mut button = Button::new(("pw-library-folder", index))
                        .h(px(30.0))
                        .child(chrome_text(folder.clone()))
                        .accessibility_label(pw_i18n::t_args(
                            "library.file_in",
                            &[("name", &select_name), ("folder", &folder_name)],
                        ))
                        .on_click(move |_, _, cx| {
                            let folder_model = folder_model.clone();
                            let target = folder_target.clone();
                            let folder = folder_name.clone();
                            folder_model.update(cx, |model, cx| {
                                if let Err(error) =
                                    model.app.library_move_to_folder(&target, Some(&folder))
                                {
                                    model.app.library_error = Some(error);
                                }
                                cx.notify();
                            });
                        });
                    button = if picked {
                        button.primary()
                    } else {
                        button.ghost()
                    };
                    folders = folders.child(button);
                }
                body = body.child(panel_section(
                    pw_i18n::t("library.file_in_section"),
                    folders.into_any_element(),
                    cx,
                ));
            }

            // A new folder is created empty; the File in segments can then
            // file the selected map into it.
            let create_model = model.clone();
            let folder_input = self.library_folder_input.clone();
            body = body.child(panel_section(
                pw_i18n::t("library.new_folder"),
                div()
                    .flex()
                    .items_end()
                    .gap(px(6.0))
                    .child(
                        Input::new(&self.library_folder_input)
                            .aria_label(pw_i18n::t("library.new_folder.aria"))
                            .flex_1(),
                    )
                    .child(
                        Button::new("pw-library-create-folder")
                            .ghost()
                            .child(chrome_text(pw_i18n::t("library.create")))
                            .accessibility_label(pw_i18n::t("library.create.label"))
                            .on_click(move |_, window, cx| {
                                let name = folder_input.read(cx).value().to_string();
                                let create_model = create_model.clone();
                                create_model.update(cx, |model, cx| {
                                    match model.app.library_create_folder(&name) {
                                        Ok(_) => {
                                            folder_input.update(cx, |state, cx| {
                                                state.set_value("", window, cx)
                                            });
                                        }
                                        Err(error) => model.app.library_error = Some(error),
                                    }
                                    cx.notify();
                                });
                            }),
                    )
                    .into_any_element(),
                cx,
            ));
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
    use super::{campaign_groups, delete_reason};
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
    fn the_disabled_delete_says_why_in_a_visible_line() {
        assert_eq!(delete_reason(false), None, "an unopened map deletes");
        let reason = delete_reason(true).expect("the open map cannot be deleted");
        assert!(
            reason.starts_with("The open map cannot be deleted."),
            "the hint is a sentence that names the condition: {reason}"
        );
    }
}
