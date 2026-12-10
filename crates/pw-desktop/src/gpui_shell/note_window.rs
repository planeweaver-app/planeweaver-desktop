//! A note in its own operating-system window.
//!
//! The window is a second note session: it loads the file when it opens,
//! keeps its own `(mtime, len)` stamp and its own 400 ms autosave, and shares
//! the reader/editor with the floating window through [`NoteSurface`]. Two
//! windows on one note are therefore two writers, and the store's checked
//! save is the arbiter: the window that saves second is told the file changed
//! and offered Reload or Overwrite, exactly as the start screen would be.
//!
//! Closing the window flushes; a refused save keeps it open with the reason
//! on the note's status row. A window whose note was deleted reports it and
//! never recreates the file.

use super::home::note_surface::{NoteOps, NoteSurface, NoteView};
use super::*;
use pw_store::characters::CharacterStore;
use pw_store::library::Campaign;
use pw_store::notes::{NoteError, NoteIndex, NoteStore};
use std::sync::Arc;
use uuid::Uuid;

/// Open the start screen's open note in its own window.
///
/// The note is read from disk, not from the start screen's buffer: a window is
/// an independent session, so it starts from what is saved. The caller saves a
/// dirty draft first.
pub(crate) fn open_note_window(app: &mut App, model: &Entity<Model>) -> Result<(), String> {
    let (campaign, relative_path, title) = {
        let model = model.read(app);
        let home = model
            .app
            .home()
            .ok_or_else(|| pw_i18n::t("home.error.open_campaign").to_string())?;
        let open = home
            .note()
            .ok_or_else(|| pw_i18n::t("home.note.error.missing").to_string())?;
        let campaign = home
            .opened_campaign()
            .cloned()
            .ok_or_else(|| pw_i18n::t("home.error.open_campaign").to_string())?;
        (
            campaign,
            open.relative_path.clone(),
            open.note.title.clone(),
        )
    };
    let store = NoteStore::from_campaign(&campaign);
    let loaded = store
        .load(&relative_path)
        .map_err(|error| error.to_string())?;
    let session = OpenNote {
        note: loaded.note,
        relative_path: loaded.relative_path,
        path: loaded.path,
        mode: NoteMode::Reader,
        save: NoteSave::Saved,
        stamp: loaded.stamp,
        dirty: false,
    };
    let index = store.index();
    let characters = CharacterStore::from_campaign(&campaign)
        .scan()
        .characters
        .into_iter()
        .map(|entry| (entry.character.id, entry.character.name.clone()))
        .collect::<Vec<_>>();
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(900.0), px(720.0)),
            app,
        ))),
        titlebar: Some(TitlebarOptions {
            title: Some(title.clone().into()),
            appears_transparent: false,
            ..Default::default()
        }),
        is_resizable: true,
        focus: true,
        app_id: Some("planeweaver".to_string()),
        icon: window_icon(),
        inactive_frame_interval: None,
        low_power_frame_interval: None,
        thermal_frame_interval: None,
        ..Default::default()
    };
    let model_for_view = model.clone();
    let opened = gpui_kit::open_window(options, app, move |window, cx| {
        let view = cx.new(|cx| {
            NoteWindowView::new(
                model_for_view.clone(),
                campaign,
                store,
                session,
                index,
                characters,
                window,
                cx,
            )
        });
        let close_view = view.clone();
        window.on_window_should_close(cx, move |_window, cx| {
            close_view.update(cx, |view, cx| view.flush(cx))
        });
        view
    })
    .map_err(|error| error.to_string())?;
    let (handle, _view) = opened;
    // The window is one-shot: closing it drops the session. Keeping the
    // handle would only let the start screen focus a window it does not own.
    let _ = handle;
    Ok(())
}

/// One note in its own window.
struct NoteWindowView {
    model: Entity<Model>,
    campaign: Campaign,
    store: NoteStore,
    session: OpenNote,
    index: NoteIndex,
    surface: Entity<NoteSurface>,
    character_choices: Vec<(Uuid, String)>,
    map_choices: Vec<String>,
    save_generation: u64,
    autosave_stopped: bool,
    last_title: String,
    _subs: Vec<Subscription>,
}

impl NoteWindowView {
    #[allow(clippy::too_many_arguments)]
    fn new(
        model: Entity<Model>,
        campaign: Campaign,
        store: NoteStore,
        session: OpenNote,
        index: NoteIndex,
        character_choices: Vec<(Uuid, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let surface = cx.new(|cx| NoteSurface::new(window, cx));
        let inputs = surface.read(cx).inputs.clone();
        let mut subs = Vec::new();
        let title_model = cx.entity();
        subs.push(cx.subscribe(
            &inputs.title,
            move |_this, state, event: &InputEvent, cx| {
                if !matches!(event, InputEvent::Change) {
                    return;
                }
                let text = state.read(cx).value().to_string();
                title_model.update(cx, |view, cx| {
                    view.session.note.title = text;
                    view.touch(cx);
                });
            },
        ));
        let tags_model = cx.entity();
        subs.push(
            cx.subscribe(&inputs.tags, move |_this, state, event: &InputEvent, cx| {
                if !matches!(event, InputEvent::Change) {
                    return;
                }
                let text = state.read(cx).value().to_string();
                tags_model.update(cx, |view, cx| {
                    view.session.set_tags_text(&text);
                    view.touch(cx);
                });
            }),
        );
        let body_model = cx.entity();
        subs.push(
            cx.subscribe(&inputs.body, move |_this, state, event: &InputEvent, cx| {
                if !matches!(event, InputEvent::Change) {
                    return;
                }
                let text = state.read(cx).value().to_string();
                body_model.update(cx, |view, cx| {
                    view.session.note.body = text;
                    view.touch(cx);
                });
            }),
        );
        let map_choices = campaign
            .maps
            .iter()
            .map(|map| {
                map.path
                    .strip_prefix(&campaign.path)
                    .unwrap_or(&map.path)
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect();
        let last_title = session.note.title.clone();
        Self {
            model,
            campaign,
            store,
            session,
            index,
            surface,
            character_choices,
            map_choices,
            save_generation: 0,
            autosave_stopped: false,
            last_title,
            _subs: subs,
        }
    }

    fn touch(&mut self, cx: &mut Context<Self>) {
        self.session.dirty = true;
        self.session.save = NoteSave::Unsaved;
        self.schedule_save(cx);
        cx.notify();
    }

    /// Save 400 ms after the last change, like the start screen's note.
    fn schedule_save(&mut self, cx: &mut Context<Self>) {
        if self.autosave_stopped {
            return;
        }
        self.save_generation = self.save_generation.wrapping_add(1);
        let generation = self.save_generation;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(400))
                .await;
            let _ = this.update(cx, |view, cx| {
                if view.save_generation == generation {
                    let _ = view.save_now(cx);
                }
            });
        })
        .detach();
    }

    /// Write the session through the store's checked save.
    fn save_now(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.session.dirty {
            self.session.save = NoteSave::Saved;
            return true;
        }
        // A deleted note is reported, not recreated: overwriting it would
        // bring back a file the DM removed.
        if !self.session.path.is_file() {
            self.session.save = NoteSave::Deleted;
            self.autosave_stopped = true;
            cx.notify();
            return false;
        }
        self.session.save = NoteSave::Saving;
        let result = self.store.save_checked(
            &self.session.relative_path,
            &self.session.note,
            self.session.stamp,
        );
        match result {
            Ok(path) => {
                self.session.path = path;
                self.session.dirty = false;
                self.session.save = NoteSave::Saved;
                self.autosave_stopped = false;
                if let Ok(stamp) = self.store.stamp(&self.session.relative_path) {
                    self.session.stamp = stamp;
                }
                self.refresh_index(cx);
                true
            }
            Err(NoteError::ChangedOnDisk { .. }) => {
                self.session.save = NoteSave::ChangedOnDisk;
                self.autosave_stopped = true;
                cx.notify();
                false
            }
            Err(NoteError::FolderGone { .. }) => {
                self.session.save = NoteSave::FolderGone;
                self.autosave_stopped = true;
                cx.notify();
                false
            }
            Err(NoteError::Write { reason, .. })
                if reason.contains("Permission denied")
                    || reason.contains("Read-only")
                    || reason.contains("read-only") =>
            {
                self.session.save = NoteSave::ReadOnly;
                self.autosave_stopped = true;
                cx.notify();
                false
            }
            Err(error) => {
                self.session.save = NoteSave::Failed(error.to_string());
                self.autosave_stopped = true;
                cx.notify();
                false
            }
        }
    }

    fn reload(&mut self, cx: &mut Context<Self>) -> bool {
        match self.store.load(&self.session.relative_path) {
            Ok(loaded) => {
                self.session.note = loaded.note;
                self.session.path = loaded.path;
                self.session.stamp = loaded.stamp;
                self.session.dirty = false;
                self.session.save = NoteSave::Saved;
                self.session.mode = NoteMode::Reader;
                self.autosave_stopped = false;
                self.refresh_index(cx);
                cx.notify();
                true
            }
            Err(error) => {
                self.session.save = NoteSave::Failed(error.to_string());
                cx.notify();
                false
            }
        }
    }

    fn overwrite(&mut self, cx: &mut Context<Self>) -> bool {
        match self
            .store
            .save(&self.session.relative_path, &self.session.note)
        {
            Ok(path) => {
                self.session.path = path;
                self.session.dirty = false;
                self.session.save = NoteSave::Saved;
                self.autosave_stopped = false;
                if let Ok(stamp) = self.store.stamp(&self.session.relative_path) {
                    self.session.stamp = stamp;
                }
                self.refresh_index(cx);
                cx.notify();
                true
            }
            Err(error) => {
                self.session.save = NoteSave::Failed(error.to_string());
                cx.notify();
                false
            }
        }
    }

    fn retry(&mut self, cx: &mut Context<Self>) -> bool {
        self.autosave_stopped = false;
        self.session.save = NoteSave::Unsaved;
        self.save_now(cx)
    }

    /// Re-read the campaign's notes and tell the start screen its index moved.
    fn refresh_index(&mut self, cx: &mut Context<Self>) {
        self.index = self.store.index();
        let model = self.model.clone();
        model.update(cx, |model, cx| {
            model.app.refresh_note_index();
            cx.notify();
        });
    }

    /// Flush and say whether the window may close.
    fn flush(&mut self, cx: &mut Context<Self>) -> bool {
        self.save_now(cx)
    }

    /// Load another note into this window (a `pw:note` link in the reader).
    fn open_note(&mut self, id: Uuid, cx: &mut Context<Self>) {
        let Some(entry) = self.index.note(id) else {
            return;
        };
        let relative_path = entry.relative_path.clone();
        match self.store.load(&relative_path) {
            Ok(loaded) => {
                self.session = OpenNote {
                    note: loaded.note,
                    relative_path: loaded.relative_path,
                    path: loaded.path,
                    mode: NoteMode::Reader,
                    save: NoteSave::Saved,
                    stamp: loaded.stamp,
                    dirty: false,
                };
                self.autosave_stopped = false;
                self.index = self.store.index();
                cx.notify();
            }
            Err(error) => {
                self.session.save = NoteSave::Failed(error.to_string());
                cx.notify();
            }
        }
    }

    fn note_ops(&self, cx: &mut Context<Self>) -> NoteOps {
        let view = cx.entity();
        let with = |view: Entity<Self>, f: fn(&mut Self, &mut Context<Self>)| {
            let view = view.clone();
            Arc::new(move |cx: &mut App| {
                view.update(cx, f);
            }) as Arc<dyn Fn(&mut App) + Send + Sync>
        };
        let edit = with(view.clone(), |view, cx| {
            view.session.mode = NoteMode::Editor;
            cx.notify();
        });
        let read = with(view.clone(), |view, cx| {
            let _ = view.save_now(cx);
            view.session.mode = NoteMode::Reader;
            cx.notify();
        });
        let close = with(view.clone(), |view, cx| {
            let _ = view.flush(cx);
            cx.notify();
        });
        let reload = with(view.clone(), |view, cx| {
            let _ = view.reload(cx);
        });
        let overwrite = with(view.clone(), |view, cx| {
            let _ = view.overwrite(cx);
        });
        let retry = with(view.clone(), |view, cx| {
            let _ = view.retry(cx);
        });
        let open_note = {
            let view = view.clone();
            Arc::new(move |id: Uuid, cx: &mut App| {
                view.update(cx, |view, cx| view.open_note(id, cx));
            }) as Arc<dyn Fn(Uuid, &mut App) + Send + Sync>
        };
        let no_map =
            Arc::new(|_: String, _: &mut App| {}) as Arc<dyn Fn(String, &mut App) + Send + Sync>;
        let no_character =
            Arc::new(|_: Uuid, _: &mut App| {}) as Arc<dyn Fn(Uuid, &mut App) + Send + Sync>;
        let add_map = {
            let view = view.clone();
            Arc::new(move |map: &str, cx: &mut App| {
                let map = map.to_string();
                view.update(cx, |view, cx| {
                    view.session.add_map(&map);
                    view.touch(cx);
                });
            }) as Arc<dyn Fn(&str, &mut App) + Send + Sync>
        };
        let remove_map = {
            let view = view.clone();
            Arc::new(move |map: &str, cx: &mut App| {
                let map = map.to_string();
                view.update(cx, |view, cx| {
                    view.session.remove_map(&map);
                    view.touch(cx);
                });
            }) as Arc<dyn Fn(&str, &mut App) + Send + Sync>
        };
        let add_character = {
            let view = view.clone();
            Arc::new(move |character: &str, cx: &mut App| {
                let character = character.to_string();
                view.update(cx, |view, cx| {
                    view.session.add_character(&character);
                    view.touch(cx);
                });
            }) as Arc<dyn Fn(&str, &mut App) + Send + Sync>
        };
        let remove_character = {
            let view = view.clone();
            Arc::new(move |character: &str, cx: &mut App| {
                let character = character.to_string();
                view.update(cx, |view, cx| {
                    view.session.remove_character(&character);
                    view.touch(cx);
                });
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
            open_map: no_map,
            open_character: no_character,
            add_map,
            remove_map,
            add_character,
            remove_character,
        }
    }
}

impl Render for NoteWindowView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        if self.last_title != self.session.note.title {
            self.last_title = self.session.note.title.clone();
            window.set_window_title(&self.last_title);
        }
        let entry = self.index.note(self.session.note.id);
        let render_source = match entry {
            Some(entry) => {
                pw_store::notes::render_source(&self.session.note.body, &self.index, entry)
            }
            None => self.session.note.body.clone(),
        };
        let unresolved = entry
            .map(|entry| {
                entry
                    .links
                    .iter()
                    .filter(|link| !link.is_resolved())
                    .map(|link| link.target.clone())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let backlinks = self
            .index
            .backlinks_of(self.session.note.id)
            .into_iter()
            .map(|entry| (entry.note.id, entry.note.title.clone()))
            .collect::<Vec<_>>();
        let headings = entry
            .map(|entry| entry.headings.clone())
            .unwrap_or_default();
        let view = NoteView {
            session: &self.session,
            render_source: &render_source,
            unresolved: &unresolved,
            backlinks: &backlinks,
            map_choices: &self.map_choices,
            character_choices: &self.character_choices,
        };
        let ops = self.note_ops(cx);
        let surface = self.surface.clone();
        let outline_open = surface.read(cx).outline_open();
        let outline = if outline_open && !headings.is_empty() {
            surface.update(cx, |surface, cx| surface.outline(&headings, cx))
        } else {
            div().into_any_element()
        };
        let contents_label = pw_i18n::t("home.note.outline.title");
        let close_label = pw_i18n::t("home.note.window.close");
        let view_entity = cx.entity();
        let close_view = view_entity.clone();
        let campaign = self.campaign.name.clone();
        let bar = div()
            .h(px(36.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(8.0))
            .px(px(12.0))
            .border_b_1()
            .border_color(theme.border)
            .child(
                Icon::default()
                    .path("icons/notebook-text.svg")
                    .w(px(14.0))
                    .h(px(14.0))
                    .text_color(theme.muted_foreground),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .text_size(px(12.0))
                    .text_color(theme.muted_foreground)
                    .child(campaign)
                    .child("/")
                    .child(
                        div()
                            .text_color(theme.foreground)
                            .font_weight(FontWeight::MEDIUM)
                            .truncate()
                            .child(self.session.note.title.clone()),
                    ),
            )
            .child({
                let surface = surface.clone();
                let mut toggle = Button::new("pw-note-os-contents")
                    .ghost()
                    .w(px(28.0))
                    .h(px(28.0))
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
                if headings.is_empty() {
                    toggle = toggle.disabled(true);
                }
                toggle
            })
            .child(
                Button::new("pw-note-os-close")
                    .ghost()
                    .w(px(28.0))
                    .h(px(28.0))
                    .icon(Icon::default().path("icons/x.svg").w(px(15.0)).h(px(15.0)))
                    .tooltip(close_label)
                    .accessibility_label(close_label)
                    .on_click(move |_, window, cx| {
                        let mut close = false;
                        close_view.update(cx, |view, cx| {
                            close = view.flush(cx);
                        });
                        if close {
                            window.remove_window();
                        }
                    }),
            );
        let body = surface.update(cx, |surface, cx| surface.render(&view, &ops, window, cx));
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.background)
            .text_color(theme.foreground)
            .on_key_down({
                let key_view = view_entity.clone();
                move |event, window, cx| {
                    let modified =
                        event.keystroke.modifiers.control || event.keystroke.modifiers.platform;
                    match event.keystroke.key.to_lowercase().as_str() {
                        "escape" => {
                            cx.stop_propagation();
                            let mut close = false;
                            key_view.update(cx, |view, cx| {
                                if view.session.mode == NoteMode::Editor {
                                    let _ = view.save_now(cx);
                                    view.session.mode = NoteMode::Reader;
                                    cx.notify();
                                } else {
                                    close = view.flush(cx);
                                }
                            });
                            if close {
                                window.remove_window();
                            }
                        }
                        "s" if modified => {
                            cx.stop_propagation();
                            key_view.update(cx, |view, cx| {
                                let _ = view.save_now(cx);
                            });
                        }
                        _ => {}
                    }
                }
            })
            .child(bar)
            .child(div().flex().flex_1().min_h_0().child(outline).child(body))
    }
}
