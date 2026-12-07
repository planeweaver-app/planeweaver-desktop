//! The map library panel.
//!
//! When the open map belongs to a campaign, the panel manages that campaign:
//! its maps as rows, an add that copies images in, a delete that moves a map
//! to the campaign's trash, a restore, the display order and the folders a
//! map can be filed in. It reads the campaign from the shared `App`, so the
//! home page and the editor list the same maps in the same order.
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

/// The accessible name of a map row: what it is, whether it is filed in a
/// folder, and whether it is the map on screen.
///
/// The open map is named in words because the row marks it with a hue as well
/// as a tick; a listener hears the tick's meaning, not its colour.
fn map_row_name(label: &str, filed: bool, open: bool) -> String {
    let key = match (filed, open) {
        (true, true) => "library.row.in_folder_open",
        (true, false) => "library.row.in_folder",
        (false, true) => "library.row.open",
        (false, false) => "library.row.select",
    };
    pw_i18n::t_args(key, &[("name", label)])
}

/// Why the selected map's Delete does nothing, or nothing when it does.
///
/// The reason is drawn as a hint under the action row: a tooltip is not
/// reachable with a finger, and a disabled button that does not say why is a
/// dead end.
fn delete_reason(is_open: bool) -> Option<&'static str> {
    is_open.then_some(pw_i18n::t("library.delete.open_reason"))
}

impl DmView {
    pub(crate) fn library_panel(
        &mut self,
        model: &Entity<Model>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (campaign, selection, notice, error) = {
            let model = model.read(cx);
            let app = &model.app;
            (
                app.library_campaign.clone(),
                app.library_selection,
                app.library_notice.clone(),
                app.library_error.clone(),
            )
        };
        // A notice or an error is a panel-level event, so both are the first
        // thing in the body, above the first section, on the same surface.
        let mut body = div().flex().flex_col().gap(px(PANEL_SECTION_GAP));
        if let Some(notice) = notice {
            body = body.child(panel_status(StatusTone::Success, notice, cx));
        }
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

        // The campaign's maps as rows. The one on the map says so in words and
        // carries a tick, so neither the selection nor the open map is a hue.
        let maps_content = if campaign.maps.is_empty() {
            panel_empty(
                "icons/map.svg",
                pw_i18n::t("library.empty.title"),
                pw_i18n::t("library.empty.description"),
                cx,
            )
        } else {
            let mut list = div().flex().flex_col().gap(px(2.0));
            for (index, map) in campaign.maps.iter().enumerate() {
                let is_open = open_path
                    .as_ref()
                    .is_some_and(|path| same_path(path, &map.path));
                let label = match &map.folder {
                    Some(folder) => format!("{folder} / {}", map.name),
                    None => map.name.clone(),
                };
                let row_model = model.clone();
                let open_ink = cx.theme().primary;
                let accessible = map_row_name(&label, map.folder.is_some(), is_open);
                list = list.child(panel_row(
                    index == selection,
                    ListItem::new(("pw-library-row", index))
                        .accessibility_label(accessible)
                        .min_h(px(32.0))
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
                                        .child(label),
                                )
                                .when(map.folder.is_some(), |row| {
                                    row.child(
                                        div()
                                            .text_size(px(10.0))
                                            .text_color(cx.theme().muted_foreground)
                                            .child(pw_i18n::t("library.row.in_a_folder")),
                                    )
                                }),
                        )
                        .suffix(move |_, _| {
                            if !is_open {
                                return div().into_any_element();
                            }
                            div()
                                .flex()
                                .items_center()
                                .gap(px(4.0))
                                .flex_shrink_0()
                                .child(
                                    Icon::default()
                                        .path("icons/check.svg")
                                        .w(px(12.0))
                                        .h(px(12.0))
                                        .text_color(open_ink),
                                )
                                .child(
                                    div()
                                        .text_size(px(10.0))
                                        .text_color(open_ink)
                                        .child(pw_i18n::t("library.row.open_badge")),
                                )
                                .into_any_element()
                        })
                        .on_click(move |_, _, cx| {
                            row_model.update(cx, |model, cx| {
                                model.app.library_selection = index;
                                cx.notify();
                            });
                        }),
                    cx,
                ));
            }
            list.into_any_element()
        };
        body = body.child(panel_section(
            pw_i18n::t("chrome.nav.maps"),
            maps_content,
            cx,
        ));

        // The selected map's operations. Selecting a row never loads a map by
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
    use super::{delete_reason, map_row_name};

    #[::core::prelude::v1::test]
    fn the_map_list_rows_carry_their_state_in_words() {
        assert_eq!(map_row_name("crypt", false, false), "Select crypt");
        assert_eq!(
            map_row_name("crypt", false, true),
            "Select crypt, open on the map",
            "the open map says so in words, not only in the primary hue"
        );
        assert_eq!(
            map_row_name("Ruins / altar", true, false),
            "Select Ruins / altar, in a folder"
        );
        assert!(
            map_row_name("Ruins / altar", true, true).contains("open on the map")
                && map_row_name("Ruins / altar", true, true).contains("in a folder"),
            "a filed, open map carries both facts"
        );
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
