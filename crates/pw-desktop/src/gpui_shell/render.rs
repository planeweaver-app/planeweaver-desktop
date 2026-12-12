//! What the DM's window draws: the picture first, the chrome over it.

use super::floating::CardDrag;
use super::*;

impl DmView {
    /// Rebuild the renderer when the document, and so the map's pixels,
    /// changed.
    ///
    /// The renderer caches an uploaded texture by asset name. The map's name
    /// belongs to the document, so a second map is a second upload; the first
    /// map's texture would otherwise sit in the cache for the rest of the run,
    /// tens of megabytes per opened map. A new renderer (and a new shared
    /// cache, which both windows take their textures from) is what frees it.
    pub(crate) fn sync_map_textures(&mut self, cx: &mut Context<Self>) {
        let (epoch, shared) = {
            let model = self.model.read(cx);
            (model.map_epoch, model.shared_textures.clone())
        };
        if epoch == self.map_epoch {
            return;
        }
        self.map_epoch = epoch;
        let device = self.renderer.device().clone();
        let queue = self.renderer.queue().clone();
        self.renderer = Renderer::new(device, queue, wgpu::TextureFormat::Rgba8Unorm)
            .expect("a renderer")
            .with_shared_textures(shared);
        self.present = PresentPath::new(&self.renderer);
        self.image = None;
        self.recent_images.clear();
    }
}

/// A zero-size element that registers a window-wide mouse-up listener when
/// it paints.
///
/// `Window::on_mouse_event` may only be called during paint, and the root's
/// hitbox is behind the occluding Notes sheet. This element is how a release
/// anywhere in the window ends the divider drag.
struct SplitRelease {
    model: Entity<Model>,
}

pub(crate) struct SplitReleaseLayout {
    leaf: Div,
    frame: DivFrameState,
}

impl Element for SplitRelease {
    type RequestLayoutState = SplitReleaseLayout;
    type PrepaintState = Option<Hitbox>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut leaf = div();
        let (layout_id, frame) = leaf.request_layout(global_id, inspector_id, window, cx);
        (layout_id, SplitReleaseLayout { leaf, frame })
    }

    fn prepaint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        state.leaf.prepaint(
            global_id,
            inspector_id,
            bounds,
            &mut state.frame,
            window,
            cx,
        )
    }

    fn paint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let model = self.model.clone();
        window.on_mouse_event(move |_event: &MouseUpEvent, phase, _window, cx| {
            if phase != DispatchPhase::Capture {
                return;
            }
            model.update(cx, |model, cx| {
                if model.app.notes_panel.split_drag.is_some() {
                    model.app.notes_panel_end_split_drag();
                    cx.notify();
                }
            });
        });
        state.leaf.paint(
            global_id,
            inspector_id,
            bounds,
            &mut state.frame,
            prepaint,
            window,
            cx,
        );
    }
}

impl DmView {
    /// Hear the whole card drag, wherever the pointer goes.
    ///
    /// A card sets its own origin on the press and starts GPUI's drag
    /// gesture; this root receives every move of that gesture and the
    /// release. It is on the root rather than the card because a card is an
    /// occluding surface: as soon as the pointer left it, a move handler on
    /// the card would stop hearing it.
    fn floating_drag_root(root: Div, model: &Entity<Model>, cx: &mut Context<Self>) -> Div {
        let drag_view = cx.entity();
        let root = root.on_drag_move::<CardDrag>(move |event, window, cx| {
            let pointer = (
                event.event.position.x.as_f32(),
                event.event.position.y.as_f32(),
            );
            drag_view.update(cx, |view, cx| view.drag_floating(pointer, window, cx));
        });
        let notes_model = model.clone();
        let root =
            root.on_drag_move::<super::chrome::NotesDividerDrag>(move |event, window, cx| {
                let y = event.event.position.y.as_f32();
                let height = window.viewport_size().height.as_f32();
                notes_model.update(cx, |model, cx| model.notes_split_drag(y, height, cx));
            });
        let root = root.child(SplitRelease {
            model: model.clone(),
        });
        let drag_view = cx.entity();
        let notes_model = model.clone();
        root.capture_any_mouse_up(move |_, _, cx| {
            drag_view.update(cx, |view, cx| view.end_floating_drag(cx));
            notes_model.update(cx, |model, cx| {
                if model.app.notes_panel.split_drag.is_some() {
                    model.app.notes_panel_end_split_drag();
                    cx.notify();
                }
            });
        })
    }
}

impl Render for DmView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let startup_model = self.model.clone();
        startup_model.update(cx, |model, cx| {
            model.service_open_install(cx);
            // A screen or panel reports a finished action into its own
            // field; this is the one place that turns those fields into the
            // stack, whichever screen is about to draw.
            model.drain_notices(cx);
        });
        // The map may have just been installed: its pixels are new, so the
        // renderer's textures are the previous map's until this runs.
        self.sync_map_textures(cx);
        // The global Settings screen is a full-window mode. The document's
        // Settings is a right-hand sheet, so it falls through to the normal
        // map frame and is appended with the other sheets below.
        if self.model.read(cx).app.settings_open
            && self.model.read(cx).app.settings_scope() == crate::SettingsScope::Global
        {
            self.settings_panel_visible = false;
            crate::note_first_frame();
            let screen = self.settings_screen(window, cx);
            return div()
                .size_full()
                .relative()
                .child(screen)
                .child(self.toast_layer(cx))
                .into_any_element();
        }
        self.settings_visible = false;
        if !(self.model.read(cx).app.settings_open
            && self.model.read(cx).app.settings_scope() == crate::SettingsScope::Document)
        {
            self.settings_panel_visible = false;
        }
        // The character document screen is the same kind of mode: it draws
        // instead of the campaign pane and returns to the Characters tab.
        if self.model.read(cx).app.home_character_open() {
            crate::note_first_frame();
            let screen = self.character_screen(window, cx);
            return div()
                .size_full()
                .relative()
                .child(screen)
                .child(self.toast_layer(cx))
                .into_any_element();
        }
        self.character_visible = false;
        // The start screen is a mode of this window, not a second window: no
        // map frame is built, no chrome is drawn, and the pointer handlers
        // that reach the fog are not registered below. The one thing it owns
        // is the campaign cards and the keys that move between them.
        if self.model.read(cx).app.is_home() {
            crate::note_first_frame();
            let home = self.home_screen(window, cx);
            if self.model.read(cx).opening.is_some() {
                let model = self.model.clone();
                let overlay = self.opening_overlay(&model, cx);
                self.model
                    .update(cx, |model, cx| model.note_overlay_frame(cx));
                let root = div()
                    .size_full()
                    .relative()
                    .child(home)
                    .child(overlay)
                    .child(self.media_viewer_layer(window, cx))
                    .child(self.media_delete_layer(cx))
                    .child(self.toast_layer(cx));
                return Self::floating_drag_root(root, &self.model, cx).into_any_element();
            }
            let root = div()
                .size_full()
                .relative()
                .child(home)
                .child(self.media_viewer_layer(window, cx))
                .child(self.media_delete_layer(cx))
                .child(self.toast_layer(cx));
            return Self::floating_drag_root(root, &self.model, cx).into_any_element();
        }

        let viewport = window.viewport_size();
        let bounds = window.bounds();
        let scale_factor = window.scale_factor();
        // The root this frame is a child of is laid out inside the window's
        // content, not its surface: on Wayland the surface carries
        // gpui-component's 20-point client-decoration band on each untiled
        // edge. The media card was already measured this way; the chrome must
        // be too, or a right-hand sheet and the centred view switch sit 20
        // points right and 20 points low and the sheet's right edge leaves the
        // window. Each side's own padding is used because a tiled edge carries
        // no band, and the padding is zero on a platform without one.
        let pad = gpui_kit::component::window_paddings(window);
        let (width, height, logical_width, logical_height) = {
            let content_width =
                (viewport.width.as_f32() - pad.left.as_f32() - pad.right.as_f32()).max(1.0);
            let content_height =
                (viewport.height.as_f32() - pad.top.as_f32() - pad.bottom.as_f32()).max(1.0);
            let width = (content_width * scale_factor).round().max(1.0) as u32;
            let height = (content_height * scale_factor).round().max(1.0) as u32;
            (width, height, content_width, content_height)
        };
        self.model.update(cx, |model, _| {
            model.scale = scale_factor;
            model.last_logical = (logical_width, logical_height);
            // The shared model fits a newly opened map to this size; it is
            // the only window whose size it needs.
            model.app.view_width = width;
            model.app.view_height = height;
            if model.log_bounds {
                eprintln!(
                    "planeweaver: scale {scale_factor} viewport {}x{}",
                    viewport.width.as_f32(),
                    viewport.height.as_f32()
                );
            }
            model.log_bounds(bounds);
        });

        let model = self.model.clone();
        if !self.fitted || (self.fit_on_resize && self.last_size != Some((width, height))) {
            model.update(cx, |model, cx| model.fit_at(width, height, cx));
            if let Some(zoom) = self.proof_zoom {
                model.update(cx, |model, _| model.app.camera.zoom *= zoom);
            }
            self.fitted = true;
        }
        self.last_size = Some((width, height));

        let stats = model.update(cx, |model, cx| model.frame_edit(width, height, cx));
        // The two live facts the Share control shows are the window handle
        // and the child process. Read them every frame; a child that exits
        // on its own cannot keep the control saying Stop sharing.
        model.update(cx, |model, cx| model.refresh_liveness(cx));

        // The measurement's next-frame signal: it runs at the start of the
        // frame after the one carrying this image was presented.
        let measuring = model.read(cx).measure.as_ref().is_some_and(|measure| {
            matches!(
                measure.phase,
                Phase::Warmup | Phase::Sustained | Phase::Latency
            )
        });
        let tracing = model.read(cx).trace.is_some();
        if measuring || tracing {
            let model = self.model.clone();
            window.on_next_frame(move |_window, cx| {
                model.update(cx, |model, cx| model.presented(cx));
            });
        }
        // While the DM is dragging, panning or wheeling, one frame per vblank:
        // the display sets the rhythm instead of the pointer's report rate.
        // The last frame of a gesture asks for nothing, so an idle window
        // still presents zero frames.
        if model.read(cx).gesture_active() {
            let model = self.model.clone();
            window.on_next_frame(move |_window, cx| {
                model.update(cx, |model, cx| {
                    if model.gesture_active() {
                        cx.notify();
                    }
                });
            });
        }
        // A ping grows and fades for under a second. Keep presenting until the
        // last one has expired; like a gesture, the final frame asks for
        // nothing, so an idle DM window still presents zero frames.
        if model.read(cx).app.pings_active(Instant::now()) {
            // Always ask for this frame, even if the last ring expires
            // before it is drawn: that frame is what erases the ring. The
            // next one schedules nothing because nothing is alive then.
            let model = self.model.clone();
            window.on_next_frame(move |_window, cx| {
                model.update(cx, |_, cx| cx.notify());
            });
        }

        let panel = panel_of(&model.read(cx).app);
        let panel_changed = self.synced_panel != panel;
        if panel_changed {
            // A hidden text field must not keep the keyboard: return focus to
            // the root when the sheet changes, so shortcuts work again.
            window.focus(&self.focus, cx);
            self.synced_panel = panel;
        }
        if panel == Some(Panel::Tokens) && self.thumbs_panel != panel {
            self.thumbs.clear();
        }
        self.thumbs_panel = panel;
        self.sync_inputs(panel, panel_changed, window, cx);

        // The hint's width is its content, so the layout and the pointer guard
        // need the measurement before the chrome is composed.
        let hint_width = self.hint_width(&model, window, cx);
        model.update(cx, |model, _| model.hint_width = hint_width);

        let accent = super::chrome::token_color_from_hsla(cx.theme().primary);
        let Some(timing) = self.frame(model.read(cx), width, height, accent, window) else {
            return div().size_full().bg(rgb(0x101010)).into_any_element();
        };
        // A presentation that the preview could not draw is reported where
        // the Media sheet can say so, and the map comes back rather than a
        // black window.
        if let Some((name, reason)) = self.presentation_error.take() {
            let message = pw_i18n::t_args(
                "media.error.decoder_failed",
                &[("name", &name), ("reason", &reason)],
            );
            model.update(cx, |model, cx| {
                model.app.media.error = Some(message);
                model.app.stop_presentation();
                cx.notify();
            });
        }
        if let Some(reason) = self.presentation_sound_error.take() {
            model.update(cx, |model, cx| {
                model.app.presentation_audio_error = Some(reason);
                cx.notify();
            });
        }
        if self.presentation_animating {
            window.request_animation_frame();
        }

        // Keep the last few images alive for GPUI's cached scene; release
        // the rest.
        while self.recent_images.len() >= IMAGE_KEEP {
            if let Some(old) = self.recent_images.pop_front() {
                let _ = window.drop_image(old);
            }
        }
        self.image = Some(timing.image.clone());
        self.recent_images.push_back(timing.image.clone());

        // The dirty rectangles were uploaded by this frame; forgetting them
        // now is what keeps a stroke's cost proportional to the brush.
        model.update(cx, |model, _| {
            if model.app.player_view {
                // The player window's renderer owns the published grid's
                // dirty region; the DM's preview must not clear work it did
                // not upload.
                if !model.app.player_window {
                    model.app.player_document.fog.clear_dirty();
                }
            } else {
                model.app.document.fog.clear_dirty();
            }
            if !model.app.player_window && logical_width > 0.0 && logical_height > 0.0 {
                model.app.player_aspect = logical_width / logical_height;
            }
        });
        crate::note_first_frame();

        let uploading = model.read(cx).opening.as_ref().is_some_and(|opening| {
            opening.stage == LoadStage::Uploading
                && !model.read(cx).install_after_overlay
                && model.read(cx).pending_install.is_none()
        });
        model.update(cx, |model, _| {
            model.frame_record(stats, &timing, width, height);
        });
        if uploading {
            // The map is on screen: the loading card has done its job, and
            // the next frame is the clean one.
            model.update(cx, |model, _| model.opening = None);
            cx.notify();
        } else {
            model.update(cx, |model, cx| model.note_overlay_frame(cx));
        }
        if model.read(cx).quit_after_open && model.read(cx).open_trace.is_none() {
            cx.quit();
        }

        self.sync_media_field_focus(window, cx);
        self.sync_notes_panel_focus(window, cx);
        let mut root = div()
            .size_full()
            .relative()
            .bg(rgb(0x101010))
            .track_focus(&self.focus);

        if let Some(image) = self.image.clone() {
            root = root.child(
                img(ImageSource::Render(image))
                    .object_fit(ObjectFit::Fill)
                    .size_full(),
            );
        }

        root = root
            .child(self.viewport_overlay(&model, cx))
            .child(self.measure_overlay(&model, window, cx))
            .child(self.identity_chip(&model, cx))
            .child(self.glance(&model, cx))
            .child(self.tool_rail(&model, cx))
            .child(self.brush_panel(&model, cx))
            .child(self.measure_panel(&model, cx))
            .child(self.hint_line(&model, cx))
            .child(self.navigation(&model, cx))
            .child(self.share_control(&model, cx));

        if model.read(cx).opening.is_some() {
            root = root.child(self.opening_overlay(&model, cx));
        }

        // The sheets are appended after the overlays: the measure line sits
        // on the map under a sheet, never over one. Share is appended last
        // and separately, because it is a popover: a sheet can be open under
        // it, and closing either one leaves the other where it was.
        match panel {
            Some(Panel::Library) => {
                root = root.child(self.library_panel(&model, cx));
            }
            Some(Panel::Characters) => {
                root = root.child(self.characters_panel(&model, cx));
            }
            Some(Panel::Tokens) => {
                root = root.child(self.tokens_panel(&model, cx));
            }
            Some(Panel::Media) => {
                root = root.child(self.media_panel(&model, cx));
            }
            Some(Panel::Notes) => {
                root = root.child(self.notes_panel(&model, cx));
            }
            Some(Panel::Settings) => {
                root = root.child(self.settings_panel(&model, window, cx));
            }
            None => {}
        }
        // The view switch is persistent chrome and is appended after the
        // sheets so a centred switch stays whole beside an open one; the
        // sheet's content keeps a two point clearance for it. It is hidden
        // while a map is loading, because the opening overlay owns the
        // window then.
        if model.read(cx).opening.is_none() {
            root = root.child(self.view_switch(&model, cx));
        }
        if model.read(cx).app.share.open {
            root = root.child(self.share_dropdown(&model, cx));
        }

        if model.read(cx).context_menu.is_some() {
            root = root.child(self.token_menu(&model, cx));
        }
        // The Maps sheet's own layers sit over it in this order: the card's
        // menu under the pointer, then the rename and delete confirmations
        // that menu can open. They are appended after the sheets so a menu is
        // never clipped by the sheet that owns the card.
        if panel == Some(Panel::Library) {
            root = root
                .child(self.library_menu_layer(cx))
                .child(self.library_rename_layer(cx))
                .child(self.library_delete_layer(cx));
        }
        // The Notes sheet's tree menu, its rename form and its confirmation
        // sit over the sheet in that order, so a menu is never clipped by the
        // sheet that owns the row.
        if panel == Some(Panel::Notes) {
            root = root
                .child(self.notes_menu_layer(cx))
                .child(self.notes_rename_layer(cx))
                .child(self.notes_confirm_layer(cx));
        }
        // The Media sheet's row menu sits over the sheet it was opened from,
        // exactly as the tab's does. The shared layer dismisses on a press
        // outside it and stays inside the sheet's own edge when the keyboard
        // opens it.
        if panel == Some(Panel::Media) {
            root = root.child(
                self.media_menu_layer(crate::gpui_shell::home::media::MediaSurface::Sheet, cx),
            );
        }
        // The app's media window and the delete confirmation sit over the
        // sheets they were opened from; presenting is a different action and
        // the players' window keeps its own picture.
        root = root
            .child(self.media_viewer_layer(window, cx))
            .child(self.media_delete_layer(cx));
        root = root.child(self.toast_layer(cx));
        // Presses and releases are captured at the root so a stroke that
        // ends over chrome still ends: the panel's own handlers may consume
        // the bubble, but never the capture.
        let model = self.model.clone();
        let mut root = root.capture_any_mouse_down(move |event, _window, cx| {
            let modifiers = event.modifiers;
            let button = event.button;
            model.update(cx, |model, cx| {
                model.mouse_down(button, event.position, modifiers, cx)
            });
        });
        let model = self.model.clone();
        root = root.capture_any_mouse_up(move |event, _window, cx| {
            let button = event.button;
            model.update(cx, |model, cx| model.mouse_up(button, cx));
        });
        let model = self.model.clone();
        root = root.on_mouse_move(move |event, _window, cx| {
            let modifiers = event.modifiers;
            let pressed = event.pressed_button;
            model.update(cx, |model, cx| {
                model.mouse_move(event.position, pressed, modifiers, cx)
            });
        });
        let model = self.model.clone();
        root = root.on_scroll(move |event, _window, cx| {
            let delta = event.delta;
            model.update(cx, |model, cx| model.wheel(event.position, delta, cx));
        });
        // The keyboard goes to the focused element and its ancestors. A
        // focused text field is checked at event time; every other panel
        // lets the shell's key model see the key.
        let inputs = self.text_inputs(cx);
        let note_surface = self.note_surface.clone();
        let model = self.model.clone();
        root = root.on_key_down(move |event, window, cx| {
            let field_typing = inputs.iter().any(|input| {
                input
                    .read(cx)
                    .presentation()
                    .focus_handle()
                    .is_focused(window)
            });
            let note_typing = note_surface
                .as_ref()
                .is_some_and(|surface| surface.read(cx).typing(window, cx));
            // The first Escape belongs to the field being edited: it leaves
            // the field and nothing behind it closes. The note surface is
            // the exception, because its Escape has its own order (details,
            // then the editor, then the reader, then the list).
            if field_typing && !note_typing && event.keystroke.key.eq_ignore_ascii_case("escape") {
                window.blur(cx);
                cx.stop_propagation();
                return;
            }
            let typing = field_typing || note_typing;
            let event = event.clone();
            let pending = model.update(cx, |model, cx| {
                model.key(&event, typing, cx);
                model.app.take_notes_panel_open()
            });
            // Enter in the Notes panel asks for a note rather than opening
            // one inside the keyboard model; the window belongs to the shell.
            if let Some(index) = pending {
                let entity = model.clone();
                model.update(cx, |model, cx| {
                    match model.app.notes_panel_open_row(index) {
                        Ok((campaign, loaded)) => {
                            if let Err(error) = super::note_window::open_loaded_note_window(
                                cx, &entity, campaign, loaded,
                            ) {
                                model.app.notes_panel.error = Some(error);
                            }
                        }
                        Err(error) => model.app.notes_panel.error = Some(error),
                    }
                    cx.notify();
                });
            }
        });
        Self::floating_drag_root(root, &self.model, cx).into_any_element()
    }
}

impl DmView {
    /// The card that says a map is loading.
    ///
    /// A large map is decoded and its session parsed on a background
    /// thread; the window keeps drawing the screen it had, and this card
    /// keeps moving so the DM can see the application is alive. The new
    /// map replaces the old one in one step, never as a half-built
    /// picture.
    pub(crate) fn opening_overlay(&self, model: &Entity<Model>, cx: &App) -> AnyElement {
        let Some(opening) = model.read(cx).opening.as_ref() else {
            return div().into_any_element();
        };
        let name = opening
            .path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| opening.path.display().to_string());
        let elapsed = opening.requested.elapsed().as_secs_f32();
        let stage = opening.stage;
        let stage_index = stage.index();
        // The bar is the stages, not a smooth percentage. Each stage is one
        // segment, so it sits still while a long decode or the final upload
        // runs, and the label says which one.
        let mut segments = div().flex().gap(px(4.0)).w_full();
        for index in 0..LoadStage::COUNT {
            let reached = index <= stage_index;
            segments = segments.child(div().h(px(4.0)).w(px(53.0)).rounded_full().bg(if reached {
                cx.theme().primary
            } else {
                cx.theme().border
            }));
        }
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .w(px(380.0))
                    .p(px(22.0))
                    .rounded(px(12.0))
                    .bg(cx.theme().popover)
                    .border_1()
                    .border_color(cx.theme().border)
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .text_size(px(15.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(cx.theme().foreground)
                            .child(pw_i18n::t("load.opening_map")),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(cx.theme().muted_foreground)
                            .child(name),
                    )
                    .child(segments)
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .text_size(px(11.0))
                            .text_color(cx.theme().muted_foreground)
                            .child(format!(
                                "{} ({}/{})",
                                stage.label(),
                                stage_index + 1,
                                LoadStage::COUNT
                            ))
                            .child(format!("{elapsed:.1} s")),
                    ),
            )
            .into_any_element()
    }
}
