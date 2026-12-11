//! The app's own media viewer: a still fitted to the window, a GIF at its own
//! delays, and a video the DM plays without touching the players' window.
//!
//! Playing here is not presenting. The players' picture stays whatever the
//! Media sheet last handed it; this layer is the DM's own look at an item.
//! A video decoder is the same trimmed runner the players' window uses, but
//! its process belongs to this layer: closing the viewer, pressing Stop,
//! leaving the surface or presenting something else drops it, and the child
//! is killed before the next frame.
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

/// The viewer's close control. A Button is not Clone, so the helper keeps the
/// one header control and its call site in step.
fn viewer_close_button(model: Entity<Model>) -> Button {
    Button::new("pw-media-viewer-close")
        .ghost()
        .h(px(32.0))
        .icon(
            Icon::default()
                .path("icons/close.svg")
                .w(px(16.0))
                .h(px(16.0))
                .text_color(rgb(0xf0f0f0)),
        )
        .tooltip(pw_i18n::t("media.viewer.close"))
        .accessibility_label(pw_i18n::t("media.viewer.close"))
        .on_click(move |_, _, cx| {
            model.update(cx, |model, cx| {
                model.app.media_close_viewer();
                cx.notify();
            });
        })
}

impl DmView {
    /// The app's viewer over the surface the DM opened the item on.
    pub(crate) fn media_viewer_layer(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(viewer) = self.model.read(cx).app.media_viewer().cloned() else {
            self.media_play = None;
            return div().into_any_element();
        };
        let viewport = window.viewport_size();
        let scale = window.scale_factor();
        let width = (viewport.width.as_f32() * scale).round().max(2.0) as u32;
        let height = (viewport.height.as_f32() * scale).round().max(2.0) as u32;

        let fresh = !self
            .media_play
            .as_ref()
            .is_some_and(|play| play.matches(&viewer.relative, viewer.generation, width, height));
        if fresh {
            self.media_play = Some(MediaPlay::new(
                &viewer.relative,
                viewer.generation,
                width,
                height,
            ));
            match viewer.kind {
                MediaKind::Video => {
                    let play = self.media_play.as_mut().expect("just created");
                    // The viewer never turns the picture and never makes a
                    // sound: those belong to a presentation.
                    match VideoPlayer::start(&viewer.path, width, height, 0.0, None) {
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

        let mut footer = div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .px(px(20.0))
            .py(px(12.0))
            .border_t_1()
            .border_color(cx.theme().border);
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
                    .text_color(rgb(0xb8b8b8))
                    .child(pw_i18n::t_args(
                        "media.viewer.time",
                        &[("time", &media_clock(elapsed))],
                    )),
            );
        }
        footer = footer.child(div().flex_1());

        let mut body = div()
            .flex_1()
            .min_h_0()
            .flex()
            .items_center()
            .justify_center()
            .p(px(20.0));
        if let Some(error) = error {
            body = body.child(
                div()
                    .max_w(px(560.0))
                    .text_size(px(14.0))
                    .text_color(rgb(0xff9a9a))
                    .child(error),
            );
        } else if let Some(image) = image {
            body = body.child(
                img(ImageSource::Render(image))
                    .id("pw-media-viewer-image")
                    .object_fit(ObjectFit::Contain)
                    .size_full(),
            );
        } else {
            body = body.child(
                div()
                    .text_size(px(13.0))
                    .text_color(rgb(0xb8b8b8))
                    .child(pw_i18n::t("media.viewer.loading")),
            );
        }

        // Keep the picture moving only while it is moving: a paused video or
        // a still asks for no further frame, so an idle viewer costs nothing.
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
        let mut panel = div()
            .id("pw-media-viewer")
            .debug_selector(|| "pw-media-viewer".into())
            .absolute()
            .left(px(0.0))
            .top(px(0.0))
            .w_full()
            .h_full()
            .bg(rgb(0x0b0b0d))
            .occlude()
            .flex()
            .flex_col()
            .text_color(rgb(0xf5f5f5))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(9.0))
                    .px(px(20.0))
                    .py(px(12.0))
                    .child(
                        Icon::default()
                            .path(kind_icon)
                            .w(px(16.0))
                            .h(px(16.0))
                            .text_color(rgb(0xc8c8c8)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(1.0))
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(viewer.name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(rgb(0xa8a8a8))
                                    .child(kind_word),
                            ),
                    )
                    .child(viewer_close_button(self.model.clone())),
            )
            .child(body);
        if has_video || viewer.kind == MediaKind::Animation {
            panel = panel.child(footer);
        }
        panel.into_any_element()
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
