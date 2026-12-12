//! Drawing a presented item into a window, whichever window it is.
//!
//! The players' window and the DM's own preview draw the same picture: the
//! same file, the same angle, the same letterboxing, the same sound. It is
//! therefore one type here rather than two call sites that agree by luck.
//!
//! # Rotation
//!
//! The angle belongs to the presentation, never to the file: it is held in
//! the [`pw_app::Presentation`] view state, `stop` drops it and the media on
//! disk is untouched. A still is turned here, in `rotate_bgra_into`; a video
//! is turned by the decoder process, which applies the same
//! [`pw_app::RotatedFit`] geometry to the frame it decodes. The two use one
//! rule — the picture's rotated bounding box is scaled to fit the frame and
//! centred — so the DM's preview cannot show a different crop from the
//! players' window.
//!
//! # Sound
//!
//! The decoder process writes its audio as PCM on a second pipe; this module
//! hands it to the Rust audio backend ([`super::audio`]). Only one window
//! owns a presentation's sound — the players' window when it exists, the
//! DM's preview when it does not — because both windows are on the DM's
//! machine and two outputs would be an echo.

use super::*;

use crate::gpui_shell::video::{VideoPlayer, VideoState};
use pw_store::media::MediaKind;

/// What a window should draw for a presentation this frame.
pub(crate) enum Drawn {
    /// Draw this image. `animated` asks GPUI for the next animation frame,
    /// which an animated GIF needs and a still does not.
    Image {
        image: Arc<RenderImage>,
        animated: bool,
    },
    /// Nothing new to draw yet; the previous frame stays on screen. `running`
    /// says the decoder is still producing, so the window asks GPUI for
    /// another frame instead of going idle.
    Waiting { running: bool },
    /// The item cannot be drawn. The sentence is for the Media sheet, and
    /// the presentation stops so the projector never stays black.
    Failed(String),
}

/// The presentation one window is drawing, and the decoders it owns.
///
/// A presentation is drawn by exactly one revision: showing another item,
/// turning it, or stopping it is a new revision, and the decoder or the
/// decode is rebuilt. A mute is not a revision — the running decoder applies
/// it in place, so the picture keeps its place in the file.
pub(crate) struct PresentationSurface {
    revision: u64,
    size: (u32, u32),
    /// Whether this window owns the presentation's sound.
    with_audio: bool,
    /// The decoded still, or every frame of an animated picture.
    still: Option<Still>,
    /// The running decoder, when the presentation is a video.
    video: Option<VideoPlayer>,
    /// The newest decoded picture and the two before it, so the atlas tile
    /// is not freed while a scene may still name it.
    video_image: Option<Arc<RenderImage>>,
    video_recent: VecDeque<Arc<RenderImage>>,
    /// Where the audio playout was when the last frame was drawn, for the
    /// players' trace's drift column.
    drift_ms: Option<f64>,
    /// Why this presentation's sound could not start, for the sheet.
    sound_error: Option<String>,
    /// The A/V trace, when `PLANEWEAVER_GPUI_AV_TRACE` names a file.
    trace: Option<AvTrace>,
}

/// One row of the A/V trace, named rather than passed as eight arguments.
struct AvRow {
    pts: f64,
    drift: Option<f64>,
    hold: f64,
    queued: f64,
    latency: f64,
    underflows: u64,
    overflows: u64,
    dropped: u64,
}

/// What a window does with the presentation's sound.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Sound {
    /// Whether the DM has muted it.
    pub(crate) muted: bool,
    /// The gain, from 0.0 to 1.0.
    pub(crate) volume: f32,
    /// Whether this window owns the output at all — the players' window when
    /// it exists, the DM's preview when it is the only presenting surface.
    pub(crate) with_audio: bool,
}

/// A decoded still (or an animation's frames) and what it was decoded for.
struct Still {
    revision: u64,
    size: (u32, u32),
    image: Option<Arc<RenderImage>>,
}

/// One line per presented video frame: which moment of the file was shown,
/// how far the picture was from the sound when it was shown, and whether the
/// sound stream had to pad or drop anything. It is the measurement the drift
/// report is made of, and it is off unless asked for.
struct AvTrace {
    out: std::io::BufWriter<std::fs::File>,
    start: Instant,
    frames: u64,
}

impl AvTrace {
    fn from_env() -> Option<Self> {
        let path = std::env::var("PLANEWEAVER_GPUI_AV_TRACE").ok()?;
        let file = std::fs::File::create(&path).ok()?;
        let mut out = std::io::BufWriter::new(file);
        use std::io::Write as _;
        let _ = writeln!(
            out,
            "frame,wall_ms,media_pts,drift_ms,hold_ms,queued_ms,latency_ms,underflows,overflows,dropped"
        );
        Some(Self {
            out,
            start: Instant::now(),
            frames: 0,
        })
    }

    fn row(&mut self, row: AvRow) {
        use std::io::Write as _;
        self.frames += 1;
        let _ = writeln!(
            self.out,
            "{},{:.1},{:.6},{},{:.3},{:.3},{:.3},{},{},{}",
            self.frames,
            self.start.elapsed().as_secs_f64() * 1000.0,
            row.pts,
            row.drift
                .map(|value| format!("{value:.3}"))
                .unwrap_or_else(|| "-".to_string()),
            row.hold * 1000.0,
            row.queued * 1000.0,
            row.latency * 1000.0,
            row.underflows,
            row.overflows,
            row.dropped,
        );
    }
}

impl Default for PresentationSurface {
    fn default() -> Self {
        Self {
            revision: 0,
            size: (0, 0),
            with_audio: false,
            still: None,
            video: None,
            video_image: None,
            video_recent: VecDeque::new(),
            drift_ms: None,
            sound_error: None,
            trace: AvTrace::from_env(),
        }
    }
}

impl PresentationSurface {
    /// Why the sound could not start, once: the reason the sheet shows.
    pub(crate) fn take_sound_error(&mut self) -> Option<String> {
        let reason = self.sound_error.take();
        if let Some(video) = self.video.as_mut() {
            self.sound_error = video.take_audio_error();
        }
        reason
    }

    /// The last A/V drift this window measured, in milliseconds, positive
    /// when the picture is ahead of the sound.
    pub(crate) fn drift_ms(&self) -> Option<f64> {
        self.drift_ms
    }

    /// Release the atlas tiles this window uploaded.
    ///
    /// GPUI owns the tiles, so a window that drops a surface must say so;
    /// a plain `Drop` cannot call into the window.
    pub(crate) fn release(&mut self, window: &mut Window) {
        self.video = None;
        if let Some(image) = self.video_image.take() {
            let _ = window.drop_image(image);
        }
        while let Some(image) = self.video_recent.pop_front() {
            let _ = window.drop_image(image);
        }
        self.still = None;
    }

    /// Draw `presentation` at `width` × `height`.
    ///
    /// `with_audio` decides which window plays the sound. A decoder that was
    /// started for the other answer is replaced, so the two windows can
    /// never both be playing and a window that loses the sound does not keep
    /// a silent pipe open.
    pub(crate) fn draw(
        &mut self,
        presentation: &pw_app::Presentation,
        revision: u64,
        size: (u32, u32),
        sound: Sound,
        window: &mut Window,
    ) -> Drawn {
        let (width, height) = size;
        let size = (width.max(2), height.max(2));
        if presentation.kind == MediaKind::Video {
            self.video_path(presentation, revision, size, sound, window)
        } else {
            self.still_path(presentation, revision, size)
        }
    }

    /// A still, or an animated picture.
    ///
    /// An unrotated picture is drawn as GPUI's own `contain`, which letterboxes
    /// the frames at their own size and costs one decode; a turned one is laid
    /// out into the frame here, because a rotation has to happen before the
    /// letterbox to leave the picture's own bounding box as the picture.
    fn still_path(
        &mut self,
        presentation: &pw_app::Presentation,
        revision: u64,
        size: (u32, u32),
    ) -> Drawn {
        self.stop_video();
        let degrees = presentation.rotation_degrees();
        let key = (revision, size);
        if self
            .still
            .as_ref()
            .map(|still| (still.revision, still.size))
            != Some(key)
        {
            let image = decode_presentation(&presentation.path, presentation.kind, size, degrees);
            if image.is_none() {
                eprintln!(
                    "planeweaver: the presented picture {} could not be decoded",
                    presentation.path.display()
                );
                return Drawn::Failed(pw_i18n::t("media.error.unreadable_picture").to_string());
            }
            self.still = Some(Still {
                revision,
                size,
                image,
            });
        }
        let Some(still) = self.still.as_ref() else {
            return Drawn::Waiting { running: false };
        };
        match &still.image {
            Some(image) => Drawn::Image {
                image: Arc::clone(image),
                animated: image.frame_count() > 1,
            },
            None => Drawn::Failed(pw_i18n::t("media.error.unreadable_picture").to_string()),
        }
    }

    /// A video, decoded outside the UI process.
    fn video_path(
        &mut self,
        presentation: &pw_app::Presentation,
        revision: u64,
        size: (u32, u32),
        sound: Sound,
        window: &mut Window,
    ) -> Drawn {
        let Sound {
            muted,
            volume,
            with_audio,
        } = sound;
        self.still = None;
        let (width, height) = size;
        let degrees = presentation.rotation_degrees();
        let same = self.revision == revision
            && self.size == size
            && self.with_audio == with_audio
            && self
                .video
                .as_ref()
                .is_some_and(|video| video.rotation() == degrees);
        if !same {
            self.stop_video();
            match VideoPlayer::start(
                &presentation.path,
                width,
                height,
                degrees,
                with_audio.then_some(muted),
            ) {
                Ok(video) => {
                    self.video = Some(video);
                    self.revision = revision;
                    self.size = size;
                    self.with_audio = with_audio;
                }
                Err(reason) => return Drawn::Failed(reason),
            }
        }
        if let Some(video) = self.video.as_mut() {
            video.set_muted(muted);
            video.set_volume(volume);
            if self.sound_error.is_none() {
                self.sound_error = video.take_audio_error();
            }
        }
        let mut ended = false;
        let state = self.video.as_mut().map(|video| video.poll());
        let frame = self.video.as_mut().and_then(|video| {
            let dimensions = video.dimensions();
            video.take_due().map(|frame| (frame, dimensions))
        });
        match state {
            Some(VideoState::Running) | None => {}
            Some(VideoState::Ended) => ended = true,
            Some(VideoState::Failed(reason)) => {
                self.stop_video();
                return Drawn::Failed(reason);
            }
        }
        self.drift_ms = self
            .video
            .as_mut()
            .and_then(|video| video.sync_drift_ms(frame.as_ref().map(|(frame, _)| frame)));
        if let Some((frame, (frame_width, frame_height))) = frame {
            if let (Some(trace), Some(pts)) = (self.trace.as_mut(), frame.pts) {
                let (underflows, overflows) = self
                    .video
                    .as_ref()
                    .map(VideoPlayer::audio_trouble)
                    .unwrap_or((0, 0));
                let (hold, queued, latency, dropped) = self
                    .video
                    .as_ref()
                    .map(|video| {
                        let (queued, latency) = video.hold_parts();
                        (
                            video.hold_seconds(),
                            queued,
                            latency,
                            video.dropped_frames(),
                        )
                    })
                    .unwrap_or((0.0, 0.0, 0.0, 0));
                trace.row(AvRow {
                    pts,
                    drift: self.drift_ms,
                    hold,
                    queued,
                    latency,
                    underflows,
                    overflows,
                    dropped,
                });
            }
            if let Some(buffer) = ImageBuffer::<ImageRgba<u8>, Vec<u8>>::from_raw(
                frame_width,
                frame_height,
                frame.bytes,
            ) {
                let image = Arc::new(RenderImage::new(vec![Frame::new(buffer)]));
                if let Some(previous) = self.video_image.replace(image) {
                    self.video_recent.push_back(previous);
                }
                while self.video_recent.len() > IMAGE_KEEP {
                    if let Some(old) = self.video_recent.pop_front() {
                        let _ = window.drop_image(old);
                    }
                }
            }
        }
        let Some(image) = self.video_image.clone() else {
            return Drawn::Waiting { running: !ended };
        };
        Drawn::Image {
            image,
            animated: !ended,
        }
    }

    fn stop_video(&mut self) {
        self.video = None;
        self.video_recent.clear();
        self.video_image = None;
    }
}

/// An opaque black picture of the given size, for the moment a video's first
/// frame has not arrived yet.
pub(crate) fn black_frame(width: u32, height: u32) -> Arc<RenderImage> {
    let width = width.max(1);
    let height = height.max(1);
    let mut bytes = vec![0u8; (width as usize) * (height as usize) * 4];
    for pixel in bytes.as_chunks_mut::<4>().0 {
        pixel.copy_from_slice(&[0, 0, 0, 255]);
    }
    let buffer = ImageBuffer::<ImageRgba<u8>, Vec<u8>>::from_raw(width, height, bytes)
        .expect("one pixel per texel");
    Arc::new(RenderImage::new(vec![Frame::new(buffer)]))
}

/// Decode a presented still or animated GIF into the BGRA frames GPUI draws.
///
/// A GIF keeps its frame delays, so gpui's image element animates it at the
/// pace the file asks for; a still is one frame. The bytes are swapped to
/// BGRA because that is the order the atlas expects, exactly as the map
/// library's previews are.
pub(crate) fn decode_presentation(
    path: &std::path::Path,
    kind: MediaKind,
    frame: (u32, u32),
    degrees: f32,
) -> Option<Arc<RenderImage>> {
    /// Swap an animation's frames to BGRA, keeping their own delays.
    fn animation_frames(
        frames: impl Iterator<Item = image::ImageResult<image::Frame>>,
        frame_size: Option<(u32, u32)>,
        degrees: f32,
    ) -> Option<Arc<RenderImage>> {
        let frames = frames
            .flatten()
            .map(|mut frame| {
                for pixel in frame.buffer_mut().pixels_mut() {
                    let [red, green, blue, alpha] = pixel.0;
                    pixel.0 = [blue, green, red, alpha];
                }
                let Some((frame_width, frame_height)) = frame_size else {
                    return frame;
                };
                let (width, height) = frame.buffer().dimensions();
                let mut laid_out = vec![0u8; (frame_width * frame_height * 4) as usize];
                rotate_bgra_into(
                    frame.buffer().as_raw(),
                    width,
                    height,
                    &mut laid_out,
                    frame_width,
                    frame_height,
                    degrees,
                );
                let buffer = ImageBuffer::<ImageRgba<u8>, Vec<u8>>::from_raw(
                    frame_width,
                    frame_height,
                    laid_out,
                )
                .expect("one pixel per texel");
                image::Frame::from_parts(buffer, 0, 0, frame.delay())
            })
            .collect::<Vec<_>>();
        (!frames.is_empty()).then(|| Arc::new(RenderImage::new(frames)))
    }

    let turned = degrees != 0.0;
    if kind == MediaKind::Animation {
        let file = std::fs::File::open(path).ok()?;
        let decoder = image::codecs::gif::GifDecoder::new(std::io::BufReader::new(file)).ok()?;
        return animation_frames(
            image::AnimationDecoder::into_frames(decoder),
            turned.then_some(frame),
            degrees,
        );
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
                return animation_frames(
                    image::AnimationDecoder::into_frames(decoder),
                    turned.then_some(frame),
                    degrees,
                );
            }
        }
    }
    let image = image::open(path).ok()?.to_rgba8();
    let (width, height) = image.dimensions();
    let mut bgra = image.into_raw();
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    if turned {
        let (frame_width, frame_height) = frame;
        let mut laid_out = vec![0u8; (frame_width * frame_height * 4) as usize];
        rotate_bgra_into(
            &bgra,
            width,
            height,
            &mut laid_out,
            frame_width,
            frame_height,
            degrees,
        );
        let buffer =
            ImageBuffer::<ImageRgba<u8>, Vec<u8>>::from_raw(frame_width, frame_height, laid_out)?;
        return Some(Arc::new(RenderImage::new(vec![Frame::new(buffer)])));
    }
    let buffer = ImageBuffer::<ImageRgba<u8>, Vec<u8>>::from_raw(width, height, bgra)?;
    Some(Arc::new(RenderImage::new(vec![Frame::new(buffer)])))
}

/// Lay a BGRA picture, turned by `degrees`, into a `frame_width` ×
/// `frame_height` opaque black frame.
///
/// The destination is the picture's rotated bounding box, scaled to fit the
/// frame and centred; every pixel outside it stays black, which is the
/// letterbox. Sampling is bilinear in the source, which keeps an odd angle
/// smooth and a quarter turn exact where the scale is exact.
pub(crate) fn rotate_bgra_into(
    source: &[u8],
    source_width: u32,
    source_height: u32,
    frame: &mut [u8],
    frame_width: u32,
    frame_height: u32,
    degrees: f32,
) {
    // A black, opaque frame: the letterbox is black, never transparent.
    for pixel in frame.as_chunks_mut::<4>().0.iter_mut() {
        pixel.copy_from_slice(&[0, 0, 0, 255]);
    }
    if source_width == 0 || source_height == 0 || frame_width == 0 || frame_height == 0 {
        return;
    }
    let fit = pw_app::RotatedFit::contain(
        source_width as f32,
        source_height as f32,
        degrees,
        (frame_width as f32, frame_height as f32),
    );
    let left = fit.offset.0.floor().max(0.0) as u32;
    let top = fit.offset.1.floor().max(0.0) as u32;
    let right = ((fit.offset.0 + fit.extent.0).ceil() as u32).min(frame_width);
    let bottom = ((fit.offset.1 + fit.extent.1).ceil() as u32).min(frame_height);
    let source_size = (source_width as f32, source_height as f32);
    let sample = |x: f32, y: f32| -> [u8; 4] {
        // Bilinear, clamped at the edges so a fractional edge does not go
        // black and outline the picture.
        let x = x.clamp(0.0, (source_width - 1) as f32);
        let y = y.clamp(0.0, (source_height - 1) as f32);
        let x0 = x.floor() as u32;
        let y0 = y.floor() as u32;
        let x1 = (x0 + 1).min(source_width - 1);
        let y1 = (y0 + 1).min(source_height - 1);
        let fx = x - x0 as f32;
        let fy = y - y0 as f32;
        let at = |px: u32, py: u32| -> &[u8] {
            let index = ((py as usize) * (source_width as usize) + px as usize) * 4;
            &source[index..index + 4]
        };
        let p00 = at(x0, y0);
        let p10 = at(x1, y0);
        let p01 = at(x0, y1);
        let p11 = at(x1, y1);
        let mut out = [0u8; 4];
        for channel in 0..4 {
            let top = p00[channel] as f32 * (1.0 - fx) + p10[channel] as f32 * fx;
            let bottom = p01[channel] as f32 * (1.0 - fx) + p11[channel] as f32 * fx;
            out[channel] = (top * (1.0 - fy) + bottom * fy).round().clamp(0.0, 255.0) as u8;
        }
        out[3] = 255;
        out
    };
    for y in top..bottom {
        for x in left..right {
            // The pixel's centre, moved back into the source and turned the
            // other way — the same inverse the runner applies.
            let (sx, sy) = fit.unproject((x as f32 + 0.5, y as f32 + 0.5), source_size);
            // Outside the picture is the letterbox, not the picture's edge
            // stretched out: a rotated corner samples past the source.
            if sx < 0.0 || sy < 0.0 || sx > source_size.0 || sy > source_size.1 {
                continue;
            }
            let pixel = sample(sx - 0.5, sy - 0.5);
            let index = ((y as usize) * (frame_width as usize) + x as usize) * 4;
            frame[index..index + 4].copy_from_slice(&pixel);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::rotate_bgra_into;

    /// A tiny BGRA picture: a bright square in one corner, so a turn is
    /// visible as a move rather than as a shade.
    fn picture(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = vec![0u8; (width * height * 4) as usize];
        for y in 0..height {
            for x in 0..width {
                let index = ((y * width + x) * 4) as usize;
                let bright = x < width / 2 && y < height / 2;
                bytes[index..index + 4].copy_from_slice(if bright {
                    &[10, 220, 30, 255]
                } else {
                    &[40, 40, 200, 255]
                });
            }
        }
        bytes
    }

    fn at(frame: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
        let index = ((y * width + x) * 4) as usize;
        [
            frame[index],
            frame[index + 1],
            frame[index + 2],
            frame[index + 3],
        ]
    }

    #[test]
    fn a_quarter_turn_swaps_the_sides_and_keeps_the_letterbox_black() {
        // A 4:2 picture into a square frame: the turned picture is 2:4, so
        // the letterbox is on the sides.
        let source = picture(8, 4);
        let mut frame = vec![0u8; 4 * 4 * 4];
        rotate_bgra_into(&source, 8, 4, &mut frame, 4, 4, 90.0);
        assert_eq!(
            at(&frame, 4, 0, 0),
            [0, 0, 0, 255],
            "the left bar is black and opaque"
        );
        assert_eq!(
            at(&frame, 4, 3, 0),
            [0, 0, 0, 255],
            "the right bar is black and opaque"
        );
        // The picture occupies the two middle columns; the bright corner
        // was the source's top left, which a clockwise turn takes to the
        // top right.
        let top = at(&frame, 4, 2, 0);
        let bottom = at(&frame, 4, 2, 3);
        assert!(
            top[1] > 150,
            "the source's top-left corner is at the top of the turned picture: {top:?}"
        );
        assert!(
            bottom[1] < 100,
            "and its bottom-left corner is at the bottom: {bottom:?}"
        );
        assert_eq!(
            at(&frame, 4, 0, 0),
            [0, 0, 0, 255],
            "the left edge of the picture is column 1, so column 0 is black"
        );
    }

    #[test]
    fn an_odd_angle_fits_its_rotated_bounding_box_and_does_not_clip() {
        let source = picture(8, 4);
        let mut frame = vec![0u8; 8 * 8 * 4];
        rotate_bgra_into(&source, 8, 4, &mut frame, 8, 8, 45.0);
        // 45 degrees of 8x4 has a bounding box of 12/sqrt(2) ≈ 8.49 on both
        // sides, so it shrinks to fit the 8 px frame and every corner of the
        // picture is inside it.
        let mut lit = 0;
        for y in 0..8 {
            for x in 0..8 {
                if at(&frame, 8, x, y)[3] == 255 && at(&frame, 8, x, y)[2] > 100 {
                    lit += 1;
                }
            }
        }
        assert!(lit > 20, "the picture is drawn, not lost: {lit} pixels");
        assert_eq!(
            at(&frame, 8, 0, 0)[3],
            255,
            "the letterbox is opaque black, not a hole"
        );
        assert_eq!(at(&frame, 8, 0, 0), [0, 0, 0, 255]);
    }

    #[test]
    fn zero_degrees_is_the_plain_letterboxed_picture() {
        let source = picture(8, 4);
        let mut frame = vec![0u8; 8 * 4 * 4];
        rotate_bgra_into(&source, 8, 4, &mut frame, 8, 4, 0.0);
        assert_eq!(at(&frame, 8, 0, 0), [10, 220, 30, 255]);
        assert_eq!(at(&frame, 8, 7, 3), [40, 40, 200, 255]);
    }
}
