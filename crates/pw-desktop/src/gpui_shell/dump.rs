//! `--dump` without a window: the map and its fog as a PNG.

use super::*;

/// `--dump` without a window: render the map through `pw-render` at the
/// requested size and write it as a PNG.
///
/// GPUI exposes no surface readback, and the chrome is GPUI's own, so the
/// picture is the map and its fog only. That is stated in the help and the
/// README rather than shipping a dump that quietly lost half the frame; the
/// full-frame picture with chrome exists only as a window screenshot.
pub(crate) fn dump(args: Args, path: std::path::PathBuf) -> Result<(), String> {
    let (width, height) = std::env::var("PLANEWEAVER_DUMP_SIZE")
        .ok()
        .and_then(|value| crate::parse_dump_size(&value))
        .or_else(|| {
            std::env::var("PLANEWEAVER_GPUI_SIZE")
                .ok()
                .and_then(|value| parse_size(&value))
        })
        .unwrap_or((DM_WIDTH, DM_HEIGHT));

    let mut app = prepare_app(args);
    let (map_width, map_height) = app.document.size();
    app.camera.zoom = app.fit_zoom(width as f32, height as f32);
    app.camera.center = MapPoint::new(map_width / 2.0, map_height / 2.0);

    let (device, queue, _) = gpu()?;
    let mut assets = app.assets();
    let preview = app.player_view;
    let (projection, source) = if preview {
        let camera = app.player_camera(width as f32, height as f32);
        (
            crate::player_projection(&camera, width as f32, height as f32, 1.0),
            &app.player_document,
        )
    } else {
        (
            view_projection(&app.camera, width, height, 1.0),
            &app.document,
        )
    };
    // The same transient marks the window draws: a ping is shown to both
    // audiences, and the players' picture carries the measurement only when
    // the DM turned the option on.
    let pings = app.pings(Instant::now());
    // The offscreen picture has no theme, so an accent ping falls back to
    // the model's red; a chosen colour is the document's.
    let ping_style = (
        pw_viewer::Rgba::from(app.ping_color(TokenColor::RED)),
        app.ping_thickness(),
    );
    let measure = if preview {
        app.shared_measurement()
    } else {
        None
    };
    let viewer = Viewer::new(ViewOptions {
        player_view: preview,
        selected_token: if preview {
            None
        } else {
            app.token_selection.primary()
        },
        ..Default::default()
    })
    .with_selected_tokens(if preview {
        Vec::new()
    } else {
        app.token_selection.ids().to_vec()
    })
    .with_pings(pings)
    .with_ping_style(ping_style.0, ping_style.1)
    .with_measure(measure);
    let list = viewer.build(source, &projection);
    let mut renderer = Renderer::new(
        device.clone(),
        queue.clone(),
        wgpu::TextureFormat::Rgba8Unorm,
    )
    .map_err(|error| format!("the dump's renderer: {error}"))?;
    let pixels = renderer
        .render_to_pixels(&list, width, height, &mut assets)
        .map_err(|error| format!("the DM dump: {error}"))?;
    crate::write_png(&path, width, height, &pixels)
        .map_err(|error| format!("the DM dump: {error}"))?;
    eprintln!(
        "planeweaver: wrote {width}x{height} to {} (the map and its fog; the GPUI chrome is not \
         in an offscreen picture)",
        path.display()
    );

    if app.player_window {
        // A fresh renderer: the DM's keeps the DM's fog texture.
        let player_path = crate::player_dump_path(&path);
        let camera = app.player_camera(width as f32, height as f32);
        let projection = crate::player_projection(&camera, width as f32, height as f32, 1.0);
        let viewer = Viewer::new(ViewOptions {
            player_view: true,
            ..Default::default()
        })
        .with_pings(app.pings(Instant::now()))
        .with_ping_style(
            pw_viewer::Rgba::from(app.ping_color(TokenColor::RED)),
            app.ping_thickness(),
        )
        .with_measure(app.shared_measurement());
        let list = viewer.build(&app.player_document, &projection);
        let mut renderer = Renderer::new(
            device.clone(),
            queue.clone(),
            wgpu::TextureFormat::Rgba8Unorm,
        )
        .map_err(|error| format!("the player dump: {error}"))?;
        let pixels = renderer
            .render_to_pixels(&list, width, height, &mut assets)
            .map_err(|error| format!("the player dump: {error}"))?;
        crate::write_png(&player_path, width, height, &pixels)
            .map_err(|error| format!("the player dump: {error}"))?;
        eprintln!(
            "planeweaver: wrote {width}x{height} to {} (the players' picture)",
            player_path.display()
        );
    }

    Ok(())
}
