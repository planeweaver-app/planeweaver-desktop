//! The Media panel: the campaign's pictures handed to the players.
//!
//! It is a sheet beside Maps, Tokens and Settings, built from the same
//! anatomy as the others. The DM walks the campaign's `media/` folder, picks
//! a picture and shows it; the players' window draws that picture instead of
//! the map until the DM comes back. Closing the sheet stops the presentation,
//! which is why the way back is also in the sheet's own foot.

use super::panel::*;
use super::*;

use crate::gpui_shell::home::media::MediaSurface;
use crate::MediaRow;
use pw_store::media::{MediaEntry, MediaKind};

impl DmView {
    /// The decoded thumbnail of one media item, from the library's cache.
    ///
    /// The key is the item's own path; `None` remembers a file that will not
    /// decode, so the frame does not try it again.
    pub(crate) fn media_thumb(&mut self, entry: &MediaEntry, cx: &App) -> Option<Arc<RenderImage>> {
        // The key carries the file's size and stamp, not just its path: a
        // deleted item that a different file re-uses must not inherit the
        // old picture, and a replaced file must decode again.
        let key = (entry.path.clone(), entry.size, entry.modified);
        if let Some(cached) = self.media_thumbs.get(&key) {
            return cached.clone();
        }
        let thumbnail = {
            let model = self.model.read(cx);
            let app = &model.app;
            let store = app.media.store()?;
            let library = app.campaign_library.as_ref()?;
            store.thumbnail(entry, library.thumbnails()).ok()
        };
        let image = thumbnail.and_then(|thumbnail| decode_preview(&thumbnail.path));
        self.media_thumbs.insert(key, image.clone());
        image
    }

    pub(crate) fn media_panel(
        &mut self,
        model: &Entity<Model>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (
            crumbs,
            rows,
            selected,
            view,
            presenting,
            error,
            new_folder,
            moving,
            has_campaign,
            video_pending,
        ) = {
            let model = model.read(cx);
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
                app.presenting().cloned(),
                app.media.error.clone(),
                app.media.new_folder.clone(),
                app.media.moving.clone(),
                app.media.campaign.is_some(),
                app.media_video_selected(),
            )
        };
        let handler = crate::gpui_shell::home::media::media_handler(
            MediaSurface::Sheet,
            self.model.clone(),
            self.focus.clone(),
        );

        let mut body = div().flex().flex_col().gap(px(PANEL_SECTION_GAP));

        if !has_campaign {
            body = body.child(panel_empty(
                "icons/images.svg",
                pw_i18n::t("media.empty.no_campaign.title"),
                pw_i18n::t("media.empty.no_campaign.body"),
                cx,
            ));
        } else {
            // The sheet is the tab's twin from here down: the same section
            // header, path row, rows, selection menu, trash and viewer. It is
            // 380 points wide, so the shared row folds the kind and date into
            // its second line and the tiles are measured to fit.
            body = body.child(self.media_header(MediaSurface::Sheet, model, view, cx));
            body = body.child(self.media_breadcrumb(MediaSurface::Sheet, &crumbs, &handler, cx));
            if let Some(error) = &error {
                body = body.child(panel_status(StatusTone::Error, error.clone(), cx));
            }
            if let Some(draft) = &new_folder {
                body = body.child(self.media_sheet_folder_field(draft, cx));
            }
            if let Some(moving) = &moving {
                body = body.child(self.media_sheet_move_field(moving, cx));
            }
            if video_pending && presenting.is_none() {
                let key = if crate::gpui_shell::audio::AudioOut::available() {
                    "media.video.sound_hint"
                } else {
                    "media.video.silent_platform"
                };
                body = body.child(panel_hint(pw_i18n::t(key), cx));
            }
            if let Some(shown) = &presenting {
                body = body.child(self.media_presentation(shown, model, cx));
            }
            // The item's own actions stay above the list, so Delete and Open
            // are reachable at 1000 × 620 without scrolling the sheet. They
            // are the same actions the row's right-click menu offers.
            let selected_entry = model.read(cx).app.media.selected_entry().cloned();
            if let Some(entry) = &selected_entry {
                body = body.child(self.media_selected_section(entry, model, cx));
            }

            if rows.is_empty() {
                body = body.child(self.media_empty(MediaSurface::Sheet, model, view, &handler, cx));
            } else {
                body = body.child(self.media_list(
                    MediaSurface::Sheet,
                    &rows,
                    selected,
                    view,
                    &handler,
                    cx,
                ));
            }
            if let Some(trash) = self.media_trash(MediaSurface::Sheet, &handler, cx) {
                body = body.child(trash);
            }
        }

        let mut footer = Vec::new();
        if has_campaign {
            let can_show = rows
                .iter()
                .any(|(index, _, entry)| *index == selected && entry.is_some());
            let show_model = model.clone();
            footer.push(
                Button::new("pw-media-show")
                    .primary()
                    .h(px(34.0))
                    .flex_1()
                    .icon(
                        Icon::default()
                            .path("icons/monitor-play.svg")
                            .w(px(15.0))
                            .h(px(15.0)),
                    )
                    .label(pw_i18n::t("media.present.show"))
                    .tooltip(pw_i18n::t("media.present.show.tooltip"))
                    .accessibility_label(pw_i18n::t("media.present.show"))
                    .disabled(!can_show)
                    // The toolkit's disabled primary is a 15 % primary wash
                    // with half-strength muted ink: 2.44:1 on the deck, below
                    // the product's own disabled state (the muted fill and
                    // half-strength muted ink the confirmations use, 2.56:1).
                    // The instance style is replayed over the disabled layer,
                    // so the two colors below are the product's, not the
                    // toolkit's. Nothing here is the enabled ink.
                    .when(!can_show, |button| {
                        button
                            .bg(cx.theme().muted)
                            .text_color(cx.theme().muted_foreground.opacity(0.5))
                    })
                    .on_click(move |_, _, cx| {
                        show_model.update(cx, |model, cx| {
                            let _ = model.app.media_present_selected();
                            cx.notify();
                        });
                    })
                    .into_any_element(),
            );
            if presenting.is_some() {
                let back_model = model.clone();
                footer.push(
                    Button::new("pw-media-back")
                        .outline()
                        .h(px(34.0))
                        .icon(
                            Icon::default()
                                .path("icons/map.svg")
                                .w(px(15.0))
                                .h(px(15.0)),
                        )
                        .label(pw_i18n::t("media.present.back"))
                        .tooltip(pw_i18n::t("media.present.back.tooltip"))
                        .accessibility_label(pw_i18n::t("media.present.back"))
                        .on_click(move |_, _, cx| {
                            back_model.update(cx, |model, cx| {
                                model.app.stop_presentation();
                                model.app.media.notice = None;
                                model.app.media.notice_action = None;
                                cx.notify();
                            });
                        })
                        .into_any_element(),
                );
            }
        }

        let body = div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap(px(PANEL_SECTION_GAP))
            .child(body)
            .into_any_element();
        let footer = (!footer.is_empty()).then(|| panel_footer(footer, cx));
        self.panel_card(
            Panel::Media,
            pw_i18n::t("panel.media.title"),
            body,
            footer,
            cx,
        )
    }

    /// The presented item, and the two controls that change how the players
    /// see it.
    ///
    /// The angle and the sound are the presentation's, not the file's: they
    /// are view state that `stop` throws away, and the media on disk is never
    /// touched. Both are drawn here, beside the row that shows the item, so
    /// a DM setting the angle does not have to hunt for the control.
    fn media_presentation(
        &self,
        shown: &crate::Presentation,
        model: &Entity<Model>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let angle = shown.rotation_degrees();
        let status = panel_status(
            StatusTone::Success,
            pw_i18n::t_args("media.present.status", &[("name", &shown.name)]),
            cx,
        );

        let mut turns = div().flex().gap(px(4.0));
        for (index, degrees) in [0.0_f32, 90.0, 180.0, 270.0].into_iter().enumerate() {
            let picked = (angle - degrees).abs() < 0.5;
            let turn_model = model.clone();
            let rotation_input = self.media_rotation_input.clone();
            let mut button = Button::new(("pw-media-turn", index))
                .h(px(30.0))
                .flex_1()
                .label(format!("{degrees:.0}°"))
                .tooltip(pw_i18n::t_args(
                    "media.present.rotate.quarter.tooltip",
                    &[("degrees", &format!("{degrees:.0}"))],
                ))
                .accessibility_label(pw_i18n::t_args(
                    "media.present.rotate.quarter",
                    &[("degrees", &format!("{degrees:.0}"))],
                ))
                .on_click(move |_, window, cx| {
                    rotation_input.update(cx, |state, cx| {
                        state.set_value(format!("{degrees:.0}"), window, cx)
                    });
                    turn_model.update(cx, |model, cx| {
                        model.app.rotate_presentation(degrees);
                        cx.notify();
                    });
                });
            // Four chips, not one filled label and three loose words: the
            // same outline treatment the Measure card's tiles use, so every
            // quarter reads as a control at rest.
            button = if picked {
                button.primary()
            } else {
                button.outline()
            };
            turns = turns.child(button);
        }

        let reset_model = model.clone();
        let reset_input = self.media_rotation_input.clone();
        let reset = Button::new("pw-media-turn-reset")
            .ghost()
            .h(px(30.0))
            .icon(
                Icon::default()
                    .path("icons/rotate-ccw.svg")
                    .w(px(14.0))
                    .h(px(14.0)),
            )
            .label(pw_i18n::t("media.present.rotate.reset"))
            .tooltip(pw_i18n::t("media.present.rotate.reset.tooltip"))
            .accessibility_label(pw_i18n::t("media.present.rotate.reset"))
            .on_click(move |_, window, cx| {
                reset_input.update(cx, |state, cx| state.set_value("0", window, cx));
                reset_model.update(cx, |model, cx| {
                    model.app.reset_presentation_rotation();
                    cx.notify();
                });
            });

        let free = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&self.media_rotation_input).into_any_element()),
            )
            .child(reset);

        let mut controls = div()
            .flex()
            .flex_col()
            .gap(px(PANEL_SECTION_GAP))
            .child(panel_field(
                pw_i18n::t("media.present.rotate"),
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(turns)
                    .child(free)
                    .into_any_element(),
                Some(pw_i18n::t("media.present.rotate.hint").to_string()),
                cx,
            ));

        if shown.kind == MediaKind::Video {
            let (muted, available, audio_error) = {
                let app = &model.read(cx).app;
                (
                    app.presentation_muted(),
                    crate::gpui_shell::audio::AudioOut::available(),
                    app.presentation_audio_error.clone(),
                )
            };
            // A control that cannot work on this platform is not drawn at
            // all: a disabled mute is a promise the build cannot keep.
            let (control, hint) = if available {
                // A toggle, not a checkbox: the state has to read at every
                // size from the theme's primary, and a 30 px button beside the
                // angle field is the sheet's own vocabulary for on and off.
                let sound_model = model.clone();
                let mut sound = Button::new("pw-media-sound")
                    .h(px(30.0))
                    .icon(
                        Icon::default()
                            .path(if muted {
                                "icons/volume-x.svg"
                            } else {
                                "icons/volume-2.svg"
                            })
                            .w(px(14.0))
                            .h(px(14.0)),
                    )
                    .label(if muted {
                        pw_i18n::t("media.present.muted")
                    } else {
                        pw_i18n::t("media.present.sound")
                    })
                    .tooltip(if muted {
                        pw_i18n::t("media.present.sound.on.tooltip")
                    } else {
                        pw_i18n::t("media.present.sound.off.tooltip")
                    })
                    .accessibility_label(if muted {
                        pw_i18n::t("media.present.muted")
                    } else {
                        pw_i18n::t("media.present.sound")
                    })
                    .on_click(move |_, _, cx| {
                        sound_model.update(cx, |model, cx| {
                            model.app.toggle_presentation_sound();
                            cx.notify();
                        });
                    });
                sound = if muted {
                    sound.ghost()
                } else {
                    sound.primary()
                };
                (
                    // A field's control sits at the field's own edge; a raw
                    // button would stretch across the 338-point column and
                    // read as a centred label instead of a toggle.
                    div().flex().items_center().child(sound).into_any_element(),
                    pw_i18n::t("media.present.sound.hint").to_string(),
                )
            } else {
                (
                    div().into_any_element(),
                    pw_i18n::t("media.video.silent_platform").to_string(),
                )
            };
            let mut sound_field =
                div()
                    .flex()
                    .flex_col()
                    .gap(px(PANEL_SECTION_GAP))
                    .child(panel_field(
                        pw_i18n::t("media.present.sound.title"),
                        control,
                        Some(hint),
                        cx,
                    ));
            if let Some(reason) = audio_error {
                sound_field = sound_field.child(panel_status(
                    StatusTone::Error,
                    pw_i18n::t_args("media.present.audio_unavailable", &[("reason", &reason)]),
                    cx,
                ));
            }
            controls = controls.child(sound_field);
        }

        panel_section(
            pw_i18n::t("media.section.presentation"),
            div()
                .flex()
                .flex_col()
                .gap(px(PANEL_SECTION_GAP))
                .child(status)
                .child(controls)
                .into_any_element(),
            cx,
        )
    }

    fn media_sheet_folder_field(&self, _draft: &str, _cx: &mut Context<Self>) -> AnyElement {
        let create_model = self.model.clone();
        let cancel_model = self.model.clone();
        div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&self.media_folder_input).into_any_element()),
            )
            .child(
                Button::new("pw-media-folder-create")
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
                Button::new("pw-media-folder-cancel")
                    .ghost()
                    .h(px(30.0))
                    .icon(Icon::default().path("icons/x.svg").w(px(14.0)).h(px(14.0)))
                    .tooltip(pw_i18n::t("modal.cancel"))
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

    fn media_sheet_move_field(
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
                    .min_w(px(90.0))
                    .child(Input::new(&self.media_move_input).into_any_element()),
            )
            .child(
                Button::new("pw-media-move-submit")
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
                Button::new("pw-media-move-cancel")
                    .ghost()
                    .h(px(30.0))
                    .icon(Icon::default().path("icons/x.svg").w(px(14.0)).h(px(14.0)))
                    .tooltip(pw_i18n::t("modal.cancel"))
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

    /// The selected item's own actions: open it in the app, or move it to
    /// the campaign's trash. The destructive action is a ghost whose icon
    /// takes the theme's danger, and the line under it says where the item
    /// goes; Present keeps its own place in the sheet's foot.
    fn media_selected_section(
        &self,
        entry: &MediaEntry,
        model: &Entity<Model>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let open_model = model.clone();
        let relative = entry.relative_path();
        let name = entry.name.clone();
        let open_label = pw_i18n::t_args("media.open.label", &[("name", &name)]);
        let open = Button::new("pw-media-open-viewer")
            .outline()
            .h(px(30.0))
            .icon(
                Icon::default()
                    .path("icons/play.svg")
                    .w(px(14.0))
                    .h(px(14.0)),
            )
            .label(pw_i18n::t("media.open"))
            .tooltip(pw_i18n::t("media.open.tooltip"))
            .accessibility_label(open_label)
            .on_click(move |_, _, cx| {
                let relative = relative.clone();
                open_model.update(cx, |model, cx| {
                    let _ = model.app.media_open_viewer(&relative);
                    cx.notify();
                });
            });
        let delete_model = model.clone();
        let delete_relative = entry.relative_path();
        let delete_name = entry.name.clone();
        let delete_label = pw_i18n::t_args("media.delete.label", &[("name", &delete_name)]);
        let delete = Button::new("pw-media-delete")
            .ghost()
            .h(px(30.0))
            .icon(
                Icon::default()
                    .path("icons/trash.svg")
                    .w(px(14.0))
                    .h(px(14.0))
                    .text_color(cx.theme().danger),
            )
            .label(pw_i18n::t("media.delete"))
            .tooltip(pw_i18n::t("media.delete.tooltip"))
            .accessibility_label(delete_label)
            .on_click(move |_, _, cx| {
                let relative = delete_relative.clone();
                delete_model.update(cx, |model, cx| {
                    model.app.media_request_delete(&relative);
                    cx.notify();
                });
            });
        panel_section(
            pw_i18n::t("media.selected"),
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(cx.theme().foreground)
                        .truncate()
                        .child(
                            entry
                                .relative_path()
                                .rsplit('/')
                                .next()
                                .unwrap_or(&entry.name)
                                .to_string(),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(open)
                        .child(delete),
                )
                .child(panel_hint(pw_i18n::t("media.delete.reason"), cx))
                .into_any_element(),
            cx,
        )
    }
}

/// The presentation's angle as the field shows it: degrees, with a decimal
/// only when the angle has one. A quarter turn reads `90`, not `90.0`, so a
/// DM can tell the detent from a free angle at a glance.
pub(crate) fn angle_text(degrees: f32) -> String {
    let text = format!("{degrees:.1}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

impl Model {
    /// Open the system file picker and add the media it returns.
    ///
    /// The action is about the files the person chooses, not about whatever
    /// folder is on screen: the picker offers several pictures, GIFs or
    /// video files, and the store copies each one into the campaign's media
    /// library (a still becomes WebP; nothing is moved or overwritten). The
    /// dialog runs off the frame thread; the copy and the conversion run on
    /// this thread afterwards, and the panel's status row says what happened.
    pub(crate) fn open_media_add_dialog(&mut self, cx: &mut Context<Self>) {
        let start = self
            .app
            .media
            .media_dir()
            .or_else(|| self.app.map_directory.clone())
            .unwrap_or_default();
        let request = crate::PathRequest::new(0, crate::PathTarget::ImportMedia, start);
        let model = cx.entity();
        cx.spawn(async move |_this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move { super::super::dialog::choose(&request) })
                .await;
            model.update(cx, |model, cx| {
                match outcome {
                    super::super::dialog::DialogOutcome::ChosenMany(paths) => {
                        if let Err(error) = model.app.media_import_sources(&paths) {
                            model.app.media.error = Some(error);
                        }
                    }
                    // The typed fallback and the older single-file answer
                    // still name one path at a time.
                    super::super::dialog::DialogOutcome::Chosen(path) => {
                        if let Err(error) = model.app.media_import_from(&path) {
                            model.app.media.error = Some(error);
                        }
                    }
                    super::super::dialog::DialogOutcome::Cancelled => {}
                    super::super::dialog::DialogOutcome::Unavailable(reason) => {
                        model.app.media.error = Some(reason);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
