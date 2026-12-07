//! What a DM frame does before and after the picture: the edit and the record.

use super::*;

impl Model {
    /// The work that has to happen at the top of a DM frame, before the draw
    /// list is built: the coalesced paint, the deferred save and the
    /// measurement's next step.
    pub(crate) fn frame_edit(
        &mut self,
        width: u32,
        height: u32,
        cx: &mut Context<Self>,
    ) -> FrameStats {
        if preview_is_stale(&self.app, self.preview_revision) {
            // A map change (fog, tokens, grid, settings or another document)
            // is a DM action: leave the players' picture.
            self.show_player_view(false, cx);
        }
        let started = Instant::now();
        if let Some(scenario) = self
            .trace
            .as_ref()
            .filter(|trace| trace.free_run)
            .map(|trace| trace.scenario)
        {
            let (step, over) = {
                let trace = self.trace.as_mut().expect("checked above");
                trace.step += 1;
                trace.input_at = Some(started);
                (
                    trace.step,
                    started.saturating_duration_since(trace.start) >= trace.run,
                )
            };
            if over {
                if let Some(trace) = self.trace.as_mut() {
                    trace.finished = true;
                }
                self.report_scenario_end();
                cx.quit();
                return FrameStats::default();
            }
            self.scenario_gesture(scenario, step, started, cx);
        }
        self.last_size = (width, height);
        if self
            .app
            .save_due_at()
            .is_some_and(|due| Instant::now() >= due)
        {
            self.service_deferred_save(cx);
        }
        if self
            .app
            .publish_due_at()
            .is_some_and(|due| Instant::now() >= due)
        {
            self.app.service_deferred_publish();
        }
        // Autosave: any change leaves a due time, and the shell must wake
        // for it even when no further input arrives.
        if self.app.save_due_at().is_some() || self.app.publish_due_at().is_some() {
            self.schedule_save_wake(cx);
        }

        let mut stats = FrameStats::default();
        let Some(measure) = self.measure.as_mut() else {
            self.app.paint_pending();
            if let Some(trace) = self.trace.as_mut() {
                trace.edit = started.elapsed();
            }
            return stats;
        };
        measure.frames += 1;
        match measure.phase {
            Phase::Boot => {
                measure.phase = Phase::Waiting;
                let window = self.dm_handle;
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(START_DELAY).await;
                    let _ = this.update(cx, |model, cx| {
                        if let Some(measure) = model.measure.as_mut() {
                            measure.phase = Phase::Warmup;
                            measure.warmup_left = WARMUP_FRAMES;
                        }
                        cx.notify();
                    });
                    let _ = window;
                })
                .detach();
            }
            Phase::Warmup => {
                self.app.paint_pending();
                measure.warmup_left = measure.warmup_left.saturating_sub(1);
                if measure.warmup_left == 0 {
                    if measure.quick {
                        self.start_idle(cx);
                    } else {
                        let (map_width, map_height) = self.app.document.size();
                        measure.stroke_phase = 0.0;
                        measure.stroke_previous = MapPoint::new(map_width * 0.5, map_height * 0.5);
                        measure.sustained_started = Instant::now();
                        self.app.cursor = Some(measure.stroke_previous);
                        self.app.begin_stroke(pw_core::brush::BrushMode::Reveal);
                        measure.phase = Phase::Sustained;
                    }
                }
            }
            Phase::Sustained => {
                let (map_width, map_height) = self.app.document.size();
                measure.stroke_phase += 0.007;
                let angle = measure.stroke_phase;
                let point = MapPoint::new(
                    map_width * (0.5 + 0.34 * angle.cos()),
                    map_height * (0.5 + 0.34 * angle.sin()),
                );
                self.app.cursor = Some(point);
                self.app.paint_later(point);
                let started = Instant::now();
                self.app.paint_pending();
                stats.edit_ms = started.elapsed().as_secs_f64() * 1000.0;
            }
            Phase::Latency => {
                if measure.latency_t0.is_none() {
                    // The same edit `fog_edit::stroke` performs for a real
                    // dab; the shell's stroke bookkeeping would add a
                    // publish and a deferred save that a latency probe is not
                    // asking about.
                    let i = measure.latency_index as f32;
                    let angle = i * 2.399_963;
                    let radius = 0.12 + 0.22 * ((i * 0.37).sin().abs());
                    let (map_width, map_height) = self.app.document.size();
                    let point = MapPoint::new(
                        map_width * (0.5 + radius * angle.cos()),
                        map_height * (0.5 + radius * angle.sin()),
                    );
                    let brush = pw_core::brush::Brush::circle(48.0);
                    let mode = if measure.latency_index % 2 == 0 {
                        pw_core::brush::BrushMode::Shroud
                    } else {
                        pw_core::brush::BrushMode::Reveal
                    };
                    let hlc = measure.hlc;
                    measure.hlc += 1;
                    let started = Instant::now();
                    pw_core::fog_edit::stroke(
                        &mut self.app.document,
                        &[point, point],
                        &brush,
                        mode,
                        Hlc::new(hlc, 0, [0; 16]),
                    );
                    measure.latency_t0 = Some(started);
                    measure.latency_to_image = None;
                }
                self.app.paint_pending();
            }
            Phase::Idle | Phase::Waiting => {
                self.app.paint_pending();
            }
        }
        if let Some(trace) = self.trace.as_mut() {
            trace.edit = started.elapsed();
        }
        stats
    }

    /// The work after the image exists, before GPUI presents the frame.
    pub(crate) fn frame_record(
        &mut self,
        stats: FrameStats,
        timing: &FrameTiming,
        width: u32,
        height: u32,
    ) {
        self.note_open_frame();
        if let Some(trace) = self.trace.as_mut() {
            if !trace.size_logged {
                trace.size_logged = true;
                use std::io::Write as _;
                let _ = writeln!(trace.out, "# window {width}x{height}");
            }
            trace.build = timing.build;
            trace.cost = timing.cost;
            trace.frame_end = Some(Instant::now());
            // The tool change is "drawn" when the frame that carries it has
            // been built; the present callback then stamps when it reached
            // the compositor.
            if let Some((at, tool)) = trace.pending_tool {
                if self.app.tool == tool {
                    trace.pending_tool = None;
                    trace.drawn_tool = Some((at, tool));
                }
            }
        }
        let (build, readback, swizzle, total) =
            (timing.build, timing.readback, timing.swizzle, timing.total);
        let Some(measure) = self.measure.as_mut() else {
            return;
        };
        measure.actual_size = Some((width, height));
        match measure.phase {
            Phase::Latency => {
                if measure.latency_t0.is_some() && measure.latency_to_image.is_none() {
                    measure.latency_to_image = measure
                        .latency_t0
                        .map(|t0| t0.elapsed().as_secs_f64() * 1000.0);
                }
            }
            Phase::Sustained => {
                measure.sustained_frames += 1;
                measure.sustained_edit.push(stats.edit_ms);
                measure.sustained_build.push(build.as_secs_f64() * 1000.0);
                measure
                    .sustained_readback
                    .push(readback.as_secs_f64() * 1000.0);
                measure
                    .sustained_swizzle
                    .push(swizzle.as_secs_f64() * 1000.0);
                measure
                    .sustained_total
                    .push(stats.edit_ms + total.as_secs_f64() * 1000.0);
                if measure.sustained_started.elapsed() >= SUSTAINED {
                    self.app.end_stroke();
                    // The measurement's own session write would land in the
                    // middle of the latency probes; do it now, once, and
                    // clear the deferral the stroke end scheduled.
                    self.app.save_due = None;
                    self.app.save_session();
                    measure.phase = Phase::Latency;
                    measure.latency_index = 0;
                    measure.latency_t0 = None;
                    measure.latency_to_image = None;
                }
            }
            _ => {}
        }
    }

    /// The frame after the image was presented: the latency's on-screen
    /// signal, and the request for the next measured frame.
    pub(crate) fn presented(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        if let Some(trace) = self.trace.as_mut() {
            if let Some((at, tool)) = trace.drawn_tool.take() {
                trace.switch_row(at, tool, now);
            }
            trace.frame_row(now);
            if trace.free_run && !trace.finished {
                // Keep the shell drawing: the free-run diagnostic's own demand.
                cx.notify();
            }
        }
        let Some(measure) = self.measure.as_mut() else {
            return;
        };
        if !matches!(
            measure.phase,
            Phase::Warmup | Phase::Sustained | Phase::Latency
        ) {
            return;
        }
        if measure.phase == Phase::Latency {
            if let Some(t0) = measure.latency_t0 {
                let to_screen = t0.elapsed().as_secs_f64() * 1000.0;
                let to_image = measure.latency_to_image.unwrap_or(0.0);
                measure.latency_samples.push((to_image, to_screen));
                if measure.latency_index + 1 >= LATENCY_SAMPLES {
                    self.start_idle(cx);
                    return;
                }
                measure.latency_index += 1;
                measure.latency_t0 = None;
                measure.latency_to_image = None;
            }
        }
        cx.notify();
    }
}
