//! The frame trace and its scenario driver: development scaffolding.

use super::*;

/// What the driver does to the application, one gesture per input report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scenario {
    /// No input at all: a frame only when something else asks for one.
    Static,
    /// A camera pan in screen pixels: the alt-drag and Move path.
    Pan,
    /// A camera zoom: the wheel path.
    Zoom,
    /// A tool change every 240 ms: the number keys and the rail.
    Tool,
    /// A brush stroke at 125 reports a second: the coalesced paint path.
    Paint,
    /// A stroke that ends every third of a second, so publish and save are
    /// in the run.
    Stroke,
    /// The whole-map action every half second.
    Whole,
    /// The players' view turned every report: the Viewport tool's drag.
    Viewport,
}

impl Scenario {
    pub(crate) fn from_env() -> Option<Self> {
        match std::env::var("PLANEWEAVER_GPUI_SCENARIO").ok()?.as_str() {
            "static" => Some(Scenario::Static),
            "pan" => Some(Scenario::Pan),
            "zoom" => Some(Scenario::Zoom),
            "tool" => Some(Scenario::Tool),
            "paint" => Some(Scenario::Paint),
            "stroke" => Some(Scenario::Stroke),
            "whole" => Some(Scenario::Whole),
            "viewport" => Some(Scenario::Viewport),
            _ => None,
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Scenario::Static => "static",
            Scenario::Pan => "pan",
            Scenario::Zoom => "zoom",
            Scenario::Tool => "tool",
            Scenario::Paint => "paint",
            Scenario::Stroke => "stroke",
            Scenario::Whole => "whole",
            Scenario::Viewport => "viewport",
        }
    }
}

/// One CSV line per presented frame, plus one per tool change.
const TRACE_HEADER: &str = "kind,frame,scenario,t_input_ms,edit_ms,build_ms,render_ms,wait_ms,copy_ms,frame_ms,latency_ms,interval_ms,present_ms,note";

/// The driver's input rate, in reports a second, unless the run says otherwise.
const DRIVER_HZ: u32 = 125;

/// The frame trace: per-frame attribution, present intervals and the latency
/// from an input to the frame that shows it.
pub(crate) struct Trace {
    pub(crate) out: std::io::BufWriter<std::fs::File>,
    pub(crate) start: Instant,
    pub(crate) scenario: Scenario,
    pub(crate) run: Duration,
    /// The previous frame's present mark, for the interval.
    pub(crate) prev_present: Option<Instant>,
    /// When the most recent input report arrived.
    pub(crate) input_at: Option<Instant>,
    /// The frame being drawn, filled in as it goes.
    pub(crate) edit: Duration,
    pub(crate) build: Duration,
    pub(crate) cost: FrameCost,
    pub(crate) frame_end: Option<Instant>,
    pub(crate) frames: u64,
    pub(crate) step: u64,
    /// A tool change the driver asked for, and has not seen drawn yet.
    pub(crate) pending_tool: Option<(Instant, Tool)>,
    /// A tool change that is in the frame now being presented.
    pub(crate) drawn_tool: Option<(Instant, Tool)>,
    /// The driver's period: one report every `period`.
    pub(crate) period: Duration,
    /// How long the window is given before the run starts: a resize the
    /// compositor owns (a fullscreen) lands here, not in the trace.
    pub(crate) wait: Duration,
    /// Present as fast as the shell will draw, with one input per frame,
    /// instead of waiting for a timer. A diagnostic, not a measurement of
    /// anything the DM does.
    pub(crate) free_run: bool,
    pub(crate) size_logged: bool,
    /// The process's CPU ticks when the run started.
    pub(crate) cpu_start: u64,
    pub(crate) dabs: u64,
    pub(crate) switches: u64,
    pub(crate) switches_seen: u64,
    pub(crate) finished: bool,
}

impl Trace {
    pub(crate) fn from_env() -> Option<Self> {
        let path = std::env::var("PLANEWEAVER_GPUI_TRACE").ok()?;
        let scenario = Scenario::from_env()?;
        let run = std::env::var("PLANEWEAVER_GPUI_SECONDS")
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
            .map(Duration::from_secs)
            .unwrap_or(Duration::from_secs(6));
        let file = std::fs::File::create(&path).ok()?;
        let mut out = std::io::BufWriter::new(file);
        use std::io::Write as _;
        let _ = writeln!(out, "{TRACE_HEADER}");
        let hz = std::env::var("PLANEWEAVER_GPUI_REPORT_HZ")
            .ok()
            .and_then(|value| value.parse::<u32>().ok())
            .filter(|hz| *hz > 0)
            .unwrap_or(DRIVER_HZ);
        Some(Self {
            out,
            start: Instant::now(),
            scenario,
            run,
            prev_present: None,
            input_at: None,
            edit: Duration::ZERO,
            build: Duration::ZERO,
            cost: FrameCost::default(),
            frame_end: None,
            frames: 0,
            step: 0,
            pending_tool: None,
            drawn_tool: None,
            period: Duration::from_micros(1_000_000 / hz as u64),
            wait: Duration::from_millis(
                std::env::var("PLANEWEAVER_GPUI_WAIT_MS")
                    .ok()
                    .and_then(|value| value.parse::<u64>().ok())
                    .unwrap_or(0),
            ),
            free_run: std::env::var("PLANEWEAVER_GPUI_FREE_RUN").is_ok_and(|value| value == "1"),
            size_logged: false,
            cpu_start: cpu_ticks(),
            dabs: 0,
            switches: 0,
            switches_seen: 0,
            finished: false,
        })
    }

    pub(crate) fn elapsed_ms(&self, at: Instant) -> f64 {
        at.saturating_duration_since(self.start).as_secs_f64() * 1000.0
    }

    pub(crate) fn input_ms(&self) -> f64 {
        self.input_at.map(|at| self.elapsed_ms(at)).unwrap_or(-1.0)
    }

    /// One presented frame. Called from the frame after the one it describes,
    /// which is when GPUI runs its next-frame callbacks.
    pub(crate) fn frame_row(&mut self, present: Instant) {
        self.frames += 1;
        let interval = self
            .prev_present
            .map(|previous| present.saturating_duration_since(previous));
        let latency = self
            .input_at
            .map(|input| present.saturating_duration_since(input));
        let row = FrameRow {
            frame: self.frames,
            scenario: self.scenario,
            t_input: self.input_ms(),
            edit: self.edit,
            build: self.build,
            cost: self.cost,
            total: self.edit + self.build + self.cost.total(),
            latency,
            interval,
            present: self.elapsed_ms(present),
            note: "",
        };
        let _ = write_row(&mut self.out, row);
        self.prev_present = Some(present);
        // The input this frame answered is spent; the next report starts a
        // new latency sample.
        self.input_at = None;
        self.frame_end = None;
        self.edit = Duration::ZERO;
        self.build = Duration::ZERO;
        self.cost = FrameCost::default();
    }

    pub(crate) fn switch_row(&mut self, at: Instant, tool: Tool, present: Instant) {
        self.switches_seen += 1;
        let latency = present.saturating_duration_since(at);
        let row = FrameRow {
            frame: self.frames,
            scenario: self.scenario,
            t_input: self.elapsed_ms(at),
            edit: Duration::ZERO,
            build: Duration::ZERO,
            cost: FrameCost::default(),
            total: Duration::ZERO,
            latency: Some(latency),
            interval: None,
            present: self.elapsed_ms(present),
            note: match tool {
                Tool::Select => "select",
                Tool::Reveal => "reveal",
                Tool::Shroud => "shroud",
                Tool::Token => "token",
                Tool::Viewport => "viewport",
                Tool::Measure => "measure",
                Tool::Ping => "ping",
            },
        };
        let _ = write_row(&mut self.out, row);
    }
}

struct FrameRow<'a> {
    frame: u64,
    scenario: Scenario,
    t_input: f64,
    edit: Duration,
    build: Duration,
    cost: FrameCost,
    total: Duration,
    latency: Option<Duration>,
    interval: Option<Duration>,
    present: f64,
    note: &'a str,
}

fn write_row(
    out: &mut std::io::BufWriter<std::fs::File>,
    row: FrameRow<'_>,
) -> std::io::Result<()> {
    use std::io::Write as _;
    let ms = |value: Duration| value.as_secs_f64() * 1000.0;
    writeln!(
        out,
        "frame,{},{},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{},{:.3},{}",
        row.frame,
        row.scenario.name(),
        row.t_input,
        ms(row.edit),
        ms(row.build),
        ms(row.cost.render),
        ms(row.cost.wait),
        ms(row.cost.copy),
        ms(row.total),
        row.latency.map(ms).unwrap_or(-1.0),
        row.interval.map(ms).unwrap_or(-1.0),
        row.present,
        row.note,
    )
}

// ---------------------------------------------------------------------------
// Driver hooks

#[derive(Debug, Clone)]
pub(crate) enum Step {
    /// Pick a tool by the name the palette uses.
    Tool(Tool),
    /// Set the brush's shape and radius, in fog texels.
    Brush(pw_core::brush::BrushShape, f32),
    /// Reveal a stroke between two points, given as fractions of the map.
    Reveal(f32, f32, f32, f32),
    /// A Select-tool click at a fraction of the map.
    Select(f32, f32),
    /// A Select-tool Ctrl+click at a fraction of the map.
    CtrlSelect(f32, f32),
    /// A Select-tool drag between two fractions of the map.
    Drag(f32, f32, f32, f32),
    /// A Measure-tool drag between two fractions of the map, in this mode.
    Measure(MeasureMode, f32, f32, f32, f32),
    Undo,
    Save,
    Copy,
    Paste,
    Duplicate,
    Delete,
}

fn numbers(value: &str) -> Vec<f32> {
    value
        .split([' ', ',', ':'])
        .filter_map(|token| token.trim().parse::<f32>().ok())
        .collect()
}

pub(crate) fn parse_steps(value: &str) -> Vec<Step> {
    let mut steps = Vec::new();
    for part in value.split(';') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        match part {
            "undo" => steps.push(Step::Undo),
            "save" => steps.push(Step::Save),
            "copy" => steps.push(Step::Copy),
            "paste" => steps.push(Step::Paste),
            "duplicate" => steps.push(Step::Duplicate),
            "delete" => steps.push(Step::Delete),
            _ => {
                if let Some(rest) = part.strip_prefix("tool ") {
                    match Tool::from_name(rest.trim()) {
                        Some(tool) => steps.push(Step::Tool(tool)),
                        None => eprintln!("planeweaver: `{rest}` is not a tool name"),
                    }
                } else if let Some(rest) = part.strip_prefix("brush ") {
                    let mut words = rest.split_whitespace();
                    let radius = words.next().and_then(|value| value.parse::<f32>().ok());
                    let shape = words.next();
                    match (radius, shape) {
                        (Some(radius), Some(shape)) => {
                            let shape = match shape {
                                "circle" => Some(pw_core::brush::BrushShape::Circle),
                                "square" => Some(pw_core::brush::BrushShape::Square),
                                _ => None,
                            };
                            match shape {
                                Some(shape) => steps.push(Step::Brush(shape, radius)),
                                None => eprintln!(
                                    "planeweaver: the brush step `{part}` needs circle or square"
                                ),
                            }
                        }
                        _ => eprintln!(
                            "planeweaver: the brush step `{part}` is `brush RADIUS circle|square`"
                        ),
                    }
                } else if let Some(rest) = part.strip_prefix("reveal ") {
                    let numbers = numbers(rest);
                    if numbers.len() == 4 {
                        steps.push(Step::Reveal(numbers[0], numbers[1], numbers[2], numbers[3]));
                    } else {
                        eprintln!("planeweaver: the step `{part}` needs four fractions");
                    }
                } else if let Some(rest) = part.strip_prefix("measure ") {
                    let mode = match rest.split_whitespace().next() {
                        Some("line") => Some(MeasureMode::Line),
                        Some("circle") => Some(MeasureMode::Circle),
                        Some("cone") => Some(MeasureMode::Cone),
                        Some("square") => Some(MeasureMode::Square),
                        _ => None,
                    };
                    let numbers = numbers(rest);
                    match (mode, numbers.len()) {
                        (Some(mode), 4) => steps.push(Step::Measure(
                            mode, numbers[0], numbers[1], numbers[2], numbers[3],
                        )),
                        (None, _) => {
                            eprintln!(
                                "planeweaver: the measure step `{part}` needs line, circle, cone or square"
                            )
                        }
                        _ => eprintln!("planeweaver: the step `{part}` needs four fractions"),
                    }
                } else if let Some(rest) = part.strip_prefix("select ") {
                    let numbers = numbers(rest);
                    if numbers.len() == 2 {
                        steps.push(Step::Select(numbers[0], numbers[1]));
                    } else {
                        eprintln!("planeweaver: the step `{part}` needs two fractions");
                    }
                } else if let Some(rest) = part.strip_prefix("ctrlselect ") {
                    let numbers = numbers(rest);
                    if numbers.len() == 2 {
                        steps.push(Step::CtrlSelect(numbers[0], numbers[1]));
                    } else {
                        eprintln!("planeweaver: the step `{part}` needs two fractions");
                    }
                } else if let Some(rest) = part.strip_prefix("drag ") {
                    let numbers = numbers(rest);
                    if numbers.len() == 4 {
                        steps.push(Step::Drag(numbers[0], numbers[1], numbers[2], numbers[3]));
                    } else {
                        eprintln!("planeweaver: the step `{part}` needs four fractions");
                    }
                } else {
                    eprintln!("planeweaver: the step `{part}` is not a step");
                }
            }
        }
    }
    steps
}

impl Model {
    /// Start the trace's driver: one input report every 8 ms (125 a second,
    /// a gaming mouse's rate), applied through the same `App` methods the
    /// pointer and the keys call, and a quit when the run is over.
    pub(crate) fn start_scenario(&mut self, cx: &mut Context<Self>) {
        let Some(scenario) = self.trace.as_ref().map(|trace| trace.scenario) else {
            return;
        };
        if scenario == Scenario::Paint {
            let radius = std::env::var("PLANEWEAVER_GPUI_BRUSH")
                .ok()
                .and_then(|value| value.parse::<f32>().ok())
                .unwrap_or(30.0);
            self.app.set_brush_shape(pw_core::brush::BrushShape::Circle);
            self.app.set_brush_radius(radius);
            let (width, height) = self.app.document.size();
            let start = MapPoint::new(width * 0.78, height * 0.5);
            self.app.cursor = Some(start);
            self.app.begin_stroke(pw_core::brush::BrushMode::Reveal);
        }
        let Some(trace) = self.trace.as_ref() else {
            return;
        };
        let period = trace.period;
        let wait = trace.wait;
        let free_run = trace.free_run;
        cx.spawn(async move |this, cx| {
            if !wait.is_zero() {
                cx.background_executor().timer(wait).await;
                // The run starts now: the frames before it were the window
                // being placed, and are not part of the measurement.
                let _ = this.update(cx, |model, cx| {
                    if let Some(trace) = model.trace.as_mut() {
                        trace.start = Instant::now();
                        trace.prev_present = None;
                        trace.frames = 0;
                        trace.step = 0;
                        trace.size_logged = false;
                        trace.cpu_start = cpu_ticks();
                    }
                    if free_run {
                        // Kick the frame chain: after this, each present asks
                        // for the next frame itself.
                        cx.notify();
                    }
                });
            }
            if free_run {
                // One input per frame, no timer: the shell draws as fast as it
                // can. A diagnostic for the present path, not a DM gesture.
                return;
            }
            loop {
                cx.background_executor().timer(period).await;
                let Ok(alive) = this.update(cx, |model, cx| model.scenario_tick(scenario, cx))
                else {
                    break;
                };
                if !alive {
                    break;
                }
            }
        })
        .detach();
    }

    /// One input report. Returns whether the run continues.
    pub(crate) fn scenario_tick(&mut self, scenario: Scenario, cx: &mut Context<Self>) -> bool {
        let now = Instant::now();
        let step = {
            let Some(trace) = self.trace.as_mut() else {
                return false;
            };
            if trace.finished {
                return false;
            }
            if now.saturating_duration_since(trace.start) >= trace.run {
                trace.finished = true;
                self.report_scenario_end();
                cx.quit();
                return false;
            }
            trace.step += 1;
            trace.input_at = Some(now);
            trace.step
        };
        self.scenario_gesture(scenario, step, now, cx);
        // `static` is the idle proof: it asks for no frame of its own, so a
        // run of it must present nothing at all until it ends.
        if scenario != Scenario::Static {
            cx.notify();
        }
        true
    }

    /// The gesture itself, through the same `App` methods the pointer and the
    /// keys call.
    pub(crate) fn scenario_gesture(
        &mut self,
        scenario: Scenario,
        step: u64,
        now: Instant,
        cx: &mut Context<Self>,
    ) {
        match scenario {
            Scenario::Static => {}
            Scenario::Pan => {
                // Four screen pixels a report, reversing every third of a
                // second, so the map stays under the camera and the frame is
                // never mostly emptied background.
                self.note_gesture();
                let direction = if (step / 40).is_multiple_of(2) {
                    1.0
                } else {
                    -1.0
                };
                self.app.pan_by_screen(4.0 * direction, 1.5 * direction);
                // The pointer handler does not mark the players' picture
                // changed for a camera move; the driver must not either.
            }
            Scenario::Zoom => {
                self.note_gesture();
                let factor = if (step / 62).is_multiple_of(2) {
                    0.996
                } else {
                    1.004
                };
                self.app.zoom(factor);
            }
            Scenario::Tool => {
                if step.is_multiple_of(30) {
                    let tools = [
                        Tool::Select,
                        Tool::Reveal,
                        Tool::Shroud,
                        Tool::Token,
                        Tool::Viewport,
                    ];
                    let next = tools[((step / 30) as usize) % tools.len()];
                    self.set_tool(next, cx);
                    if let Some(trace) = self.trace.as_mut() {
                        trace.switches += 1;
                        trace.pending_tool = Some((now, next));
                    }
                }
            }
            Scenario::Paint => {
                self.note_gesture();
                // A synthetic pointer leave can end a stroke the driver did
                // not end; re-arm so every report of the run is a dab.
                if self.app.painting.is_none() {
                    self.app.begin_stroke(pw_core::brush::BrushMode::Reveal);
                }
                let t = step as f32 * 0.012;
                let (width, height) = self.app.document.size();
                let point = MapPoint::new(
                    width * (0.5 + 0.28 * t.cos()),
                    height * (0.5 + 0.28 * t.sin()),
                );
                self.app.cursor = Some(point);
                self.app.paint_later(point);
                if let Some(trace) = self.trace.as_mut() {
                    trace.dabs += 1;
                }
            }
            Scenario::Stroke => {
                // Two seconds of strokes, then idle: the last end_stroke's
                // deferred save comes due while frames still run, so the
                // trace sees it.
                if step < 250 {
                    self.note_gesture();
                    if self.app.painting.is_none() {
                        self.app.begin_stroke(pw_core::brush::BrushMode::Reveal);
                    }
                    let t = step as f32 * 0.012;
                    let (width, height) = self.app.document.size();
                    let point = MapPoint::new(
                        width * (0.5 + 0.28 * t.cos()),
                        height * (0.5 + 0.28 * t.sin()),
                    );
                    self.app.cursor = Some(point);
                    self.app.paint_later(point);
                    if step.is_multiple_of(40) {
                        self.app.end_stroke();
                    }
                    if let Some(trace) = self.trace.as_mut() {
                        trace.dabs += 1;
                    }
                }
            }
            Scenario::Whole => {
                if step < 250 && step.is_multiple_of(60) {
                    let tool = if (step / 60).is_multiple_of(2) {
                        Tool::Reveal
                    } else {
                        Tool::Shroud
                    };
                    self.app.set_tool(tool);
                    self.app.whole_map();
                }
            }
            Scenario::Viewport => {
                // Two seconds of turning at a mouse's report rate, then
                // idle, so the deferred save that follows the drag is in the
                // trace.
                if step < 250 {
                    self.note_gesture();
                    let (width, height) = self.app.document.size();
                    self.app
                        .commit_player_view(pw_core::player_view::PlayerView::new(
                            MapPoint::new(width / 2.0, height / 2.0),
                            1.5,
                            (step as f32 * 0.5) % 360.0,
                        ));
                }
            }
        }
    }

    /// The driver's parting line: how many dabs it asked for, what the app did
    /// with them, and what the whole frame cost the process in CPU.
    ///
    /// The last number is the one the frame trace cannot give: our own work is
    /// timed inside `frame`, but GPUI's draw and its atlas upload happen after
    /// that, on the same thread. Whole-run CPU over frames puts a number on
    /// everything the UI thread did for a frame.
    pub(crate) fn report_scenario_end(&self) {
        let Some(trace) = self.trace.as_ref() else {
            return;
        };
        let cpu = cpu_ticks().saturating_sub(trace.cpu_start);
        let cpu_ms = cpu as f64 * 1000.0 / ticks_per_second();
        eprintln!(
            "planeweaver: trace end: {} frames, {} dabs, painting={}, pending={}, \
             cpu {:.0} ms over {:.1} s ({:.2} ms of CPU a frame)",
            trace.frames,
            trace.dabs,
            self.app.painting.is_some(),
            self.app.pending_paint.is_some(),
            cpu_ms,
            trace.start.elapsed().as_secs_f64(),
            cpu_ms / trace.frames.max(1) as f64,
        );
    }
}
