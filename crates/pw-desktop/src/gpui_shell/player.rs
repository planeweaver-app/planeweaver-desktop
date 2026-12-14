//! The players' window: opening it, placing it and drawing it.

use super::*;

use pw_app::share::Placement as PolicyPlacement;

/// Open the players' window for a destination.
///
/// Both the startup path and the Share panel come here, so the picture and
/// the placement cannot depend on which one opened it. The window is the
/// players' picture: no chrome, the published fog and the map's
/// `PlayerView` with the window's own aspect.
pub(crate) fn open_player_window_now(
    app: &mut App,
    model: &Entity<Model>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    destination: PlayerDestination,
) -> Result<(), String> {
    // The start screen has no map to project and no Share panel to ask from;
    // every path that opens this window comes through here, so the rule has
    // one home.
    if model.read(app).app.is_home() {
        return Err(pw_i18n::t("share.player.start_screen").to_string());
    }
    // The players' copy is the published snapshot. A window opened after
    // startup has to rebuild it; the one that existed at startup already
    // did through `App::new`.
    let open_requested = Instant::now();
    model.update(app, |model, _| model.app.prepare_player_document());
    eprintln!(
        "planeweaver: player open: published copy ready in {:.1} ms",
        open_requested.elapsed().as_secs_f64() * 1000.0
    );
    let displays = app.displays();
    let (dm_title, dm_bounds) = {
        let model = model.read(app);
        let dm_title = model.app.title();
        let dm_bounds = model
            .dm_handle
            .and_then(|handle| handle.update(app, |_, window, _| window.bounds()).ok());
        (dm_title, dm_bounds)
    };
    let dm_display = dm_bounds.and_then(|bounds| {
        displays
            .iter()
            .find(|display| {
                let display = display.bounds();
                let centre = bounds.center();
                centre.x >= display.origin.x
                    && centre.x < display.origin.x + display.size.width
                    && centre.y >= display.origin.y
                    && centre.y < display.origin.y + display.size.height
            })
            .map(|display| display.id())
    });
    if std::env::var("PLANEWEAVER_GPUI_LOG_DISPLAYS").is_ok() {
        eprintln!(
            "planeweaver: GPUI displays {:?}, DM bounds {:?}, DM display {:?}",
            displays
                .iter()
                .map(|display| (display.id(), display.bounds()))
                .collect::<Vec<_>>(),
            dm_bounds,
            dm_display
        );
    }
    let preferred = match &destination {
        PlayerDestination::Output(name) => Some(name.clone()),
        _ => std::env::var("PLANEWEAVER_PLAYER_OUTPUT").ok(),
    };
    let requested = match &destination {
        PlayerDestination::Display(id) => displays
            .iter()
            .find(|display| u64::from(display.id()) == *id),
        _ => None,
    };
    let fallback = displays
        .iter()
        .find(|display| Some(display.id()) != dm_display)
        .or_else(|| displays.first());
    let mut display_notice = None;
    if matches!(destination, PlayerDestination::Display(_)) && requested.is_none() {
        display_notice = Some(pw_i18n::t("share.player.display_changed").to_string());
    }
    let Some(display) = requested.or(fallback) else {
        return Err(pw_i18n::t("share.player.no_display").to_string());
    };
    let display_bounds = display.bounds();
    let player_title = model.read(app).app.player_title();
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(display_bounds)),
        display_id: Some(display.id()),
        titlebar: Some(TitlebarOptions {
            title: Some(tagged(&player_title).into()),
            appears_transparent: false,
            ..Default::default()
        }),
        is_resizable: false,
        focus: false,
        app_id: Some("planeweaver".to_string()),
        icon: window_icon(),
        inactive_frame_interval: None,
        low_power_frame_interval: None,
        thermal_frame_interval: None,
        ..Default::default()
    };
    let title_for_open = tagged(&player_title);
    let model_for_view = model.clone();
    let device_for_view = device.clone();
    let queue_for_view = queue.clone();
    let opened = gpui_kit::open_window(options, app, move |window, cx| {
        window.set_window_title(&title_for_open);
        cx.new(|cx| {
            PlayerView::new(
                model_for_view.clone(),
                device_for_view.clone(),
                queue_for_view.clone(),
                open_requested,
                cx,
            )
        })
    })
    .map_err(|error| {
        pw_i18n::t_args("share.player.open_failed", &[("error", &error.to_string())])
    })?;
    let (handle, _) = opened;
    if model.read(app).share.cancel_open {
        // Stop was pressed while this window was being created. Close it
        // now rather than adopt a share the person already stopped.
        let _ = handle.update(app, |_, window, _| window.remove_window());
        model.update(app, |model, _| {
            model.share.opening_screen = false;
            model.share.cancel_open = false;
        });
        return Ok(());
    }
    let player_id = handle.window_id();
    let model_for_close = model.clone();
    let closed = app.on_window_closed(move |app, id| {
        if id == player_id {
            let model_for_close = model_for_close.clone();
            // The close can be delivered while the model is already being
            // updated (a Stop the shell initiated); defer the borrow.
            app.defer(move |app| {
                model_for_close.update(app, |model, cx| {
                    // A quick stop-and-reopen can deliver the old window's
                    // close after the new handle is installed; only clear the
                    // handle that is actually the one closing.
                    if model
                        .player_handle
                        .is_some_and(|handle| handle.window_id() == id)
                    {
                        model.player_handle = None;
                        model.app.set_sharing(false, None);
                        model.refresh_liveness(cx);
                        if model.last_logical.1 > 0.0 {
                            model.app.player_aspect = model.last_logical.0 / model.last_logical.1;
                        }
                        cx.notify();
                    }
                });
            });
        }
    });

    // The players' window lands where the compositor puts it. Only the
    // platforms whose policy says an IPC can place it are asked; the rest
    // open where the compositor decides and do not pretend otherwise.
    let placement = model.read(app).app.share.policy.placement;
    let target_label = preferred.clone().unwrap_or_else(|| {
        format!(
            "the display at {}x{}+{},{}",
            display_bounds.size.width,
            display_bounds.size.height,
            display_bounds.origin.x,
            display_bounds.origin.y
        )
    });
    let single_display = displays.len() <= 1;
    model.update(app, |model, cx| {
        model.player_handle = Some(handle);
        model._player_closed = Some(closed);
        model.share.opening_screen = false;
        model.app.set_sharing(true, display_notice);
        cx.notify();
    });
    if placement == PolicyPlacement::DisplayId && !single_display {
        fullscreen_display_id_player(app, handle);
    }
    if placement == PolicyPlacement::LiveIpc {
        spawn_player_placement(
            app,
            model.clone(),
            player_title,
            dm_title,
            preferred,
            target_label,
            single_display,
        );
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// The players' window

struct PlayerView {
    model: Entity<Model>,
    renderer: Renderer,
    /// The reusable BGRA target and readback buffer, like the DM window's.
    present: PresentPath,
    /// When the open was requested, for the first-frame log.
    opened: Instant,
    first_frame_logged: bool,
    image: Option<Arc<RenderImage>>,
    recent_images: VecDeque<Arc<RenderImage>>,
    frame_key: pw_app::PlayersFrameKey,
    /// The frame key and size the image was rendered for, so a redraw GPUI
    /// asks for with no new published or transient state reuses it instead
    /// of drawing the map and uploading it to the atlas again.
    rendered: Option<(pw_app::PlayersFrameKey, u32, u32)>,
    /// The map epoch the renderer's textures belong to, so a new map's pixels
    /// replace the previous map's instead of reusing its cached texture.
    map_epoch: u64,
    /// Whether the cached image has a ping ring in it. The frame after the
    /// last ping expires must be drawn once more to erase it.
    rendered_pings: bool,
    /// The presentation this window is drawing, and the decoders it owns.
    /// It is the same type the DM's preview draws, so the two windows cannot
    /// disagree about the angle, the letterbox or the sound.
    presentation: PresentationSurface,
    /// The players' window's own frame trace, when a run asked for one.
    trace: Option<PlayerTrace>,
    _observed: Subscription,
}

/// One line per players' frame: the picture size, what the render cost, and
/// the interval since the previous frame. Measurement scaffolding, like the
/// DM's trace, and off unless `PLANEWEAVER_GPUI_PLAYER_TRACE` names a file.
struct PlayerTrace {
    out: std::io::BufWriter<std::fs::File>,
    start: Instant,
    previous: Option<Instant>,
    frames: u64,
}

impl PlayerTrace {
    fn from_env() -> Option<Self> {
        let path = std::env::var("PLANEWEAVER_GPUI_PLAYER_TRACE").ok()?;
        let file = std::fs::File::create(&path).ok()?;
        let mut out = std::io::BufWriter::new(file);
        use std::io::Write as _;
        let _ = writeln!(
            out,
            "frame,stamp,width,height,work_ms,interval_ms,present_ms,drawn,drift_ms"
        );
        Some(Self {
            out,
            start: Instant::now(),
            previous: None,
            frames: 0,
        })
    }

    fn row(
        &mut self,
        stamp: u64,
        size: (u32, u32),
        work: Duration,
        present: Instant,
        drawn: bool,
        drift: Option<f64>,
    ) {
        use std::io::Write as _;
        self.frames += 1;
        let interval = self
            .previous
            .map(|previous| present.saturating_duration_since(previous));
        let _ = writeln!(
            self.out,
            "{},{},{},{},{:.3},{},{:.3},{},{}",
            self.frames,
            stamp,
            size.0,
            size.1,
            work.as_secs_f64() * 1000.0,
            interval
                .map(|value| format!("{:.3}", value.as_secs_f64() * 1000.0))
                .unwrap_or_else(|| "-1".to_string()),
            present.saturating_duration_since(self.start).as_secs_f64() * 1000.0,
            u8::from(drawn),
            drift
                .map(|value| format!("{value:.3}"))
                .unwrap_or_else(|| "-".to_string()),
        );
        self.previous = Some(present);
    }
}

impl PlayerView {
    fn new(
        model: Entity<Model>,
        device: wgpu::Device,
        queue: wgpu::Queue,
        opened: Instant,
        cx: &mut Context<Self>,
    ) -> Self {
        let observed = cx.observe(&model, |this, model, cx| {
            let key = model.read(cx).app.player_frame_key();
            if key != this.frame_key {
                this.frame_key = key;
                cx.notify();
            }
        });
        let frame_key = model.read(cx).app.player_frame_key();
        let map_epoch = model.read(cx).map_epoch;
        let shared = model.read(cx).shared_textures.clone();
        let renderer = Renderer::new(device, queue, wgpu::TextureFormat::Rgba8Unorm)
            .expect("a renderer")
            .with_shared_textures(shared);
        let present = PresentPath::new(&renderer);
        Self {
            model,
            renderer,
            present,
            opened,
            first_frame_logged: false,
            image: None,
            recent_images: VecDeque::new(),
            frame_key,
            rendered: None,
            map_epoch,
            rendered_pings: false,
            presentation: PresentationSurface::default(),
            trace: PlayerTrace::from_env(),
            _observed: observed,
        }
    }
}

impl PlayerView {
    /// Put the decoder's sentence in the Media sheet and return to the map,
    /// so a file that cannot play is never a black projector.
    fn report_video_failure(&mut self, name: &str, reason: &str, cx: &mut Context<Self>) {
        let message = pw_i18n::t_args(
            "media.error.decoder_failed",
            &[("name", name), ("reason", reason)],
        );
        self.model.update(cx, |model, cx| {
            model.app.media.error = Some(message);
            model.app.stop_presentation();
            cx.notify();
        });
    }
}

impl Drop for PlayerView {
    fn drop(&mut self) {
        // Dropping the decoder kills its process; GPUI's own tiles go with
        // the window, and no window call is safe here.
    }
}

impl Render for PlayerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport = window.viewport_size();
        let scale = window.scale_factor();
        let width = (viewport.width.as_f32() * scale).round().max(1.0) as u32;
        let height = (viewport.height.as_f32() * scale).round().max(1.0) as u32;
        // A new map is a new texture; the renderer's cache still holds the
        // previous map's until it is rebuilt.
        let epoch = self.model.read(cx).map_epoch;
        if epoch != self.map_epoch {
            self.map_epoch = epoch;
            let (device, queue) = {
                let renderer = &self.renderer;
                (renderer.device().clone(), renderer.queue().clone())
            };
            let shared = self.model.read(cx).shared_textures.clone();
            self.renderer = Renderer::new(device, queue, wgpu::TextureFormat::Rgba8Unorm)
                .expect("a renderer")
                .with_shared_textures(shared);
            self.present = PresentPath::new(&self.renderer);
            self.image = None;
            self.recent_images.clear();
            self.rendered = None;
        }
        let started = Instant::now();
        let frame_key = self.model.read(cx).app.player_frame_key();
        self.frame_key = frame_key;

        // A presented picture is the whole window: the players see it, not
        // the map. The decode happens once per presentation; the window then
        // draws the cached frames, and GPUI advances a GIF's frames itself.
        let presentation = self.model.read(cx).app.presented_frame().cloned();
        if let Some(presentation) = presentation {
            let (revision, muted, volume) = {
                let app = &self.model.read(cx).app;
                (
                    app.presentation_revision(),
                    app.presentation_muted(),
                    app.presentation_volume(),
                )
            };
            // The players' window is the presentation's window: when it
            // exists it owns the sound, and the DM's preview is silent.
            let drawn = self.presentation.draw(
                &presentation,
                revision,
                (width, height),
                Sound {
                    muted,
                    volume,
                    with_audio: true,
                },
                window,
            );
            let mut root = div().size_full().relative().bg(rgb(0x000000));
            let mut animated = false;
            match drawn {
                Drawn::Image {
                    image,
                    animated: more,
                } => {
                    animated = more;
                    root = root.child(
                        img(ImageSource::Render(image))
                            .id("pw-player-presentation")
                            .object_fit(ObjectFit::Fill)
                            .size_full(),
                    );
                }
                Drawn::Waiting { running } => animated = running,
                Drawn::Failed(reason) => {
                    let name = presentation.name.clone();
                    self.presentation.release(window);
                    self.report_video_failure(&name, &reason, cx);
                }
            }
            if let Some(reason) = self.presentation.take_sound_error() {
                self.model.update(cx, |model, cx| {
                    model.app.presentation_audio_error = Some(reason);
                    cx.notify();
                });
            }
            if animated {
                window.request_animation_frame();
            }
            if let Some(trace) = self.trace.as_mut() {
                let drift = self.presentation.drift_ms();
                trace.row(
                    revision,
                    (width, height),
                    started.elapsed(),
                    Instant::now(),
                    true,
                    drift,
                );
            }
            // The players' window has no chrome, so the picture itself is
            // its drag area. The compositor does the move; this window still
            // takes no keyboard and no other pointer gesture.
            root = root
                .window_control_area(WindowControlArea::Drag)
                .on_mouse_down(MouseButton::Left, |_, window, _| {
                    window.start_window_move();
                });
            return root.into_any_element();
        }
        self.presentation.release(window);

        let now = Instant::now();
        let pings = self.model.read(cx).app.pings(now);
        let measure = self.model.read(cx).app.shared_measurement();
        // A ping is an animation: its ring grows and fades every frame, so
        // the cached image cannot stand in for the new one until it expires.
        let animating = !pings.is_empty();

        let mut drew = false;
        let cached = self.image.is_some()
            && self.rendered == Some((frame_key, width, height))
            && !animating
            && !self.rendered_pings;
        if !cached {
            let image = {
                self.model.update(cx, |model, cx| {
                    let aspect = width as f32 / height.max(1) as f32;
                    if (model.app.player_aspect - aspect).abs() > 1e-4 {
                        model.app.player_aspect = aspect;
                        // The DM's viewport rectangle has the players' shape.
                        cx.notify();
                    }
                });
                let model = self.model.read(cx);
                let camera = model.app.player_camera(width as f32, height as f32);
                let projection =
                    crate::player_projection(&camera, width as f32, height as f32, scale);
                // Always the players' view: an opaque fog is why this window
                // exists, and the DM's half-opacity is never shown here.
                let accent = super::chrome::token_color_from_hsla(cx.theme().primary);
                let viewer = Viewer::new(ViewOptions {
                    player_view: true,
                    ..Default::default()
                })
                .with_pings(pings)
                .with_ping_style(
                    pw_viewer::Rgba::from(model.app.ping_color(accent)),
                    model.app.ping_thickness(),
                )
                .with_measure(measure);
                let list = viewer.build(&model.app.player_document, &projection);
                let mut assets = model.app.assets();
                match self
                    .present
                    .pixels(&mut self.renderer, &list, width, height, &mut assets)
                {
                    Ok((pixels, _cost)) => {
                        let buffer =
                            ImageBuffer::<ImageRgba<u8>, Vec<u8>>::from_raw(width, height, pixels)
                                .expect("one pixel per texel");
                        Some(Arc::new(RenderImage::new(vec![Frame::new(buffer)])))
                    }
                    Err(error) => {
                        eprintln!("planeweaver: the players' GPUI frame: {error}");
                        None
                    }
                }
            };
            if let Some(image) = image {
                if !self.first_frame_logged {
                    self.first_frame_logged = true;
                    eprintln!(
                        "planeweaver: player open: first frame after {:.1} ms \
                         (render {:.1} ms)",
                        self.opened.elapsed().as_secs_f64() * 1000.0,
                        started.elapsed().as_secs_f64() * 1000.0
                    );
                }
                while self.recent_images.len() >= IMAGE_KEEP {
                    if let Some(old) = self.recent_images.pop_front() {
                        let _ = window.drop_image(old);
                    }
                }
                self.image = Some(image.clone());
                self.recent_images.push_back(image);
                self.rendered = Some((frame_key, width, height));
                self.rendered_pings = animating;
                drew = true;
                self.model.update(cx, |model, _| {
                    model.app.player_document.fog.clear_dirty();
                });
            }
        }
        if let Some(trace) = self.trace.as_mut() {
            trace.row(
                frame_key.published ^ frame_key.transient,
                (width, height),
                started.elapsed(),
                Instant::now(),
                drew,
                self.presentation.drift_ms(),
            );
        }

        let mut root = div().size_full().relative().bg(rgb(0x000000));
        if let Some(image) = self.image.clone() {
            root = root.child(
                img(ImageSource::Render(image))
                    .object_fit(ObjectFit::Fill)
                    .size_full(),
            );
        }
        // A ping is the one thing in this window that moves on its own. Ask
        // for the next frame until every ring has expired; an idle window
        // still presents zero frames.
        if animating {
            window.request_animation_frame();
        }
        // No focus and no chrome: the players' window takes no keyboard. Its
        // one pointer gesture is the drag that moves the window itself.
        root = root
            .window_control_area(WindowControlArea::Drag)
            .on_mouse_down(MouseButton::Left, |_, window, _| {
                window.start_window_move();
            });
        root.into_any_element()
    }
}
