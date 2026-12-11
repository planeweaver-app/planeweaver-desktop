//! The players' window's video decoder process.
//!
//! Video is decoded outside the UI process: a trimmed FFmpeg front end
//! (`packaging/ffmpeg-runner.c`) is started with the players' window size,
//! reads one file, and writes BGRA frames to its standard output, paced by
//! the frames' own timestamps. A bounded queue of three frames sits between
//! it and GPUI: the decoder blocks when the window is behind, and the window
//! never waits for a decode. Audio is never opened.
//!
//! The decoder is found relative to the AppDir first (`PLANEWEAVER_FFMPEG`,
//! then beside the executable and in `../lib/planeweaver`), with a system
//! `ffmpeg` as a developer fallback. A missing or failed decoder is a
//! sentence for the Media sheet, never a black projector.
//!
//! Nothing here touches the document: a presentation is view state, and the
//! process is killed when the presentation stops, the window closes or the
//! application exits.

use super::*;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};

/// How many decoded frames may wait for the window. With the decoder paced
/// by its own timestamps, three frames is enough to ride out a slow paint
/// without letting a fast decoder run ahead into memory.
const QUEUE_FRAMES: usize = 3;

/// Which argument grammar the found decoder speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DecoderKind {
    /// Planeweaver's trimmed runner: `WIDTH HEIGHT FILE`.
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
    frames: Receiver<Vec<u8>>,
    revision: u64,
    width: u32,
    height: u32,
    latest: Option<Vec<u8>>,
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
    /// Start decoding `path` at the players' window size.
    pub(crate) fn start(
        path: &Path,
        width: u32,
        height: u32,
        revision: u64,
    ) -> Result<Self, String> {
        let (binary, kind) = locate_decoder()?;
        let width = width.max(2);
        let height = height.max(2);
        let frame_size = (width as usize)
            .saturating_mul(height as usize)
            .saturating_mul(4);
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
        match kind {
            DecoderKind::Runner => {
                command
                    .arg(width.to_string())
                    .arg(height.to_string())
                    .arg(path);
            }
            DecoderKind::Cli => {
                command
                    .args(["-v", "error", "-nostdin", "-re", "-i"])
                    .arg(path)
                    .args(["-map", "0:v:0", "-an", "-sn", "-dn"])
                    .arg("-vf")
                    .arg(format!(
                        "scale={width}:{height}:force_original_aspect_ratio=decrease,\
                         pad={width}:{height}:(ow-iw)/2:(oh-ih)/2"
                    ))
                    .args(["-pix_fmt", "bgra", "-f", "rawvideo", "-"]);
            }
        }
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::from(stderr));
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::process::CommandExt;
            // The decoder must not outlive a killed application.
            unsafe {
                command.pre_exec(|| {
                    libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
                    Ok(())
                });
            }
        }
        let mut child = command.spawn().map_err(|error| {
            let _ = std::fs::remove_file(&stderr_path);
            pw_i18n::t_args(
                "media.error.decoder_start",
                &[("reason", &error.to_string())],
            )
        })?;
        let stdout = child.stdout.take().ok_or_else(|| {
            let _ = child.kill();
            pw_i18n::t_args(
                "media.error.decoder_start",
                &[("reason", "the decoder's output was not available")],
            )
        })?;
        let (sender, frames) = sync_channel(QUEUE_FRAMES);
        std::thread::spawn(move || pump_frames(stdout, frame_size, sender));

        Ok(Self {
            child,
            frames,
            revision,
            width,
            height,
            latest: None,
            stderr_path,
            finished: false,
        })
    }

    /// The presentation revision this decoder belongs to.
    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    /// The size every frame is packed at.
    pub(crate) fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// The decoder process's id, for the proof that a stop reaps it.
    pub(crate) fn pid(&self) -> u32 {
        self.child.id()
    }

    /// Drain what has arrived and report where the decoder is.
    ///
    /// The newest frame wins: a window painting slower than the video skips
    /// the frames in between instead of falling further behind.
    pub(crate) fn poll(&mut self) -> VideoState {
        while let Ok(frame) = self.frames.try_recv() {
            self.latest = Some(frame);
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
                if self.latest.is_some() {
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

    /// The newest complete frame, if one has not been drawn yet.
    pub(crate) fn take_latest(&mut self) -> Option<Vec<u8>> {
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
fn pump_frames(
    mut stdout: std::process::ChildStdout,
    frame_size: usize,
    sender: SyncSender<Vec<u8>>,
) {
    let mut frame = vec![0u8; frame_size];
    loop {
        match stdout.read_exact(&mut frame) {
            Ok(()) => {
                // A full queue blocks here, which is the backpressure the
                // decoder needs to stay in step with the window.
                if sender.send(frame.clone()).is_err() {
                    return;
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => return,
            Err(_) => return,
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
