//! The start screen's modal: the new-campaign form, and the system dialog's
//! typed fallback when the dialog cannot open at all.
//!
//! It is a sibling of the screen's content and is drawn above it: a full-size
//! scrim closes the modal when it is clicked, and the panel is a later
//! sibling. The panel must call `.occlude()`: without a blocking hitbox of its
//! own, a press on the panel's background found the full-size scrim
//! underneath in the hit test and closed the modal before any button saw the
//! press. Escape and a click genuinely outside both call
//! `App::home_close_modal`.
//!
//! Nothing here decides a name, reads a directory or writes a file: the
//! panel forwards the clicks to the `App` methods the tests drive, and draws
//! the state they return. The native dialog itself is a window of its own,
//! opened by the shell in `home`; this file only draws the fallback the
//! application shows when that window cannot exist.

use super::*;
use crate::{CampaignForm, PathRequest, PathTarget};
use std::rc::Rc;

/// What a form button asks the shell to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FormAction {
    Cancel,
    Create,
    ChooseMaps,
    ClearMaps,
    AcceptTypedPath,
}

/// What the form panel does when one of its controls fires.
pub(crate) type FormActionHandler = Rc<dyn Fn(FormAction, &mut Window, &mut App)>;

/// The new-campaign form's panel.
///
/// It is kept apart from the view so the panel's own press routing can be
/// exercised headless: the same element tree, inputs and buttons the window
/// draws, with the actions handed to a test instead of to a `Model`.
pub(crate) struct CampaignFormPanel<'a> {
    pub(crate) form: &'a CampaignForm,
    pub(crate) path: Option<&'a PathRequest>,
    pub(crate) name_input: &'a Entity<InputState>,
    pub(crate) path_input: &'a Entity<InputState>,
    pub(crate) on_action: FormActionHandler,
}

impl CampaignFormPanel<'_> {
    pub(crate) fn render(&self, cx: &mut App) -> AnyElement {
        let form = self.form;
        let name_input = self.name_input;
        let cancel_action = self.on_action.clone();
        let cancel = Button::new("pw-campaign-cancel")
            .ghost()
            .label(pw_i18n::t("modal.cancel"))
            .on_click(move |_, window, cx| {
                cancel_action(FormAction::Cancel, window, cx);
            })
            .into_any_element();

        let create_action = self.on_action.clone();
        let create = Button::new("pw-campaign-create")
            .primary()
            .label(pw_i18n::t("modal.create"))
            .on_click(move |_, window, cx| {
                create_action(FormAction::Create, window, cx);
            })
            .into_any_element();

        let choose_action = self.on_action.clone();
        let choose = Button::new("pw-campaign-choose-maps")
            .ghost()
            .label(if form.maps_path().is_some() {
                pw_i18n::t("modal.change_folder")
            } else {
                pw_i18n::t("modal.choose_folder")
            })
            .on_click(move |_, window, cx| {
                choose_action(FormAction::ChooseMaps, window, cx);
            })
            .into_any_element();

        let maps_text = form
            .maps_path()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| pw_i18n::t("modal.no_maps").to_string());

        let mut maps_row = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(12.0))
                    .text_color(cx.theme().muted_foreground)
                    .truncate()
                    .child(maps_text),
            )
            .child(choose);
        if form.maps_path().is_some() {
            let clear_action = self.on_action.clone();
            maps_row = maps_row.child(
                Button::new("pw-campaign-clear-maps")
                    .ghost()
                    .label(pw_i18n::t("modal.clear"))
                    .on_click(move |_, window, cx| {
                        clear_action(FormAction::ClearMaps, window, cx);
                    }),
            );
        }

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
            .debug_selector(|| "pw-campaign-panel".into())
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
                            .child(pw_i18n::t("home.new_campaign")),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(cx.theme().muted_foreground)
                            .child(pw_i18n::t("modal.created_path")),
                    ),
            )
            .child(
                Field::new()
                    .label(pw_i18n::t("modal.name"))
                    .description(pw_i18n::t("modal.name.description"))
                    .child(
                        div()
                            .debug_selector(|| "pw-campaign-name".into())
                            .child(Input::new(name_input)),
                    )
                    .w_full(),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(cx.theme().foreground)
                            .child(pw_i18n::t("modal.maps_folder")),
                    )
                    .child(maps_row),
            );
        if let Some(path) = self.path.filter(|path| path.is_unavailable()) {
            panel = panel.child(path_fallback(
                path,
                self.path_input,
                self.on_action.clone(),
                cx,
            ));
        }
        if let Some(error) = &form.error {
            panel = panel.child(panel_status(StatusTone::Error, error.clone(), cx));
        }
        panel
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(8.0))
                    .child(
                        div()
                            .debug_selector(|| "pw-campaign-cancel-box".into())
                            .child(cancel),
                    )
                    .child(
                        div()
                            .debug_selector(|| "pw-campaign-create-box".into())
                            .child(create),
                    ),
            )
            // The panel owns every press on its own pixels. Without this
            // hitbox the full-size scrim behind it was the hit, and a press
            // on the form's background closed the form.
            .occlude()
            .into_any_element()
    }
}

/// The system dialog's typed fallback, drawn inside the form it belongs to.
///
/// It is a warning Alert and a real Field, so the fallback says the same
/// thing in the same language as the rest of the form. The input keeps its
/// debug selector for the press tests, and pw_i18n::t("modal.use_path") is an ordinary
/// button: the fallback works with the mouse alone.
fn path_fallback(
    path: &PathRequest,
    input: &Entity<InputState>,
    on_action: FormActionHandler,
    cx: &App,
) -> AnyElement {
    let accept = on_action.clone();
    let use_path = Button::new("pw-path-use")
        .ghost()
        .label(pw_i18n::t("modal.use_path"))
        .on_click(move |_, window, cx| {
            accept(FormAction::AcceptTypedPath, window, cx);
        })
        .into_any_element();
    let mut block = div()
        .debug_selector(|| "pw-path-fallback".into())
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(panel_status(
            StatusTone::Warning,
            pw_i18n::t_args(
                "modal.dialog_failed",
                &[("reason", path.state.reason().unwrap_or("unknown reason"))],
            ),
            cx,
        ))
        .child(
            Field::new()
                .label(pw_i18n::t("modal.path"))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex_1()
                                .debug_selector(|| "pw-path-input".into())
                                .child(Input::new(input)),
                        )
                        .child(
                            div()
                                .debug_selector(|| "pw-path-use".into())
                                .child(use_path),
                        ),
                )
                .w_full(),
        );
    if let Some(error) = path.state.error() {
        block = block.child(panel_status(StatusTone::Error, error.to_string(), cx));
    }
    block.into_any_element()
}

/// Everything the start screen can put in front, in one value.
///
/// The layer is one function because only one modal is ever in front; the
/// struct keeps the call site readable instead of a row of option parameters.
pub(crate) struct HomeModalState<'a> {
    pub form_open: bool,
    pub path: Option<&'a PathRequest>,
    pub form: &'a CampaignForm,
    pub confirm: Option<&'a crate::HomeConfirm>,
    pub rename: Option<&'a crate::CampaignRename>,
    pub item_rename: Option<&'a crate::ItemRename>,
    pub icon_picker: Option<usize>,
    pub icon_picker_error: Option<&'a str>,
}

impl DmView {
    /// The scrim and the panel in front of the start screen.
    pub(crate) fn home_modal_layer(
        &self,
        state: &HomeModalState<'_>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let HomeModalState {
            form_open,
            path,
            form,
            confirm,
            rename,
            item_rename,
            icon_picker,
            icon_picker_error,
        } = *state;
        let scrim_model = self.model.clone();
        let scrim = div()
            .id("pw-home-modal-scrim")
            .absolute()
            .left(px(0.0))
            .top(px(0.0))
            .w_full()
            .h_full()
            .bg(rgba(0x000000a8))
            // The scrim owns the press it catches; otherwise the same press
            // also reaches the start screen under it and can open a card.
            .occlude()
            .on_click(move |_, _, cx| {
                scrim_model.update(cx, |model, cx| {
                    model.app.home_close_modal();
                    cx.notify();
                });
            });
        let fallback = path.filter(|path| path.is_unavailable());
        let panel = if form_open {
            self.home_form_panel(form, fallback, cx)
        } else if let Some(path) = fallback {
            self.home_path_panel(path, cx)
        } else if let Some(confirm) = confirm {
            self.home_confirm_panel(confirm, cx)
        } else if let Some(rename) = rename {
            self.home_rename_panel(rename, cx)
        } else if let Some(rename) = item_rename {
            self.home_item_rename_panel(rename, cx)
        } else if let Some(index) = icon_picker {
            self.home_icon_picker_panel(index, icon_picker_error, cx)
        } else {
            return div().into_any_element();
        };
        modal_frame(scrim, panel)
    }

    /// The new-campaign form, with the fallback inside it when the system
    /// dialog could not open.
    fn home_form_panel(
        &self,
        form: &CampaignForm,
        path: Option<&PathRequest>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let model = self.model.clone();
        let focus = self.focus.clone();
        let on_action = Rc::new(
            move |action: FormAction, window: &mut Window, cx: &mut App| match action {
                FormAction::Cancel => {
                    model.update(cx, |model, cx| {
                        model.app.home_close_modal();
                        cx.notify();
                    });
                    window.focus(&focus, cx);
                }
                FormAction::Create => {
                    model.update(cx, |model, cx| model.home_form_create(cx));
                }
                FormAction::ChooseMaps => {
                    model.update(cx, |model, cx| {
                        model.home_choose_path(PathTarget::CampaignFormMaps, cx)
                    });
                }
                FormAction::ClearMaps => {
                    model.update(cx, |model, cx| {
                        if let Some(home) = model.app.home_mut() {
                            home.form.maps_source.clear();
                            home.form.error = None;
                        }
                        cx.notify();
                    });
                }
                FormAction::AcceptTypedPath => {
                    model.update(cx, |model, cx| model.accept_typed_path(cx));
                }
            },
        );
        CampaignFormPanel {
            form,
            path,
            name_input: &self.home_campaign_name_input,
            path_input: &self.home_path_input,
            on_action,
        }
        .render(cx)
    }

    /// The typed fallback for an import or Open map, when the system dialog
    /// could not open. This is the only place a typed path stands alone.
    fn home_path_panel(&self, path: &PathRequest, cx: &mut Context<Self>) -> AnyElement {
        let model = self.model.clone();
        let focus = self.focus.clone();
        let on_action = Rc::new(
            move |action: FormAction, window: &mut Window, cx: &mut App| match action {
                FormAction::Cancel => {
                    model.update(cx, |model, cx| {
                        model.app.home_close_modal();
                        cx.notify();
                    });
                    window.focus(&focus, cx);
                }
                FormAction::AcceptTypedPath => {
                    model.update(cx, |model, cx| model.accept_typed_path(cx));
                }
                _ => {}
            },
        );
        let cancel_action = on_action.clone();
        let cancel = Button::new("pw-path-cancel")
            .ghost()
            .label(pw_i18n::t("modal.cancel"))
            .on_click(move |_, window, cx| {
                cancel_action(FormAction::Cancel, window, cx);
            })
            .into_any_element();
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
            .debug_selector(|| "pw-path-panel".into())
            .child(
                div()
                    .text_size(px(19.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(cx.theme().foreground)
                    .child(path.target.title()),
            )
            .child(path_fallback(path, &self.home_path_input, on_action, cx))
            .child(div().flex().items_center().justify_end().child(cancel))
            .occlude()
            .into_any_element();
        panel
    }

    /// The confirmation in front: a map's move to the campaign trash, or a
    /// whole campaign's directory.
    ///
    /// Both are modals, not sheets: a confirmation interrupts. The whole
    /// campaign's button stays disabled until its name is typed exactly, and
    /// the warning says where the folder goes and what goes with it.
    fn home_confirm_panel(
        &self,
        confirm: &crate::HomeConfirm,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let model = self.model.clone();
        let cancel_model = self.model.clone();
        let focus = self.focus.clone();
        let is_campaign = confirm.is_delete_campaign();
        let is_character = confirm.character_id().is_some();
        let is_note = confirm.note_relative_path().is_some();
        let is_folder = confirm.folder_path().is_some();
        let (name, title, purpose, path_line, warning) = match confirm {
            crate::HomeConfirm::DeleteMap { campaign, name, .. } => {
                let campaign_name = campaign
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| pw_i18n::t("modal.the_campaign").to_string());
                (
                    name.clone(),
                    pw_i18n::t_args("modal.delete.title", &[("name", name.as_str())]),
                    pw_i18n::t("modal.delete_map.purpose").to_string(),
                    pw_i18n::t_args("modal.trash_folder", &[("campaign", &campaign_name)]),
                    pw_i18n::t("modal.delete_map.warning").to_string(),
                )
            }
            crate::HomeConfirm::DeleteCampaign { campaign, name, .. } => {
                let (maps, characters, notes) = campaign_counts(&self.model, cx, campaign);
                (
                    name.clone(),
                    pw_i18n::t_args("modal.delete.title", &[("name", name.as_str())]),
                    pw_i18n::t("modal.delete_campaign.purpose").to_string(),
                    pw_i18n::t_args("modal.folder", &[("path", &super::folder_label(campaign))]),
                    pw_i18n::t_args(
                        "modal.delete_campaign.warning",
                        &[("contents", &campaign_contents(maps, characters, notes))],
                    ),
                )
            }
            crate::HomeConfirm::DeleteNote {
                relative_path,
                title,
                ..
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
            crate::HomeConfirm::DeleteFolder { path, count, .. } => (
                path.rsplit('/').next().unwrap_or(path).to_string(),
                pw_i18n::t_args(
                    "modal.delete.title",
                    &[("name", path.rsplit('/').next().unwrap_or(path))],
                ),
                pw_i18n::t("modal.delete_folder.purpose").to_string(),
                pw_i18n::t_args("modal.folder", &[("path", &format!("notes/{path}"))]),
                pw_i18n::tn("modal.delete_folder.warning", *count as u64, &[]),
            ),
            crate::HomeConfirm::DeleteCharacter { id, name } => (
                name.clone(),
                pw_i18n::t_args("modal.delete.title", &[("name", name.as_str())]),
                pw_i18n::t("modal.delete_character.purpose").to_string(),
                pw_i18n::t_args(
                    "modal.delete_character.path",
                    &[("file", &format!("characters/{id}.json"))],
                ),
                pw_i18n::t_args(
                    "modal.delete_character.warning",
                    &[("portrait", &format!("characters/avatars/{id}.*"))],
                ),
            ),
        };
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
            .id("pw-home-confirm-panel")
            .debug_selector(|| "pw-home-confirm-panel".into())
            .role(gpui_kit::Role::Alert)
            .aria_label(if is_campaign {
                pw_i18n::t_args("modal.delete.aria", &[("name", name.as_str())])
            } else if is_character {
                pw_i18n::t_args("modal.delete_character.aria", &[("name", name.as_str())])
            } else if is_note {
                pw_i18n::t_args("modal.delete_note.aria", &[("name", name.as_str())])
            } else if is_folder {
                pw_i18n::t_args("modal.delete_folder.aria", &[("name", name.as_str())])
            } else {
                pw_i18n::t_args("modal.delete_map.aria", &[("name", name.as_str())])
            })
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
                    .debug_selector(|| "pw-home-confirm-path".into())
                    .text_size(px(11.0))
                    .text_color(cx.theme().foreground)
                    .child(path_line),
            )
            .child(panel_status(StatusTone::Warning, warning, cx));
        if let Some(error) = model
            .read(cx)
            .app
            .home()
            .and_then(|home| home.error.clone())
        {
            panel = panel.child(panel_status(StatusTone::Error, error, cx));
        }
        if is_campaign {
            panel = panel.child(
                Field::new()
                    .label(pw_i18n::t_args(
                        "modal.type_to_confirm",
                        &[("name", name.as_str())],
                    ))
                    .child(
                        div()
                            .debug_selector(|| "pw-home-confirm-name".into())
                            .child(Input::new(&self.home_confirm_input)),
                    )
                    .w_full(),
            );
        }
        let ready = confirm.typed_matches();
        let cancel_action = cancel_model.clone();
        let cancel = Button::new("pw-home-confirm-cancel")
            .ghost()
            .label(pw_i18n::t("modal.cancel"))
            .debug_selector(|| "pw-home-confirm-cancel-button".into())
            .on_click(move |_, window, cx| {
                cancel_action.update(cx, |model, cx| {
                    model.app.home_close_modal();
                    cx.notify();
                });
                window.focus(&focus, cx);
            })
            .into_any_element();
        let delete_ready = ready;
        let label = if is_campaign {
            pw_i18n::t("modal.delete_campaign.button")
        } else if is_character {
            pw_i18n::t("modal.delete_character.button")
        } else if is_note {
            pw_i18n::t("modal.delete_note.button")
        } else if is_folder {
            pw_i18n::t("modal.delete_folder.button")
        } else {
            pw_i18n::t("modal.delete_map.button")
        };
        let mut delete = div()
            .id("pw-home-confirm-delete-button")
            .debug_selector(|| "pw-home-confirm-delete-button".into())
            .flex()
            .items_center()
            .justify_center()
            .h(px(32.0))
            .px(px(14.0))
            .rounded(px(8.0))
            .text_size(px(12.0))
            .font_weight(FontWeight::MEDIUM)
            .role(gpui_kit::Role::Button)
            .aria_label(label)
            .when(delete_ready, |button| {
                button
                    .bg(cx.theme().danger_active)
                    .text_color(danger_button_ink(cx.theme()))
                    .cursor_pointer()
                    .hover(|style| style.bg(cx.theme().danger_hover))
            })
            .when(!delete_ready, |button| {
                // Disabled is a state, not a colour alone: the surface drops
                // to the muted fill and the ink to half-strength muted
                // foreground, and no press is attached.
                button
                    .bg(cx.theme().muted)
                    .text_color(cx.theme().muted_foreground.opacity(0.5))
            })
            .child(label);
        if delete_ready {
            delete = delete.on_click(move |_, _, cx| {
                model.update(cx, |model, cx| {
                    if let Err(error) = model.app.home_confirm_delete() {
                        eprintln!("planeweaver: {error}");
                    }
                    cx.notify();
                });
            });
        }
        let delete = delete.into_any_element();
        panel
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(8.0))
                    .child(
                        div()
                            .debug_selector(|| "pw-home-confirm-cancel-box".into())
                            .child(cancel),
                    )
                    .child(
                        div()
                            .debug_selector(|| "pw-home-confirm-delete-box".into())
                            .child(delete),
                    ),
            )
            .occlude()
            .into_any_element()
    }

    /// The campaign icon dialog: ten shipped marks, and Add more for a file.
    fn home_icon_picker_panel(
        &self,
        index: usize,
        error: Option<&str>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let model = self.model.clone();
        let cancel_model = self.model.clone();
        let focus = self.focus.clone();
        let name = model
            .read(cx)
            .app
            .home()
            .and_then(|home| home.campaigns().get(index))
            .map(|campaign| campaign.name.clone())
            .unwrap_or_else(|| pw_i18n::t("home.menu.a_campaign").to_string());
        let has_icon = model
            .read(cx)
            .app
            .home()
            .and_then(|home| home.campaigns().get(index))
            .is_some_and(pw_app::home::has_icon);
        let mut grid = div()
            .id("pw-home-icon-presets")
            .flex()
            .flex_wrap()
            .gap(px(8.0))
            .role(gpui_kit::Role::List)
            .aria_label(pw_i18n::t("home.icon.dialog.grid"));
        for preset in pw_app::home::CAMPAIGN_ICON_PRESETS {
            let choose_model = model.clone();
            let id = preset.id;
            let tile = div()
                .id(format!("pw-home-icon-preset-{id}"))
                .w(px(68.0))
                .h(px(68.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(9.0))
                .bg(cx.theme().background)
                .border_1()
                .border_color(cx.theme().border)
                .cursor_pointer()
                .hover(|style| style.border_color(cx.theme().primary))
                .role(gpui_kit::Role::Button)
                .aria_label(pw_i18n::t(preset.label_key))
                .on_click(move |_, _, cx| {
                    choose_model.update(cx, |model, cx| {
                        let _ = model.app.home_choose_icon_preset(id);
                        cx.notify();
                    });
                });
            // The vendored SVG is drawn with the theme's own ink: the grid
            // is the shipped preset as it will look in the rail, on either
            // deck, at this size and at 32 px.
            let tile = tile.child(
                Icon::default()
                    .data(preset.svg)
                    .w(px(40.0))
                    .h(px(40.0))
                    .text_color(cx.theme().foreground),
            );
            grid = grid.child(tile);
        }
        let add_model = model.clone();
        let add_focus = self.focus.clone();
        let add = Button::new("pw-home-icon-add-more")
            .outline()
            .h(px(30.0))
            .icon(
                Icon::default()
                    .path("icons/image-plus.svg")
                    .w(px(14.0))
                    .h(px(14.0)),
            )
            .label(pw_i18n::t("home.icon.add_more"))
            .tooltip(pw_i18n::t("home.icon.add_more.tooltip"))
            .accessibility_label(pw_i18n::t("home.icon.add_more"))
            .on_click(move |_, window, cx| {
                add_model.update(cx, |model, cx| {
                    model.home_choose_path(crate::PathTarget::CampaignIcon(index), cx);
                });
                window.focus(&add_focus, cx);
            })
            .into_any_element();
        let cancel = Button::new("pw-home-icon-cancel")
            .ghost()
            .label(pw_i18n::t("modal.cancel"))
            .on_click(move |_, window, cx| {
                cancel_model.update(cx, |model, cx| {
                    model.app.home_close_modal();
                    cx.notify();
                });
                window.focus(&focus, cx);
            })
            .into_any_element();
        let mut footer = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .child(add);
        let mut trailing = div().flex().items_center().gap(px(8.0));
        if has_icon {
            let remove_model = model.clone();
            trailing = trailing.child(
                Button::new("pw-home-icon-remove")
                    .ghost()
                    .h(px(30.0))
                    .icon(
                        Icon::default()
                            .path("icons/image-off.svg")
                            .w(px(14.0))
                            .h(px(14.0))
                            .text_color(cx.theme().danger),
                    )
                    .label(pw_i18n::t("home.campaign.icon.remove"))
                    .accessibility_label(pw_i18n::t("home.campaign.icon.remove"))
                    .on_click(move |_, _, cx| {
                        remove_model.update(cx, |model, cx| {
                            let _ = model.app.home_clear_campaign_icon(index);
                            model.app.home_close_modal();
                            cx.notify();
                        });
                    }),
            );
        }
        footer = footer.child(trailing.child(cancel));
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
            .debug_selector(|| "pw-home-icon-picker".into())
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
                            .child(pw_i18n::t("home.icon.dialog.title")),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(cx.theme().muted_foreground)
                            .child(pw_i18n::t_args(
                                "home.icon.dialog.description",
                                &[("name", &name)],
                            )),
                    ),
            )
            .child(grid)
            .child(footer);
        if let Some(error) = error {
            panel = panel.child(panel_status(StatusTone::Error, error.to_string(), cx));
        }
        panel.occlude().into_any_element()
    }

    /// A character's or a note's rename form, with the campaign form's
    /// anatomy and the same field.
    fn home_item_rename_panel(
        &self,
        rename: &crate::ItemRename,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let model = self.model.clone();
        let cancel_model = self.model.clone();
        let focus = self.focus.clone();
        let cancel = Button::new("pw-home-item-rename-cancel")
            .ghost()
            .label(pw_i18n::t("modal.cancel"))
            .on_click(move |_, window, cx| {
                cancel_model.update(cx, |model, cx| {
                    model.app.home_close_modal();
                    cx.notify();
                });
                window.focus(&focus, cx);
            })
            .into_any_element();
        let submit = Button::new("pw-home-item-rename-submit")
            .primary()
            .label(pw_i18n::t("modal.rename"))
            .on_click(move |_, _, cx| {
                model.update(cx, |model, cx| {
                    let _ = model.app.home_submit_item_rename();
                    cx.notify();
                });
            })
            .into_any_element();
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
            .debug_selector(|| "pw-home-item-rename-panel".into())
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
                            .debug_selector(|| "pw-home-item-rename-name".into())
                            .child(Input::new(&self.home_item_rename_input)),
                    )
                    .w_full(),
            );
        if let Some(error) = &rename.error {
            panel = panel.child(panel_status(StatusTone::Error, error.clone(), cx));
        }
        panel
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(8.0))
                    .child(cancel)
                    .child(submit),
            )
            .occlude()
            .into_any_element()
    }

    /// The rename form, with the new-campaign form's anatomy.
    fn home_rename_panel(
        &self,
        rename: &crate::CampaignRename,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let model = self.model.clone();
        let cancel_model = self.model.clone();
        let focus = self.focus.clone();
        let cancel = Button::new("pw-home-rename-cancel")
            .ghost()
            .label(pw_i18n::t("modal.cancel"))
            .debug_selector(|| "pw-home-rename-cancel-box".into())
            .on_click(move |_, window, cx| {
                cancel_model.update(cx, |model, cx| {
                    model.app.home_close_modal();
                    cx.notify();
                });
                window.focus(&focus, cx);
            })
            .into_any_element();
        let submit = Button::new("pw-home-rename-submit")
            .primary()
            .label(pw_i18n::t("modal.rename"))
            .debug_selector(|| "pw-home-rename-submit-box".into())
            .on_click(move |_, _, cx| {
                model.update(cx, |model, cx| {
                    let _ = model.app.home_submit_rename();
                    cx.notify();
                });
            })
            .into_any_element();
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
            .id("pw-home-rename-panel")
            .debug_selector(|| "pw-home-rename-panel".into())
            .role(gpui_kit::Role::Alert)
            .aria_label(pw_i18n::t("modal.rename.title"))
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
                            .child(pw_i18n::t("modal.rename.title")),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(cx.theme().muted_foreground)
                            .child(
                                "The folder is renamed. Its maps, notes and characters stay \
                                 where they are.",
                            ),
                    ),
            )
            .child(
                Field::new()
                    .label(pw_i18n::t("modal.name"))
                    .description(pw_i18n::t("modal.name.description"))
                    .child(
                        div()
                            .debug_selector(|| "pw-home-rename-name".into())
                            .child(Input::new(&self.home_rename_input)),
                    )
                    .w_full(),
            );
        if let Some(error) = &rename.error {
            panel = panel.child(panel_status(StatusTone::Error, error.clone(), cx));
        }
        panel
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(8.0))
                    .child(cancel)
                    .child(submit),
            )
            .occlude()
            .into_any_element()
    }
}

/// How many maps, characters and notes a campaign holds, for the warning.
fn campaign_counts(
    model: &Entity<Model>,
    cx: &mut Context<DmView>,
    campaign: &std::path::Path,
) -> (usize, usize, usize) {
    let Some(home) = model.read(cx).app.home() else {
        return (0, 0, 0);
    };
    let Some(entry) = home
        .campaigns()
        .iter()
        .find(|entry| crate::same_path(&entry.path, campaign))
    else {
        return (0, 0, 0);
    };
    (
        entry.maps.len(),
        home.characters().len(),
        home.notes().len(),
    )
}

/// The counts line in the campaign warning, in words a person would say.
fn campaign_contents(maps: usize, characters: usize, notes: usize) -> String {
    pw_i18n::t_args(
        "modal.contents",
        &[
            ("maps", &pw_i18n::tn("home.count.map", maps as u64, &[])),
            (
                "characters",
                &pw_i18n::tn("home.count.character", characters as u64, &[]),
            ),
            ("notes", &pw_i18n::tn("home.count.note", notes as u64, &[])),
        ],
    )
}

/// The full-window layer a modal is drawn in: the scrim behind, the panel in
/// front, both in one hit-test tree.
///
/// The panel must have a blocking hitbox (`.occlude()`) before it reaches
/// here; the wrapper cannot give it one without changing which element owns
/// the press. This function exists so a headless test draws the same layer a
/// window does.
pub(crate) fn modal_frame(scrim: impl IntoElement, panel: impl IntoElement) -> AnyElement {
    div()
        .absolute()
        .left(px(0.0))
        .top(px(0.0))
        .w_full()
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .child(scrim)
        .child(panel)
        .into_any_element()
}

#[cfg(test)]
mod input_tests {
    use super::*;
    use gpui_kit::{size, TestAppContext};
    use std::cell::{Cell, RefCell};

    /// A window with a clickable background under the same modal layer the
    /// start screen draws.
    struct Probe {
        name_input: Entity<InputState>,
        path_input: Entity<InputState>,
        form: CampaignForm,
        path: Option<PathRequest>,
        actions: Rc<RefCell<Vec<FormAction>>>,
        outside: Rc<Cell<usize>>,
        background: Rc<Cell<usize>>,
    }

    impl Render for Probe {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let actions = self.actions.clone();
            let panel = CampaignFormPanel {
                form: &self.form,
                path: self.path.as_ref(),
                name_input: &self.name_input,
                path_input: &self.path_input,
                on_action: Rc::new(move |action, _, _| actions.borrow_mut().push(action)),
            }
            .render(cx);

            let outside = self.outside.clone();
            let scrim = div()
                .id("probe-scrim")
                .absolute()
                .left(px(0.0))
                .top(px(0.0))
                .w_full()
                .h_full()
                .bg(rgba(0x000000a8))
                .occlude()
                .on_click(move |_, _, _| outside.set(outside.get() + 1));

            let background = self.background.clone();
            div()
                .size_full()
                .child(
                    div()
                        .id("probe-background")
                        .absolute()
                        .left(px(0.0))
                        .top(px(0.0))
                        .w_full()
                        .h_full()
                        .debug_selector(|| "probe-background".into())
                        .on_click(move |_, _, _| background.set(background.get() + 1)),
                )
                .child(modal_frame(scrim, panel))
        }
    }

    fn frame(cx: &mut gpui_kit::VisualTestContext) {
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
        });
    }

    #[allow(clippy::type_complexity)]
    fn probe(
        cx: &mut TestAppContext,
    ) -> (
        Entity<Probe>,
        &mut gpui_kit::VisualTestContext,
        Rc<RefCell<Vec<FormAction>>>,
        Rc<Cell<usize>>,
        Rc<Cell<usize>>,
    ) {
        probe_with(cx, None)
    }

    #[allow(clippy::type_complexity)]
    fn probe_with(
        cx: &mut TestAppContext,
        path: Option<PathRequest>,
    ) -> (
        Entity<Probe>,
        &mut gpui_kit::VisualTestContext,
        Rc<RefCell<Vec<FormAction>>>,
        Rc<Cell<usize>>,
        Rc<Cell<usize>>,
    ) {
        cx.update(gpui_kit::init);
        cx.update(|cx| cx.set_reduce_motion(true));
        let actions = Rc::new(RefCell::new(Vec::new()));
        let outside = Rc::new(Cell::new(0));
        let background = Rc::new(Cell::new(0));
        let a = actions.clone();
        let o = outside.clone();
        let b = background.clone();
        let (view, cx) = cx.add_window_view(move |window, cx| {
            let name_input = cx.new(|cx| InputState::new(window, cx));
            let path_input = cx.new(|cx| InputState::new(window, cx));
            Probe {
                name_input,
                path_input,
                form: CampaignForm::default(),
                path,
                actions: a,
                outside: o,
                background: b,
            }
        });
        cx.simulate_resize(size(px(900.0), px(700.0)));
        frame(cx);
        (view, cx, actions, outside, background)
    }

    #[::core::prelude::v1::test]
    fn a_press_on_the_form_keeps_it_open_and_only_a_press_outside_closes_it() {
        let mut app_cx = TestAppContext::single();
        let (_view, cx, actions, outside, background) = probe(&mut app_cx);
        let panel = cx.debug_bounds("pw-campaign-panel").expect("the panel");
        // A point inside the panel's padding, away from its controls.
        let bare = panel.origin + gpui_kit::point(px(4.0), px(4.0));
        cx.simulate_click(bare, Modifiers::default());
        frame(cx);
        assert_eq!(
            outside.get(),
            0,
            "a press on the form's background reached the scrim"
        );
        assert_eq!(background.get(), 0, "the start screen took the press");
        assert!(actions.borrow().is_empty(), "the form closed or acted");

        // A press genuinely outside the panel is the scrim's, and only that
        // press closes the modal.
        cx.simulate_click(gpui_kit::point(px(4.0), px(4.0)), Modifiers::default());
        frame(cx);
        assert_eq!(outside.get(), 1, "a press outside did not close the modal");
        assert_eq!(background.get(), 0, "the press fell through the scrim");
        assert!(actions.borrow().is_empty());
    }

    #[::core::prelude::v1::test]
    fn a_press_on_the_name_field_focuses_it_and_accepts_typing() {
        let mut app_cx = TestAppContext::single();
        let (view, cx, actions, outside, _background) = probe(&mut app_cx);
        let name = cx.debug_bounds("pw-campaign-name").expect("the name field");
        cx.simulate_click(name.center(), Modifiers::default());
        frame(cx);
        assert_eq!(outside.get(), 0, "the name field was not the hit");
        assert!(actions.borrow().is_empty(), "the form closed on the field");
        cx.simulate_input("Tomb");
        frame(cx);
        let value = cx.update(|_, cx| view.read(cx).name_input.read(cx).value().to_string());
        assert_eq!(value, "Tomb", "the focused field did not accept typing");
    }

    #[::core::prelude::v1::test]
    fn the_typed_fallback_inside_the_form_is_usable_with_the_mouse_alone() {
        let mut app_cx = TestAppContext::single();
        let request = PathRequest {
            id: 7,
            target: PathTarget::CampaignFormMaps,
            kind: crate::PathKind::Folder,
            start: std::path::PathBuf::from("/tmp"),
            state: crate::PathState::Unavailable {
                reason: "no portal on this machine".to_string(),
                typed: String::new(),
                error: None,
            },
        };
        let (view, cx, actions, outside, _background) = probe_with(&mut app_cx, Some(request));
        assert!(
            cx.debug_bounds("pw-path-fallback").is_some(),
            "the unavailable dialog must draw its typed fallback"
        );

        // The field takes the keyboard and the press stays inside the panel.
        let field = cx.debug_bounds("pw-path-input").expect("the path field");
        cx.simulate_click(field.center(), Modifiers::default());
        frame(cx);
        assert_eq!(outside.get(), 0, "the path field reached the scrim");
        cx.simulate_input("~/maps");
        frame(cx);
        let value = cx.update(|_, cx| view.read(cx).path_input.read(cx).value().to_string());
        assert_eq!(value, "~/maps", "the focused fallback did not take typing");

        // "Use this path" is an ordinary button, not a keyboard-only path.
        let use_path = cx.debug_bounds("pw-path-use").expect("the use button");
        cx.simulate_click(use_path.center(), Modifiers::default());
        frame(cx);
        assert_eq!(outside.get(), 0, "the use button reached the scrim");
        assert_eq!(
            *actions.borrow(),
            vec![FormAction::AcceptTypedPath],
            "the mouse press did not accept the typed path"
        );
    }

    #[::core::prelude::v1::test]
    fn cancel_and_create_are_the_buttons_own_presses() {
        let mut app_cx = TestAppContext::single();
        let (_view, cx, actions, outside, _background) = probe(&mut app_cx);
        let cancel = cx
            .debug_bounds("pw-campaign-cancel-box")
            .expect("the cancel button");
        cx.simulate_click(cancel.center(), Modifiers::default());
        frame(cx);
        assert_eq!(outside.get(), 0, "cancel reached the scrim");
        assert_eq!(*actions.borrow(), vec![FormAction::Cancel]);

        let create = cx
            .debug_bounds("pw-campaign-create-box")
            .expect("the create button");
        cx.simulate_click(create.center(), Modifiers::default());
        frame(cx);
        assert_eq!(outside.get(), 0, "create reached the scrim");
        assert_eq!(
            *actions.borrow(),
            vec![FormAction::Cancel, FormAction::Create]
        );
    }

    #[::core::prelude::v1::test]
    fn a_press_inside_a_list_row_is_the_rows_and_not_the_scrim() {
        let mut cx = TestAppContext::single();
        cx.update(gpui_kit::init);
        cx.update(|cx| cx.set_reduce_motion(true));
        struct ListProbe {
            entered: Rc<Cell<usize>>,
            outside: Rc<Cell<usize>>,
        }
        impl Render for ListProbe {
            fn render(
                &mut self,
                _window: &mut Window,
                _cx: &mut Context<Self>,
            ) -> impl IntoElement {
                let entered = self.entered.clone();
                let rows = div()
                    .w(px(320.0))
                    .p(px(8.0))
                    .occlude()
                    .debug_selector(|| "probe-list".into())
                    .child(
                        div()
                            .id("probe-row")
                            .debug_selector(|| "probe-row".into())
                            .py(px(8.0))
                            .on_click(move |_, _, _| entered.set(entered.get() + 1))
                            .child("Cave/"),
                    );
                let outside = self.outside.clone();
                let scrim = div()
                    .id("probe-list-scrim")
                    .absolute()
                    .left(px(0.0))
                    .top(px(0.0))
                    .w_full()
                    .h_full()
                    .occlude()
                    .on_click(move |_, _, _| outside.set(outside.get() + 1));
                div()
                    .size_full()
                    .child(modal_frame(scrim, rows.into_any_element()))
            }
        }

        let entered = Rc::new(Cell::new(0));
        let outside = Rc::new(Cell::new(0));
        let (e, o) = (entered.clone(), outside.clone());
        let (_view, cx) = cx.add_window_view(move |_window, _cx| ListProbe {
            entered: e,
            outside: o,
        });
        cx.simulate_resize(size(px(700.0), px(500.0)));
        frame(cx);
        let row = cx.debug_bounds("probe-row").expect("the row");
        cx.simulate_click(row.center(), Modifiers::default());
        frame(cx);
        assert_eq!(entered.get(), 1, "the folder row did not take the press");
        assert_eq!(outside.get(), 0, "the row's press reached the scrim");
    }
}
