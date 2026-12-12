//! The floating note window on the start screen.
//!
//! The window is chrome: a title bar, the maximize control, and the position.
//! The reader, the editor and everything they carry are a [`NoteSurface`],
//! shared with a real OS window; the session stays in the start screen's
//! state, so the app's Escape, Q and window-close paths flush the same buffer
//! they always did.

use super::note_surface::{NoteOps, NoteSurface, NoteView};
use super::*;
use gpui_kit::base::input::InputEvent;
use std::sync::Arc;
use uuid::Uuid;

impl DmView {
    /// The floating note window: the reader or the editor in a panel over the
    /// start screen.
    ///
    /// The list, the tabs and the rail stay where they were; the panel is not
    /// a modal, so the campaign is still the screen underneath. Maximize
    /// fills the app window and restore returns to the floating rectangle.
    pub(crate) fn home_note_window(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(open) = self
            .model
            .read(cx)
            .app
            .home()
            .and_then(HomeState::note)
            .cloned()
        else {
            // A note closed from the keyboard (Escape) never passes through a
            // close button, so the panel's own state is reset here.
            self.note_surface = None;
            self.note_surface_note = None;
            self.note_maximized = false;
            self.note_position = None;
            self.floating_drag = None;
            return div().into_any_element();
        };
        if self.note_surface_note != Some(open.note.id) {
            self.note_surface_note = Some(open.note.id);
            self.note_surface = Some(self.new_note_surface(window, cx));
            // A new note opens where a fresh window opens.
            self.note_position = None;
        }
        let Some(surface) = self.note_surface.clone() else {
            return div().into_any_element();
        };
        let theme = cx.theme().clone();
        let viewport = window.viewport_size();
        let (base_left, base_top, width, height) = note_window_rect(
            viewport.width.as_f32(),
            viewport.height.as_f32(),
            self.note_maximized,
        );
        // A dragged card keeps the origin the DM left it at, clamped into a
        // window that may have become smaller since. Maximized ignores it.
        let (left, top) = if self.note_maximized {
            (base_left, base_top)
        } else {
            crate::gpui_shell::floating::clamp_origin(
                self.note_position.unwrap_or((base_left, base_top)),
                (width, height),
                (viewport.width.as_f32(), viewport.height.as_f32()),
            )
        };
        let headings = self
            .model
            .read(cx)
            .app
            .home()
            .map(HomeState::note_headings)
            .unwrap_or_default();
        let outline_open = surface.read(cx).outline_open();
        let title = open.note.title.clone();
        let has_outline = surface.read(cx).has_outline(&title, &headings);
        let campaign = self
            .model
            .read(cx)
            .app
            .home()
            .and_then(HomeState::opened_campaign)
            .map(|campaign| campaign.name.clone())
            .unwrap_or_default();

        // Everything the surface draws, read once from the start screen's
        // state. The session itself stays there; the surface only reads it.
        let (render_source, unresolved, backlinks, map_choices, character_choices) = {
            let home = self.model.read(cx);
            let Some(home) = home.app.home() else {
                return div().into_any_element();
            };
            (
                home.note_render_source(),
                home.note_unresolved(),
                home.note_backlinks(),
                home.note_map_choices(),
                home.note_character_choices(),
            )
        };
        let view = NoteView {
            session: &open,
            render_source: &render_source,
            unresolved: &unresolved,
            backlinks: &backlinks,
            map_choices: &map_choices,
            character_choices: &character_choices,
        };
        let ops = self.note_ops(cx);
        let view_entity = cx.entity();
        let maximize_icon = if self.note_maximized {
            "icons/minimize-2.svg"
        } else {
            "icons/maximize-2.svg"
        };
        let maximize_label = if self.note_maximized {
            pw_i18n::t("home.note.window.restore")
        } else {
            pw_i18n::t("home.note.window.maximize")
        };
        let close_label = pw_i18n::t("home.note.window.close");
        let contents_label = pw_i18n::t("home.note.outline.title");
        let detach_label = pw_i18n::t("home.note.window.detach");
        let detach_model = self.model.clone();
        let drag_view = cx.entity();
        let title_bar = div()
            .h(px(36.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(8.0))
            .px(px(12.0))
            .border_b_1()
            .border_color(theme.border)
            .child(
                // The icon and the campaign name are the drag handle. The
                // buttons on the right keep their own presses: the handle
                // stops before them.
                div()
                    .id("pw-note-window-drag")
                    .debug_selector(|| "pw-note-window-drag".into())
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        Icon::default()
                            .path("icons/notebook-text.svg")
                            .w(px(14.0))
                            .h(px(14.0))
                            .text_color(theme.muted_foreground),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .text_size(px(12.0))
                            .text_color(theme.muted_foreground)
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(theme.foreground)
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(campaign),
                            )
                            .child("/")
                            .child(pw_i18n::t("home.section.notes")),
                    )
                    .on_mouse_down(MouseButton::Left, {
                        let drag_view = drag_view.clone();
                        move |event, _, cx| {
                            let pointer = (event.position.x.as_f32(), event.position.y.as_f32());
                            let origin = (left, top);
                            drag_view.update(cx, |view, _cx| {
                                view.begin_floating_drag(
                                    crate::gpui_shell::floating::FloatingCard::Note,
                                    pointer,
                                    origin,
                                );
                            });
                        }
                    })
                    .on_drag(
                        crate::gpui_shell::floating::CardDrag,
                        |_, _, _window, cx| cx.new(|_| crate::gpui_shell::floating::DragGhost),
                    ),
            )
            .child({
                let detach_model = detach_model.clone();
                Button::new("pw-note-window-detach")
                    .ghost()
                    .w(px(28.0))
                    .h(px(28.0))
                    .icon(
                        Icon::default()
                            .path("icons/external-link.svg")
                            .w(px(14.0))
                            .h(px(14.0))
                            .text_color(theme.muted_foreground),
                    )
                    .tooltip(detach_label)
                    .accessibility_label(detach_label)
                    .on_click(move |_, _, cx| {
                        detach_model.update(cx, |model, cx| {
                            if !model.app.home_save_note() {
                                cx.notify();
                                return;
                            }
                            let entity = cx.entity();
                            if let Err(error) =
                                super::super::note_window::open_note_window(cx, &entity)
                            {
                                model.app.set_home_error(pw_i18n::t_args(
                                    "home.note.window.failed",
                                    &[("reason", &error)],
                                ));
                            }
                            cx.notify();
                        });
                    })
            })
            .child({
                let surface = surface.clone();
                let mut toggle = Button::new("pw-note-window-contents")
                    .ghost()
                    .w(px(28.0))
                    .h(px(28.0))
                    .selected(outline_open)
                    .icon(
                        Icon::default()
                            .path("icons/table-of-contents.svg")
                            .w(px(15.0))
                            .h(px(15.0))
                            .text_color(if outline_open {
                                theme.primary
                            } else {
                                theme.muted_foreground
                            }),
                    )
                    .tooltip(contents_label)
                    .accessibility_label(contents_label)
                    .on_click(move |_, _, cx| {
                        surface.update(cx, |surface, cx| surface.toggle_outline(cx));
                    });
                if !has_outline {
                    toggle = toggle.disabled(true);
                }
                toggle
            })
            .child(
                Button::new("pw-note-window-maximize")
                    .ghost()
                    .w(px(28.0))
                    .h(px(28.0))
                    .icon(Icon::default().path(maximize_icon).w(px(14.0)).h(px(14.0)))
                    .tooltip(maximize_label)
                    .accessibility_label(maximize_label)
                    .on_click(move |_, _, cx| {
                        view_entity.update(cx, |view, cx| {
                            view.note_maximized = !view.note_maximized;
                            cx.notify();
                        });
                    }),
            )
            .child({
                let close_ops = ops.close.clone();
                Button::new("pw-note-window-close")
                    .ghost()
                    .w(px(28.0))
                    .h(px(28.0))
                    .icon(Icon::default().path("icons/x.svg").w(px(15.0)).h(px(15.0)))
                    .tooltip(close_label)
                    .accessibility_label(close_label)
                    .on_click(move |_, _, cx| (close_ops)(cx))
            });
        let outline = if outline_open && has_outline {
            surface
                .update(cx, |surface, cx| surface.outline(&title, &headings, cx))
                .unwrap_or_else(|| div().into_any_element())
        } else {
            div().into_any_element()
        };
        let body = surface.update(cx, |surface, cx| surface.render(&view, &ops, window, cx));
        div()
            .id("pw-note-window")
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(width))
            .h(px(height))
            .occlude()
            .flex()
            .flex_col()
            .rounded(px(12.0))
            .bg(theme.popover)
            .border_1()
            .border_color(theme.border)
            .shadow_lg()
            .child(title_bar)
            .child(div().flex().flex_1().min_h_0().child(outline).child(body))
            .into_any_element()
    }

    /// The surface for a new note, with its fields wired to the start
    /// screen's session and save timer.
    fn new_note_surface(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<NoteSurface> {
        let surface = cx.new(|cx| NoteSurface::new(window, cx));
        let inputs = surface.read(cx).inputs.clone();
        let title_model = self.model.clone();
        self._input_subs.push(cx.subscribe(
            &inputs.title,
            move |this, state, event: &InputEvent, cx| {
                if !matches!(event, InputEvent::Change) {
                    return;
                }
                let text = state.read(cx).value().to_string();
                title_model.update(cx, |model, cx| {
                    model.app.home_note_set_title(&text);
                    cx.notify();
                });
                this.schedule_note_save(cx);
            },
        ));
        let tags_model = self.model.clone();
        self._input_subs.push(cx.subscribe(
            &inputs.tags,
            move |this, state, event: &InputEvent, cx| {
                if !matches!(event, InputEvent::Change) {
                    return;
                }
                let text = state.read(cx).value().to_string();
                tags_model.update(cx, |model, cx| {
                    model.app.home_note_set_tags(&text);
                    cx.notify();
                });
                this.schedule_note_save(cx);
            },
        ));
        let body_model = self.model.clone();
        self._input_subs.push(cx.subscribe(
            &inputs.body,
            move |this, state, event: &InputEvent, cx| {
                if !matches!(event, InputEvent::Change) {
                    return;
                }
                let text = state.read(cx).value().to_string();
                body_model.update(cx, |model, cx| {
                    model.app.home_note_set_body(&text);
                    cx.notify();
                });
                this.schedule_note_save(cx);
            },
        ));
        surface
    }

    /// The start screen's side of the surface's contract.
    fn note_ops(&self, cx: &mut Context<Self>) -> NoteOps {
        let model = self.model.clone();
        let view = cx.entity();
        let with = |model: Entity<Model>, f: fn(&mut pw_app::App, &mut Context<Model>)| {
            let model = model.clone();
            Arc::new(move |cx: &mut App| {
                model.update(cx, |model, cx| f(&mut model.app, cx));
            }) as Arc<dyn Fn(&mut App) + Send + Sync>
        };
        let edit = with(model.clone(), |app, cx| {
            app.home_note_mode(NoteMode::Editor);
            cx.notify();
        });
        let read = with(model.clone(), |app, cx| {
            let _ = app.home_save_note();
            app.home_note_mode(NoteMode::Reader);
            cx.notify();
        });
        let close = with(model.clone(), |app, cx| {
            let _ = app.home_close_note();
            cx.notify();
        });
        let reload = with(model.clone(), |app, cx| {
            let _ = app.home_reload_note();
            cx.notify();
        });
        let overwrite = with(model.clone(), |app, cx| {
            let _ = app.home_overwrite_note();
            cx.notify();
        });
        let retry = with(model.clone(), |app, cx| {
            let _ = app.home_retry_note();
            cx.notify();
        });
        let open_note = {
            let model = model.clone();
            Arc::new(move |id: Uuid, cx: &mut App| {
                model.update(cx, |model, cx| {
                    let _ = model.app.home_open_note_id(id);
                    cx.notify();
                });
            }) as Arc<dyn Fn(Uuid, &mut App) + Send + Sync>
        };
        let open_map = {
            let model = model.clone();
            Arc::new(move |map: String, cx: &mut App| {
                model.update(cx, |model, cx| {
                    if let Some(campaign) = model.app.home().and_then(HomeState::opened_campaign) {
                        let path = campaign.path.join(&map);
                        if model.app.home_select_path(&path) {
                            model.request_open_map(path, true, cx);
                        }
                    }
                    cx.notify();
                });
            }) as Arc<dyn Fn(String, &mut App) + Send + Sync>
        };
        let open_character = {
            let model = model.clone();
            Arc::new(move |id: Uuid, cx: &mut App| {
                model.update(cx, |model, cx| {
                    let _ = id;
                    if model.app.home_close_note() {
                        model.app.home_set_section(HomeSection::Characters);
                    }
                    cx.notify();
                });
            }) as Arc<dyn Fn(Uuid, &mut App) + Send + Sync>
        };
        let add_map = {
            let model = model.clone();
            let view = view.clone();
            Arc::new(move |map: &str, cx: &mut App| {
                let map = map.to_string();
                model.update(cx, |model, cx| {
                    model.app.home_note_add_map(&map);
                    cx.notify();
                });
                view.update(cx, |view, cx| view.schedule_note_save(cx));
            }) as Arc<dyn Fn(&str, &mut App) + Send + Sync>
        };
        let remove_map = {
            let model = model.clone();
            let view = view.clone();
            Arc::new(move |map: &str, cx: &mut App| {
                let map = map.to_string();
                model.update(cx, |model, cx| {
                    model.app.home_note_remove_map(&map);
                    cx.notify();
                });
                view.update(cx, |view, cx| view.schedule_note_save(cx));
            }) as Arc<dyn Fn(&str, &mut App) + Send + Sync>
        };
        let add_character = {
            let model = model.clone();
            let view = view.clone();
            Arc::new(move |character: &str, cx: &mut App| {
                let character = character.to_string();
                model.update(cx, |model, cx| {
                    model.app.home_note_add_character(&character);
                    cx.notify();
                });
                view.update(cx, |view, cx| view.schedule_note_save(cx));
            }) as Arc<dyn Fn(&str, &mut App) + Send + Sync>
        };
        let remove_character = {
            let model = model.clone();
            let view = view.clone();
            Arc::new(move |character: &str, cx: &mut App| {
                let character = character.to_string();
                model.update(cx, |model, cx| {
                    model.app.home_note_remove_character(&character);
                    cx.notify();
                });
                view.update(cx, |view, cx| view.schedule_note_save(cx));
            }) as Arc<dyn Fn(&str, &mut App) + Send + Sync>
        };
        NoteOps {
            edit,
            read,
            close,
            reload,
            overwrite,
            retry,
            open_note,
            open_map,
            open_character,
            add_map,
            remove_map,
            add_character,
            remove_character,
        }
    }
}

/// The floating note window's rectangle inside an app window.
///
/// It is 760 x 520, centred, with at least 48 px of the app window visible
/// around it on each axis; a smaller window shrinks it rather than letting it
/// hang off the edge. Maximized it is the app window exactly.
pub(crate) fn note_window_rect(width: f32, height: f32, maximized: bool) -> (f32, f32, f32, f32) {
    if maximized {
        return (0.0, 0.0, width, height);
    }
    let panel_width = 760.0_f32.min((width - 96.0).max(360.0));
    let panel_height = 520.0_f32.min((height - 96.0).max(240.0));
    let left = ((width - panel_width) / 2.0).max(0.0);
    let top = ((height - panel_height) / 2.0).max(0.0);
    (left, top, panel_width, panel_height)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn the_floating_window_fits_the_minimum_and_the_design_window() {
        // The tab underneath keeps its own width: 1000 − 248 rail − 48
        // padding = 704; the note itself floats at 760 x 520 over it.
        let tab_width = 1000.0 - 248.0 - 2.0 * 24.0;
        assert_eq!(tab_width, 704.0);

        let (left, top, width, height) = note_window_rect(1000.0, 620.0, false);
        assert_eq!((width, height), (760.0, 520.0));
        assert!(left >= 48.0 && top >= 48.0);
        assert!(left + width <= 1000.0 - 48.0);
        assert!(top + height <= 620.0 - 48.0);

        let (left, top, width, height) = note_window_rect(1280.0, 720.0, false);
        assert_eq!((width, height), (760.0, 520.0));
        assert_eq!((left, top), (260.0, 100.0));

        assert_eq!(
            note_window_rect(1000.0, 620.0, true),
            (0.0, 0.0, 1000.0, 620.0)
        );

        let (left, top, width, height) = note_window_rect(800.0, 500.0, false);
        assert!(width <= 800.0 - 96.0 + 0.5 && height <= 500.0 - 96.0 + 0.5);
        assert!(left + width <= 800.0 && top + height <= 500.0);
    }
}
