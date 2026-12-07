//! Enumerating outputs through the compositor's `wl_output` global.
//!
//! The portal deliberately exposes only the streams it was asked to capture;
//! it has no "list every output" call. The list a person picks a projector
//! from therefore has to come from the compositor, and each entry has to be
//! named the way the compositor names it, because that is the name the person
//! recognises on the desktop's display settings: `DP-3`, `HDMI-A-1`.
//!
//! `wl_output` v4 carries that connector name. It carries the position, the
//! current mode and the integer scale as well, but those three are not enough
//! to state the output's **logical** rectangle under fractional scaling. The
//! `zxdg_output_manager_v1` protocol exists precisely to publish the logical
//! position and size the compositor uses, so it is preferred when the
//! compositor advertises it; `wl_output` is the fallback.
//!
//! All of this is read-only and needs no permission: binding `wl_output` does
//! not capture anything, so [`super::wayland_portal::WaylandPortalBackend::displays`]
//! can answer without showing the consent dialog.

use std::collections::BTreeMap;

use wayland_client::{
    globals::{registry_queue_init, GlobalListContents},
    protocol::{wl_output, wl_registry},
    Connection, Dispatch, Proxy, QueueHandle, WEnum,
};
use wayland_protocols::xdg::xdg_output::zv1::client::{
    zxdg_output_manager_v1::ZxdgOutputManagerV1,
    zxdg_output_v1::{self, ZxdgOutputV1},
};

use crate::{Bounds, CaptureError, Display};

/// The display identifier for a connector name.
///
/// Shared with the X11 backend so a connector or monitor name has a single
/// identity no matter which backend enumerated it.
pub(crate) use crate::platform::display_id_for_name;

/// What the compositor said about one output, accumulated across its events.
#[derive(Debug, Default, Clone)]
struct OutputBuilder {
    connector: Option<String>,
    description: Option<String>,
    make: String,
    model: String,
    x: i32,
    y: i32,
    mode: Option<(i32, i32)>,
    scale: i32,
    transform: Option<wl_output::Transform>,
    logical_position: Option<(i32, i32)>,
    logical_size: Option<(i32, i32)>,
}

impl OutputBuilder {
    fn finish(self, index: usize) -> Display {
        let name = connector_name(&self, index);
        let bounds = logical_bounds(&self);
        Display {
            id: display_id_for_name(&name),
            name,
            bounds,
            scale_factor: scale_factor(&self, bounds),
            // `wl_output` has no notion of a primary output. A display at
            // the desktop origin is the closest portable signal; otherwise
            // the first output in name order takes the flag so exactly one
            // display is ever advertised as primary.
            primary: false,
        }
    }
}

struct State {
    outputs: BTreeMap<u32, OutputBuilder>,
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _state: &mut Self,
        _proxy: &wl_registry::WlRegistry,
        _event: wl_registry::Event,
        _data: &GlobalListContents,
        _conn: &Connection,
        _qhandle: &QueueHandle<Self>,
    ) {
        // The global list is read once from `GlobalListContents`; dynamic
        // hotplug changes during this short roundtrip are not interesting.
    }
}

impl Dispatch<wl_output::WlOutput, u32> for State {
    fn event(
        state: &mut Self,
        _proxy: &wl_output::WlOutput,
        event: wl_output::Event,
        data: &u32,
        _conn: &Connection,
        _qhandle: &QueueHandle<Self>,
    ) {
        let output = state.outputs.entry(*data).or_default();
        match event {
            wl_output::Event::Geometry {
                x,
                y,
                make,
                model,
                transform,
                ..
            } => {
                output.x = x;
                output.y = y;
                output.make = make;
                output.model = model;
                output.transform = transform.into_result().ok();
            }
            wl_output::Event::Mode {
                flags,
                width,
                height,
                ..
            } => match flags {
                WEnum::Value(flags) if flags.contains(wl_output::Mode::Current) => {
                    output.mode = Some((width, height));
                }
                _ => {}
            },
            wl_output::Event::Scale { factor } => output.scale = factor,
            wl_output::Event::Name { name } => output.connector = Some(name),
            wl_output::Event::Description { description } => output.description = Some(description),
            _ => {}
        }
    }
}

impl Dispatch<ZxdgOutputManagerV1, ()> for State {
    fn event(
        _state: &mut Self,
        _proxy: &ZxdgOutputManagerV1,
        _event: <ZxdgOutputManagerV1 as Proxy>::Event,
        _data: &(),
        _conn: &Connection,
        _qhandle: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZxdgOutputV1, u32> for State {
    fn event(
        state: &mut Self,
        _proxy: &ZxdgOutputV1,
        event: zxdg_output_v1::Event,
        data: &u32,
        _conn: &Connection,
        _qhandle: &QueueHandle<Self>,
    ) {
        let output = state.outputs.entry(*data).or_default();
        match event {
            zxdg_output_v1::Event::LogicalPosition { x, y } => {
                output.logical_position = Some((x, y));
            }
            zxdg_output_v1::Event::LogicalSize { width, height } => {
                output.logical_size = Some((width, height));
            }
            // At version 2 the xdg-output protocol repeats the connector
            // name. It is the same string `wl_output` v4 sends; keeping it
            // here makes the fallback path work on compositors that expose
            // xdg-output but cap `wl_output` below version 4.
            zxdg_output_v1::Event::Name { name } => output.connector = Some(name),
            _ => {}
        }
    }
}

/// Whether the compositor advertises a global interface.
///
/// A probe cannot bind a protocol a compositor does not implement, so the
/// only honest check is the registry's global list. This opens a short-lived
/// connection, reads the list and closes it; capture binds nothing.
pub(crate) fn is_advertised(interface: &str) -> Result<bool, CaptureError> {
    struct RegistryProbe;

    impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for RegistryProbe {
        fn event(
            _state: &mut Self,
            _proxy: &wl_registry::WlRegistry,
            _event: wl_registry::Event,
            _data: &GlobalListContents,
            _conn: &Connection,
            _qhandle: &QueueHandle<Self>,
        ) {
        }
    }

    let connection = Connection::connect_to_env().map_err(|error| {
        CaptureError::Failed(format!("cannot connect to the Wayland compositor: {error}"))
    })?;
    let (globals, _queue) = registry_queue_init::<RegistryProbe>(&connection).map_err(|error| {
        CaptureError::Failed(format!("cannot read the Wayland global list: {error}"))
    })?;
    Ok(globals
        .contents()
        .clone_list()
        .iter()
        .any(|global| global.interface == interface))
}

/// Enumerate the compositor's outputs, in a stable name order.
pub(crate) fn enumerate() -> Result<Vec<Display>, CaptureError> {
    let connection = Connection::connect_to_env().map_err(|error| {
        CaptureError::Failed(format!("cannot connect to the Wayland compositor: {error}"))
    })?;
    let (globals, mut queue) = registry_queue_init::<State>(&connection).map_err(|error| {
        CaptureError::Failed(format!("cannot read the Wayland global list: {error}"))
    })?;
    let qhandle = queue.handle();

    let manager = globals
        .bind::<ZxdgOutputManagerV1, _, _>(&qhandle, 1..=3, ())
        .ok();

    let mut state = State {
        outputs: BTreeMap::new(),
    };
    // Proxies must stay alive until the roundtrip has delivered their events.
    let mut outputs = Vec::new();
    let mut xdg_outputs = Vec::new();

    for global in globals.contents().clone_list() {
        if global.interface != "wl_output" {
            continue;
        }
        let version = global.version.min(4);
        let output = globals.registry().bind::<wl_output::WlOutput, u32, State>(
            global.name,
            version,
            &qhandle,
            global.name,
        );
        if let Some(manager) = &manager {
            xdg_outputs.push(manager.get_xdg_output(&output, &qhandle, global.name));
        }
        outputs.push(output);
    }

    if outputs.is_empty() {
        return Err(CaptureError::Failed(
            "the compositor advertised no wl_output globals".into(),
        ));
    }

    // Two roundtrips: the first asks for the state, the second makes sure
    // the `done` events that follow the initial burst have been read.
    queue.roundtrip(&mut state).map_err(|error| {
        CaptureError::Failed(format!(
            "cannot read output state from the compositor: {error}"
        ))
    })?;
    queue.roundtrip(&mut state).map_err(|error| {
        CaptureError::Failed(format!(
            "cannot read output state from the compositor: {error}"
        ))
    })?;

    let mut displays: Vec<Display> = state
        .outputs
        .into_values()
        .enumerate()
        .map(|(index, output)| output.finish(index))
        .collect();

    // Names are the stable identity, so name order is the display order the
    // application sees. The `enumerate` index is only a fallback for a
    // compositor that supplies no name at all.
    displays.sort_by(|left, right| left.name.cmp(&right.name));

    let primary = displays
        .iter()
        .position(|display| display.bounds.x == 0 && display.bounds.y == 0)
        .unwrap_or(0);
    if let Some(display) = displays.get_mut(primary) {
        display.primary = true;
    }

    Ok(displays)
}

/// The human-readable name for an output.
///
/// The connector name is the one the desktop uses and the one a person
/// recognises. The fallbacks exist so an old compositor still yields a usable
/// list, not because a made-up name is as good.
fn connector_name(output: &OutputBuilder, index: usize) -> String {
    if let Some(name) = output.connector.as_deref().filter(|name| !name.is_empty()) {
        return name.to_owned();
    }
    if let Some(description) = output
        .description
        .as_deref()
        .filter(|description| !description.is_empty())
    {
        return description.to_owned();
    }
    let make_model = format!("{} {}", output.make, output.model);
    let make_model = make_model.trim();
    if !make_model.is_empty() {
        return make_model.to_owned();
    }
    format!("output-{index}")
}

/// The output's rectangle in the compositor's logical coordinate space.
fn logical_bounds(output: &OutputBuilder) -> Bounds {
    let (width, height) = match (output.logical_size, output.mode) {
        (Some((width, height)), _) => (width.max(1) as u32, height.max(1) as u32),
        (None, Some((width, height))) => {
            logical_size_from_mode((width, height), output.transform, output.scale)
        }
        (None, None) => (0, 0),
    };
    let (x, y) = output.logical_position.unwrap_or((output.x, output.y));
    Bounds {
        x,
        y,
        width,
        height,
    }
}

/// Compute a logical size from a `wl_output` mode when xdg-output is absent.
fn logical_size_from_mode(
    mode: (i32, i32),
    transform: Option<wl_output::Transform>,
    scale: i32,
) -> (u32, u32) {
    let (width, height) = if matches!(
        transform,
        Some(
            wl_output::Transform::_90
                | wl_output::Transform::_270
                | wl_output::Transform::Flipped90
                | wl_output::Transform::Flipped270
        )
    ) {
        (mode.1, mode.0)
    } else {
        mode
    };
    let scale = f64::from(scale.max(1));
    let logical = |value: i32| -> u32 {
        let value = f64::from(value.max(1)) / scale;
        value.round().max(1.0) as u32
    };
    (logical(width), logical(height))
}

/// Device pixels per logical pixel.
///
/// Derived from the current mode and the logical size when both are known,
/// because that is the only way to report fractional scaling: `wl_output`
/// only carries an integer scale.
fn scale_factor(output: &OutputBuilder, bounds: Bounds) -> f32 {
    let rotated = matches!(
        output.transform,
        Some(
            wl_output::Transform::_90
                | wl_output::Transform::_270
                | wl_output::Transform::Flipped90
                | wl_output::Transform::Flipped270
        )
    );
    if let (Some(mode), true) = (output.mode, bounds.width > 0 && bounds.height > 0) {
        let device_width = if rotated { mode.1 } else { mode.0 };
        let ratio = f64::from(device_width.max(1)) / f64::from(bounds.width);
        if ratio.is_finite() && ratio > 0.0 {
            return ratio as f32;
        }
    }
    output.scale.max(1) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_connector_name_is_the_identity() {
        let output = OutputBuilder {
            connector: Some("DP-3".into()),
            description: Some("LG Electronics - LG ULTRAGEAR - DP-3".into()),
            make: "LG Electronics".into(),
            model: "LG ULTRAGEAR".into(),
            ..Default::default()
        };
        assert_eq!(connector_name(&output, 0), "DP-3");
    }

    #[test]
    fn a_display_id_is_stable_across_list_order() {
        // The id is what the DM's saved choice points at, so it must not
        // depend on the position of the output in the list.
        let first = display_id_for_name("DP-3");
        let second = display_id_for_name("DP-3");
        assert_eq!(first, second);
        assert_ne!(first, display_id_for_name("HDMI-A-1"));
    }

    #[test]
    fn a_fallback_name_is_not_empty() {
        let no_name = OutputBuilder {
            description: Some("Some monitor".into()),
            ..Default::default()
        };
        assert_eq!(connector_name(&no_name, 0), "Some monitor");

        let no_anything = OutputBuilder::default();
        assert_eq!(connector_name(&no_anything, 2), "output-2");
    }

    #[test]
    fn a_rotated_output_swaps_its_logical_axes() {
        // This is the HDMI-A-1 on the development machine: 1920x1080 at 90
        // degrees counter-clockwise is a 1080x1920 logical output.
        assert_eq!(
            logical_size_from_mode((1920, 1080), Some(wl_output::Transform::_90), 1),
            (1080, 1920)
        );
        assert_eq!(
            logical_size_from_mode((1920, 1080), Some(wl_output::Transform::Normal), 1),
            (1920, 1080)
        );
    }

    #[test]
    fn a_fractional_scale_is_recovered_from_the_logical_size() {
        let output = OutputBuilder {
            mode: Some((3840, 2160)),
            scale: 2,
            logical_size: Some((2560, 1440)),
            transform: Some(wl_output::Transform::Normal),
            ..Default::default()
        };
        let bounds = logical_bounds(&output);
        assert_eq!(bounds.width, 2560);
        assert_eq!(bounds.height, 1440);
        assert_eq!(scale_factor(&output, bounds), 1.5);
    }

    #[test]
    fn xdg_output_geometry_wins_over_the_wl_output_estimate() {
        let output = OutputBuilder {
            mode: Some((1920, 1080)),
            scale: 1,
            transform: Some(wl_output::Transform::Normal),
            logical_position: Some((2590, -257)),
            logical_size: Some((1080, 1920)),
            ..Default::default()
        };
        assert_eq!(
            logical_bounds(&output),
            Bounds {
                x: 2590,
                y: -257,
                width: 1080,
                height: 1920,
            }
        );
    }
}
