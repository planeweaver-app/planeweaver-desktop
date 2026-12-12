//! The app's own media window: a still fitted or zoomed inside it, a GIF at
//! its own delays, and a video the DM plays without touching the players'
//! window.
//!
//! It is a floating card over the app, with the note window's chrome: a title
//! bar, a maximize/restore control and a close control. Playing here is not
//! presenting. The players' picture stays whatever the Media sheet last handed
//! it; opening the window presents nothing, and closing it stops nothing.
//! A video decoder is the same trimmed runner the players' window uses, but
//! its process belongs to this window: closing it, pressing Stop, leaving the
//! surface or deleting the item drops it, and the child is killed before the
//! next frame.
//!
//! A still fits its frame by default, reaches 1:1 with one press, zooms with
//! the wheel or the pair of buttons up to a stated limit, and pans by dragging
//! when it is larger than the frame. Zoom and pan are view state in
//! [`pw_app::MediaViewer`], so maximizing the window changes the frame and not
//! the picture's scale.
//!
//! The layer also owns the delete confirmation. It is one panel on both
//! surfaces (the start screen's Media tab and the editor's Media sheet), so
//! the sentence naming the item cannot differ between them.

use super::*;
use crate::gpui_shell::home::modal::modal_frame;
use crate::gpui_shell::video::{VideoPlayer, VideoState};
use pw_store::media::MediaKind;

/// One item's playback state in the DM window.
pub(crate) struct MediaPlay {
    relative: String,
    generation: u64,
    width: u32,
    height: u32,
    /// The running decoder, for a video. Dropping it kills the process.
    video: Option<VideoPlayer>,
    /// The still or the animation's frames.
    image: Option<Arc<RenderImage>>,
    /// The last two frames, so GPUI's atlas is never asked to free a tile a
    /// cached scene still names.
    recent: VecDeque<Arc<RenderImage>>,
    /// How many video frames have arrived, for the proof log.
    frames: u64,
    ended: bool,
    error: Option<String>,
    /// When playback started, and how long it was paused before now.
    started: Instant,
    paused_total: Duration,
    paused_at: Option<Instant>,
    /// When the video reached its end, so the readout stops there.
    ended_at: Option<Instant>,
    was_paused: bool,
    /// The timed proof has already stopped this playback once.
    probe_stopped: bool,
}

impl MediaPlay {
    fn new(relative: &str, generation: u64, width: u32, height: u32) -> Self {
        Self {
            relative: relative.to_string(),
            generation,
            width: width.max(2),
            height: height.max(2),
            video: None,
            image: None,
            recent: VecDeque::new(),
            frames: 0,
            ended: false,
            error: None,
            started: Instant::now(),
            paused_total: Duration::ZERO,
            paused_at: None,
            ended_at: None,
            was_paused: false,
            probe_stopped: false,
        }
    }

    /// Whether this playback belongs to the viewer's current item and run.
    fn matches(&self, relative: &str, generation: u64, width: u32, height: u32) -> bool {
        self.relative == relative
            && self.generation == generation
            && (self.width, self.height) == (width.max(2), height.max(2))
    }

    /// Account for a pause or a resume exactly once.
    fn sync_pause(&mut self, paused: bool) {
        if paused == self.was_paused {
            return;
        }
        if paused {
            self.paused_at = Some(Instant::now());
        } else if let Some(at) = self.paused_at.take() {
            self.paused_total += at.elapsed();
        }
        self.was_paused = paused;
    }

    /// The time played so far, with the paused spans left out.
    fn elapsed(&self) -> Duration {
        let now = self
            .ended_at
            .or(self.paused_at)
            .unwrap_or_else(Instant::now);
        now.saturating_duration_since(self.started)
            .saturating_sub(self.paused_total)
    }

    fn keep(&mut self, image: Arc<RenderImage>, window: &mut Window) {
        if let Some(previous) = self.image.replace(image) {
            self.recent.push_back(previous);
        }
        while self.recent.len() > 3 {
            if let Some(old) = self.recent.pop_front() {
                let _ = window.drop_image(old);
            }
        }
    }
}

impl Drop for MediaPlay {
    fn drop(&mut self) {
        // VideoPlayer's own Drop kills and reaps the decoder; doing it here
        // makes the intent visible at the layer that owns the process.
        self.video = None;
    }
}

/// Minutes and seconds, for the viewer's readout.
fn media_clock(elapsed: Duration) -> String {
    let seconds = elapsed.as_secs();
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// The media window's width at the design size.
pub(crate) const MEDIA_WINDOW_WIDTH: f32 = 860.0;

/// The media window's height at the design size.
pub(crate) const MEDIA_WINDOW_HEIGHT: f32 = 560.0;

/// The window's title bar, the same 40 points the note window uses.
pub(crate) const MEDIA_WINDOW_TITLE: f32 = 40.0;

/// The size the app's own content occupies, which is where the card's
/// coordinates are measured from.
///
/// The viewport is the window's surface. On Wayland a client-decorated window
/// carries the 20-point shadow band on each edge that is not tiled, and
/// gpui-component zeroes that side's padding when the compositor has tiled it.
/// The band is therefore per side: a floating window has all four, a column
/// tiled against both screens has none horizontally, and a maximized window
/// has none at all, where the surface is the content.
///
/// Subtracting one inset from every side is right for a floating window and
/// wrong for a tiled one: a maximized 1040 × 660 surface is 1040 × 660 of
/// content, not 1000 × 620, so the card came out forty points small and its
/// bottom-right frame sat off the surface. The crate's per-side number is the
/// padding the window wrapper actually applies, so it is the one measured here.
pub(crate) fn media_content_size(window: &Window) -> (f32, f32) {
    let viewport = window.viewport_size();
    media_content_from_surface(
        viewport.width.as_f32(),
        viewport.height.as_f32(),
        gpui_kit::component::window_paddings(window),
    )
}

/// The content size of a window surface, with each edge's own decoration band
/// removed. A tiled edge carries no band.
pub(crate) fn media_content_from_surface(
    width: f32,
    height: f32,
    pad: Edges<Pixels>,
) -> (f32, f32) {
    (
        (width - pad.left.as_f32() - pad.right.as_f32()).max(1.0),
        (height - pad.top.as_f32() - pad.bottom.as_f32()).max(1.0),
    )
}

/// The window's footer: the controls, 12 points above and below a 32 point
/// row plus its 1 px top border.
pub(crate) const MEDIA_WINDOW_FOOTER: f32 = 57.0;

/// The floating media window's rectangle inside an app window.
///
/// It is 860 × 560, centred, with at least 48 points of the app window visible
/// around it on each axis; a smaller window shrinks it rather than letting it
/// hang off the edge. Maximized it is the app window exactly. The number is
/// the window's, not the picture's: the picture fits inside what is left
/// after the title bar and the footer.
pub(crate) fn media_window_rect(width: f32, height: f32, maximized: bool) -> (f32, f32, f32, f32) {
    if maximized {
        return (0.0, 0.0, width, height);
    }
    let panel_width = MEDIA_WINDOW_WIDTH.min((width - 96.0).max(360.0));
    let panel_height = MEDIA_WINDOW_HEIGHT.min((height - 96.0).max(240.0));
    let left = ((width - panel_width) / 2.0).max(0.0);
    let top = ((height - panel_height) / 2.0).max(0.0);
    (left, top, panel_width, panel_height)
}

/// The picture's frame inside the window: everything but the 1 px border,
/// the title bar and the footer.
pub(crate) fn media_window_frame(width: f32, height: f32) -> (f32, f32) {
    (
        (width - 2.0).max(1.0),
        (height - 2.0 - MEDIA_WINDOW_TITLE - MEDIA_WINDOW_FOOTER).max(1.0),
    )
}

impl DmView {
    /// The app's media window: a floating card over the surface the DM opened
    /// the item on.
    ///
    /// The note window is the model: a title bar with the item's name, a
    /// maximize/restore control and a close control, floating over the app
    /// rather than taking it over. A still fills the frame, fits it by
    /// default, and zooms and pans inside it; a video and an animation keep
    /// the same play, stop and time controls they had in the old layer.
    ///
    /// The window is not the players' presentation. Opening it presents
    /// nothing, closing it stops nothing, and maximizing it changes no
    /// picture but this one.
    pub(crate) fn media_viewer_layer(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(viewer) = self.model.read(cx).app.media_viewer().cloned() else {
            self.media_play = None;
            self.media_maximized = false;
            self.media_position = None;
            self.floating_drag = None;
            return div().into_any_element();
        };
        let theme = cx.theme().clone();
        let (content_width, content_height) = media_content_size(window);
        let (base_left, base_top, width, height) =
            media_window_rect(content_width, content_height, self.media_maximized);
        // A dragged window keeps the origin it was left at, clamped into the
        // app window; a maximized one owns the whole surface and ignores it.
        let (left, top) = if self.media_maximized {
            (base_left, base_top)
        } else {
            crate::gpui_shell::floating::clamp_origin(
                self.media_position.unwrap_or((base_left, base_top)),
                (width, height),
                (content_width, content_height),
            )
        };
        // The card's coordinates are relative to the root, which is laid out
        // inside the decoration padding; the pointer arrives in surface
        // coordinates. This is the offset between the two.
        let pad = gpui_kit::component::window_paddings(window);
        let (frame_width, frame_height) = media_window_frame(width, height);
        let scale = window.scale_factor();
        let decode_width = (frame_width * scale).round().max(2.0) as u32;
        let decode_height = (frame_height * scale).round().max(2.0) as u32;

        let fresh = !self.media_play.as_ref().is_some_and(|play| {
            play.matches(
                &viewer.relative,
                viewer.generation,
                decode_width,
                decode_height,
            )
        });
        if fresh {
            self.media_play = Some(MediaPlay::new(
                &viewer.relative,
                viewer.generation,
                decode_width,
                decode_height,
            ));
            match viewer.kind {
                MediaKind::Video => {
                    let play = self.media_play.as_mut().expect("just created");
                    // The window never turns the picture and never makes a
                    // sound: those belong to a presentation.
                    match VideoPlayer::start(&viewer.path, decode_width, decode_height, 0.0, None) {
                        Ok(video) => play.video = Some(video),
                        Err(reason) => {
                            play.error = Some(pw_i18n::t_args(
                                "media.error.decoder_failed",
                                &[("name", &viewer.name), ("reason", &reason)],
                            ));
                            play.ended = true;
                        }
                    }
                }
                MediaKind::Image | MediaKind::Animation => {
                    let image = decode_presentation(&viewer.path, viewer.kind, (0, 0), 0.0);
                    let play = self.media_play.as_mut().expect("just created");
                    if image.is_none() {
                        play.error = Some(pw_i18n::t_args(
                            "media.error.unreadable",
                            &[
                                ("name", &viewer.name),
                                ("error", "the picture could not be decoded"),
                            ],
                        ));
                        play.ended = true;
                    }
                    play.image = image;
                }
            }
        }

        let play = self.media_play.as_mut().expect("the viewer has a playback");
        play.sync_pause(viewer.paused);
        if viewer.kind == MediaKind::Video && !viewer.paused && !play.ended {
            let mut frame = None;
            let mut ended = false;
            if let Some(video) = play.video.as_mut() {
                match video.poll() {
                    VideoState::Running => {}
                    VideoState::Ended => ended = true,
                    VideoState::Failed(reason) => {
                        play.error = Some(pw_i18n::t_args(
                            "media.error.decoder_failed",
                            &[("name", &viewer.name), ("reason", &reason)],
                        ));
                        ended = true;
                    }
                }
                let dimensions = video.dimensions();
                if let Some(decoded) = video.take_due() {
                    frame = ImageBuffer::<ImageRgba<u8>, Vec<u8>>::from_raw(
                        dimensions.0,
                        dimensions.1,
                        decoded.bytes,
                    )
                    .map(|buffer| Arc::new(RenderImage::new(vec![Frame::new(buffer)])));
                }
                if ended {
                    // A finished or failed decoder is reaped now; only its
                    // last frame stays on screen.
                    play.video = None;
                }
            }
            if let Some(image) = frame {
                play.frames += 1;
                play.keep(image, window);
            }
            if ended && play.ended_at.is_none() {
                play.ended_at = Some(Instant::now());
            }
            play.ended |= ended;
        }

        // The proof hook: stop a playing video after a fixed time so a
        // script can show that the decoder process is gone. Off unless set.
        let mut probe_stop = false;
        if !play.probe_stopped && !viewer.paused && viewer.kind == MediaKind::Video {
            if let Some(millis) = std::env::var("PLANEWEAVER_GPUI_MEDIA_STOP_MS")
                .ok()
                .and_then(|value| value.parse::<u64>().ok())
            {
                if play.elapsed() >= Duration::from_millis(millis) {
                    play.probe_stopped = true;
                    let pid = play.video.as_ref().map(VideoPlayer::pid);
                    eprintln!(
                        "planeweaver: media probe: stop after {} frames, {:.2}s, decoder {:?}",
                        play.frames,
                        play.elapsed().as_secs_f64(),
                        pid
                    );
                    probe_stop = true;
                }
            }
        }
        let paused = viewer.paused;
        let ended = play.ended;
        let frames = play.frames;
        let error = play.error.clone();
        let elapsed = play.elapsed();
        let image = play.image.clone();
        let animation_frames = image.as_ref().map(|image| image.frame_count()).unwrap_or(0);
        let has_video = viewer.kind == MediaKind::Video;
        let is_still = viewer.kind == MediaKind::Image;
        let kind_icon = match viewer.kind {
            MediaKind::Image => "icons/image.svg",
            MediaKind::Animation => "icons/image-play.svg",
            MediaKind::Video => "icons/film.svg",
        };
        let kind_word = match viewer.kind {
            MediaKind::Image => pw_i18n::t("media.kind.image"),
            MediaKind::Animation => pw_i18n::t("media.kind.animation"),
            MediaKind::Video => pw_i18n::t("media.kind.video"),
        };

        // The still's own pixels, when it decoded. `RenderImage::size` is in
        // the file's pixels and the decode kept the file's scale of one.
        let image_size = image
            .as_ref()
            .map(|image| {
                let size = image.size(0);
                (size.width.0 as f32, size.height.0 as f32)
            })
            .filter(|(width, height)| *width > 0.0 && *height > 0.0)
            .unwrap_or((frame_width, frame_height));
        let frame = (frame_width, frame_height);
        let zoom = viewer.viewport;
        let display = zoom.display(image_size, frame);
        let pan = zoom.clamped_pan(image_size, frame);
        let percent = zoom.percent(image_size, frame);
        let zoom_label =
            pw_i18n::t_args("media.zoom.percent", &[("percent", &percent.to_string())]);

        let mut footer = div()
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(8.0))
            .px(px(16.0))
            .py(px(12.0))
            .h(px(MEDIA_WINDOW_FOOTER))
            .border_t_1()
            .border_color(theme.border);
        if is_still {
            let out_model = self.model.clone();
            let out_label = pw_i18n::t("media.zoom.out");
            footer = footer.child(
                Button::new("pw-media-zoom-out")
                    .ghost()
                    .h(px(32.0))
                    .icon(
                        Icon::default()
                            .path("icons/zoom-out.svg")
                            .w(px(15.0))
                            .h(px(15.0)),
                    )
                    .tooltip(out_label)
                    .accessibility_label(out_label)
                    .on_click(move |_, _, cx| {
                        out_model.update(cx, |model, cx| {
                            model.app.media_zoom_out(image_size, frame);
                            cx.notify();
                        });
                    }),
            );
            footer = footer.child(
                div()
                    .debug_selector(|| "pw-media-zoom-level".into())
                    .min_w(px(52.0))
                    .text_center()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.foreground)
                    .child(zoom_label),
            );
            let in_model = self.model.clone();
            let in_label = pw_i18n::t("media.zoom.in");
            footer = footer.child(
                Button::new("pw-media-zoom-in")
                    .ghost()
                    .h(px(32.0))
                    .icon(
                        Icon::default()
                            .path("icons/zoom-in.svg")
                            .w(px(15.0))
                            .h(px(15.0)),
                    )
                    .tooltip(in_label)
                    .accessibility_label(in_label)
                    .on_click(move |_, _, cx| {
                        in_model.update(cx, |model, cx| {
                            model.app.media_zoom_in(image_size, frame);
                            cx.notify();
                        });
                    }),
            );
            footer = footer.child(
                div()
                    .w(px(1.0))
                    .h(px(20.0))
                    .bg(theme.border)
                    .flex_shrink_0(),
            );
            let actual_model = self.model.clone();
            let actual_label = pw_i18n::t("media.zoom.actual");
            footer = footer.child(
                Button::new("pw-media-zoom-actual")
                    .ghost()
                    .h(px(32.0))
                    .label("1:1")
                    .tooltip(actual_label)
                    .accessibility_label(actual_label)
                    .on_click(move |_, _, cx| {
                        actual_model.update(cx, |model, cx| {
                            model.app.media_zoom_actual(image_size, frame);
                            cx.notify();
                        });
                    }),
            );
            let fit_model = self.model.clone();
            let fit_label = pw_i18n::t("media.zoom.fit");
            let fit_tooltip = pw_i18n::t("media.zoom.fit.tooltip");
            footer = footer.child(
                Button::new("pw-media-zoom-fit")
                    .outline()
                    .h(px(32.0))
                    .icon(
                        Icon::default()
                            .path("icons/expand.svg")
                            .w(px(14.0))
                            .h(px(14.0)),
                    )
                    .label(fit_label)
                    .tooltip(fit_tooltip)
                    .accessibility_label(fit_label)
                    .on_click(move |_, _, cx| {
                        fit_model.update(cx, |model, cx| {
                            model.app.media_zoom_fit();
                            cx.notify();
                        });
                    }),
            );
        } else {
            if has_video || viewer.kind == MediaKind::Animation {
                let control_model = self.model.clone();
                let control_label = if ended {
                    pw_i18n::t("media.viewer.replay")
                } else if paused {
                    pw_i18n::t("media.viewer.play")
                } else {
                    pw_i18n::t("media.viewer.pause")
                };
                let control_icon = if paused || ended {
                    "icons/play.svg"
                } else {
                    "icons/pause.svg"
                };
                footer = footer.child(
                    Button::new("pw-media-viewer-play")
                        .outline()
                        .h(px(32.0))
                        .icon(Icon::default().path(control_icon).w(px(15.0)).h(px(15.0)))
                        .label(control_label)
                        .accessibility_label(control_label)
                        .on_click(move |_, _, cx| {
                            control_model.update(cx, |model, cx| {
                                if ended {
                                    model.app.media_restart_viewer();
                                } else {
                                    model.app.media_toggle_pause();
                                }
                                cx.notify();
                            });
                        }),
                );
                let stop_model = self.model.clone();
                footer = footer.child(
                    Button::new("pw-media-viewer-stop")
                        .outline()
                        .h(px(32.0))
                        .icon(
                            Icon::default()
                                .path("icons/square.svg")
                                .w(px(14.0))
                                .h(px(14.0)),
                        )
                        .label(pw_i18n::t("media.viewer.stop"))
                        .tooltip(pw_i18n::t("media.viewer.stop.tooltip"))
                        .accessibility_label(pw_i18n::t("media.viewer.stop"))
                        .on_click(move |_, _, cx| {
                            stop_model.update(cx, |model, cx| {
                                model.app.media_close_viewer();
                                cx.notify();
                            });
                        }),
                );
            }
            if has_video {
                footer = footer.child(
                    div()
                        .debug_selector(|| "pw-media-viewer-time".into())
                        .text_size(px(12.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.muted_foreground)
                        .child(pw_i18n::t_args(
                            "media.viewer.time",
                            &[("time", &media_clock(elapsed))],
                        )),
                );
            }
        }
        footer = footer.child(div().flex_1());

        let mut body = div()
            .flex_shrink_0()
            .relative()
            .w_full()
            .h(px(frame_height))
            .overflow_hidden()
            .bg(rgb(0x0b0b0d));
        if let Some(error) = error {
            body = body.child(
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .p(px(20.0))
                    .child(
                        div()
                            .max_w(px(560.0))
                            .text_size(px(14.0))
                            .text_color(rgb(0xff9a9a))
                            .child(error),
                    ),
            );
        } else if let Some(image) = image {
            if is_still {
                // The picture's own rectangle, moved by the pan. The frame
                // clips it, so a zoomed picture never paints over the title
                // bar, the footer or the app behind the window.
                let picture_left = (frame_width - display.0) * 0.5 + pan.0;
                let picture_top = (frame_height - display.1) * 0.5 + pan.1;
                let wheel_model = self.model.clone();
                let down_model = self.model.clone();
                let move_model = self.model.clone();
                let up_model = self.model.clone();
                let content_origin = (
                    pad.left.as_f32() + left + 1.0,
                    pad.top.as_f32() + top + 1.0 + MEDIA_WINDOW_TITLE,
                );
                body = body.child(
                    div()
                        .size_full()
                        .relative()
                        .overflow_hidden()
                        .on_scroll(move |event, _, cx| {
                            let steps = match event.delta {
                                ScrollDelta::Lines(point) => point.y,
                                ScrollDelta::Pixels(point) => point.y.as_f32() / 50.0,
                            };
                            if steps == 0.0 {
                                return;
                            }
                            let cursor = (
                                event.position.x.as_f32() - content_origin.0,
                                event.position.y.as_f32() - content_origin.1,
                            );
                            wheel_model.update(cx, |model, cx| {
                                model.app.media_zoom_wheel(
                                    steps,
                                    cursor,
                                    image_size,
                                    (frame_width, frame_height),
                                );
                                cx.notify();
                            });
                            cx.stop_propagation();
                        })
                        .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                            let at = (
                                event.position.x.as_f32() - content_origin.0,
                                event.position.y.as_f32() - content_origin.1,
                            );
                            down_model.update(cx, |model, cx| {
                                model.app.media_pan_start(at);
                                cx.notify();
                            });
                            cx.stop_propagation();
                        })
                        .on_mouse_move(move |event, _, cx| {
                            if event.pressed_button != Some(MouseButton::Left) {
                                return;
                            }
                            let at = (
                                event.position.x.as_f32() - content_origin.0,
                                event.position.y.as_f32() - content_origin.1,
                            );
                            move_model.update(cx, |model, cx| {
                                model
                                    .app
                                    .media_pan_to(at, image_size, (frame_width, frame_height));
                                cx.notify();
                            });
                            cx.stop_propagation();
                        })
                        .on_mouse_up(MouseButton::Left, move |_, _, cx| {
                            up_model.update(cx, |model, cx| {
                                model.app.media_pan_end();
                                cx.notify();
                            });
                            cx.stop_propagation();
                        })
                        .child(
                            div()
                                .absolute()
                                .left(px(picture_left))
                                .top(px(picture_top))
                                .w(px(display.0))
                                .h(px(display.1))
                                .child(
                                    img(ImageSource::Render(image))
                                        .id("pw-media-viewer-image")
                                        .size_full()
                                        .object_fit(ObjectFit::Contain),
                                ),
                        ),
                );
            } else {
                body = body.child(
                    img(ImageSource::Render(image))
                        .id("pw-media-viewer-image")
                        .object_fit(ObjectFit::Contain)
                        .size_full(),
                );
            }
        } else {
            body = body.child(
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(13.0))
                    .text_color(rgb(0xb8b8b8))
                    .child(pw_i18n::t("media.viewer.loading")),
            );
        }

        // Keep the picture moving only while it is moving: a paused video or
        // a still asks for no further frame, so an idle window costs nothing.
        let animating = !paused && (animation_frames > 1 || (has_video && !ended));
        if animating {
            window.request_animation_frame();
        }
        if std::env::var("PLANEWEAVER_GPUI_MEDIA_LOG").is_ok() && (has_video || ended) {
            eprintln!(
                "planeweaver: media viewer {} {} frame {frames} at {:.1}s{}",
                viewer.name,
                if paused { "paused" } else { "playing" },
                elapsed.as_secs_f64(),
                if ended { " (ended)" } else { "" }
            );
        }

        if probe_stop {
            self.media_play = None;
            self.model.update(cx, |model, cx| {
                model.app.media_close_viewer();
                cx.notify();
            });
        }

        let view_entity = cx.entity();
        let drag_view = view_entity.clone();
        let maximize_icon = if self.media_maximized {
            "icons/minimize-2.svg"
        } else {
            "icons/maximize-2.svg"
        };
        let maximize_label = if self.media_maximized {
            pw_i18n::t("media.window.restore")
        } else {
            pw_i18n::t("media.window.maximize")
        };
        let close_label = pw_i18n::t("media.viewer.close");
        let title_bar = div()
            .h(px(MEDIA_WINDOW_TITLE))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(9.0))
            .px(px(12.0))
            .border_b_1()
            .border_color(theme.border)
            .child(
                // The kind icon and the item's name drag the window. The
                // controls to their right keep their own presses.
                div()
                    .id("pw-media-window-drag")
                    .debug_selector(|| "pw-media-window-drag".into())
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(9.0))
                    .child(
                        Icon::default()
                            .path(kind_icon)
                            .w(px(15.0))
                            .h(px(15.0))
                            .text_color(theme.muted_foreground),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(1.0))
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.foreground)
                                    .truncate()
                                    .child(viewer.name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .text_color(theme.muted_foreground)
                                    .child(kind_word),
                            ),
                    )
                    .on_mouse_down(MouseButton::Left, {
                        let drag_view = drag_view.clone();
                        move |event, _, cx| {
                            let pointer = (event.position.x.as_f32(), event.position.y.as_f32());
                            let origin = (left, top);
                            drag_view.update(cx, |view, _cx| {
                                view.begin_floating_drag(
                                    crate::gpui_shell::floating::FloatingCard::Media,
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
            .child(
                Button::new("pw-media-window-maximize")
                    .ghost()
                    .w(px(28.0))
                    .h(px(28.0))
                    .icon(Icon::default().path(maximize_icon).w(px(14.0)).h(px(14.0)))
                    .tooltip(maximize_label)
                    .accessibility_label(maximize_label)
                    .on_click(move |_, _, cx| {
                        view_entity.update(cx, |view, cx| {
                            view.media_maximized = !view.media_maximized;
                            cx.notify();
                        });
                    }),
            )
            .child({
                let close_model = self.model.clone();
                Button::new("pw-media-window-close")
                    .ghost()
                    .w(px(28.0))
                    .h(px(28.0))
                    .icon(Icon::default().path("icons/x.svg").w(px(15.0)).h(px(15.0)))
                    .tooltip(close_label)
                    .accessibility_label(close_label)
                    .on_click(move |_, _, cx| {
                        close_model.update(cx, |model, cx| {
                            model.app.media_close_viewer();
                            cx.notify();
                        });
                    })
            });

        div()
            .id("pw-media-window")
            .debug_selector(|| "pw-media-window".into())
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
            .text_color(theme.foreground)
            .child(title_bar)
            .child(body)
            .child(footer)
            .into_any_element()
    }

    /// The delete confirmation that names the item before anything moves.
    pub(crate) fn media_delete_layer(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(delete) = self.model.read(cx).app.media_delete_confirm().cloned() else {
            return div().into_any_element();
        };
        let cancel_model = self.model.clone();
        let scrim = div()
            .id("pw-media-delete-scrim")
            .absolute()
            .left(px(0.0))
            .top(px(0.0))
            .w_full()
            .h_full()
            .bg(rgba(0x000000a8))
            .occlude()
            .on_click(move |_, _, cx| {
                cancel_model.update(cx, |model, cx| {
                    model.app.media_cancel_delete();
                    cx.notify();
                });
            });

        let cancel = Button::new("pw-media-delete-cancel")
            .ghost()
            .label(pw_i18n::t("modal.cancel"))
            .on_click({
                let model = self.model.clone();
                move |_, _, cx| {
                    model.update(cx, |model, cx| {
                        model.app.media_cancel_delete();
                        cx.notify();
                    });
                }
            });
        let model = self.model.clone();
        let delete_button = div()
            .id("pw-media-delete-confirm")
            .debug_selector(|| "pw-media-delete-confirm".into())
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
                "media.delete.aria",
                &[("name", &delete.name)],
            ))
            .child(pw_i18n::t("media.delete.button"))
            .on_click(move |_, _, cx| {
                model.update(cx, |model, cx| {
                    if let Err(error) = model.app.media_confirm_delete() {
                        model.app.media.error = Some(error);
                    }
                    cx.notify();
                });
            });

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
            .id("pw-media-delete-panel")
            .role(gpui_kit::Role::Alert)
            .aria_label(pw_i18n::t_args(
                "media.delete.aria",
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
                            .child(pw_i18n::t("media.delete.purpose")),
                    ),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(cx.theme().foreground)
                    .child(format!(
                        "{}/{}",
                        pw_store::media::MEDIA_DIR,
                        delete.relative
                    )),
            )
            .child(panel_status(
                StatusTone::Warning,
                pw_i18n::t("media.delete.reason").to_string(),
                cx,
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(8.0))
                    .child(cancel)
                    .child(delete_button),
            )
            .occlude();
        modal_frame(scrim, panel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn the_media_window_fits_both_sizes_and_maximizes_to_the_app() {
        let (left, top, width, height) = media_window_rect(1280.0, 720.0, false);
        assert_eq!((left, top, width, height), (210.0, 80.0, 860.0, 560.0));
        assert_eq!(media_window_frame(width, height), (858.0, 461.0));

        let (left, top, width, height) = media_window_rect(1000.0, 620.0, false);
        assert_eq!((left, top, width, height), (70.0, 48.0, 860.0, 524.0));
        assert_eq!(media_window_frame(width, height), (858.0, 425.0));

        assert_eq!(
            media_window_rect(1280.0, 720.0, true),
            (0.0, 0.0, 1280.0, 720.0)
        );
        assert_eq!(
            media_window_rect(1000.0, 620.0, true),
            (0.0, 0.0, 1000.0, 620.0)
        );

        // A window below the design size shrinks rather than hanging off the
        // edge, and the picture's frame stays positive at the minimum.
        let (left, top, width, height) = media_window_rect(800.0, 500.0, false);
        assert!(width <= 800.0 - 96.0 + 0.5 && height <= 500.0 - 96.0 + 0.5);
        assert!(left + width <= 800.0 && top + height <= 500.0);
        let (frame_width, frame_height) = media_window_frame(width, height);
        assert!(frame_width > 0.0 && frame_height > 0.0);
    }

    #[::core::prelude::v1::test]
    fn the_card_is_measured_inside_the_decorations_band() {
        let band = Edges {
            top: px(20.0),
            right: px(20.0),
            bottom: px(20.0),
            left: px(20.0),
        };
        // A floating Wayland window reserves a 20-point shadow band on every
        // edge: a 1000x620 content window reports a 1040x660 surface. The
        // card is a child of the content, so that band is not its space.
        assert_eq!(
            media_content_from_surface(1040.0, 660.0, band),
            (1000.0, 620.0)
        );
        assert_eq!(
            media_content_from_surface(1320.0, 760.0, band),
            (1280.0, 720.0)
        );

        // Tiled on every edge, as a maximized or fullscreen window is: the
        // wrapper draws no band and the surface is the content. A uniform
        // 20-point subtraction would answer 1000x620 here and leave the card
        // forty points short; this is the case that fix is for.
        assert_eq!(
            media_content_from_surface(1040.0, 660.0, Edges::all(px(0.0))),
            (1040.0, 660.0)
        );

        // Tiled on the two sides only, as a column flush with both screen
        // edges is: the top and bottom band remain.
        let sides_tiled = Edges {
            top: px(20.0),
            right: px(0.0),
            bottom: px(20.0),
            left: px(0.0),
        };
        assert_eq!(
            media_content_from_surface(1040.0, 660.0, sides_tiled),
            (1040.0, 620.0)
        );

        // Server-side decorations carry no client band at all: unchanged.
        assert_eq!(
            media_content_from_surface(1000.0, 620.0, Edges::all(px(0.0))),
            (1000.0, 620.0)
        );
        // Never a negative box, even if a platform reports an absurd band.
        assert_eq!(media_content_from_surface(30.0, 30.0, band), (1.0, 1.0));
    }
}
