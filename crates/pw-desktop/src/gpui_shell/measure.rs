//! The measurement sequence: fps, fog latency and the idle window.

use super::*;

pub(crate) fn mean(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.iter().sum::<f64>() / values.len() as f64
}

pub(crate) fn percentile(values: &mut [f64], p: f64) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let index = ((values.len() - 1) as f64 * p).round() as usize;
    values[index]
}

/// utime + stime in clock ticks, from /proc/self/stat.
pub(crate) fn cpu_ticks() -> u64 {
    let text = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
    let Some(close) = text.rfind(')') else {
        return 0;
    };
    let fields: Vec<&str> = text[close + 1..].split_whitespace().collect();
    let utime = fields
        .get(11)
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);
    let stime = fields
        .get(12)
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);
    utime + stime
}

pub(crate) fn ticks_per_second() -> f64 {
    #[cfg(unix)]
    {
        let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
        if hz > 0 {
            hz as f64
        } else {
            100.0
        }
    }
    #[cfg(not(unix))]
    {
        // `cpu_ticks` reads /proc/self/stat, which exists on Linux, not here.
        // On Windows the measurement reports no CPU time; it still compiles.
        100.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Phase {
    Boot,
    Waiting,
    Warmup,
    Sustained,
    Latency,
    Idle,
}

#[derive(Default)]
pub(crate) struct FrameStats {
    pub(crate) edit_ms: f64,
}

pub(crate) struct Measure {
    pub(crate) phase: Phase,
    pub(crate) size: (u32, u32),
    pub(crate) report_path: Option<String>,
    pub(crate) quick: bool,

    pub(crate) frames: u64,
    pub(crate) warmup_left: u64,

    pub(crate) sustained_started: Instant,
    pub(crate) sustained_frames: u64,
    pub(crate) sustained_edit: Vec<f64>,
    pub(crate) sustained_build: Vec<f64>,
    pub(crate) sustained_readback: Vec<f64>,
    pub(crate) sustained_swizzle: Vec<f64>,
    pub(crate) sustained_total: Vec<f64>,
    pub(crate) stroke_phase: f32,
    pub(crate) stroke_previous: MapPoint,

    pub(crate) latency_index: usize,
    pub(crate) latency_samples: Vec<(f64, f64)>,
    pub(crate) latency_t0: Option<Instant>,
    pub(crate) latency_to_image: Option<f64>,
    pub(crate) hlc: u64,

    pub(crate) idle_frames_start: u64,
    pub(crate) idle_cpu_start: u64,
    pub(crate) idle_frames: u64,
    pub(crate) idle_cpu_ticks: u64,
    pub(crate) settle_frames: u64,
    pub(crate) reported: bool,
    pub(crate) actual_size: Option<(u32, u32)>,
}

impl Measure {
    pub(crate) fn from_env() -> Option<Self> {
        std::env::var("PLANEWEAVER_GPUI_MEASURE")
            .ok()
            .filter(|value| value != "0")?;
        let size = std::env::var("PLANEWEAVER_GPUI_SIZE")
            .ok()
            .and_then(|value| parse_size(&value))
            .unwrap_or((1920, 1080));
        Some(Self {
            phase: Phase::Boot,
            size,
            report_path: std::env::var("PLANEWEAVER_GPUI_OUT").ok(),
            quick: std::env::var("PLANEWEAVER_GPUI_QUICK").is_ok_and(|value| value == "1"),
            frames: 0,
            warmup_left: WARMUP_FRAMES,
            sustained_started: Instant::now(),
            sustained_frames: 0,
            sustained_edit: Vec::new(),
            sustained_build: Vec::new(),
            sustained_readback: Vec::new(),
            sustained_swizzle: Vec::new(),
            sustained_total: Vec::new(),
            stroke_phase: 0.0,
            stroke_previous: MapPoint::new(0.0, 0.0),
            latency_index: 0,
            latency_samples: Vec::new(),
            latency_t0: None,
            latency_to_image: None,
            hlc: 2,
            idle_frames_start: 0,
            idle_cpu_start: 0,
            idle_frames: 0,
            idle_cpu_ticks: 0,
            settle_frames: 0,
            reported: false,
            actual_size: None,
        })
    }
}
impl Model {
    pub(crate) fn start_idle(&mut self, cx: &mut Context<Self>) {
        let Some(measure) = self.measure.as_mut() else {
            return;
        };
        measure.phase = Phase::Idle;
        measure.idle_frames = 0;
        measure.idle_cpu_ticks = 0;
        measure.settle_frames = 0;
        let start = measure.frames;
        eprintln!("planeweaver: gpui settle starts (no frame requested)");
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(IDLE_SETTLE).await;
            let _ = this.update(cx, |model, cx| {
                if let Some(measure) = model.measure.as_mut() {
                    measure.settle_frames = measure.frames - start;
                    measure.idle_frames_start = measure.frames;
                    measure.idle_cpu_start = cpu_ticks();
                }
                let _ = cx;
            });
            cx.background_executor().timer(IDLE).await;
            let _ = this.update(cx, |model, cx| {
                if let Some(measure) = model.measure.as_mut() {
                    measure.idle_frames = measure.frames - measure.idle_frames_start;
                    measure.idle_cpu_ticks = cpu_ticks().saturating_sub(measure.idle_cpu_start);
                }
                model.finish_measure(cx);
            });
        })
        .detach();
    }

    pub(crate) fn finish_measure(&mut self, cx: &mut Context<Self>) {
        let Some(measure) = self.measure.as_mut() else {
            return;
        };
        if measure.reported {
            return;
        }
        measure.reported = true;
        let (width, height) = measure.actual_size.unwrap_or(measure.size);
        let sustained_secs = SUSTAINED.as_secs_f64();
        let mut to_image: Vec<f64> = measure.latency_samples.iter().map(|s| s.0).collect();
        let mut to_screen: Vec<f64> = measure.latency_samples.iter().map(|s| s.1).collect();
        let mut frame_ms = measure.sustained_total.clone();
        let cpu_ms = measure.idle_cpu_ticks as f64 * 1000.0 / ticks_per_second();
        let report = serde_json::json!({
            "shell": "gpui",
            "adapter": self.adapter,
            "size": format!("{width}x{height}"),
            "window_px": measure.actual_size.map(|(w, h)| format!("{w}x{h}")),
            "map": {
                "width": self.app.document.grid.map_width,
                "height": self.app.document.grid.map_height,
                "asset": format!("{}x{}", self.app.map.width, self.app.map.height),
            },
            "fog": {
                "columns": self.app.document.fog_resolution().0,
                "rows": self.app.document.fog_resolution().1,
            },
            "sustained": {
                "seconds": sustained_secs,
                "frames": measure.sustained_frames,
                "fps": measure.sustained_frames as f64 / sustained_secs.max(0.001),
                "frame_ms_mean": mean(&frame_ms),
                "frame_ms_p95": percentile(&mut frame_ms, 0.95),
                "edit_ms_mean": mean(&measure.sustained_edit),
                "build_ms_mean": mean(&measure.sustained_build),
                "readback_ms_mean": mean(&measure.sustained_readback),
                "swizzle_ms_mean": mean(&measure.sustained_swizzle),
            },
            "latency": {
                "samples": measure.latency_samples.len(),
                "edit_to_image_ms": {
                    "mean": mean(&to_image),
                    "p50": percentile(&mut to_image, 0.50),
                    "p95": percentile(&mut to_image, 0.95),
                },
                "edit_to_screen_ms": {
                    "mean": mean(&to_screen),
                    "p50": percentile(&mut to_screen, 0.50),
                    "p95": percentile(&mut to_screen, 0.95),
                },
            },
            "idle": {
                "seconds": IDLE.as_secs_f64(),
                "settle_seconds": IDLE_SETTLE.as_secs_f64(),
                "settle_frames": measure.settle_frames,
                "frames": measure.idle_frames,
                "cpu_ticks": measure.idle_cpu_ticks,
                "cpu_ms": cpu_ms,
            },
            "chrome": {
                "saved": self.app.save_state().label(),
                "published": self.app.publish_state().label(),
            },
        })
        .to_string();
        eprintln!("planeweaver: GPUI REPORT {report}");
        if let Some(path) = measure.report_path.clone() {
            let _ = std::fs::write(&path, &report);
            eprintln!("planeweaver: wrote {path}");
        }
        let _ = std::fs::write("/tmp/opencode/gpui-shell-ready", &report);
        if let Some(handle) = self.dm_handle {
            let title = tagged(&format!("Planeweaver — GPUI {width}x{height} (ready)"));
            let _ = handle.update(cx, |_, window, _| window.set_window_title(&title));
        }
        // One repaint, after the idle window, so the screenshot shows the
        // frame that was measured.
        cx.notify();
    }
}
