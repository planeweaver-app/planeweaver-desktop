//! The model both windows read, and the input that drives it.

use super::*;

use pw_app::share::Placement as PolicyPlacement;

/// What F11 in the DM's window does with the current state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PlayerFullscreenAction {
    None,
    Gpui,
    Niri,
}

/// The DM's F11 dispatch: only a real F11, not while typing or in a trace
/// run, and only while a players' window exists. The chosen placement says
/// whether GPUI's own toggle is enough or niri's IPC must be asked.
pub(crate) fn player_fullscreen_action(
    key: &str,
    typing: bool,
    ignore_input: bool,
    has_player: bool,
    placement: PolicyPlacement,
) -> PlayerFullscreenAction {
    if ignore_input || typing || !key.eq_ignore_ascii_case("f11") || !has_player {
        return PlayerFullscreenAction::None;
    }
    match placement {
        PolicyPlacement::LiveIpc => PlayerFullscreenAction::Niri,
        PolicyPlacement::DisplayId | PolicyPlacement::CompositorDecides => {
            PlayerFullscreenAction::Gpui
        }
    }
}

/// Leave the players' preview when a DM action asks for the map.
///
/// The preview is a view of the players' picture; selecting a tool or
/// changing the map is a DM action, so the window must be back on the DM's
/// own view by the time that action is drawn.
pub(crate) fn leave_players_view(app: &mut crate::App) -> bool {
    if app.player_view {
        app.set_player_view(false);
        true
    } else {
        false
    }
}

/// Whether the players' preview was entered before a map change.
pub(crate) fn preview_is_stale(app: &crate::App, preview_revision: u64) -> bool {
    app.player_view && app.document.revision.counter != preview_revision
}

/// Open the Tokens panel on a token that was just placed.
///
/// `before` is the token count at the press. A placement is the only thing
/// that grows it; when it did, the new token becomes the selection and the
/// panel opens ready to edit it.
pub(crate) fn reveal_new_token(app: &mut crate::App, before: usize) -> bool {
    if app.document.tokens.len() <= before {
        return false;
    }
    let Some(id) = app.document.tokens.last().map(|token| token.id) else {
        return false;
    };
    app.open_tokens();
    app.select_token(id);
    app.flush_publish();
    true
}

// ---------------------------------------------------------------------------
// The model both windows read

/// Adopt a finished load as the editor's map, naming the file that was asked
/// for.
///
/// [`crate::App::adopt_loaded`] takes the map's path, not its session's: the
/// path is what the identity card, the map library and the recent list show.
/// Handing it `LoadedMap::session` (the `.planeweaver.json` beside the image)
/// made every start-screen open name the fog file as the map.
fn adopt_map(
    app: &mut crate::App,
    path: &std::path::Path,
    loaded: crate::LoadedMap,
    from_home: bool,
) {
    app.adopt_loaded(path, loaded, from_home);
}

/// Measurement scaffolding: one map open, timed from the request to the
/// first frame that draws it.
pub(crate) struct OpenTrace {
    pub(crate) requested: Instant,
    pub(crate) loaded: Option<Instant>,
    pub(crate) installed: Option<Instant>,
    /// Whether the load ran on a background thread (the after side) rather
    /// than on the UI thread (the before side).
    pub(crate) background: bool,
}

/// A loaded map waiting for one overlay frame before it is installed.
pub(crate) struct PendingInstall {
    pub(crate) loaded: crate::LoadedMap,
    /// The map file that was asked for. Not `loaded.session`: the session is
    /// the fog's file beside the map, and adopting it as the map would name
    /// the wrong thing everywhere the path is shown or scanned.
    pub(crate) path: std::path::PathBuf,
    pub(crate) from_home: bool,
    pub(crate) trace: bool,
    pub(crate) requested: Instant,
    pub(crate) loaded_at: Instant,
}

/// A map being decoded and loaded on the background executor.
pub(crate) struct Opening {
    pub(crate) path: std::path::PathBuf,
    pub(crate) requested: Instant,
    pub(crate) from_home: bool,
    /// Whether this open is the measurement hook's, so the first frame is
    /// reported and the run quits.
    pub(crate) trace: bool,
    /// Advanced by the loading overlay's ticker, so the window keeps
    /// drawing while the decode runs.
    pub(crate) tick: u64,
    /// The stage the background loader has reached.
    pub(crate) stage: LoadStage,
    /// Where the loader writes its stage, sampled by the ticker.
    pub(crate) stage_source: std::sync::Arc<std::sync::atomic::AtomicU8>,
    /// The load finished and its document is being installed or uploaded.
    pub(crate) loaded: bool,
}

pub(crate) struct Model {
    /// The application state, driven through the shared model.
    pub(crate) app: crate::App,
    pub(crate) adapter: String,
    /// The scale factor of the last DM frame, so the pointer maps to the
    /// same map point the picture shows.
    pub(crate) scale: f32,
    pub(crate) last_size: (u32, u32),
    /// The last frame's logical size, which is what the chrome is laid out
    /// in and what the pointer is reported in.
    pub(crate) last_logical: (f32, f32),
    pub(crate) last_pointer: Option<(f32, f32)>,
    pub(crate) dm_handle: Option<AnyWindowHandle>,
    pub(crate) player_handle: Option<AnyWindowHandle>,
    /// The players' window title as written to the window (with the test
    /// tag), so niri IPC finds it by PID and exact title.
    pub(crate) player_window_title: Option<String>,
    /// The document revision the players' preview was entered at.
    ///
    /// A map change while the DM is looking at the players' picture is a DM
    /// action; the next frame returns to the DM view.
    pub(crate) preview_revision: u64,
    /// The GPU device and queue both windows render with, so the share
    /// button can open the players' window after startup.
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    /// Map and token textures the two windows share.
    pub(crate) shared_textures: std::sync::Arc<SharedTextures>,
    pub(crate) _player_closed: Option<Subscription>,
    pub(crate) _window_closed: Option<Subscription>,
    pub(crate) save_wake_pending: bool,
    /// The id of the system dialog request the shell has already launched,
    /// so a request is opened once and a result for an old one is ignored.
    pub(crate) home_dialog: Option<u64>,

    /// Until when the DM's gesture keeps the frame clock open.
    pub(crate) gesture_until: Option<Instant>,

    pub(crate) measure: Option<Measure>,
    /// Measurement scaffolding: drop pointer and key input.
    ///
    /// A trace run drives the application through the same methods the
    /// pointer and keys call, so real input arriving while it measures
    /// (a pointer over a rail button, a stray key) would change the brush
    /// in the middle of a run. Off unless asked for.
    pub(crate) ignore_input: bool,
    /// An open request whose first frame has not been drawn yet.
    pub(crate) open_trace: Option<OpenTrace>,
    /// A map being loaded in the background.
    pub(crate) opening: Option<Opening>,
    /// A finished map waiting for the overlay frame that names the upload.
    pub(crate) pending_install: Option<PendingInstall>,
    /// One frame is spent showing "Uploading" before the map frame blocks.
    pub(crate) install_after_overlay: bool,
    /// Counts the maps this window has adopted.
    ///
    /// The renderers cache uploaded textures by asset name and a map has a
    /// name of its own, so a new map is a new upload. The old map's texture
    /// would stay in the cache for the rest of the run, tens of megabytes
    /// per map; the two views watch this counter to drop their renderer (and
    /// with it the old textures) when the map changes.
    pub(crate) map_epoch: u64,
    /// Quit once the open trace has seen its first frame (a hook run).
    pub(crate) quit_after_open: bool,
    /// The tool dock starts collapsed to its icon column: the DM's map is
    /// the stage, and the seven tools keep their keycaps without the names.
    pub(crate) rail_collapsed: bool,
    /// The shortcut hint's measured content width, from the last frame. The
    /// pointer guard reads it before the next frame is laid out.
    pub(crate) hint_width: f32,
    /// The open token context menu, if any.
    pub(crate) context_menu: Option<ContextMenu>,
    /// The stack of transient reports over whatever screen is showing.
    pub(crate) toasts: ToastStack,
    /// The Share panel's shell side: the compositor policy, the casting
    /// child and the rule prompt.
    pub(crate) share: ShareRuntime,
    /// The frame trace and its scenario driver, when one was asked for.
    pub(crate) trace: Option<Trace>,
    pub(crate) input_log: bool,
    pub(crate) log_bounds: bool,
    pub(crate) last_bounds: Option<Bounds<Pixels>>,
}

impl Model {
    pub(crate) fn new(
        args: Args,
        adapter: String,
        device: wgpu::Device,
        queue: wgpu::Queue,
        cx: &mut Context<Self>,
    ) -> Self {
        let measure = Measure::from_env();
        let app = prepare_app(args);
        let preview_revision = app.document.revision.counter;

        let mut model = Self {
            app,
            adapter,
            scale: 1.0,
            last_size: (DM_WIDTH, DM_HEIGHT),
            last_logical: (DM_WIDTH as f32, DM_HEIGHT as f32),
            last_pointer: None,
            dm_handle: None,
            player_handle: None,
            player_window_title: None,
            preview_revision,
            device,
            queue,
            shared_textures: SharedTextures::new(),
            _player_closed: None,
            _window_closed: None,
            save_wake_pending: false,
            home_dialog: None,
            gesture_until: None,
            measure,
            ignore_input: std::env::var("PLANEWEAVER_GPUI_NO_INPUT")
                .is_ok_and(|value| value != "0"),
            open_trace: None,
            opening: None,
            pending_install: None,
            install_after_overlay: false,
            map_epoch: 0,
            quit_after_open: false,
            // Collapsed is the product default; the hook opens the dock
            // before the first frame for its screenshot.
            rail_collapsed: std::env::var("PLANEWEAVER_GPUI_RAIL")
                .map_or(true, |value| value != "open"),
            hint_width: HINT_MAX_WIDTH,
            context_menu: None,
            toasts: ToastStack::default(),
            share: ShareRuntime::default(),
            trace: Trace::from_env(),
            input_log: std::env::var("PLANEWEAVER_GPUI_LOG_INPUT").is_ok_and(|v| v != "0"),
            log_bounds: std::env::var("PLANEWEAVER_GPUI_LOG_BOUNDS").is_ok_and(|v| v != "0"),
            last_bounds: None,
        };
        model.configure_share(cx);
        model.seed_proof_toasts(cx);
        model.start_scenario(cx);
        model.start_open_hook(cx);
        model
    }

    /// Note that a gesture is in flight, so the next few frames are drawn on
    /// the display's clock rather than the pointer's.
    pub(crate) fn note_gesture(&mut self) {
        self.gesture_until = Some(Instant::now() + GESTURE_TAIL);
    }

    /// Whether the DM moved or zoomed in the last `GESTURE_TAIL`.
    ///
    /// Deliberately not "a button is down": a held brush that is not moving
    /// needs no frames, and the last motion's own request already draws the
    /// frame that shows it. The tail is what keeps frames coming between
    /// reports, which is the whole point.
    pub(crate) fn gesture_active(&self) -> bool {
        self.gesture_until
            .is_some_and(|until| Instant::now() < until)
    }
}

impl Model {
    pub(crate) fn map_point(&self, x: f32, y: f32) -> MapPoint {
        let (width, height) = self.last_size;
        let projection = view_projection(&self.app.camera, width, height, self.scale);
        projection.screen_to_map(MapPoint::new(x * self.scale, y * self.scale))
    }

    pub(crate) fn fit(&mut self, cx: &mut Context<Self>) {
        let (width, height) = self.last_size;
        self.fit_at(width, height, cx);
    }

    /// Fit the whole map into a viewport of this size.
    ///
    /// The players have their own camera (`App::player_camera` never reads
    /// this one), so fitting the DM's view is not a change to their picture.
    pub(crate) fn fit_at(&mut self, width: u32, height: u32, cx: &mut Context<Self>) {
        let (map_width, map_height) = self.app.document.size();
        self.app.camera.zoom = self.app.fit_zoom(width as f32, height as f32);
        self.app.camera.center = MapPoint::new(map_width / 2.0, map_height / 2.0);
        // The players have their own camera (`App::player_camera` never reads
        // the DM's), so fitting the DM's view moves nothing they can see.
        cx.notify();
    }

    pub(crate) fn set_tool(&mut self, tool: Tool, cx: &mut Context<Self>) {
        if leave_players_view(&mut self.app) {
            self.refresh_title(cx);
        }
        self.app.set_tool(tool);
        self.context_menu = None;
        cx.notify();
    }

    /// The facts every floating surface and the pointer guard need.
    pub(crate) fn chrome_input(&self) -> ChromeInput {
        ChromeInput {
            panel_open: self.app.panel_open(),
            tool: self.app.tool,
            rail_collapsed: self.rail_collapsed,
            nav_expanded: self.app.appearance.nav_expanded,
            share_open: self.app.share.open,
            hint_width: self.hint_width,
        }
    }

    /// Expand or collapse the tool dock. Choosing a tool leaves the dock as
    /// it is: the keys work in both states.
    pub(crate) fn toggle_rail(&mut self, cx: &mut Context<Self>) {
        self.rail_collapsed = !self.rail_collapsed;
        cx.notify();
    }

    /// Ask the panel strip for the state its toggle names.
    ///
    /// The request is what persists; the width still decides what is drawn.
    /// The toggle is drawn only where the labelled strip fits, so a press
    /// always changes the strip on screen.
    pub(crate) fn press_nav_toggle(&mut self, cx: &mut Context<Self>) {
        let expanded =
            super::chrome::nav_shows_labels(self.app.appearance.nav_expanded, self.last_logical.0);
        if self.app.set_nav_expanded(!expanded) {
            let _ = self.app.save_appearance();
        }
        cx.notify();
    }

    /// Run a token context-menu command and close the menu.
    pub(crate) fn run_selection_action(&mut self, action: SelectionAction, cx: &mut Context<Self>) {
        self.app.run_selection_action(action);
        self.context_menu = None;
        self.schedule_save_wake(cx);
        cx.notify();
    }

    /// Show either the DM's view or the players' preview.
    ///
    /// The switch's segments name the view they select, so this is not a
    /// toggle. A press that asks for the view already showing is a no-op: no
    /// title write and no repaint, rather than flipping to the other view.
    pub(crate) fn show_player_view(&mut self, preview: bool, cx: &mut Context<Self>) {
        if self.app.player_view == preview {
            return;
        }
        self.app.set_player_view(preview);
        if preview {
            self.preview_revision = self.app.document.revision.counter;
        }
        self.refresh_title(cx);
        cx.notify();
    }

    /// Put the application's view name on the DM window after a view switch.
    fn refresh_title(&self, cx: &mut Context<Self>) {
        if let Some(handle) = self.dm_handle {
            let title = self.app.title();
            let _ = handle.update(cx, |_, window, _| window.set_window_title(&tagged(&title)));
        }
    }

    /// Press a segment of the DM/players switch.
    ///
    /// The segment names the view it selects, so this is the switch's action
    /// rather than a toggle. A press on the active segment changes nothing.
    pub(crate) fn press_view_segment(&mut self, index: usize, cx: &mut Context<Self>) {
        let before = self.app.player_view;
        super::chrome::apply_view_segment_press(&mut self.app, index);
        if self.app.player_view != before {
            if self.app.player_view {
                self.preview_revision = self.app.document.revision.counter;
            }
            self.refresh_title(cx);
            cx.notify();
        }
    }

    /// Switch the DM's window between their view and the players' preview.
    pub(crate) fn toggle_player_view(&mut self, cx: &mut Context<Self>) {
        self.show_player_view(!self.app.player_view, cx);
    }

    /// Toggle the players' window's fullscreen (F11 in either window).
    ///
    /// With no players' window this does nothing. On GPUI platforms the
    /// window's own fullscreen call is used. Under niri GPUI's request is a
    /// no-op, so the toggle goes through niri's IPC on the background
    /// executor and a failure lands in the DM's share notice.
    pub(crate) fn toggle_player_fullscreen(&mut self, cx: &mut Context<Self>) {
        let Some(handle) = self.player_handle else {
            return;
        };
        if self.app.share.policy.placement == PolicyPlacement::LiveIpc {
            let title = self
                .player_window_title
                .clone()
                .unwrap_or_else(|| tagged(&self.app.player_title()));
            let mirror = self.share.player_fullscreen.clone();
            let pid = std::process::id() as u64;
            cx.spawn(async move |this, cx| {
                let result = cx
                    .background_executor()
                    .spawn(async move {
                        super::placement::toggle_niri_player_fullscreen(pid, &title, &mirror)
                    })
                    .await;
                let _ = this.update(cx, |model, cx| {
                    const PREFIX: &str = "could not toggle the players' window fullscreen:";
                    match result {
                        Ok(()) => {
                            if model
                                .app
                                .share_notice
                                .as_deref()
                                .is_some_and(|notice| notice.starts_with(PREFIX))
                            {
                                model.app.share_notice = None;
                            }
                        }
                        Err(error) => {
                            model.app.share_notice = Some(format!("{PREFIX} {error}"));
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
            return;
        }
        let _ = handle.update(cx, |_, window, _| {
            toggle_player_fullscreen_gpui(window);
        });
    }

    /// The Share control: open or close the picker.
    ///
    /// It never stops a live share by itself. The picker shows the live
    /// destination and its own Stop action, so the same control opens the
    /// options whether or not something is being shared, exactly like a
    /// cast button.
    pub(crate) fn toggle_share(&mut self, cx: &mut Context<Self>) {
        if self.app.share.open {
            self.app.close_share();
        } else {
            self.open_share(cx);
        }
        cx.notify();
    }

    /// Open the players' window after startup, for a chosen destination.
    ///
    /// The window needs the application context, which an entity's click
    /// handler does not hold, so the work is handed to the app's executor.
    pub(crate) fn open_player_window(
        &mut self,
        destination: PlayerDestination,
        cx: &mut Context<Self>,
    ) {
        let model = cx.entity();
        let device = self.device.clone();
        let queue = self.queue.clone();
        cx.spawn(async move |_this, cx| {
            if let Err(error) =
                cx.update(|app| open_player_window_now(app, &model, device, queue, destination))
            {
                model.update(cx, |model, cx| {
                    model.share.opening_screen = false;
                    model.app.set_sharing(false, Some(error.to_string()));
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn open_panel(&mut self, panel: Panel, cx: &mut Context<Self>) {
        match panel {
            Panel::Library => {
                if self.app.library_open {
                    self.app.close_library();
                } else {
                    self.app.open_library();
                }
            }
            Panel::Characters => {
                if self.app.characters_open {
                    self.app.close_characters();
                } else {
                    self.app.open_characters();
                }
            }
            Panel::Tokens => {
                if self.app.tokens_open {
                    self.app.close_tokens();
                } else {
                    self.app.open_tokens();
                }
            }
            Panel::Media => {
                if self.app.media_open {
                    self.app.close_media();
                } else {
                    self.app.open_media();
                }
            }
            Panel::Notes => {
                if self.app.notes_open {
                    self.app.close_notes_panel();
                } else {
                    self.app.open_notes_panel();
                }
            }
            Panel::Settings => {
                if self.app.settings_open {
                    self.app.close_settings();
                } else if self.app.is_home() {
                    // The start screen's sheet is the same panel, scoped to
                    // what exists without a document.
                    self.app.open_home_settings();
                } else {
                    self.app.open_settings();
                }
            }
        }
        // The App has the panel flags; the shell follows them to keep the
        // open sheet and the pointer guard in step.
        cx.notify();
    }

    pub(crate) fn close_panels(&mut self, cx: &mut Context<Self>) {
        self.app.close_panels();
        cx.notify();
    }

    pub(crate) fn open_selected_map(&mut self, cx: &mut Context<Self>) {
        // The selected row is the campaign's list when one owns the open
        // map, and the pre-campaign directory list otherwise. Both are the
        // application's answer, so the key and the panel cannot disagree.
        let Some(path) = self.app.library_selected_path() else {
            let message = "no maps to open".to_string();
            self.app.library_error = Some(message.clone());
            eprintln!("planeweaver: {message}");
            return;
        };
        self.request_open_map(path, false, cx);
    }

    /// Start opening a map in the background.
    ///
    /// The decode, the fog grid and the session JSON all run on the
    /// background executor; the UI thread only installs the finished
    /// document. Until then the window keeps drawing the old screen and a
    /// loading card, and the new map appears whole in one frame.
    pub(crate) fn request_open_map(
        &mut self,
        path: std::path::PathBuf,
        from_home: bool,
        cx: &mut Context<Self>,
    ) {
        self.request_open_map_traced(path, from_home, false, cx);
    }

    fn request_open_map_traced(
        &mut self,
        path: std::path::PathBuf,
        from_home: bool,
        trace: bool,
        cx: &mut Context<Self>,
    ) {
        if leave_players_view(&mut self.app) {
            self.refresh_title(cx);
        }
        if self.opening.is_some() {
            return;
        }
        let grid = self.app.document.grid.square_size;
        let requested = Instant::now();
        if trace {
            eprintln!("planeweaver: open: requested {}", path.display());
        }
        let stage_source =
            std::sync::Arc::new(std::sync::atomic::AtomicU8::new(LoadStage::Decoding as u8));
        self.opening = Some(Opening {
            path: path.clone(),
            requested,
            from_home,
            trace,
            tick: 0,
            stage: LoadStage::Decoding,
            stage_source: stage_source.clone(),
            loaded: false,
        });
        self.app.library_error = None;
        self.start_opening_ticker(cx);
        cx.spawn(async move |this, cx| {
            let path_for_load = path.clone();
            let loaded = cx
                .background_executor()
                .spawn(async move {
                    crate::load_map_for_open_with_progress(&path_for_load, grid, &mut |stage| {
                        stage_source.store(stage as u8, std::sync::atomic::Ordering::Relaxed);
                    })
                })
                .await;
            let _ = this.update(cx, |model, cx| model.finish_open(loaded, cx));
        })
        .detach();
        cx.notify();
    }

    /// Install a map whose background load has finished.
    fn finish_open(&mut self, loaded: Result<crate::LoadedMap, String>, cx: &mut Context<Self>) {
        let Some(opening) = self.opening.as_mut() else {
            return;
        };
        match loaded {
            Ok(loaded) => {
                let loaded_at = Instant::now();
                if opening.trace {
                    eprintln!(
                        "planeweaver: open: loaded in {:.1} ms on a background thread",
                        loaded_at
                            .saturating_duration_since(opening.requested)
                            .as_secs_f64()
                            * 1000.0
                    );
                }
                opening.loaded = true;
                opening.stage = LoadStage::Uploading;
                self.pending_install = Some(PendingInstall {
                    loaded,
                    path: opening.path.clone(),
                    from_home: opening.from_home,
                    trace: opening.trace,
                    requested: opening.requested,
                    loaded_at,
                });
                self.install_after_overlay = true;
            }
            Err(error) => {
                let Some(opening) = self.opening.take() else {
                    return;
                };
                eprintln!(
                    "planeweaver: could not open {}: {error}",
                    opening.path.display()
                );
                if opening.from_home {
                    self.app.set_home_error(error);
                } else {
                    self.app.library_error = Some(error);
                }
            }
        }
        cx.notify();
    }

    /// Install a finished map, unless the overlay frame that names the
    /// upload has not been drawn yet.
    pub(crate) fn service_open_install(&mut self, cx: &mut Context<Self>) {
        if self.install_after_overlay {
            return;
        }
        let Some(pending) = self.pending_install.take() else {
            return;
        };
        self.install_pending(pending, cx);
    }

    /// The overlay frame that says "Uploading the first frame" was drawn;
    /// the next frame may install and upload the map.
    pub(crate) fn note_overlay_frame(&mut self, cx: &mut Context<Self>) {
        if self.install_after_overlay {
            self.install_after_overlay = false;
            cx.notify();
        }
    }

    fn install_pending(&mut self, pending: PendingInstall, cx: &mut Context<Self>) {
        let installed = Instant::now();
        let PendingInstall {
            loaded,
            path,
            from_home,
            trace,
            requested,
            loaded_at,
        } = pending;
        // The requested map file, not the session beside it: the session
        // path is only where the fog is saved.
        adopt_map(&mut self.app, &path, loaded, from_home);
        // The map's pixels are new, and the renderer's texture cache is keyed
        // by asset name; a fresh cache is what frees the old map's texture
        // and keeps this run at one map's worth of video memory.
        self.map_epoch = self.map_epoch.wrapping_add(1);
        self.shared_textures = SharedTextures::new();
        self.fit(cx);
        if from_home {
            if let Some(handle) = self.dm_handle {
                let title = self.app.title();
                let _ = handle.update(cx, |_, window, _| window.set_window_title(&tagged(&title)));
            }
        }
        if let Some(opening) = self.opening.as_mut() {
            opening.stage = LoadStage::Uploading;
        }
        if trace {
            self.open_trace = Some(OpenTrace {
                requested,
                loaded: Some(loaded_at),
                installed: Some(installed),
                background: true,
            });
            self.quit_after_open = true;
        }
    }

    /// Keep one frame coming while a map loads, so the loading card's
    /// progress moves instead of the window looking frozen.
    fn start_opening_ticker(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
            let again = this
                .update(cx, |model, cx| {
                    let Some(opening) = model.opening.as_mut() else {
                        return false;
                    };
                    opening.tick = opening.tick.wrapping_add(1);
                    if !opening.loaded {
                        let stage = LoadStage::from_u8(
                            opening
                                .stage_source
                                .load(std::sync::atomic::Ordering::Relaxed),
                        );
                        if opening.trace && stage != opening.stage {
                            eprintln!("planeweaver: open: stage {}", stage.label());
                        }
                        opening.stage = stage;
                    }
                    cx.notify();
                    true
                })
                .unwrap_or(false);
            if !again {
                break;
            }
        })
        .detach();
    }

    /// Measurement scaffolding: open a map after the window has settled,
    /// through the same call the library and the start screen make.
    ///
    /// Off unless `PLANEWEAVER_GPUI_OPEN_MAP` names a file. The delay lets
    /// the window finish its first frame, so the measured open is the
    /// interactive one and not cold start.
    pub(crate) fn start_open_hook(&mut self, cx: &mut Context<Self>) {
        let Ok(path) = std::env::var("PLANEWEAVER_GPUI_OPEN_MAP") else {
            return;
        };
        let after = std::env::var("PLANEWEAVER_GPUI_OPEN_AFTER_MS")
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(1200);
        // The "before" side of the measurement: the same load on the UI
        // thread, through the application's synchronous open.
        let synchronous =
            std::env::var("PLANEWEAVER_GPUI_OPEN_SYNC").is_ok_and(|value| value == "1");
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(after))
                .await;
            let _ = this.update(cx, |model, cx| {
                let path = std::path::PathBuf::from(path);
                if synchronous {
                    model.open_map_sync_traced(path, cx);
                } else {
                    model.request_open_map_traced(path, false, true, cx);
                }
            });
        })
        .detach();
    }

    /// The synchronous open, timed: the measurement's "before".
    pub(crate) fn open_map_sync_traced(
        &mut self,
        path: std::path::PathBuf,
        cx: &mut Context<Self>,
    ) {
        if leave_players_view(&mut self.app) {
            self.refresh_title(cx);
        }
        let requested = Instant::now();
        eprintln!("planeweaver: open: requested {}", path.display());
        match self.app.open_map(&path) {
            Ok(()) => {
                // The map's pixels are new: drop the renderer caches that
                // still hold the previous map's texture.
                self.map_epoch = self.map_epoch.wrapping_add(1);
                self.shared_textures = SharedTextures::new();
                let loaded = Instant::now();
                eprintln!(
                    "planeweaver: open: loaded in {:.1} ms (the UI thread was blocked)",
                    loaded.saturating_duration_since(requested).as_secs_f64() * 1000.0
                );
                self.open_trace = Some(OpenTrace {
                    requested,
                    loaded: Some(loaded),
                    installed: Some(loaded),
                    background: false,
                });
                self.quit_after_open = true;
                self.fit(cx);
            }
            Err(error) => eprintln!("planeweaver: open: {error}"),
        }
        cx.notify();
    }

    /// Measurement scaffolding: the first frame carrying a freshly opened
    /// map has been recorded.
    pub(crate) fn note_open_frame(&mut self) {
        let Some(trace) = self.open_trace.take() else {
            return;
        };
        let now = Instant::now();
        let since_request = now.saturating_duration_since(trace.requested).as_secs_f64() * 1000.0;
        let loaded = trace
            .loaded
            .map(|at| at.saturating_duration_since(trace.requested).as_secs_f64() * 1000.0)
            .unwrap_or(0.0);
        let install = trace
            .installed
            .map(|at| at.saturating_duration_since(trace.requested).as_secs_f64() * 1000.0)
            .unwrap_or(0.0);
        eprintln!(
            "planeweaver: open: first frame after {since_request:.1} ms; load {loaded:.1} ms \
             ({}), install {:.1} ms, frame work {:.1} ms",
            if trace.background {
                "background thread"
            } else {
                "UI thread"
            },
            install - loaded,
            since_request - install
        );
    }
}

/// Whether a press outside the Share picker dismisses it.
///
/// A live share keeps the card in place: its progress is the reason the DM
/// opened it, and a stroke on the map must not take that view away. With no
/// live share the card is a popover and the press dismisses it (and still
/// reaches the map in the same gesture).
pub(crate) fn dismisses_share_on_outside_press(sharing: bool) -> bool {
    !sharing
}

impl Model {
    pub(crate) fn mouse_down(
        &mut self,
        button: MouseButton,
        position: Point<Pixels>,
        modifiers: Modifiers,
        cx: &mut Context<Self>,
    ) {
        if self.ignore_input {
            return;
        }
        // The media window and the delete confirmation float over the app and
        // own every press on their pixels: a drag that pans a zoomed picture
        // must not also begin a stroke on the map below.
        if self.app.media_viewer_open() || self.app.media_delete_confirm().is_some() {
            return;
        }
        // A toast floats over the screen and owns the press it was clicked
        // through: Undo must not also begin a stroke on the map below.
        if self.toasts.items.iter().any(|toast| toast.hovered) {
            return;
        }
        self.note_gesture();
        let (x, y) = (position.x.as_f32(), position.y.as_f32());
        if self.input_log {
            eprintln!(
                "planeweaver: pointer down at {x:.0},{y:.0} in a window of {}x{} logical",
                self.last_logical.0, self.last_logical.1
            );
        }
        if let Some(menu) = self.context_menu.as_ref() {
            if menu.contains(x, y) {
                // The menu's own buttons handle the press; the map below
                // must not also begin a tool.
                return;
            }
            self.context_menu = None;
        }
        // The Maps sheet's card menu floats over the map outside the sheet.
        // A press on one of its rows belongs to that row; a press anywhere
        // else dismisses it without also beginning a stroke underneath.
        if let Some(menu) = self.app.library_menu.as_ref() {
            let (left, top) = crate::gpui_shell::home::panes::menu_origin(
                Some(menu.at),
                (self.last_logical.0 * 0.5, self.last_logical.1 * 0.5),
                self.last_logical,
                LIBRARY_MENU_SIZE,
            );
            let (width, height) = LIBRARY_MENU_SIZE;
            let inside = x >= left && x <= left + width && y >= top && y <= top + height;
            if !inside {
                self.app.library_close_menu();
                cx.notify();
            }
            return;
        }
        // The Media sheet's row menu is the tab's menu over the editor. A
        // press inside it belongs to the row; a press outside closes it and
        // must not begin a stroke on the map below.
        if let Some(menu) = self.app.media.menu.as_ref() {
            let layout = chrome_layout(
                self.last_logical.0,
                self.last_logical.1,
                self.chrome_input(),
            );
            let fallback = layout
                .panel
                .map(|panel| (panel.x + 20.0, panel.y + 96.0))
                .unwrap_or((self.last_logical.0 * 0.5, self.last_logical.1 * 0.5));
            let (left, top) = crate::gpui_shell::home::panes::menu_origin(
                menu.at,
                fallback,
                self.last_logical,
                MEDIA_MENU_SIZE,
            );
            let (width, height) = MEDIA_MENU_SIZE;
            let inside = x >= left && x <= left + width && y >= top && y <= top + height;
            if !inside {
                self.app.media_close_menu();
                cx.notify();
            }
            return;
        }
        // The Share popover is a floating card, not a mode. A press inside
        // it belongs to it; a press on a side sheet belongs to the sheet and
        // leaves the picker where it is, so the two stay usable together.
        if self.app.share.open {
            let layout = chrome_layout(
                self.last_logical.0,
                self.last_logical.1,
                self.chrome_input(),
            );
            let inside_menu = layout.share.contains(x, y)
                || layout.share_menu.is_some_and(|menu| menu.contains(x, y));
            if inside_menu {
                return;
            }
            if layout.panel.is_some_and(|panel| panel.contains(x, y)) {
                return;
            }
            // Everywhere else the press is the DM's: it dismisses the
            // picker and reaches the map in the same gesture. While a share
            // is live the picker stays, so its progress remains in view and
            // the DM can keep painting.
            if dismisses_share_on_outside_press(self.app.is_sharing()) {
                self.app.close_share();
                cx.notify();
            }
        }
        if !press_reaches_map(
            x,
            y,
            self.last_logical.0,
            self.last_logical.1,
            self.chrome_input(),
        ) {
            return;
        }
        self.app.modifiers = crate::Modifiers {
            shift: modifiers.shift,
            control: modifiers.control,
            alt: modifiers.alt,
        };
        let point = self.map_point(x, y);
        self.app.cursor = Some(point);
        self.last_pointer = Some((x, y));
        let tokens_before = self.app.document.tokens.len();
        match button {
            MouseButton::Middle => self.fit(cx),
            // The Select tool owns the right button: it opens the token
            // menu instead of shroud-painting. Every other tool leaves the
            // right button as the brush's second mode.
            MouseButton::Right if self.app.tool == Tool::Select => {
                let items = self.app.prepare_selection_menu(point);
                self.context_menu = Some(ContextMenu::new(
                    (x, y),
                    (self.last_logical.0, self.last_logical.1),
                    items,
                ));
                cx.notify();
            }
            // A ping is a left click, as the original's Mark tool is. The
            // right button has no second ping to place.
            MouseButton::Right if self.app.tool == Tool::Ping => {}
            MouseButton::Left | MouseButton::Right => {
                if self.app.tool == Tool::Viewport {
                    let tolerance = 12.0 * self.scale / self.app.camera.zoom.max(0.02);
                    self.app.begin_tool_with_tolerance(tolerance);
                } else {
                    self.app.begin_tool();
                }
                if self.app.tool == Tool::Token && reveal_new_token(&mut self.app, tokens_before) {
                    // The new token is now the panel's selection and the
                    // players have been given it; arm the write timer.
                    self.schedule_save_wake(cx);
                }
                cx.notify();
            }
            _ => {}
        }
    }

    pub(crate) fn mouse_up(&mut self, _button: MouseButton, cx: &mut Context<Self>) {
        if self.ignore_input {
            return;
        }
        if self.app.media_viewer_open() || self.app.media_delete_confirm().is_some() {
            return;
        }
        if self.app.notes_panel.split_drag.is_some() {
            self.app.notes_panel_end_split_drag();
            cx.notify();
        }
        self.note_gesture();
        let painted = self.app.painting.is_some();
        let moved_viewport = self.app.dragging_viewport();
        self.app.end_stroke();
        self.app.end_measure();
        let panned_selection = self.app.end_select_drag();
        if painted || moved_viewport || panned_selection {
            // The stroke's publish is the players' change, a viewport
            // drag is the players' camera moving, and a selection pan is
            // the DM's camera moving.
        }
        self.schedule_save_wake(cx);
        cx.notify();
    }

    /// Continue the Notes panel's divider drag from a pointer at `y`.
    ///
    /// The gesture is driven by the drag listener on the window root, not by
    /// the hover-gated move path: the Notes sheet occludes the root, so a
    /// move handler behind it would stop hearing the pointer as soon as the
    /// divider's own row was left.
    pub(crate) fn notes_split_drag(&mut self, y: f32, window_height: f32, cx: &mut Context<Self>) {
        if self.app.notes_panel.split_drag.is_none() {
            return;
        }
        let available = crate::notes_panel_body_height(window_height);
        self.app.notes_panel_drag_split(y, available);
        cx.notify();
    }

    pub(crate) fn mouse_move(
        &mut self,
        position: Point<Pixels>,
        pressed: Option<MouseButton>,
        modifiers: Modifiers,
        cx: &mut Context<Self>,
    ) {
        if self.ignore_input {
            return;
        }
        if self.app.media_viewer_open() || self.app.media_delete_confirm().is_some() {
            return;
        }
        // A divider drag belongs to the Notes sheet even though the pointer
        // is over chrome; it is the one chrome gesture the map's move path
        // must see, and it ends on the next release.
        if self.app.notes_panel.split_drag.is_some() {
            // A release outside the divider's row may never reach its own
            // on_mouse_up. The next move with no button is that release:
            // end the drag there without moving the divider.
            if pressed.is_none() {
                self.app.notes_panel_end_split_drag();
                cx.notify();
                return;
            }
            let y = position.y.as_f32();
            self.notes_split_drag(y, self.last_logical.1, cx);
            return;
        }
        if pressed.is_some() || modifiers.alt {
            self.note_gesture();
        }
        let (x, y) = (position.x.as_f32(), position.y.as_f32());
        if self.input_log {
            eprintln!(
                "planeweaver: pointer move {x:.0},{y:.0} pressed={}",
                pressed.is_some()
            );
        }
        if over_chrome(
            x,
            y,
            self.last_logical.0,
            self.last_logical.1,
            self.chrome_input(),
        ) {
            self.last_pointer = Some((x, y));
            return;
        }
        if self
            .context_menu
            .as_ref()
            .is_some_and(|menu| menu.contains(x, y))
        {
            self.last_pointer = Some((x, y));
            return;
        }
        self.app.modifiers = crate::Modifiers {
            shift: modifiers.shift,
            control: modifiers.control,
            alt: modifiers.alt,
        };
        let point = self.map_point(x, y);
        let previous = self.last_pointer.replace((x, y));

        // A release outside the window is never delivered on Wayland; the
        // first move back inside sees no button and ends the stroke there.
        if pressed.is_none() && self.app.painting.is_some() {
            self.mouse_up(MouseButton::Left, cx);
            return;
        }
        if pressed.is_none() && self.app.dragging_selection() {
            self.mouse_up(MouseButton::Left, cx);
            return;
        }

        if modifiers.alt {
            // Alt pans, in screen pixels so the map follows the pointer.
            if let Some((px, py)) = previous {
                self.app.pan_by_screen(x - px, y - py);
                // The players' camera is their own; the DM panning is not a
                // change to the picture they see.
                cx.notify();
            }
            self.app.cursor = Some(point);
            return;
        }

        self.app.cursor = Some(point);
        if self.app.dragging_selection() {
            // A selection pan moves the DM's camera only, and a token drag
            // edits the working copy until the next publish.
            self.app.update_select_drag(point);
            cx.notify();
            return;
        }
        if self.app.measure_dragging() {
            // The ruler is the DM's own view state: no publish, no save,
            // and no camera change.
            if self.app.update_measure(point) {
                cx.notify();
            }
            return;
        }
        if self.app.dragging_viewport() {
            self.app.update_viewport_drag(point);
            self.schedule_save_wake(cx);
            cx.notify();
            return;
        }
        if self.app.painting.is_some() {
            // One stamp per frame, not per pointer report.
            self.app.paint_later(point);
            cx.notify();
        }
    }

    pub(crate) fn wheel(
        &mut self,
        position: Point<Pixels>,
        delta: ScrollDelta,
        cx: &mut Context<Self>,
    ) {
        if self.ignore_input {
            return;
        }
        // The media window's wheel zooms its own picture; the map below must
        // not move with it.
        if self.app.media_viewer_open() {
            return;
        }
        let (x, y) = (position.x.as_f32(), position.y.as_f32());
        if self
            .context_menu
            .as_ref()
            .is_some_and(|menu| menu.contains(x, y))
        {
            return;
        }
        if over_chrome(
            x,
            y,
            self.last_logical.0,
            self.last_logical.1,
            self.chrome_input(),
        ) {
            return;
        }
        let lines = match delta {
            ScrollDelta::Lines(point) => point.y,
            ScrollDelta::Pixels(point) => point.y.as_f32() / 50.0,
        };
        if lines != 0.0 {
            self.note_gesture();
            self.app.zoom(1.0 + lines * 0.1);
            // Zooming is the DM's camera; the players' picture does not move.
            cx.notify();
        }
    }

    pub(crate) fn key(&mut self, event: &KeyDownEvent, typing: bool, cx: &mut Context<Self>) {
        if self.ignore_input {
            return;
        }
        // The app's viewer owns Escape and Space while it is open: Escape
        // closes it and Space plays or pauses, instead of quitting or
        // switching the players' preview behind it.
        if self.app.media_viewer_open() {
            match event.keystroke.key.as_str() {
                "escape" => {
                    self.app.media_close_viewer();
                    cx.notify();
                    return;
                }
                "space" if !typing => {
                    self.app.media_toggle_pause();
                    cx.notify();
                    return;
                }
                _ => {}
            }
        }
        self.app.modifiers = crate::Modifiers {
            shift: event.keystroke.modifiers.shift,
            control: event.keystroke.modifiers.control,
            alt: event.keystroke.modifiers.alt,
        };
        let key = event.keystroke.key.as_str();
        // The note surface owns Escape and Ctrl/Cmd+S before the start
        // screen's campaign keys: Escape leaves the editor for the reader,
        // then the reader for the list. The platform modifier is checked
        // here because `Modifiers` has no Cmd flag.
        if self.app.is_home() {
            if let Some(note) = self.app.home().and_then(HomeState::note).cloned() {
                let save = event.keystroke.modifiers.control || event.keystroke.modifiers.platform;
                if key == "escape" {
                    if let Some(home) = self.app.home_mut() {
                        if note.mode == crate::NoteMode::Editor {
                            let _ = home.save_note();
                            if home.note().is_some_and(|open| {
                                !matches!(
                                    open.save,
                                    crate::NoteSave::ReadOnly
                                        | crate::NoteSave::ChangedOnDisk
                                        | crate::NoteSave::FolderGone
                                )
                            }) {
                                home.set_note_mode(crate::NoteMode::Reader);
                            }
                        } else if home.close_note() {
                            self.app.home_close_campaign();
                        }
                    }
                    cx.notify();
                    return;
                }
                if key == "backspace" && !typing && note.mode == crate::NoteMode::Reader {
                    if let Some(home) = self.app.home_mut() {
                        home.close_note();
                    }
                    cx.notify();
                    return;
                }
                if save && key == "s" {
                    if let Some(home) = self.app.home_mut() {
                        home.save_note();
                    }
                    cx.notify();
                    return;
                }
                if key == "e" && !typing && note.mode == crate::NoteMode::Reader {
                    if let Some(home) = self.app.home_mut() {
                        home.set_note_mode(crate::NoteMode::Editor);
                    }
                    cx.notify();
                    return;
                }
            }
        }
        // The start screen's keyboard is the application's own, and it owns
        // the modal in front; the tool, view and panel keys below never run.
        if self.app.is_home() {
            self.home_key(key, typing, cx);
            return;
        }
        if self.context_menu.is_some() {
            let escape = key == "escape";
            self.context_menu = None;
            if escape {
                cx.notify();
                return;
            }
        }
        // The Maps sheet's card menu is a pointer menu, but Escape must close
        // it as it closes every other one.
        if self.app.library_menu.is_some() {
            let escape = key == "escape";
            self.app.library_close_menu();
            if escape {
                cx.notify();
                return;
            }
        }
        // F11 toggles the players' window's fullscreen, in either window.
        // The typing guard is part of the dispatch, like every other key.
        if player_fullscreen_action(
            key,
            typing,
            self.ignore_input,
            self.player_handle.is_some(),
            self.app.share.policy.placement,
        ) != PlayerFullscreenAction::None
        {
            self.toggle_player_fullscreen(cx);
            return;
        }
        // A focused text field owns every printable key. Escape still
        // reaches the shell, so a label edit cannot trap the window.
        if typing && key != "escape" {
            return;
        }
        // The tool keys are global: a sheet being read must not swallow the
        // one gesture that changes what the pointer does. The number is the
        // tool's own number, so this table cannot drift from the palette.
        if let Some(tool) = key.parse::<u32>().ok().and_then(Tool::from_number) {
            self.set_tool(tool, cx);
            return;
        }
        // Ctrl+Tab and space are the view switch; they go through the same
        // method the chrome's control calls.
        if (key == "tab" && event.keystroke.modifiers.control) || key == "space" || key == "p" {
            self.toggle_player_view(cx);
            return;
        }
        let Some(code) = key_code(key) else {
            return;
        };
        // Enter in the map library opens the highlighted map. Route it
        // through the background loader rather than the application's
        // synchronous `open_selected_map`.
        if code == crate::Key::Enter && self.app.library_open {
            self.open_selected_map(cx);
            return;
        }
        if self.app.handle_key(code) {
            cx.quit();
            return;
        }
        // The camera and the published fog live in the App, so any key may
        // have moved the players' picture; one repaint per key is cheap and
        // cannot go stale.
        self.schedule_save_wake(cx);
        // `handle_key` may have opened or closed a sheet, which changes the
        // chrome's hit areas.
        cx.notify();
    }

    /// Serialise and write the session on the background executor.
    ///
    /// The UI hands over a snapshot (no undo stack) and is free while the
    /// JSON is built and the file is written. The shell is told when it is
    /// done so the live pill and its error state can update.
    pub(crate) fn service_deferred_save(&mut self, cx: &mut Context<Self>) {
        let Some(due) = self.app.save_due_at() else {
            return;
        };
        if Instant::now() < due || self.app.save_in_flight {
            return;
        }
        self.spawn_background_save(cx);
    }

    fn spawn_background_save(&mut self, cx: &mut Context<Self>) {
        let Some((path, document, generation)) = self.app.begin_background_save() else {
            return;
        };
        let epoch = self.app.save_epoch.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let serialize_started = Instant::now();
                    let body = match pw_store::serialize_map(&document) {
                        Ok(body) => body,
                        Err(error) => return Err(error.to_string()),
                    };
                    let serialized = serialize_started.elapsed();
                    if epoch.load(std::sync::atomic::Ordering::Relaxed) != generation {
                        // A newer edit or a manual save is already the
                        // truth; this snapshot must not reach the disk.
                        return Ok(());
                    }
                    let write_started = Instant::now();
                    let result = std::fs::write(&path, body).map_err(|error| error.to_string());
                    if result.is_ok() {
                        eprintln!(
                            "planeweaver: saved the fog to {} in {:.1} ms on the background \
                             thread (serialised in {:.1} ms)",
                            path.display(),
                            write_started.elapsed().as_secs_f64() * 1000.0,
                            serialized.as_secs_f64() * 1000.0
                        );
                    }
                    result
                })
                .await;
            let _ = this.update(cx, |model, cx| {
                model.app.finish_background_save(generation, result);
                model.schedule_save_wake(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Service the deferred save and publish, and wake for whichever comes
    /// due next.
    pub(crate) fn schedule_save_wake(&mut self, cx: &mut Context<Self>) {
        let save_due = if self.app.save_in_flight {
            None
        } else {
            self.app.save_due_at()
        };
        let due = match (save_due, self.app.publish_due_at()) {
            (Some(save), Some(publish)) => Some(save.min(publish)),
            (Some(save), None) => Some(save),
            (None, Some(publish)) => Some(publish),
            (None, None) => None,
        };
        let Some(due) = due else {
            return;
        };
        if self.save_wake_pending {
            return;
        }
        self.save_wake_pending = true;
        let delay = due.saturating_duration_since(Instant::now()) + Duration::from_millis(10);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, |model, cx| {
                model.save_wake_pending = false;
                model.service_deferred_save(cx);
                model.app.service_deferred_publish();
                // The other deferral (a save behind a publish) may still be
                // ahead; arm the timer for it again.
                model.schedule_save_wake(cx);
                cx.notify();
            });
        })
        .detach();
    }
}

impl Model {
    pub(crate) fn log_bounds(&mut self, bounds: Bounds<Pixels>) {
        if !self.log_bounds || self.last_bounds == Some(bounds) {
            return;
        }
        self.last_bounds = Some(bounds);
        eprintln!(
            "planeweaver: window bounds {:.0},{:.0} {:.0}x{:.0}",
            bounds.origin.x.as_f32(),
            bounds.origin.y.as_f32(),
            bounds.size.width.as_f32(),
            bounds.size.height.as_f32()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{adopt_map, leave_players_view, preview_is_stale, reveal_new_token};
    use crate::{App, Args, GlanceState, LoadedMap, Tool};
    use pw_core::Point;
    use std::path::{Path, PathBuf};

    fn app() -> App {
        App::new(Args {
            image: None,
            grid: 70,
            maps: Vec::new(),
            player_view: false,
            player_window: false,
            token_image: None,
            list_displays: false,
            capture: None,
            dump: None,
            list_extensions: None,
        })
    }

    /// A directory that cleans itself up.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir()
                .join(format!("planeweaver-shell-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A solid map of one size, so two maps differ in name, pixels and size.
    fn write_map(path: &Path, width: u32, height: u32, rgba: [u8; 4]) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        for _ in 0..width * height {
            pixels.extend_from_slice(&rgba);
        }
        image::RgbaImage::from_raw(width, height, pixels)
            .unwrap()
            .save(path)
            .unwrap();
    }

    /// A finished load, as the background loader hands it back.
    fn loaded(path: &Path) -> LoadedMap {
        crate::load_map_for_open(path, 70).expect("the map loads")
    }

    #[test]
    fn a_finished_load_adopts_the_map_that_was_asked_for() {
        // The shell hands the adopted document a path; it must be the map
        // file the DM chose, never the `.planeweaver.json` beside it. The
        // session is only where the fog is written, and adopting it as the
        // map made the identity card, the library and the recent list name
        // a JSON file.
        let temp = TempDir::new("adopt-path");
        let a = temp.path().join("a.png");
        let b = temp.path().join("b.png");
        write_map(&a, 300, 200, [40, 80, 140, 255]);
        write_map(&b, 500, 400, [200, 60, 40, 255]);
        let mut app = app();

        adopt_map(&mut app, &a, loaded(&a), false);
        assert_eq!(app.document.name, "a");
        let first = app.document.id;
        assert_eq!(app.document.size(), (300.0, 200.0));
        assert_eq!(app.map_path.as_deref(), Some(a.as_path()));
        assert_eq!(
            app.session.as_deref(),
            Some(crate::session_path(&a).as_path()),
            "the fog is still saved beside the map"
        );

        adopt_map(&mut app, &b, loaded(&b), false);
        assert_eq!(app.document.name, "b", "the second map is the document");
        assert_ne!(
            app.document.id, first,
            "a fresh document, not the first one"
        );
        assert_eq!(app.document.size(), (500.0, 400.0));
        assert_eq!(app.map_path.as_deref(), Some(b.as_path()));
    }

    #[test]
    fn a_new_token_opens_the_token_panel_on_that_token() {
        let mut app = app();
        app.set_tool(Tool::Token);
        app.cursor = Some(Point::new(350.0, 350.0));
        let before = app.document.tokens.len();
        app.begin_tool();
        assert_eq!(app.document.tokens.len(), before + 1);
        assert!(reveal_new_token(&mut app, before));
        let id = app.document.tokens.last().expect("the new token").id;
        assert!(app.tokens_open, "the Tokens panel opened");
        assert_eq!(app.token_selection.primary(), Some(id));
        assert_eq!(
            app.publish_state(),
            GlanceState::Live,
            "the new token reached the players"
        );
    }

    #[test]
    fn a_map_change_makes_the_players_preview_stale() {
        let mut app = app();
        app.set_player_view(true);
        let revision = app.document.revision.counter;
        assert!(!preview_is_stale(&app, revision));
        app.document.touch(pw_core::hlc::Hlc::new(9, 0, [0; 16]));
        assert!(preview_is_stale(&app, revision));
    }

    #[test]
    fn a_dm_action_leaves_the_players_preview() {
        let mut app = app();
        app.set_player_view(true);
        assert!(leave_players_view(&mut app));
        assert!(!app.player_view);
        assert!(!leave_players_view(&mut app), "already on the DM view");
    }

    #[test]
    fn f11_toggles_the_players_window_only_when_eligible() {
        use super::{player_fullscreen_action, PlayerFullscreenAction};
        use pw_app::share::Placement;

        // F11 with a players' window dispatches to GPUI's toggle, or to
        // niri's IPC on the compositor-owned placement.
        assert_eq!(
            player_fullscreen_action("f11", false, false, true, Placement::DisplayId),
            PlayerFullscreenAction::Gpui
        );
        assert_eq!(
            player_fullscreen_action("f11", false, false, true, Placement::LiveIpc),
            PlayerFullscreenAction::Niri
        );
        assert_eq!(
            player_fullscreen_action("F11", false, false, true, Placement::CompositorDecides),
            PlayerFullscreenAction::Gpui
        );

        // No window, a text field with the keyboard, a trace run that drops
        // input, or any other key does nothing.
        assert_eq!(
            player_fullscreen_action("f11", false, false, false, Placement::DisplayId),
            PlayerFullscreenAction::None,
            "no players' window"
        );
        assert_eq!(
            player_fullscreen_action("f11", true, false, true, Placement::DisplayId),
            PlayerFullscreenAction::None,
            "a focused text field owns the key"
        );
        assert_eq!(
            player_fullscreen_action("f11", false, true, true, Placement::DisplayId),
            PlayerFullscreenAction::None,
            "the trace hook drops input"
        );
        assert_eq!(
            player_fullscreen_action("f10", false, false, true, Placement::DisplayId),
            PlayerFullscreenAction::None
        );
    }
}
