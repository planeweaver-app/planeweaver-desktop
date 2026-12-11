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
            title: Some(player_title.clone().into()),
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
    let title_for_open = player_title.clone();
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
    /// The presented picture and the revision it was decoded for. A new
    /// presentation decodes once; the same one is drawn from this table,
    /// animation frames included.
    presented: Option<(u64, Option<Arc<RenderImage>>)>,
    /// The running video decoder, when the presentation is a video.
    video: Option<crate::gpui_shell::video::VideoPlayer>,
    /// The newest decoded video frame, and the two before it so the atlas
    /// tile is not freed while a scene may still name it.
    video_image: Option<Arc<RenderImage>>,
    video_recent: VecDeque<Arc<RenderImage>>,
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
            "frame,stamp,width,height,work_ms,interval_ms,present_ms,drawn"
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
        width: u32,
        height: u32,
        work: Duration,
        present: Instant,
        drawn: bool,
    ) {
        use std::io::Write as _;
        self.frames += 1;
        let interval = self
            .previous
            .map(|previous| present.saturating_duration_since(previous));
        let _ = writeln!(
            self.out,
            "{},{},{},{},{:.3},{},{:.3},{}",
            self.frames,
            stamp,
            width,
            height,
            work.as_secs_f64() * 1000.0,
            interval
                .map(|value| format!("{:.3}", value.as_secs_f64() * 1000.0))
                .unwrap_or_else(|| "-1".to_string()),
            present.saturating_duration_since(self.start).as_secs_f64() * 1000.0,
            u8::from(drawn),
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
            presented: None,
            video: None,
            video_image: None,
            video_recent: VecDeque::new(),
            trace: PlayerTrace::from_env(),
            _observed: observed,
        }
    }
}

impl PlayerView {
    /// Keep the newest frame, and at most two previous ones, dropping the
    /// atlas tiles GPUI can no longer be drawing.
    fn set_video_image(&mut self, image: Arc<RenderImage>, window: &mut Window) {
        if let Some(previous) = self.video_image.replace(image) {
            self.video_recent.push_back(previous);
        }
        while self.video_recent.len() > IMAGE_KEEP {
            if let Some(old) = self.video_recent.pop_front() {
                let _ = window.drop_image(old);
            }
        }
    }

    /// Kill the decoder and release its frames.
    fn stop_video(&mut self, window: &mut Window) {
        self.video = None;
        if let Some(image) = self.video_image.take() {
            let _ = window.drop_image(image);
        }
        while let Some(image) = self.video_recent.pop_front() {
            let _ = window.drop_image(image);
        }
    }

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
        // Dropping the decoder kills its process; no window call is safe here.
        self.video = None;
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
            let revision = self.model.read(cx).app.presentation_revision();
            if presentation.kind == pw_store::media::MediaKind::Video {
                self.presented = None;
                // A new presentation, or the window's size, starts a new
                // decoder; the old process is killed before the new one
                // exists, so two videos never overlap.
                let same = self
                    .video
                    .as_ref()
                    .is_some_and(|video| video.revision() == revision)
                    && self
                        .video
                        .as_ref()
                        .is_some_and(|video| video.dimensions() == (width, height));
                if !same {
                    self.stop_video(window);
                    match crate::gpui_shell::video::VideoPlayer::start(
                        &presentation.path,
                        width,
                        height,
                        revision,
                    ) {
                        Ok(video) => self.video = Some(video),
                        Err(reason) => {
                            self.report_video_failure(&presentation.name, &reason, cx);
                        }
                    }
                }
                let mut ended = false;
                let state = self.video.as_mut().map(|video| video.poll());
                let frame = self.video.as_mut().and_then(|video| {
                    let dimensions = video.dimensions();
                    video.take_latest().map(|bytes| (bytes, dimensions))
                });
                match state {
                    Some(crate::gpui_shell::video::VideoState::Running) | None => {}
                    Some(crate::gpui_shell::video::VideoState::Ended) => ended = true,
                    Some(crate::gpui_shell::video::VideoState::Failed(reason)) => {
                        ended = true;
                        let name = presentation.name.clone();
                        self.stop_video(window);
                        self.report_video_failure(&name, &reason, cx);
                    }
                }
                if let Some((bytes, (frame_width, frame_height))) = frame {
                    if let Some(buffer) = ImageBuffer::<ImageRgba<u8>, Vec<u8>>::from_raw(
                        frame_width,
                        frame_height,
                        bytes,
                    ) {
                        let image = Arc::new(RenderImage::new(vec![Frame::new(buffer)]));
                        self.set_video_image(image, window);
                    }
                }
                let mut root = div().size_full().relative().bg(rgb(0x000000));
                if let Some(image) = self.video_image.clone() {
                    root = root.child(
                        img(ImageSource::Render(image))
                            .object_fit(ObjectFit::Fill)
                            .size_full(),
                    );
                }
                if !ended && self.video.is_some() {
                    window.request_animation_frame();
                }
                if let Some(trace) = self.trace.as_mut() {
                    trace.row(
                        revision,
                        width,
                        height,
                        started.elapsed(),
                        Instant::now(),
                        true,
                    );
                }
                return root.into_any_element();
            }
            self.stop_video(window);
            if self.presented.as_ref().map(|(shown, _)| *shown) != Some(revision) {
                let image = decode_presentation(&presentation.path, presentation.kind);
                if image.is_none() {
                    eprintln!(
                        "planeweaver: the presented picture {} could not be decoded",
                        presentation.path.display()
                    );
                }
                self.presented = Some((revision, image));
            }
            let mut root = div().size_full().relative().bg(rgb(0x000000));
            if let Some((_, Some(image))) = self.presented.as_ref() {
                let frames = image.frame_count();
                root = root.child(
                    img(ImageSource::Render(image.clone()))
                        .id("pw-player-presentation")
                        .object_fit(ObjectFit::Contain)
                        .size_full(),
                );
                if frames > 1 {
                    window.request_animation_frame();
                }
            }
            if let Some(trace) = self.trace.as_mut() {
                trace.row(
                    revision,
                    width,
                    height,
                    started.elapsed(),
                    Instant::now(),
                    true,
                );
            }
            return root.into_any_element();
        }
        self.presented = None;
        self.stop_video(window);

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
                width,
                height,
                started.elapsed(),
                Instant::now(),
                drew,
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
        // No focus, no listeners, no chrome: the players' window takes no
        // keyboard and no pointer.
        root.into_any_element()
    }
}

/// Decode a presented still or animated GIF into the BGRA frames GPUI draws.
///
/// A GIF keeps its frame delays, so gpui's image element animates it at the
/// pace the file asks for; a still is one frame. The bytes are swapped to
/// BGRA because that is the order the atlas expects, exactly as the map
/// library's previews are.
pub(crate) fn decode_presentation(
    path: &std::path::Path,
    kind: pw_store::media::MediaKind,
) -> Option<Arc<RenderImage>> {
    use pw_store::media::MediaKind;

    /// Swap an animation's frames to BGRA, keeping their own delays.
    fn animation_frames(
        frames: impl Iterator<Item = image::ImageResult<image::Frame>>,
    ) -> Option<Arc<RenderImage>> {
        let frames = frames
            .flatten()
            .map(|mut frame| {
                for pixel in frame.buffer_mut().pixels_mut() {
                    let [red, green, blue, alpha] = pixel.0;
                    pixel.0 = [blue, green, red, alpha];
                }
                frame
            })
            .collect::<Vec<_>>();
        (!frames.is_empty()).then(|| Arc::new(RenderImage::new(frames)))
    }

    if kind == MediaKind::Animation {
        let file = std::fs::File::open(path).ok()?;
        let decoder = image::codecs::gif::GifDecoder::new(std::io::BufReader::new(file)).ok()?;
        return animation_frames(image::AnimationDecoder::into_frames(decoder));
    }
    // A WebP may animate, and an animated one is imported unchanged like a
    // GIF. The scan cannot tell without decoding, so the presentation asks
    // the decoder; a still WebP falls through to the single-frame path.
    if path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("webp"))
    {
        let file = std::fs::File::open(path).ok()?;
        if let Ok(decoder) = image::codecs::webp::WebPDecoder::new(std::io::BufReader::new(file)) {
            if decoder.has_animation() {
                return animation_frames(image::AnimationDecoder::into_frames(decoder));
            }
        }
    }
    let image = image::open(path).ok()?.to_rgba8();
    let (width, height) = image.dimensions();
    let mut bgra = image.into_raw();
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let buffer = ImageBuffer::<ImageRgba<u8>, Vec<u8>>::from_raw(width, height, bgra)?;
    Some(Arc::new(RenderImage::new(vec![Frame::new(buffer)])))
}

#[cfg(test)]
mod presentation_tests {
    use super::decode_presentation;
    use pw_store::media::MediaKind;
    use std::path::PathBuf;

    /// A directory that cleans itself up.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "planeweaver-presentation-{}-{name}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn an_animated_gif_keeps_its_frames_and_a_still_is_one_frame() {
        let directory = TempDir::new("frames");
        let gif = directory.0.join("trap.gif");
        let file = std::fs::File::create(&gif).unwrap();
        let mut encoder = image::codecs::gif::GifEncoder::new(file);
        for index in 0..3 {
            let image = image::RgbaImage::from_pixel(6, 4, image::Rgba([index * 40, 20, 200, 255]));
            encoder
                .encode_frame(image::Frame::from_parts(
                    image,
                    0,
                    0,
                    image::Delay::from_numer_denom_ms(80, 1),
                ))
                .unwrap();
        }
        drop(encoder);
        let frames = decode_presentation(&gif, MediaKind::Animation).expect("the gif");
        assert_eq!(frames.frame_count(), 3, "the animation is not flattened");
        assert!(
            std::time::Duration::from(frames.delay(0)).as_millis() >= 70,
            "the frame's own delay survives"
        );

        let still = directory.0.join("altar.png");
        image::RgbaImage::from_pixel(2, 2, image::Rgba([200, 10, 30, 255]))
            .save(&still)
            .unwrap();
        let frames = decode_presentation(&still, MediaKind::Image).expect("the still");
        assert_eq!(frames.frame_count(), 1);
        let pixel = &frames.as_bytes(0).unwrap()[0..4];
        assert_eq!(
            pixel,
            &[30, 10, 200, 255],
            "a still arrives in the BGRA order the atlas expects"
        );
    }

    #[test]
    fn a_file_that_is_not_a_picture_is_none() {
        let directory = TempDir::new("broken");
        let broken = directory.0.join("broken.png");
        std::fs::write(&broken, b"not a picture").unwrap();
        assert!(decode_presentation(&broken, MediaKind::Image).is_none());
        assert!(decode_presentation(&broken, MediaKind::Animation).is_none());
    }
}
