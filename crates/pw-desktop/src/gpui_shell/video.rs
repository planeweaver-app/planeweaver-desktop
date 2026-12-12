//! The players' window's video decoder process.
//!
//! Video is decoded outside the UI process: a trimmed FFmpeg front end
//! (`packaging/ffmpeg-runner.c`) is started with the players' window size and
//! the presentation's angle, reads one file, and writes BGRA frames to its
//! standard output, paced by the frames' own timestamps. A bounded queue of
//! three frames sits between it and GPUI: the decoder blocks when the window
//! is behind, and the window never waits for a decode.
//!
//! # Two pipes
//!
//! Standard output carries what the file is and then its pictures. A 16-byte
//! description comes first — a magic and the container's own duration — so
//! the window's control bar can show the fraction played without guessing
//! from the frames it has seen. Each picture is preceded by a 16-byte
//! header — a magic, a sequence number and the frame's own timestamp — so the
//! window can say which moment of the file it is showing, which is the only
//! way A/V drift can be measured instead of claimed. File descriptor 3
//! carries the sound, in the same process and on the same timeline: its
//! preamble names the rate, the channel count and the first sample's media
//! time, then the samples follow as `s16` little-endian. Both streams are
//! paced from one monotonic clock inside the runner, so the picture and the
//! sound cannot drift apart by scheduling; what is left is the device's own
//! clock, and [`VideoPlayer::sync_drift_ms`] measures that.
//!
//! The decoder is found relative to the AppDir first (`PLANEWEAVER_FFMPEG`,
//! then beside the executable and in `../lib/planeweaver`), with a system
//! `ffmpeg` as a developer fallback. The fallback speaks the plain FFmpeg
//! command line, so it applies the angle through its own filter and plays
//! picture only — it is a developer path, not a shipped one.
//!
//! A missing or failed decoder is a sentence for the Media sheet, never a
//! black projector. Nothing here touches the document: a presentation is
//! view state, and the process is killed when the presentation stops, the
//! window closes or the application exits.

use super::*;
use crate::gpui_shell::audio::AudioOut;
use std::collections::VecDeque;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// One frame, at most, waits for the window.
///
/// The reader takes what the decoder writes as fast as it writes it and keeps
/// only the newest frame: a window that paints slower than the file drops
/// frames instead of holding the decoder back. That matters beyond the
/// picture — the decoder writes the sound from the same loop, so a window
/// that stalled the frames would starve the speaker too.
struct FrameSlot {
    latest: Mutex<Option<(Instant, DecodedFrame)>>,
    /// The container's own duration, once the decoder has said it.
    duration: Mutex<Option<f64>>,
    /// Frames the window never saw because a newer one had arrived.
    dropped: AtomicU64,
    /// The decoder closed its output.
    closed: AtomicBool,
}

impl FrameSlot {
    fn new() -> Self {
        Self {
            latest: Mutex::new(None),
            duration: Mutex::new(None),
            dropped: AtomicU64::new(0),
            closed: AtomicBool::new(false),
        }
    }

    fn put(&self, arrived: Instant, frame: DecodedFrame) {
        let Ok(mut slot) = self.latest.lock() else {
            return;
        };
        if slot.replace((arrived, frame)).is_some() {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn take(&self) -> Option<(Instant, DecodedFrame)> {
        self.latest.lock().ok().and_then(|mut slot| slot.take())
    }

    fn set_duration(&self, seconds: f64) {
        if let Ok(mut duration) = self.duration.lock() {
            *duration = Some(seconds);
        }
    }

    fn duration(&self) -> Option<f64> {
        self.duration.lock().ok().and_then(|duration| *duration)
    }
}

/// The header before each frame on the runner's standard output.
///
/// A magic, a sequence number and the frame's media time in seconds. It is
/// what lets the window compare the picture it is showing with the sound it
/// is hearing; a full FFmpeg CLI cannot write it, and that path reports no
/// timestamps rather than a guess.
const FRAME_HEADER_BYTES: usize = 16;
const FRAME_MAGIC: &[u8; 4] = b"PWFV";

/// The block the runner writes before the first frame: the container's
/// duration, or a negative number when it knows none.
///
/// It shares the frame header's size so a reader that was built before this
/// block existed still sees a frame header it understands.
const INFO_MAGIC: &[u8; 4] = b"PWMD";

/// How far a frame may be held back to meet the sound, at most.
///
/// A device that reports a second of latency is misbehaving; holding the
/// picture that long would be worse than playing it early.
const MAX_HOLD: Duration = Duration::from_millis(400);

/// One decoded frame, with the moment of the file it shows.
pub(crate) struct DecodedFrame {
    /// The frame's media time in seconds, when the decoder reported one.
    pub(crate) pts: Option<f64>,
    pub(crate) bytes: Vec<u8>,
}

/// Which argument grammar the found decoder speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DecoderKind {
    /// Planeweaver's trimmed runner: `WIDTH HEIGHT FILE [--rotate DEG] [--audio]`.
    Runner,
    /// A full `ffmpeg` CLI, for a developer run without the bundled binary.
    Cli,
}

impl DecoderKind {
    /// Whether a binary is the runner or a general FFmpeg CLI.
    pub(crate) fn of(binary: &Path) -> Self {
        let path = binary.to_string_lossy().replace('\\', "/");
        let name = path
            .rsplit('/')
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        let name = name.strip_suffix(".exe").unwrap_or(&name);
        if name == "planeweaver-ffmpeg" {
            Self::Runner
        } else {
            Self::Cli
        }
    }
}

/// Find the decoder, preferring the copy shipped with the application.
pub(crate) fn locate_decoder() -> Result<(PathBuf, DecoderKind), String> {
    if let Some(path) = std::env::var_os("PLANEWEAVER_FFMPEG") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Ok((path.clone(), DecoderKind::of(&path)));
        }
        return Err(pw_i18n::t_args(
            "media.error.decoder_missing",
            &[("path", &path.display().to_string())],
        ));
    }

    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(directory) = exe.parent() {
            for name in ["planeweaver-ffmpeg", "planeweaver-ffmpeg.exe"] {
                candidates.push(directory.join(name));
            }
            for relative in ["lib/planeweaver", "share/planeweaver"] {
                for name in ["planeweaver-ffmpeg", "planeweaver-ffmpeg.exe"] {
                    candidates.push(directory.join("..").join(relative).join(name));
                }
            }
            // A developer build of the bundled decoder lands beside the
            // executable; a system ffmpeg is only the last resort.
            for name in ["ffmpeg", "ffmpeg.exe"] {
                candidates.push(directory.join(name));
            }
        }
    }
    for candidate in candidates {
        if candidate.is_file() {
            let kind = DecoderKind::of(&candidate);
            return Ok((candidate, kind));
        }
    }
    if let Some(path) = find_in_path(if cfg!(windows) {
        "ffmpeg.exe"
    } else {
        "ffmpeg"
    }) {
        return Ok((path.clone(), DecoderKind::of(&path)));
    }
    Err(pw_i18n::t_args(
        "media.error.decoder_missing",
        &[("path", "planeweaver-ffmpeg")],
    ))
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|directory| directory.join(name))
        .find(|candidate| candidate.is_file())
}

/// A running decoder process for one presentation.
pub(crate) struct VideoPlayer {
    child: Child,
    frames: Arc<FrameSlot>,
    width: u32,
    height: u32,
    /// The angle the decoder was told to turn the picture by.
    rotation: f32,
    /// Frames that have arrived but are not old enough to show yet, so the
    /// picture waits for the device instead of running ahead of it.
    pending: VecDeque<(Instant, DecodedFrame)>,
    latest: Option<DecodedFrame>,
    /// The sound, when this window owns it.
    audio: Option<AudioOut>,
    /// Why the sound could not start, when it could not.
    ///
    /// It is handed to the Media sheet rather than printed, because a person
    /// watching a silent film needs the reason where the control is.
    audio_error: Option<String>,
    /// The smoothed hold the picture waits out, in seconds.
    hold_seconds: Option<f64>,
    /// What the closed loop has been told to add to that hold, in seconds.
    ///
    /// The formula (`ring + reported device delay`) is a model, and the
    /// stream's own report does not describe every buffer between itself and
    /// the speaker. Rather than bake a constant into the model, the window
    /// steers the picture onto the position the sound *reports being at*,
    /// which is the same number the trace measures. The loop is slow (eight
    /// percent of the error per frame) so it cannot chase a graph cycle's
    /// wobble, and it is clamped so a bad reading cannot park the picture far
    /// from the file.
    hold_correction: f64,
    stderr_path: PathBuf,
    finished: bool,
}

/// What a poll of the decoder found.
pub(crate) enum VideoState {
    /// Frames may still be arriving.
    Running,
    /// The file played to its end; the last frame stays.
    Ended,
    /// The decoder could not play it. The sentence is for the Media sheet.
    Failed(String),
}

impl VideoPlayer {
    /// Start decoding `path` at the players' window size, turned by
    /// `degrees` clockwise.
    ///
    /// `audio` is `Some(muted)` when this window owns the presentation's
    /// sound and `None` when another window does. A decoder that fails to
    /// start its audio still plays the picture: the sound is reported and
    /// lost, never the video.
    pub(crate) fn start(
        path: &Path,
        width: u32,
        height: u32,
        degrees: f32,
        audio: Option<bool>,
    ) -> Result<Self, String> {
        let (binary, kind) = locate_decoder()?;
        let width = width.max(2);
        let height = height.max(2);
        let frame_size = (width as usize)
            .saturating_mul(height as usize)
            .saturating_mul(4);
        let degrees = pw_app::normalize_rotation(degrees);
        let header = if kind == DecoderKind::Runner {
            FRAME_HEADER_BYTES
        } else {
            0
        };
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let stderr_path = std::env::temp_dir().join(format!(
            "planeweaver-video-{}-{}.log",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let stderr = std::fs::File::create(&stderr_path).map_err(|error| {
            pw_i18n::t_args(
                "media.error.decoder_start",
                &[("reason", &error.to_string())],
            )
        })?;

        let mut command = Command::new(&binary);
        // The child writes its sound to file descriptor 3. Only the runner
        // speaks that protocol, and only a platform with a backend asks for
        // it; the developer fallback plays picture only.
        let want_audio = audio.is_some() && kind == DecoderKind::Runner && AudioOut::available();
        let audio_pipe = want_audio
            .then(std::io::pipe)
            .transpose()
            .map_err(|error| error.to_string())?;
        match kind {
            DecoderKind::Runner => {
                command
                    .arg(width.to_string())
                    .arg(height.to_string())
                    .arg(path);
                if degrees != 0.0 {
                    command.arg("--rotate").arg(format!("{degrees:.4}"));
                }
                if audio_pipe.is_some() {
                    command.arg("--audio");
                }
            }
            DecoderKind::Cli => {
                command
                    .args(["-v", "error", "-nostdin", "-re", "-i"])
                    .arg(path)
                    .args(["-map", "0:v:0", "-an", "-sn", "-dn"]);
                let filter = if degrees == 0.0 {
                    format!(
                        "scale={width}:{height}:force_original_aspect_ratio=decrease,\
                         pad={width}:{height}:(ow-iw)/2:(oh-ih)/2"
                    )
                } else {
                    let radians = degrees * std::f32::consts::PI / 180.0;
                    format!(
                        "rotate={radians}:ow=rotw({radians}):oh=roth({radians}):c=black,\
                         scale={width}:{height}:force_original_aspect_ratio=decrease,\
                         pad={width}:{height}:(ow-iw)/2:(oh-ih)/2"
                    )
                };
                command
                    .arg("-vf")
                    .arg(filter)
                    .args(["-pix_fmt", "bgra", "-f", "rawvideo", "-"]);
            }
        }
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::from(stderr));
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::io::AsRawFd;
            use std::os::unix::process::CommandExt;
            if let Some((read, write)) = audio_pipe.as_ref() {
                let read = read.as_raw_fd();
                let write = write.as_raw_fd();
                // The decoder must not outlive a killed application, and the
                // reader end belongs to this process: the child must not keep
                // a copy, or the pipe would never report its end.
                unsafe {
                    command.pre_exec(move || {
                        libc::dup2(write, 3);
                        libc::close(read);
                        libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
                        Ok(())
                    });
                }
            } else {
                unsafe {
                    command.pre_exec(|| {
                        libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
                        Ok(())
                    });
                }
            }
        }
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                let _ = std::fs::remove_file(&stderr_path);
                return Err(pw_i18n::t_args(
                    "media.error.decoder_start",
                    &[("reason", &error.to_string())],
                ));
            }
        };
        // The write end is the child's now (as descriptor 3); holding it
        // here would keep the audio pipe open after the decoder exits.
        let audio_read = audio_pipe.map(|(read, write)| {
            drop(write);
            read
        });
        let stdout = child.stdout.take().ok_or_else(|| {
            let _ = child.kill();
            pw_i18n::t_args(
                "media.error.decoder_start",
                &[("reason", "the decoder's output was not available")],
            )
        })?;
        let frames = Arc::new(FrameSlot::new());
        let reader_slot = Arc::clone(&frames);
        std::thread::spawn(move || pump_frames(stdout, frame_size, header, reader_slot));

        let mut audio_error = None;
        let audio = match audio_read {
            None => None,
            Some(read) => match AudioOut::start(read) {
                Ok(Some(out)) => {
                    out.set_muted(audio.unwrap_or(true));
                    Some(out)
                }
                Ok(None) => None,
                Err(reason) => {
                    eprintln!("planeweaver: the presentation's sound: {reason}");
                    audio_error = Some(reason);
                    None
                }
            },
        };
        Ok(Self {
            child,
            frames,
            width,
            height,
            rotation: degrees,
            pending: VecDeque::new(),
            latest: None,
            audio,
            audio_error,
            hold_seconds: None,
            hold_correction: 0.0,
            stderr_path,
            finished: false,
        })
    }

    /// The angle this decoder was started with.
    pub(crate) fn rotation(&self) -> f32 {
        self.rotation
    }

    /// The size every frame is packed at.
    pub(crate) fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// The file's duration as the container reported it, when it did.
    ///
    /// This is the runner's own number, not a count of frames: a variable
    /// frame rate would make a frame count a guess, and a file that does not
    /// know its duration answers `None` rather than an invented total.
    pub(crate) fn duration(&self) -> Option<Duration> {
        let seconds = self.frames.duration()?;
        (seconds.is_finite() && seconds > 0.0).then(|| Duration::from_secs_f64(seconds))
    }

    /// The decoder process's id, for the proof that a stop reaps it.
    pub(crate) fn pid(&self) -> u32 {
        self.child.id()
    }

    /// Mute or unmute the sound in place, without restarting anything.
    pub(crate) fn set_muted(&mut self, muted: bool) {
        if let Some(audio) = self.audio.as_ref() {
            audio.set_muted(muted);
        }
    }

    /// Set the sound's gain in place, without restarting anything.
    pub(crate) fn set_volume(&mut self, volume: f32) {
        if let Some(audio) = self.audio.as_ref() {
            audio.set_volume(volume);
        }
    }

    /// Where the sound is, if this window owns it.
    fn sound_position(&self) -> Option<crate::gpui_shell::audio::SoundPosition> {
        self.audio.as_ref().and_then(AudioOut::position)
    }

    /// How far the picture is ahead of the sound, in milliseconds, for the
    /// frame about to be shown.
    ///
    /// Positive means the picture is early. It is measured against the
    /// device's own reported position, minus the delay from the stream to
    /// the speaker, so it is the offset a person in the room would hear and
    /// see, not a difference between two counters.
    pub(crate) fn sync_drift_ms(&mut self, frame: Option<&DecodedFrame>) -> Option<f64> {
        let position = self.sound_position()?;
        let pts = frame?.pts?;
        // A stream that had to pad silence or drop sound is not where the
        // file says it is, so its offset would be a guess dressed as a
        // measurement. No number is reported for such a run.
        let audio = self.audio.as_ref()?;
        if audio.underflows() > 0 || audio.overflows() > 0 {
            return None;
        }
        let heard = position.media_seconds
            + Instant::now()
                .saturating_duration_since(position.captured)
                .as_secs_f64();
        let drift = (pts - heard) * 1000.0;
        // The picture waits on a model; the sound reports where it really is.
        // Steer the wait by that error, slowly, so the two meet and stay met
        // whatever the file's frame interval is.
        self.hold_correction = (self.hold_correction + (drift / 1000.0) * 0.08).clamp(-0.5, 0.5);
        Some(drift)
    }

    /// The two parts of the hold, for the trace: the ring's depth and the
    /// stream's own reported delay, in seconds.
    pub(crate) fn hold_parts(&self) -> (f64, f64) {
        let queued = self
            .audio
            .as_ref()
            .map(AudioOut::queued_seconds)
            .unwrap_or(0.0);
        let latency = self
            .sound_position()
            .map(|position| position.latency_seconds)
            .unwrap_or(0.0);
        (queued, latency)
    }

    /// The hold this decoder settled on, in seconds, as it is applied: the
    /// smoothed model plus whatever the closed loop has added.
    pub(crate) fn hold_seconds(&self) -> f64 {
        (self.hold_seconds.unwrap_or(0.0) + self.hold_correction).clamp(0.0, MAX_HOLD.as_secs_f64())
    }

    /// Why the sound could not start, once. The sheet shows it; a second
    /// frame does not repeat it.
    pub(crate) fn take_audio_error(&mut self) -> Option<String> {
        self.audio_error.take()
    }

    /// Frames the device asked for and did not get, and frames dropped
    /// because the ring was full. Both are zero in a run whose drift figure
    /// can be trusted.
    pub(crate) fn audio_trouble(&self) -> (u64, u64) {
        match self.audio.as_ref() {
            Some(audio) => (audio.underflows(), audio.overflows()),
            None => (0, 0),
        }
    }

    /// How long a frame is held back so it meets the sound.
    ///
    /// Two things stand between the samples the runner writes and the speaker
    /// the room hears: the ring this window keeps, and the report from the
    /// stream to the device. The picture waits for both, so it shows a moment
    /// of the file when the sound for that moment is heard. The ring's depth
    /// is smoothed because it wobbles by a few milliseconds per graph cycle,
    /// and a picture that jumped with it would judder.
    fn hold(&mut self) -> Duration {
        let queued = self.audio.as_ref().map(AudioOut::queued_seconds);
        let Some(position) = self.sound_position() else {
            return Duration::ZERO;
        };
        if !position.latency_seconds.is_finite() {
            return Duration::ZERO;
        }
        let queued = queued.unwrap_or(0.0);
        let sample = queued + position.latency_seconds;
        // One pole, about a fifth of a second of frames: slow enough that a
        // graph cycle's wobble never reaches the picture, fast enough that a
        // real change is followed.
        self.hold_seconds = Some(match self.hold_seconds {
            None => sample,
            Some(previous) => previous + (sample - previous) * 0.15,
        });
        let seconds = self.hold_seconds.unwrap_or(sample) + self.hold_correction;
        Duration::from_secs_f64(seconds.clamp(0.0, MAX_HOLD.as_secs_f64()))
    }

    /// Drain what has arrived and report where the decoder is.
    pub(crate) fn poll(&mut self) -> VideoState {
        if let Some((arrived, frame)) = self.frames.take() {
            self.pending.push_back((arrived, frame));
        }
        if self.finished {
            return VideoState::Ended;
        }
        match self.child.try_wait() {
            Ok(Some(status)) => {
                self.finished = true;
                if !status.success() {
                    let text = std::fs::read_to_string(&self.stderr_path).unwrap_or_default();
                    let reason = text
                        .lines()
                        .rev()
                        .find(|line| line.contains("planeweaver-ffmpeg:"))
                        .or_else(|| text.lines().rev().find(|line| !line.trim().is_empty()))
                        .map(|line| line.trim())
                        .map(|line| {
                            line.strip_prefix("planeweaver-ffmpeg: ")
                                .unwrap_or(line)
                                .to_string()
                        })
                        .filter(|line| !line.is_empty())
                        .unwrap_or_else(|| format!("the decoder exited with {status}"));
                    let reason = if reason.chars().count() > 300 {
                        reason.chars().take(300).collect::<String>()
                    } else {
                        reason
                    };
                    return VideoState::Failed(reason);
                }
                if self.latest.is_some() || !self.pending.is_empty() {
                    VideoState::Ended
                } else {
                    self.finished = true;
                    VideoState::Failed(pw_i18n::t("media.error.no_video_picture").to_string())
                }
            }
            Ok(None) => VideoState::Running,
            Err(error) => VideoState::Failed(error.to_string()),
        }
    }

    /// Frames the window never saw because a newer one had arrived.
    pub(crate) fn dropped_frames(&self) -> u64 {
        self.frames.dropped.load(Ordering::Relaxed)
    }

    /// The newest frame that is old enough to be shown, if any.
    ///
    /// A window painting slower than the video skips the frames in between
    /// instead of falling further behind: every frame that has come due is
    /// dropped except the last.
    pub(crate) fn take_due(&mut self) -> Option<DecodedFrame> {
        let hold = self.hold();
        let now = Instant::now();
        let mut due = None;
        while let Some((arrived, _)) = self.pending.front() {
            if now.saturating_duration_since(*arrived) < hold {
                break;
            }
            due = self.pending.pop_front().map(|(_, frame)| frame);
        }
        if due.is_some() {
            self.latest = due;
        }
        self.latest.take()
    }
}

impl Drop for VideoPlayer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_file(&self.stderr_path);
    }
}

/// Read whole frames from the decoder until it closes its output.
///
/// This never waits for the window: it keeps reading so the decoder is never
/// blocked on a slow paint, and keeps the newest frame for the window to
/// take.
fn pump_frames(
    mut stdout: std::process::ChildStdout,
    frame_size: usize,
    header_bytes: usize,
    slot: Arc<FrameSlot>,
) {
    let mut frame = vec![0u8; frame_size];
    let mut header = [0u8; FRAME_HEADER_BYTES];
    // The runner's description block comes before the first frame. An older
    // runner writes a frame header there instead; that header is kept and
    // used as the first frame's rather than read again.
    let mut first_header = None;
    if header_bytes > 0 {
        if stdout.read_exact(&mut header).is_err() {
            slot.closed.store(true, Ordering::Relaxed);
            return;
        }
        if &header[0..4] == INFO_MAGIC {
            let seconds = f64::from_le_bytes(header[8..16].try_into().unwrap_or([0; 8]));
            if seconds.is_finite() && seconds > 0.0 {
                slot.set_duration(seconds);
            }
        } else {
            first_header = Some(header);
        }
    }
    loop {
        let pts = if header_bytes > 0 {
            let header = match first_header.take() {
                Some(header) => header,
                None => {
                    if stdout.read_exact(&mut header).is_err() {
                        slot.closed.store(true, Ordering::Relaxed);
                        return;
                    }
                    header
                }
            };
            if &header[0..4] != FRAME_MAGIC {
                slot.closed.store(true, Ordering::Relaxed);
                return;
            }
            Some(f64::from_le_bytes(
                header[8..16].try_into().unwrap_or([0; 8]),
            ))
        } else {
            None
        };
        match stdout.read_exact(&mut frame) {
            Ok(()) => slot.put(
                Instant::now(),
                DecodedFrame {
                    pts,
                    bytes: frame.clone(),
                },
            ),
            Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => {
                slot.closed.store(true, Ordering::Relaxed);
                return;
            }
            Err(_) => {
                slot.closed.store(true, Ordering::Relaxed);
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::DecoderKind;
    use std::path::Path;

    #[test]
    fn a_bundled_runner_and_a_full_ffmpeg_are_told_apart() {
        assert_eq!(
            DecoderKind::of(Path::new("/x/planeweaver-ffmpeg")),
            DecoderKind::Runner
        );
        assert_eq!(
            DecoderKind::of(Path::new(r"C:\x\planeweaver-ffmpeg.exe")),
            DecoderKind::Runner
        );
        assert_eq!(
            DecoderKind::of(Path::new("/usr/bin/ffmpeg")),
            DecoderKind::Cli
        );
        assert_eq!(
            DecoderKind::of(Path::new(r"C:\x\ffmpeg.exe")),
            DecoderKind::Cli
        );
    }
}
