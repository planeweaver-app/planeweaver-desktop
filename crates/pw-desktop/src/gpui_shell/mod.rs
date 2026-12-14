//! The application's shell: the DM's window in GPUI, with gpui-kit chrome.
//!
//! It owns a [`App`] and drives it: the document, camera, fog, brush, tools,
//! tokens, publish, undo and session file all live in the library, and this
//! module adds the window around them. GPUI draws the map, GPUI delivers the
//! pointer and the keyboard, and gpui-kit's components draw the chrome.
//!
//! # The picture
//!
//! The map is still built by `pw-viewer` and drawn by `pw-render`; nothing in
//! this module draws a map or a fog. `pw-render` renders the draw list into a
//! `Bgra8Unorm` target - the channel order GPUI's atlas stores a picture in, so
//! no swap is needed - reads the pixels back through a buffer it reuses, and
//! copies them once into the image GPUI uploads. That round trip is the only
//! bridge GPUI offers for a texture produced by a different device; it is
//! 0.85-1.3 ms at 2560x1440, and `tools/gpui-shell/RESULTS-frame-path.md`
//! measures it in pieces.
//!
//! # The frame clock
//!
//! A frame is drawn when something asks for one, and GPUI parks the loop
//! between requests. Left to itself, that makes the *input device* the frame
//! clock: at 125 pointer reports a second against a 165 Hz panel, a third of
//! the frames are held for three or four vblanks and a drag stutters. So while
//! the DM is moving or zooming, the last [`GESTURE_TAIL`] of frames each ask
//! for the next one, and the display sets the rhythm. It ends when the gesture
//! does: an idle window still presents nothing at all.
//!
//! # The chrome
//!
//! The DM's control deck floats over the map in the lineage of Dungeon
//! Revealer Desktop: an identity card with the map mark, a tool dock that
//! starts as a narrow icon column, the save and publish pills with Share at
//! the top right, and one bottom row with the five sheet buttons, the DM /
//! Players switch centred on the window and a compact shortcut hint sized to
//! its contents. Every surface is opaque; nothing dims to a ghost while the
//! DM is looking at the map.
//!
//! The deck wears gpui-kit's own light and dark themes, dark by default, and
//! Settings offers the pair. Collapsed, the dock keeps all seven tools as
//! icons with their keycaps and folds only the names away; a toggle widens it
//! in place to the named rows. The brush panel and the Measure mode tiles sit
//! under it, or beside a compact dock, and belong to the tool in hand. The map library, token gallery
//! and settings are right-hand sheets over the shared `App` state; Share is a
//! dropdown under its control, because it is a short, transient decision and
//! not a place the DM works in.
//!
//! gpui-kit supplies the buttons, inputs, checkboxes, list rows, keycaps,
//! separators and icons (`gpui_kit::component`). Its `Badge` is a
//! notification count bubble, not a labelled status pill, and its `GroupBox`
//! sizes to its content rather than filling a fixed sheet, so the pill and
//! the floating cards are built from GPUI div primitives with the theme's
//! own colours. No behaviour depends on which of the two supplies the
//! surface.
//!
//! # Development hooks
//!
//! They exist for the proof and change nothing unless asked for:
//!
//! * `PLANEWEAVER_GPUI_SIZE=WxH` opens the DM's window at that size.
//! * `PLANEWEAVER_GPUI_MEASURE=1` runs the measurement sequence (fps, fog
//!   latency, idle) and writes its report to `PLANEWEAVER_GPUI_OUT`.
//! * `PLANEWEAVER_GPUI_REVEAL=1` paints one committed reveal stroke before
//!   the first frame, so a screenshot shows the fog's edge.
//! * `PLANEWEAVER_FOG_SIZE=WxH` sets the fog's resolution, so the measurement
//!   runs on the full 4096 over a real 2100x1400 map rather than on the
//!   smaller resolution that map would recommend. It is scaffolding, not a
//!   map feature.
//! * `PLANEWEAVER_GPUI_STEPS` runs driver steps (`tool NAME`, `brush RADIUS
//!   circle|square`, a one-segment paint, `measure line|circle|cone|square`,
//!   undo, save)
//!   through the same [`App`] methods the pointer and keys call, then quits.
//!   `PLANEWEAVER_GPUI_STEPS_KEEP=1` leaves the window open on that state,
//!   which is how a screenshot of a driven state is taken.
//! * `PLANEWEAVER_GPUI_PROBE` prints whether the fog covers a few points of
//!   the map after loading, then quits. The two together are the session
//!   round trip.
//! * `PLANEWEAVER_GPUI_HOME=form|form-fallback|path|file` opens that
//!   start-screen state before the first frame: the form, the form with the
//!   system dialog's typed fallback, the import dialog, or the Open map
//!   dialog. `picker` is accepted as the old name for `path`. `open`,
//!   `open:1` and `open:1:notes` open a campaign (by list position and
//!   section) for the start screen's proof pictures. `confirm-character:3`
//!   opens the first character's delete confirmation, and
//!   `character:3:0` opens its document screen.
//!   `PLANEWEAVER_GPUI_HOME_MAP=Hall.png` then opens that campaign's map
//!   through the same home path the map card uses, so the editor keeps the
//!   campaign and its Notes and Media sheets have a tree to show.
//! * `PLANEWEAVER_GPUI_PANEL=library|tokens|settings|share` opens one panel
//!   or the Share picker before the first frame, for its screenshot. Share
//!   is a popover, so it can be opened together with a sheet. With
//!   `PLANEWEAVER_GPUI_THEME_MENU=1` the Settings theme dropdown is open;
//!   `PLANEWEAVER_GPUI_SETTINGS_EDIT=grid:80` (or `token`) focuses that
//!   field with the text in it; and
//!   `PLANEWEAVER_GPUI_MEASURE_UNIT=metres` turns the measure toggle on;
//!   `PLANEWEAVER_GPUI_FOG_PRESET=fast|balanced|sharp` migrates the fog
//!   before the first frame.
//! * `PLANEWEAVER_GPUI_HINT_LOG=1` prints the hint row's available width, the
//!   four measured item widths and how many it keeps, once, at the first
//!   frame that draws the row.
//! * `PLANEWEAVER_GPUI_SHARE_PROBE=1` opens the Share panel, starts the
//!   players' window, prints the control's word, stops it and prints the word
//!   again. It is the headless proof for the Share control.
//! * `PLANEWEAVER_GPUI_TOKEN=X,Y` places one token at that fraction of the
//!   map, so the token panel's label editor has something to edit.
//! * `PLANEWEAVER_GPUI_TOKEN_SNAP=vertex` places that proof token on a grid
//!   vertex instead of the default cell centre.
//! * `PLANEWEAVER_GPUI_TOKEN_SELECT=Scout` selects the saved token with that
//!   label before the first frame, for the token panel's screenshot.
//! * `PLANEWEAVER_GPUI_SERVER_DECORATIONS=1` asks for server-side window
//!   decorations, so a window capture is the window without a client shadow
//!   margin. Off by default.
//! * `PLANEWEAVER_GPUI_LIBRARY_MENU=Name.png` opens that map card's menu in
//!   the Maps sheet before the first frame, at the sheet's card column, so a
//!   capture shows the right-click menu without a pointer.
//! * `PLANEWEAVER_GPUI_PANEL_SCROLL=600` starts the Maps or Tokens sheet at
//!   that scroll position, so a picture can show what is below the fold.
//! * `PLANEWEAVER_PLAYER_OUTPUT=NAME` names the niri output the players'
//!   window must land on. Without it, and on every other platform, a startup
//!   window picks a display that is not the DM's.
//! * `PLANEWEAVER_GPUI_VIEWPORT=X,Y,SCALE[,ROTATION]` places the players'
//!   frame before the first frame, through [`crate::App::commit_player_view`].
//! * `PLANEWEAVER_GPUI_TOOL=select|reveal|shroud|token|viewport|measure`
//!   holds one tool at startup, so a screenshot can show its rectangle or
//!   its brush controls. `PLANEWEAVER_GPUI_MEASURE_MODE=line|circle|cone|square`
//!   picks the Measure card's held tile.
//! * `PLANEWEAVER_GPUI_RAIL=open` expands the tool dock before the first
//!   frame, for its screenshot; the product default is collapsed.
//! * `PLANEWEAVER_GPUI_HOME_HOVER=N` marks the Nth campaign row as the one
//!   under the pointer before the first frame, so a picture can show the
//!   rail's selected and hovered states side by side.
//! * `PLANEWEAVER_GPUI_MEDIA_ROW=N` puts the highlight on that row of the
//!   Media tab or sheet; `PLANEWEAVER_GPUI_MEDIA_MENU=selected` opens the
//!   shared row menu on the selection, the state the context-menu key draws;
//!   `PLANEWEAVER_GPUI_MEDIA_MOVE=name.png>Folder` files one item through the
//!   same store call a drag uses, so its toast is on the picture.
//! * `PLANEWEAVER_GPUI_MEDIA_OPEN=name.ext` opens that media item in the
//!   app's own floating window before the first frame;
//!   `PLANEWEAVER_GPUI_MEDIA_ZOOM=fit|actual|250` gives a still its scale,
//!   `PLANEWEAVER_GPUI_MEDIA_PAN=x,y` its pan in points,
//!   `PLANEWEAVER_GPUI_MEDIA_MAXIMIZE=1` starts the window maximized, and
//!   `PLANEWEAVER_GPUI_MEDIA_PLAY_OVERLAY=1` draws the play control as the
//!   centred overlay instead of the control bar's left end (the bar is the
//!   product's default; the overlay is the design comparison);
//!   `PLANEWEAVER_GPUI_MEDIA_PAUSE_MS=3000` pauses a video at that moment,
//!   `PLANEWEAVER_GPUI_MEDIA_STOP_MS=3000` closes the window there, and
//!   `PLANEWEAVER_GPUI_MEDIA_CONFIRM` opens the delete confirmation that
//!   names it. None of them presents anything.
//! * `PLANEWEAVER_GPUI_MEDIA_PRESENT=path/under/media` presents that item
//!   through the Media sheet's own method before the first frame;
//!   `PLANEWEAVER_GPUI_MEDIA_ANGLE=45` turns it,
//!   `PLANEWEAVER_GPUI_MEDIA_SOUND=on` unmutes its sound and
//!   `PLANEWEAVER_GPUI_MEDIA_VOLUME=70` sets the sound's gain to 70 %, so a
//!   picture of a rotated presentation and the sound control are pictures of
//!   the product's own state. The mute and the gain are one application
//!   setting, shared by the sheet and the app's own player.
//!   `PLANEWEAVER_GPUI_PLAYER_VIEW=1` shows the DM's own preview of them.
//! * `PLANEWEAVER_GPUI_AV_TRACE=path.csv` writes one line per presented video
//!   frame — the moment of the file, the offset from the sound, and whether
//!   the sound stream had to pad or drop anything. It is the drift
//!   measurement; see `docs/media.md`.
//! * `PLANEWEAVER_GPUI_THEME=light` starts on the light theme; the product
//!   default is dark.
//! * `PLANEWEAVER_GPUI_TAG=abc123` ends every window title with ` [abc123]`,
//!   so a nested test session's windows can be told apart and found without
//!   looking at focus. Unset, titles are the product's own.
//! * `PLANEWEAVER_GPUI_TOAST=1` seeds the three severities and an Undo;
//!   `PLANEWEAVER_GPUI_TOAST_HOLD=1` pauses their clocks so a picture shows
//!   all of them.
//! * `PLANEWEAVER_DUMP_SIZE=WxH` with `--dump` sets the size of the
//!   offscreen picture; `--dump` itself writes no window and no chrome.
//!
//! # The frame trace
//!
//! `PLANEWEAVER_GPUI_TRACE=path.csv` writes one line per presented frame -
//! the edit, the draw-list build, the map pass, the wait for the GPU, the copy
//! into the image, the interval since the last frame and the latency from the
//! input to the frame that shows it - and `PLANEWEAVER_GPUI_SCENARIO` drives
//! what the run does: `pan`, `zoom`, `paint`, `tool` or `static`, at
//! `PLANEWEAVER_GPUI_REPORT_HZ` (125 by default), for
//! `PLANEWEAVER_GPUI_SECONDS`, after `PLANEWEAVER_GPUI_WAIT_MS` of settling
//! (a compositor-owned resize lands there, not in the trace).
//! `PLANEWEAVER_GPUI_PLAYER_TRACE=path.csv` writes the same kind of line for
//! the players' window - its stamp, size, render work, interval and whether
//! the frame actually redrew the map or reused the image - so "the players'
//! window draws only when its published state moves" can be measured.
//! `PLANEWEAVER_GPUI_FREE_RUN=1` drives one input per frame instead, with no
//! timer: the shell draws as fast as it will, which is a diagnostic, not
//! something a DM does. The driver applies its input through the same `App`
//! methods the pointer and the keys call; it does not exercise GPUI's event
//! dispatch, so its latency is the app's share of the user's latency.
//! `PLANEWEAVER_GPUI_NO_INPUT=1` drops pointer and key input while a trace
//! runs, so a stray report cannot change the brush mid-run.
//! `PLANEWEAVER_GPUI_OPEN_MAP=PATH` opens that map after the window has
//! settled (`PLANEWEAVER_GPUI_OPEN_AFTER_MS`, 1200 by default) and prints the
//! load, install and first-frame times. `PLANEWEAVER_GPUI_OPEN_SYNC=1` runs
//! the same load on the UI thread for the before side of the measurement;
//! without it the shell uses its background loader.

use std::collections::{HashMap, VecDeque};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use controls::{Button, Checkbox};
use gpui_kit::base::input::{InputEvent, InputState, TextareaState};
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::color_picker::{ColorPicker, ColorPickerEvent, ColorPickerState};
use gpui_kit::component::form::Field;
use gpui_kit::component::input::{Input, Textarea};
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::list::ListItem;
use gpui_kit::component::scroll::{ScrollableElement as _, ScrollbarMode};
use gpui_kit::component::separator::Separator;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, Theme, ThemeMode, ThemeRegistry,
};
use gpui_kit::prelude::*;
use gpui_kit::*;
use image::{Frame, ImageBuffer, Rgba as ImageRgba};
use pw_core::grid::Cell;
use pw_core::hlc::Hlc;
use pw_core::token::{TokenColor, TokenSize, TokenSnap};
use pw_core::Point as MapPoint;
use pw_render::gpu::present::{FrameCost, PresentPath};
use pw_render::gpu::{Renderer, SharedTextures};
use pw_viewer::{ViewOptions, Viewer};

use crate::{
    brush_disc_diameter, notes_panel_body_height, same_path, view_projection, Args, CharacterSave,
    CharacterTarget, FogPreset, GlanceState, HomeSection, HomeState, LoadStage, MeasureMode,
    NoteMode, NoteMove, NoteRow, NoteSave, NoteView, OpenCharacter, OpenNote, SelectionAction,
    TokenEdit, Tool, NOTES_SPLIT_BOTTOM_MIN, NOTES_SPLIT_DIVIDER, NOTES_SPLIT_TOP_MIN,
};

use chrome::*;
use dump::*;
use input::*;
use measure::*;
use model::*;
use placement::*;
use player::*;
use prepare::*;
use share::*;
use sound::*;
use tag::*;
use toast::*;
use trace::*;
use view::*;

/// The window's X11 icon, from the same PNG the icon set ships.
///
/// Wayland has no per-window icon: there the desktop entry that matches the
/// window's `app_id` supplies it. GPUI documents `WindowOptions::icon` as
/// X11-only, so this is the one place the mark rides on the window itself.
fn window_icon() -> Option<Arc<image::RgbaImage>> {
    let bytes = include_bytes!("../../../../assets/icons/png/256.png");
    image::load_from_memory(bytes)
        .ok()
        .map(|image| Arc::new(image.to_rgba8()))
}

/// Decode an image file into the BGRA picture GPUI's atlas expects.
///
/// The map library's previews and the media thumbnails are both cached PNGs;
/// this is the one decoder, so a row, a card and the panel cannot disagree
/// about a file. `None` remembers a file that will not decode.
pub(crate) fn decode_preview(path: &std::path::Path) -> Option<Arc<RenderImage>> {
    let image = image::open(path).ok()?.to_rgba8();
    let (width, height) = image.dimensions();
    let mut bgra = image.into_raw();
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let buffer = ImageBuffer::<ImageRgba<u8>, Vec<u8>>::from_raw(width, height, bgra)?;
    Some(Arc::new(RenderImage::new(vec![Frame::new(buffer)])))
}

/// One media item being dragged onto a folder.
#[derive(Clone)]
pub(crate) struct MediaDrag {
    pub relative: String,
    pub name: String,
}

/// The small card that follows the pointer while a media item is dragged.
pub(crate) struct MediaDragPreview {
    pub name: String,
}

impl Render for MediaDragPreview {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(10.0))
            .py(px(6.0))
            .rounded(px(8.0))
            .bg(cx.theme().popover)
            .border_1()
            .border_color(cx.theme().primary)
            .shadow_lg()
            .text_size(px(12.0))
            .text_color(cx.theme().foreground)
            .child(self.name.clone())
    }
}

/// Where a media list row sits in its list.
///
/// GPUI's overflow clip is rectangular, so a list's own rounded corners do
/// not cut a row's fill. The row that touches an edge must take that edge's
/// radius itself: the first row the top pair, the last row the bottom pair,
/// and the one row of a one-row list both. That is what keeps a selection at
/// the bottom from painting into the panel's rounded corners.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub(crate) enum MediaRowEdge {
    Only,
    First,
    Middle,
    Last,
}

impl MediaRowEdge {
    #[allow(dead_code)]
    pub(crate) fn top(self) -> bool {
        matches!(self, Self::Only | Self::First)
    }

    #[allow(dead_code)]
    pub(crate) fn bottom(self) -> bool {
        matches!(self, Self::Only | Self::Last)
    }
}

/// The edge a media list row occupies in a list of `count` rows.
#[allow(dead_code)]
pub(crate) fn media_row_edge(index: usize, count: usize) -> MediaRowEdge {
    match (index, count) {
        (_, 0 | 1) => MediaRowEdge::Only,
        (0, _) => MediaRowEdge::First,
        (index, count) if index + 1 >= count => MediaRowEdge::Last,
        _ => MediaRowEdge::Middle,
    }
}

fn parse_size(value: &str) -> Option<(u32, u32)> {
    let (width, height) = value.split_once(['x', 'X'])?;
    let width = width.trim().parse().ok()?;
    let height = height.trim().parse().ok()?;
    (width > 0 && height > 0).then_some((width, height))
}

/// The measurement sequence, the same one the spike used.
const WARMUP_FRAMES: u64 = 30;
const SUSTAINED: Duration = Duration::from_secs(4);
const LATENCY_SAMPLES: usize = 24;
const IDLE: Duration = Duration::from_secs(10);
const IDLE_SETTLE: Duration = Duration::from_secs(3);
const START_DELAY: Duration = Duration::from_secs(5);

/// The DM's window when no size was asked for.
const DM_WIDTH: u32 = 1280;
const DM_HEIGHT: u32 = 720;

/// How many recent frames' images to keep before telling GPUI to release the
/// atlas tile. A tile cannot be freed while a cached scene may still name it.
const IMAGE_KEEP: usize = 3;

/// How long a gesture keeps the frame clock open after its last input.
///
/// A frame's work is under a millisecond, so the app can draw every vblank;
/// what it cannot do is draw every vblank *on its own*. GPUI parks the frame
/// loop when nothing is invalidated, so the cadence is set by how often the
/// pointer reports arrive - irregular at 125 Hz against a 165 Hz panel, which
/// the eye reads as a stutter even at a high average frame rate. While the DM
/// is dragging, panning or wheeling, this keeps one frame per vblank and lets
/// the display, not the input device, set the rhythm. It ends when the gesture
/// does, so an idle window still draws nothing at all.
const GESTURE_TAIL: Duration = Duration::from_millis(150);

// ---------------------------------------------------------------------------
// The chrome's theme
//
// The map is the stage and its field stays dark; the chrome floats above it
// on gpui-kit's own theme pair. Dark is the default because the DM works in a
// dim room, and Settings offers the light theme. Only the shape of the chrome
// is ours: the colour of every surface, ink, border, accent and status comes
// from the active gpui-kit theme, so the light and dark decks stay the same
// product instead of two palettes maintained by hand.

fn install_theme(cx: &mut App) {
    // Load every theme gpui-kit ships before a window exists. A file that
    // will not parse is kept with its reason, named in Settings, instead of
    // silently shrinking the list.
    let failures = chrome::load_shipped_themes(cx);
    for (file, reason) in &failures {
        eprintln!("planeweaver: theme {file} could not be added: {reason}");
    }

    // The person's own choices, from the same file the Settings sheet writes.
    let appearance = pw_app::appearance::appearance_path()
        .map(|path| pw_app::appearance::load_appearance(&path))
        .unwrap_or_default();

    // The language is a process-wide catalogue choice; it is set before the
    // first window so no frame is ever drawn in the wrong one. A first run
    // with no saved choice follows the system locale when it is one of the
    // three, and English otherwise.
    pw_i18n::set_language(appearance.resolved_language());

    // A named theme survives a restart. The Dark / Light hook still wins for
    // a capture, and an unknown name falls back to the default pair rather
    // than leaving the registry's first theme in place.
    let env_mode = match std::env::var("PLANEWEAVER_GPUI_THEME").as_deref() {
        Ok("light") => Some(ThemeMode::Light),
        Ok("dark") => Some(ThemeMode::Dark),
        _ => None,
    };
    let named = ThemeRegistry::global(cx)
        .themes()
        .get(appearance.theme.as_str())
        .cloned();
    let mode = env_mode
        .or_else(|| named.as_ref().map(|config| config.mode))
        .unwrap_or(ThemeMode::Dark);
    Theme::change(mode, None, cx);
    if env_mode.is_none() {
        if let Some(config) = named {
            Theme::update(cx, |theme| theme.apply_config(&config));
        }
    }
    // Panels show their scrollbar whenever the content overflows and hide it
    // when it does not; the track and thumb come from the active theme.
    Theme::set_scrollbar_mode(ScrollbarMode::Always, cx);
    Theme::update(cx, chrome::apply_product_theme_style); // The accent is fitted after the theme's own colours and before the
                                                          // boundary pass: it writes the primary and its label, and the ring the
                                                          // boundary pass may leave alone because the accent already clears 3:1.
    let accent = std::env::var("PLANEWEAVER_GPUI_ACCENT")
        .ok()
        .and_then(|hex| chrome::hsla_from_hex(&hex))
        .or_else(|| {
            appearance
                .accent_color()
                .and_then(|accent| chrome::hsla_from_hex(&accent.to_hex()))
        });
    if let Some(accent) = accent {
        Theme::update(cx, |theme| {
            if chrome::apply_accent(theme, Some(accent)).is_none() {
                eprintln!(
                    "planeweaver: accent {} cannot meet the contrast rules; kept the theme's own",
                    chrome::hex_from_hsla(accent)
                );
            }
        });
    }
    // The theme's input border, focus ring and scrollbar thumb ship below 3:1
    // against their own surface in both default themes. They are raised from
    // the theme's own foreground in a second edit: `Theme::change` may
    // re-apply the mode's config after the first one, and a config resets
    // every colour.
    Theme::update(cx, chrome::apply_boundary_tokens);
}

// ---------------------------------------------------------------------------
// Starting the shell

fn gpu() -> Result<(wgpu::Device, wgpu::Queue, String), String> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        force_fallback_adapter: false,
        compatible_surface: None,
        apply_limit_buckets: false,
    }))
    .map_err(|error| format!("a GPU adapter: {error}"))?;
    let info = adapter.get_info();
    let name = format!("{} ({:?})", info.name, info.backend);
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("planeweaver-gpui"),
        required_features: wgpu::Features::empty(),
        required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
        memory_hints: wgpu::MemoryHints::Performance,
        trace: wgpu::Trace::Off,
        experimental_features: wgpu::ExperimentalFeatures::default(),
    }))
    .map_err(|error| format!("a device: {error}"))?;
    Ok((device, queue, name))
}

pub fn run(args: Args) -> Result<(), String> {
    // `--dump` is one frame and no window: GPUI has no readback, so the
    // map is rendered offscreen instead of capturing the shell.
    if let Some(path) = args.dump.clone() {
        return dump(args, path);
    }

    let measure = Measure::from_env();
    let dims = measure
        .as_ref()
        .map(|measure| measure.size)
        .or_else(|| {
            std::env::var("PLANEWEAVER_GPUI_SIZE")
                .ok()
                .and_then(|value| parse_size(&value))
        })
        .unwrap_or((DM_WIDTH, DM_HEIGHT));
    // The driver steps normally end the run: their report is the log line,
    // not a window. A screenshot of the state they produced needs the window
    // to stay up, so `PLANEWEAVER_GPUI_STEPS_KEEP=1` keeps it.
    let quit_soon = (std::env::var("PLANEWEAVER_GPUI_STEPS").is_ok()
        || std::env::var("PLANEWEAVER_GPUI_PROBE").is_ok())
        && std::env::var_os("PLANEWEAVER_GPUI_STEPS_KEEP").is_none();
    // `--player-window` is a startup intent. Keep it here: the DM window's
    // first render calls `refresh_liveness`, which sets `app.player_window`
    // from the handle that exists so far, and that handle does not exist yet.
    let start_player_window = args.player_window;

    let (device, queue, adapter_name) = gpu()?;
    let device_for_view = device.clone();
    let queue_for_view = queue.clone();

    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            install_theme(cx);

            let model = cx.new(|cx| {
                Model::new(
                    args,
                    adapter_name,
                    device_for_view.clone(),
                    queue_for_view.clone(),
                    cx,
                )
            });
            // A picker opened before the first frame (the proof hook) still
            // does its opening work: refresh the screens and look for
            // receivers once. The window does not exist yet, which is fine:
            // this schedules the search and asks for the first draw.
            if model.read(cx).app.share.open {
                model.update(cx, |model, cx| model.open_share(cx));
            }
            let bounds = Bounds::centered(None, size(px(dims.0 as f32), px(dims.1 as f32)), cx);
            // A proof run can ask for server-side decorations: the client
            // shadow a compositor does not draw itself widens the surface by
            // 20 px a side, and a window capture then carries that margin.
            let window_decorations = std::env::var("PLANEWEAVER_GPUI_SERVER_DECORATIONS")
                .is_ok_and(|value| value != "0")
                .then_some(WindowDecorations::Server);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_decorations,
                titlebar: Some(TitlebarOptions {
                    title: Some(tagged("Planeweaver").into()),
                    appears_transparent: false,
                    ..Default::default()
                }),
                is_resizable: true,
                window_min_size: Some(size(px(1000.0), px(620.0))),
                // The shell draws only when something changed, so it needs
                // no frame cap: a cap would only throttle the DM's strokes
                // while the window is unfocused.
                inactive_frame_interval: None,
                low_power_frame_interval: None,
                thermal_frame_interval: None,
                app_id: Some("planeweaver".to_string()),
                icon: window_icon(),
                ..Default::default()
            };

            let model_for_dm = model.clone();
            let device_for_dm = device_for_view.clone();
            let queue_for_dm = queue_for_view.clone();
            let opened = gpui_kit::open_window(options, cx, move |window, cx| {
                let view = cx.new(|cx| {
                    DmView::new(
                        model_for_dm.clone(),
                        device_for_dm.clone(),
                        queue_for_dm.clone(),
                        model_for_dm.read(cx).shared_textures.clone(),
                        window,
                        cx,
                    )
                });
                let focus = view.read(cx).focus.clone();
                let title = view.read(cx).model.read(cx).app.title();
                window.set_window_title(&tagged(&title));
                window.focus(&focus, cx);
                // A dirty note is written before the window goes away. A save
                // the disk refused keeps the window up, with the note still in
                // front and the reason on its status row.
                let close_model = model_for_dm.clone();
                window.on_window_should_close(cx, move |_window, cx| {
                    let mut allowed = true;
                    close_model.update(cx, |model, _| {
                        if model.app.home().is_some_and(HomeState::note_dirty) {
                            allowed = model.app.home_close_note();
                        }
                    });
                    allowed
                });
                view
            });
            let (dm_handle, _dm_view) = match opened {
                Ok(opened) => opened,
                Err(error) => {
                    eprintln!("planeweaver: the GPUI window: {error}");
                    cx.quit();
                    return;
                }
            };
            model.update(cx, |model, _| model.dm_handle = Some(dm_handle));
            cx.activate(true);

            let save_model = model.clone();
            let save_model_for_close = save_model.clone();
            let dm_id = dm_handle.window_id();
            let closed = cx.on_window_closed(move |cx, id| {
                if id == dm_id {
                    save_model_for_close.update(cx, |model, _| model.app.save_session());
                    cx.quit();
                }
            });
            save_model.update(cx, |model, _| model._window_closed = Some(closed));

            // The players' window: its own window and renderer, the
            // published fog and the map's PlayerView, fullscreen on a display
            // that is not the DM's when there is one (and through niri's IPC
            // on a single display too). The share button opens the same
            // window through the same function.
            if start_player_window && !quit_soon {
                if let Err(notice) = open_player_window_now(
                    cx,
                    &model,
                    device_for_view.clone(),
                    queue_for_view.clone(),
                    PlayerDestination::Auto,
                ) {
                    eprintln!("planeweaver: {notice}");
                    model.update(cx, |model, cx| {
                        model.app.set_sharing(false, Some(notice));
                        cx.notify();
                    });
                }
            }

            if quit_soon {
                // The driver hooks have done their work; one frame is
                // enough for the window to exist and the session to be
                // written.
                cx.spawn(async move |cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(600))
                        .await;
                    cx.update(|cx| cx.quit());
                })
                .detach();
            }

            // Proof hook: close the full-window Settings screen after the
            // window has settled, so a picture can show what Back returns
            // to. Off unless asked for.
            if let Some(value) = std::env::var("PLANEWEAVER_GPUI_SETTINGS_BACK_AT_MS")
                .ok()
                .filter(|value| !value.trim().is_empty())
            {
                let after = value.parse::<u64>().unwrap_or(1200);
                let back_model = model.clone();
                cx.spawn(async move |cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(after))
                        .await;
                    back_model.update(cx, |model, cx| {
                        model.app.close_settings();
                        cx.notify();
                    });
                })
                .detach();
            }

            // The players' view without the Share proof: switch the DM window
            // to the players' preview after it has settled.
            if let Ok(value) = std::env::var("PLANEWEAVER_GPUI_PREVIEW_AT_MS") {
                let after = value.parse::<u64>().unwrap_or(1000);
                let preview_model = model.clone();
                cx.spawn(async move |cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(after))
                        .await;
                    preview_model.update(cx, |model, cx| {
                        model.show_player_view(true, cx);
                    });
                })
                .detach();
            }

            // The players' window without the Share proof: open it once,
            // after the window has settled, and leave it up for a trace or a
            // viewport stress run.
            if let Ok(value) = std::env::var("PLANEWEAVER_GPUI_OPEN_PLAYER_AT_MS") {
                let after = value.parse::<u64>().unwrap_or(1000);
                let open_model = model.clone();
                cx.spawn(async move |cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(after))
                        .await;
                    open_model.update(cx, |model, cx| {
                        model.open_share(cx);
                        model.share_screen_auto(cx);
                    });
                })
                .detach();
            }

            // The Share proof: open the panel, start the players' window,
            // read the control's word while it exists, stop it, and read it
            // again. It is a real window path, so it needs a compositor; a
            // nested niri is enough and never touches a physical output.
            if std::env::var("PLANEWEAVER_GPUI_SHARE_PROBE").is_ok() && !quit_soon {
                let probe_model = model.clone();
                cx.spawn(async move |cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(500))
                        .await;
                    probe_model.update(cx, |model, cx| {
                        model.open_share(cx);
                        eprintln!(
                            "planeweaver: share probe before: {}",
                            model.app.share.button_label()
                        );
                        model.share_screen_auto(cx);
                    });
                    cx.background_executor()
                        .timer(Duration::from_millis(900))
                        .await;
                    let (label, alive) = probe_model.update(cx, |model, _| {
                        (
                            model.app.share.button_label(),
                            model.player_handle.is_some(),
                        )
                    });
                    eprintln!("planeweaver: share probe sharing: {label} (window alive: {alive})");
                    probe_model.update(cx, |model, cx| model.stop_sharing(cx));
                    cx.background_executor()
                        .timer(Duration::from_millis(700))
                        .await;
                    let label = probe_model.update(cx, |model, _| model.app.share.button_label());
                    eprintln!("planeweaver: share probe after: {label}");
                    cx.update(|cx| cx.quit());
                })
                .detach();
            }
        });

    Ok(())
}

mod audio;
mod chrome;
mod controls;
mod dialog;
mod dump;
mod floating;
mod frame;
pub(crate) mod home;
mod input;
mod measure;
mod media_view;
mod model;
mod note_window;
mod placement;
mod platform;
mod player;
mod prepare;
mod presentation;
mod render;
mod share;
mod sound;
mod tag;
mod toast;
mod trace;
mod video;
mod view;

// The presentation surface is drawn by two windows — the players' and the
// DM's own preview — so its shape is named once, here, and both reach it
// through `use super::*` like every other shell type.
pub(crate) use presentation::{
    black_frame, decode_presentation, Drawn, PresentationSurface, Sound,
};

#[cfg(test)]
mod tests;
