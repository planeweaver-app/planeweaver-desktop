//! Everything an App is given before a window exists.

use super::*;

/// What the run says it opened, in the same words the binary always used.
fn announce(app: &crate::App) {
    if let Some(home) = app.home() {
        eprintln!(
            "planeweaver: the start screen: {} campaign(s), {} map(s), looking in {}",
            home.campaigns().len(),
            home.total_map_count(),
            if home.roots().is_empty() {
                "no configured folder".to_string()
            } else {
                home.roots()
                    .iter()
                    .map(|root| root.display().to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            }
        );
        eprintln!(
            "planeweaver: arrows choose, enter opens, q quits; import a folder or \
             create a campaign to bring maps in"
        );
        return;
    }
    let (width, height) = app.document.size();
    eprintln!(
        "planeweaver: {} ({}x{} px), fog {}x{}, brush {:.0} texels",
        app.document.name,
        width,
        height,
        app.document.fog_resolution().0,
        app.document.fog_resolution().1,
        app.brush.radius,
    );
    eprintln!(
        "planeweaver: left drag reveals, right drag shrouds, space toggles \
         the players' preview, arrows pan, +/- zoom, [ ] brush, t token image, \
         m maps, g tokens, , settings, q quits"
    );
}

/// The index after a screenshot hook's colon, or the first one.
fn hook_index(value: &str) -> usize {
    value
        .split_once(':')
        .map(|(_, rest)| {
            rest.chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>()
        })
        .and_then(|digits| digits.parse::<usize>().ok())
        .unwrap_or(0)
}

/// Everything an `App` is given before a window exists: the map, the fog's
/// resolution, the driver hooks and the startup panel.
///
/// The window and the `--dump` path both start here, so a proof cannot show
/// something the window could not, and a hook cannot work in one and not the
/// other.
pub(crate) fn prepare_app(args: Args) -> crate::App {
    // The one place a run decides which screen it opens on. The application
    // starts as the editor; the bare run (and its dev flags) becomes the
    // start screen before any window exists, so the window, the picture and
    // the keys all agree from the first frame.
    let start_at_home = args.starts_at_home();
    let mut app = crate::App::new(args);
    if start_at_home {
        app.open_home();
        // The screenshot hook: open one start-screen modal before the first
        // frame, so the proof does not depend on a pointer landing.
        match std::env::var("PLANEWEAVER_GPUI_HOME").as_deref() {
            Ok("form") => app.home_open_campaign_form(),
            // The proof states of the redesigned start screen: `open` opens
            // the first campaign, `open:1` the second, and an optional
            // `:maps|characters|notes` picks the section the tab row shows.
            // The no-campaign pane's preview: `select:1` highlights the
            // second campaign without opening it.
            // The character document screen: `character:0` opens the first
            // campaign's first character.
            Ok(value) if value.starts_with("character") => {
                let mut parts = value.split(':').skip(1);
                let campaign = parts
                    .next()
                    .and_then(|part| part.parse::<usize>().ok())
                    .unwrap_or(0);
                let character = parts
                    .next()
                    .and_then(|part| part.parse::<usize>().ok())
                    .unwrap_or(0);
                if app.home_open_campaign(campaign) && app.home_open_character(character).is_ok() {
                    // The screenshot hook: point the rail at one block, so a
                    // picture can show the read-only D&D block.
                    if let Some(index) = std::env::var("PLANEWEAVER_GPUI_CHARACTER_BLOCK")
                        .ok()
                        .and_then(|value| value.parse::<usize>().ok())
                    {
                        app.home_set_character_block(index);
                    }
                }
            }
            // The Notes tab: `note:2:0` opens the third campaign's first
            // note in the reader; `:edit` opens the editor and `:details`
            // opens the Details panel.
            Ok(value) if value.starts_with("note") => {
                let mut parts = value.split(':').skip(1);
                let campaign = parts
                    .next()
                    .and_then(|part| part.parse::<usize>().ok())
                    .unwrap_or(0);
                let note = parts
                    .next()
                    .and_then(|part| part.parse::<usize>().ok())
                    .unwrap_or(0);
                let mode = parts.next();
                if app.home_open_campaign(campaign) && app.home_open_note(note).is_ok() {
                    if mode == Some("edit") {
                        app.home_note_mode(crate::NoteMode::Editor);
                    }
                    if mode == Some("details") {
                        app.home_note_mode(crate::NoteMode::Editor);
                        std::env::set_var("PLANEWEAVER_GPUI_NOTE_DETAILS", "1");
                    }
                    if mode == Some("heading") {
                        app.home_note_mode(crate::NoteMode::Editor);
                        std::env::set_var("PLANEWEAVER_GPUI_NOTE_HEADING", "1");
                    }
                }
            }
            Ok(value) if value.starts_with("select:") => {
                if let Some(index) = value
                    .strip_prefix("select:")
                    .and_then(|part| part.parse::<usize>().ok())
                {
                    app.home_select_campaign(index);
                }
            }
            Ok(value) if value == "open" || value.starts_with("open:") => {
                let mut parts = value.split(':').skip(1);
                let index = parts
                    .next()
                    .and_then(|part| part.parse::<usize>().ok())
                    .unwrap_or(0);
                let section = match parts.next() {
                    Some("characters") => Some(crate::HomeSection::Characters),
                    Some("notes") => Some(crate::HomeSection::Notes),
                    Some("maps") => Some(crate::HomeSection::Maps),
                    Some("media") => Some(crate::HomeSection::Media),
                    _ => None,
                };
                if app.home_open_campaign(index) {
                    if let Some(section) = section {
                        app.home_set_section(section);
                    }
                }
            }
            Ok("form-fallback") => {
                // The proof state where the system dialog cannot open: the
                // form keeps its fields and draws the typed fallback inside
                // them. No dialog is launched for a request already marked
                // unavailable.
                app.home_open_campaign_form();
                if let Some(id) = app.home_request_path(crate::PathTarget::CampaignFormMaps) {
                    app.home_path_unavailable(id, "the desktop portal is not reachable");
                }
            }
            // The start screen's menus and confirmations, opened through the
            // same methods the buttons and keys call.
            Ok(value) if value.starts_with("menu-campaign") => {
                let index = hook_index(value);
                app.home_open_campaign(index);
                app.home_open_campaign_menu(index);
            }
            // The campaign icon dialog: a preset grid over an open campaign.
            Ok(value) if value.starts_with("icons") => {
                let index = hook_index(value);
                app.home_open_campaign(index);
                app.home_open_icon_picker(index);
            }
            // A note's delete confirmation, for its picture.
            Ok(value) if value.starts_with("confirm-note") => {
                let index = hook_index(value);
                app.home_open_campaign(index);
                app.home_set_section(crate::HomeSection::Notes);
                app.home_open_delete_note_confirm(0);
            }
            // A character's delete confirmation, for its picture.
            Ok(value) if value.starts_with("confirm-character") => {
                let index = hook_index(value);
                app.home_open_campaign(index);
                app.home_set_section(crate::HomeSection::Characters);
                if let Some(home) = app.home_mut() {
                    home.open_delete_character_confirm(0);
                }
            }
            // A character's or a note's context menu, at a stable anchor.
            Ok(value) if value.starts_with("menu-character") => {
                let index = hook_index(value);
                app.home_open_campaign(index);
                app.home_set_section(crate::HomeSection::Characters);
                app.home_open_character_menu_at(0, (640.0, 300.0));
            }
            Ok(value) if value.starts_with("menu-note") => {
                let index = hook_index(value);
                app.home_open_campaign(index);
                app.home_set_section(crate::HomeSection::Notes);
                app.home_open_note_menu_at(0, (700.0, 320.0));
            }
            Ok(value) if value.starts_with("menu-map") => {
                app.home_open_campaign(hook_index(value));
                if let Some(row) = app.home().and_then(|home| home.rows.first().copied()) {
                    app.home_open_map_menu(row);
                }
            }
            Ok(value) if value.starts_with("confirm-map") => {
                app.home_open_campaign(hook_index(value));
                if let Some(row) = app.home().and_then(|home| home.rows.first().copied()) {
                    app.home_confirm_delete_map(row);
                }
            }
            Ok(value) if value.starts_with("confirm-campaign") => {
                let index = hook_index(value);
                app.home_open_campaign(index);
                app.home_confirm_delete_campaign(index);
                if value.ends_with("-typed") {
                    if let Some(name) = app
                        .home()
                        .and_then(|home| home.campaigns().get(index))
                        .map(|campaign| campaign.name.clone())
                    {
                        app.home_set_confirm_typed(&name);
                    }
                }
            }
            Ok(value) if value.starts_with("rename") => {
                let index = hook_index(value);
                app.home_open_campaign(index);
                app.home_open_rename(index);
            }
            // The folder-gone state, for its picture: open the campaign,
            // remove its directory (the fixture is a scratch copy) and scan.
            Ok(value) if value.starts_with("missing") => {
                app.home_open_campaign(hook_index(value));
                if let Some(path) = app.home().and_then(|home| home.opened.clone()) {
                    let _ = std::fs::remove_dir_all(path);
                }
                app.refresh_home();
            }
            Ok("path") | Ok("picker") => {
                app.home_request_path(crate::PathTarget::ImportNewCampaign);
            }
            Ok("file") => {
                app.home_request_path(crate::PathTarget::OpenMap);
            }
            _ => {}
        }
    }
    // A campaign's map for the document sheets' proof pictures: the campaign
    // is opened above, then one of its maps is taken through the same
    // `home_open_path` the map card runs, so the editor keeps the campaign
    // and its Notes and Media sheets have a tree to show.
    if let Ok(name) = std::env::var("PLANEWEAVER_GPUI_HOME_MAP") {
        let path = app.home().and_then(|home| {
            home.opened_campaign().and_then(|campaign| {
                campaign
                    .maps
                    .iter()
                    .find(|entry| {
                        entry.name == name
                            || entry
                                .path
                                .file_name()
                                .is_some_and(|file| file == std::ffi::OsStr::new(&name))
                    })
                    .map(|entry| entry.path.clone())
            })
        });
        if let Some(path) = path {
            let _ = app.home_open_path(&path);
        }
    }

    // The Characters panel's proof: a campaign and its map are open above,
    // then the panel is opened and a character is selected and placed
    // through the same methods its row and button call. The portrait copy,
    // the token's fields and the panel's list are what the picture shows.
    if let Ok(name) = std::env::var("PLANEWEAVER_GPUI_PLACE_CHARACTER") {
        let id = app.home().and_then(|home| {
            home.characters()
                .iter()
                .find(|entry| entry.character.name() == name)
                .map(|entry| entry.character.id)
        });
        if let Some(id) = id {
            if let Err(error) = app.place_character(id) {
                eprintln!("planeweaver: the character was not placed: {error}");
            }
        }
    }
    if let Ok(name) = std::env::var("PLANEWEAVER_GPUI_CHARACTER_SELECT") {
        let id = app.home().and_then(|home| {
            home.characters()
                .iter()
                .find(|entry| entry.character.name() == name)
                .map(|entry| entry.character.id)
        });
        if let Some(id) = id {
            app.select_character(id);
        }
    }
    match std::env::var("PLANEWEAVER_PANEL").as_deref() {
        Ok("characters") => app.open_characters(),
        Ok("tokens") => app.open_tokens(),
        _ => {}
    }
    if std::env::var("PLANEWEAVER_GPUI_TOKEN_IMAGE_PICKER").as_deref() == Ok("1") {
        app.token_image_picker = true;
    }

    // Proof hooks for the active tab's categories: edit mode, the open
    // new-category form, a folded category and an open header menu, so the
    // captures do not depend on a pointer. They act on the section the screen
    // is showing, which is why one set serves both Maps and Characters.
    if start_at_home {
        let section = app
            .home()
            .map(|home| match home.section() {
                crate::HomeSection::Characters => crate::CategorySection::Characters,
                _ => crate::CategorySection::Maps,
            })
            .unwrap_or(crate::CategorySection::Maps);
        if std::env::var("PLANEWEAVER_GPUI_CATEGORIES_EDIT").is_ok_and(|value| value != "0") {
            app.home_set_categories_editing(section, true);
        }
        if std::env::var("PLANEWEAVER_GPUI_CATEGORIES_NEW").is_ok_and(|value| value != "0") {
            app.home_set_categories_editing(section, true);
            app.home_set_new_category_open(section, true);
        }
        if let Ok(value) = std::env::var("PLANEWEAVER_GPUI_CATEGORIES_COLLAPSED") {
            for name in value.split(',').filter(|name| !name.is_empty()) {
                let folder = (name != "all").then_some(name);
                app.home_toggle_category(section, folder);
            }
        }
        if let Ok(folder) = std::env::var("PLANEWEAVER_GPUI_CATEGORY_MENU") {
            let index = app.home().and_then(|home| {
                home.category_folders(section)
                    .iter()
                    .position(|name| name == &folder)
            });
            if let Some(index) = index {
                app.home_open_category_menu_at(section, index, (640.0, 300.0));
            }
        }
    }

    announce(&app);

    // `--maps` with no map image opens the library; there is no map to
    // show yet, so the list is the obvious first screen.
    if app.map_path.is_none() && app.library_open {
        // App::new already opened it; leave the selection on the list.
    }

    // Measurement scaffolding: the fog at its maximum 4096 even over a
    // map whose recommended resolution is smaller. The map is not
    // shrunk and the fog is not dropped: this is the hardest fog the
    // product allows, on a real 2100x1400 map.
    if let Some((columns, rows)) = std::env::var("PLANEWEAVER_FOG_SIZE")
        .ok()
        .and_then(|value| parse_size(&value))
    {
        app.set_fog_resolution(columns, rows);
        // The brush follows the lattice, as it does when the map is
        // opened: the same fraction of the map at any resolution.
        let radius = (app.document.fog_resolution().0 as f32 / 64.0).max(4.0);
        app.set_brush_radius(radius);
        // The resolution change is a document edit; publish it so the
        // players' copy is the working one, as it is after any stroke.
        app.publish_to_players();
        let (map_width, map_height) = app.document.size();
        eprintln!(
            "planeweaver: fog {}x{} over a {map_width}x{map_height} map (measurement hook)",
            app.document.fog_resolution().0,
            app.document.fog_resolution().1
        );
    }

    // The screenshot hook: one committed stroke through the real paint
    // path, so the picture shows the fog's edge without a hand.
    if std::env::var("PLANEWEAVER_GPUI_REVEAL").is_ok_and(|value| value != "0") {
        let (width, height) = app.document.size();
        app.cursor = Some(MapPoint::new(width * 0.5, height * 0.5));
        // The brush is in fog texels; on the map it is this wide.
        let (columns, _) = app.document.fog_resolution();
        let texel = width / columns as f32;
        let diameter = app.brush.radius * texel * 2.0;
        for row in -6..=6 {
            let y = height * 0.5 + row as f32 * diameter * 0.85;
            let from = MapPoint::new(width * 0.18, y);
            let to = MapPoint::new(width * 0.82, y);
            app.cursor = Some(from);
            app.begin_stroke(pw_core::brush::BrushMode::Reveal);
            for step in 1..=28 {
                let t = step as f32 / 28.0;
                app.paint_to(MapPoint::new(
                    from.x + (to.x - from.x) * t,
                    from.y + (to.y - from.y) * t,
                ));
            }
            app.end_stroke();
        }
        app.save_session();
    }

    // The screenshot hook: a brush radius in fog texels, set through the same
    // clamp the rail, the keys and a loaded session use, so a capture can
    // show the maximum without pressing `]` twenty times. It runs after the
    // reveal stroke, so setting a large brush does not make that stroke slow.
    if let Ok(value) = std::env::var("PLANEWEAVER_GPUI_BRUSH") {
        if let Ok(radius) = value.parse::<f32>() {
            app.set_brush_radius(radius);
        }
    }

    // The HUD's rest proof with work in flight: one change not yet
    // published, so the one glance pill says Stale, and a save that will
    // not come due. The word stays legible at rest.
    if std::env::var("PLANEWEAVER_GPUI_DIRTY").is_ok_and(|value| value != "0") {
        // A real fog edit, not a stroke left down: a stray pointer
        // release must not publish it and quietly turn the proof back
        // into Live.
        let (width, height) = app.document.size();
        // Shroud a strip the reveal hook has already uncovered: a reveal
        // there would change no cell, leave the revision alone and quietly
        // show Live, which is the one thing this proof must not do.
        let point = MapPoint::new(width * 0.5, height * 0.58);
        pw_core::fog_edit::stroke(
            &mut app.document,
            &[point, MapPoint::new(width * 0.62, height * 0.58)],
            &pw_core::brush::Brush::circle(48.0),
            pw_core::brush::BrushMode::Shroud,
            Hlc::new(app.stamp + 1, 0, [0; 16]),
        );
        app.save_due = Some(Instant::now() + Duration::from_secs(3600));
        eprintln!(
            "planeweaver: dirty proof: save {:?}, publish {:?}",
            app.save_state(),
            app.publish_state()
        );
    }

    // The token-panel proof: one token, placed through the real tool.
    // The snap hook chooses the placement mode first, so a dump can show the
    // same click landing on a cell centre or on a grid vertex.
    if std::env::var("PLANEWEAVER_GPUI_TOKEN_SNAP").as_deref() == Ok("vertex") {
        app.set_token_snap(pw_core::token::TokenSnap::GridVertex);
    }
    if let Ok(value) = std::env::var("PLANEWEAVER_GPUI_TOKEN") {
        let numbers: Vec<f32> = value
            .split(',')
            .filter_map(|token| token.trim().parse::<f32>().ok())
            .collect();
        if numbers.len() == 2 {
            let (width, height) = app.document.size();
            app.cursor = Some(MapPoint::new(width * numbers[0], height * numbers[1]));
            app.set_tool(Tool::Token);
            app.begin_tool();
        }
    }

    // The token panel's proof selects a token by its label, so a session's
    // saved tokens can be shown with one of them being edited.
    if let Ok(label) = std::env::var("PLANEWEAVER_GPUI_TOKEN_SELECT") {
        if let Some(id) = app
            .document
            .tokens
            .iter()
            .find(|token| token.label == label)
            .map(|token| token.id)
        {
            app.select_token(id);
        }
    }

    // The viewport proof: a start position, zoom and rotation for the
    // players' frame, set through the same method the tool writes.
    if let Ok(value) = std::env::var("PLANEWEAVER_GPUI_VIEWPORT") {
        let numbers: Vec<f32> = value
            .split(',')
            .filter_map(|token| token.trim().parse::<f32>().ok())
            .collect();
        if numbers.len() == 3 {
            let (width, height) = app.document.size();
            app.commit_player_view(pw_core::player_view::PlayerView::new(
                MapPoint::new(width * numbers[0], height * numbers[1]),
                numbers[2],
                0.0,
            ));
        } else if numbers.len() == 4 {
            let (width, height) = app.document.size();
            app.commit_player_view(pw_core::player_view::PlayerView::new(
                MapPoint::new(width * numbers[0], height * numbers[1]),
                numbers[2],
                numbers[3],
            ));
        }
    }
    if let Ok(value) = std::env::var("PLANEWEAVER_GPUI_TOOL") {
        if let Some(tool) = Tool::from_name(value.as_str()) {
            app.set_tool(tool);
        }
    }
    // The Measure card's proof selects a mode before the first frame, so a
    // picture can show every tile and the held one without driving a drag.
    if let Ok(value) = std::env::var("PLANEWEAVER_GPUI_MEASURE_MODE") {
        match value.as_str() {
            "line" => app.set_measure_mode(MeasureMode::Line),
            "circle" => app.set_measure_mode(MeasureMode::Circle),
            "cone" => app.set_measure_mode(MeasureMode::Cone),
            "square" => app.set_measure_mode(MeasureMode::Square),
            _ => {}
        }
    }

    // The ping proof: a ping already partway through its life, so an
    // offscreen capture shows the ring without waiting for a click or a
    // sleep. Both windows read the same board.
    if let Ok(value) = std::env::var("PLANEWEAVER_GPUI_PING") {
        let numbers: Vec<f32> = value
            .split(',')
            .filter_map(|token| token.trim().parse::<f32>().ok())
            .collect();
        if numbers.len() == 2 {
            let (width, height) = app.document.size();
            let age = std::env::var("PLANEWEAVER_GPUI_PING_AGE_MS")
                .ok()
                .and_then(|value| value.parse::<u64>().ok())
                .unwrap_or(450);
            app.ping_started(
                MapPoint::new(width * numbers[0], height * numbers[1]),
                Duration::from_millis(age),
            );
        }
    }

    // The shared-measure proof: a measurement drawn through the real tool
    // path, with the option on, so the players' picture carries the same
    // line, circle, cone or square the DM sees.
    if let Ok(value) = std::env::var("PLANEWEAVER_GPUI_SHARE_MEASURE") {
        let parts: Vec<&str> = value.split(',').map(str::trim).collect();
        let mode = match parts.first().copied() {
            Some("circle") => MeasureMode::Circle,
            Some("cone") => MeasureMode::Cone,
            Some("square") => MeasureMode::Square,
            _ => MeasureMode::Line,
        };
        let numbers: Vec<f32> = parts
            .iter()
            .filter_map(|token| token.parse::<f32>().ok())
            .collect();
        if numbers.len() == 4 {
            let (width, height) = app.document.size();
            let start = MapPoint::new(width * numbers[0], height * numbers[1]);
            let end = MapPoint::new(width * numbers[2], height * numbers[3]);
            app.set_tool(Tool::Measure);
            app.set_measure_mode(mode);
            app.cursor = Some(start);
            app.begin_tool();
            app.update_measure(end);
            app.end_measure();
            let shared =
                std::env::var("PLANEWEAVER_GPUI_MEASURE_SHARED").map_or(true, |value| value != "0");
            if shared {
                app.set_measure_shared(true);
            }
        }
    }

    // The round trip's driver. The steps call the same App methods a
    // pointer and the keys call; nothing here edits the fog directly.
    if let Ok(value) = std::env::var("PLANEWEAVER_GPUI_STEPS") {
        let steps = parse_steps(&value);
        let (width, height) = app.document.size();
        for step in steps {
            let label = format!("{step:?}");
            match step {
                Step::Tool(tool) => app.set_tool(tool),
                Step::Brush(shape, radius) => {
                    app.set_brush_shape(shape);
                    app.set_brush_radius(radius);
                }
                Step::Reveal(x0, y0, x1, y1) => {
                    let from = MapPoint::new(width * x0, height * y0);
                    let to = MapPoint::new(width * x1, height * y1);
                    app.cursor = Some(from);
                    app.begin_stroke(pw_core::brush::BrushMode::Reveal);
                    // One segment, the way a single pointer report
                    // between two frames is one segment.
                    app.paint_to(to);
                    app.end_stroke();
                }
                Step::Undo => app.undo(),
                Step::Save => app.save_session(),
                Step::Select(x, y) => {
                    let point = MapPoint::new(width * x, height * y);
                    app.set_tool(Tool::Select);
                    app.modifiers.control = false;
                    app.cursor = Some(point);
                    app.begin_tool();
                    app.end_select_drag();
                }
                Step::CtrlSelect(x, y) => {
                    let point = MapPoint::new(width * x, height * y);
                    app.set_tool(Tool::Select);
                    app.modifiers.control = true;
                    app.cursor = Some(point);
                    app.begin_tool();
                    app.end_select_drag();
                    app.modifiers.control = false;
                }
                Step::Drag(x0, y0, x1, y1) => {
                    app.set_tool(Tool::Select);
                    app.cursor = Some(MapPoint::new(width * x0, height * y0));
                    app.begin_tool();
                    app.update_select_drag(MapPoint::new(width * x1, height * y1));
                    app.end_select_drag();
                }
                Step::Measure(mode, x0, y0, x1, y1) => {
                    app.set_tool(Tool::Measure);
                    app.set_measure_mode(mode);
                    app.cursor = Some(MapPoint::new(width * x0, height * y0));
                    app.begin_tool();
                    app.update_measure(MapPoint::new(width * x1, height * y1));
                    app.end_measure();
                }
                Step::Copy => {
                    app.copy_selected_tokens();
                }
                Step::Paste => {
                    app.paste_tokens();
                }
                Step::Duplicate => {
                    app.duplicate_selected_tokens();
                }
                Step::Delete => {
                    app.delete_selected_tokens();
                }
            }
            let tokens: Vec<String> = app
                .document
                .tokens
                .iter()
                .map(|token| format!("{:.0},{:.0}", token.position.x, token.position.y))
                .collect();
            eprintln!(
                "planeweaver: step {label}: tool {:?} ({}), fog {}/{} visible, {} token(s) \
                 [{}], {} selected, camera {:.0},{:.0}, measure {}",
                app.tool,
                app.tool.name(),
                app.document.fog.visible_count(),
                app.document.fog.cell_count(),
                tokens.len(),
                tokens.join("; "),
                app.token_selection.len(),
                app.camera.center.x,
                app.camera.center.y,
                app.measurement_text().unwrap_or_else(|| "-".to_string()),
            );
        }
        let tokens: Vec<String> = app
            .document
            .tokens
            .iter()
            .map(|token| format!("{:.0},{:.0}", token.position.x, token.position.y))
            .collect();
        eprintln!(
            "planeweaver: steps: tool {:?} ({}), fog {}/{} visible, {} token(s) [{}], {} \
             selected, camera {:.0},{:.0}, measure {}",
            app.tool,
            app.tool.name(),
            app.document.fog.visible_count(),
            app.document.fog.cell_count(),
            tokens.len(),
            tokens.join("; "),
            app.token_selection.len(),
            app.camera.center.x,
            app.camera.center.y,
            app.measurement_text().unwrap_or_else(|| "-".to_string()),
        );
        app.save_session();
    }

    // Proof hook: show the fog at another preset for its screenshot. The
    // choice is the same single migration the panel's button makes.
    if let Ok(value) = std::env::var("PLANEWEAVER_GPUI_FOG_PRESET") {
        let preset = match value.as_str() {
            "fast" => crate::FogPreset::Fast,
            "balanced" => crate::FogPreset::Balanced,
            _ => crate::FogPreset::Sharp,
        };
        app.apply_fog_preset(preset);
    }

    // Proof hook: the measure toggle's on state, for a screenshot. It moves
    // the draft only; applying would write it into the map's session.
    if std::env::var("PLANEWEAVER_GPUI_MEASURE_UNIT").as_deref() == Ok("metres") {
        app.settings_measure_metres = true;
    }

    // The panel proof: open one panel through the same method the key
    // and the navigation row call. `PLANEWEAVER_PANEL` is the older name,
    // kept so a proof script written for the removed shell still works.
    let panel = std::env::var("PLANEWEAVER_GPUI_PANEL")
        .or_else(|_| std::env::var("PLANEWEAVER_PANEL"))
        .ok();
    // Two surfaces can be opened together for a proof: `tokens+share` and
    // `settings+share` show the picker beside a sheet, which is the
    // coexistence the popover is built for. The global Settings screen still
    // closes the picker; the document Settings sheet sits beside it.
    if let Some(panel) = panel.as_deref() {
        for part in panel.split(['+', ',']) {
            match part.trim() {
                "library" => app.open_library(),
                "tokens" => app.open_tokens(),
                "media" => app.open_media(),
                "notes" => app.open_notes_panel(),
                "settings" => {
                    if app.is_home() {
                        app.open_home_settings();
                    } else {
                        app.open_settings();
                    }
                }
                "share" => app.open_share(),
                _ => {}
            }
        }
    }

    // The Notes sheet's divider at a chosen share, for a capture. It goes
    // through the same clamped setter a drag uses, so the picture cannot
    // show a split the product would refuse.
    if let Ok(value) = std::env::var("PLANEWEAVER_GPUI_NOTES_SPLIT") {
        if let Ok(fraction) = value.parse::<f32>() {
            let height = std::env::var("PLANEWEAVER_GPUI_SIZE")
                .ok()
                .and_then(|size| {
                    size.split_once('x')
                        .map(|(_, height)| height.trim().to_string())
                })
                .and_then(|height| height.parse::<f32>().ok())
                .unwrap_or(720.0);
            app.notes_panel_set_default_split_fraction(
                fraction,
                crate::notes_panel_body_height(height),
            );
        }
    }

    // The Notes sheet's tree menu, grid and confirmation, for their pictures.
    // Each goes through the method the row's control calls.
    if let Ok(value) = std::env::var("PLANEWEAVER_GPUI_NOTES_VIEW") {
        if value == "grid" {
            app.notes_panel.view = crate::NoteView::Grid;
        } else if value == "list" {
            app.notes_panel.view = crate::NoteView::List;
        }
    }
    if let Ok(value) = std::env::var("PLANEWEAVER_GPUI_NOTES_MENU") {
        if let Some((kind, index)) = value.split_once(':') {
            if let Ok(index) = index.parse::<usize>() {
                match kind {
                    "folder" => {
                        app.notes_panel_open_folder_menu_at(index, (900.0, 320.0));
                    }
                    "note" => {
                        app.notes_panel_open_note_menu_at(index, (900.0, 320.0));
                    }
                    _ => {}
                }
            }
        }
    }
    if let Ok(value) = std::env::var("PLANEWEAVER_GPUI_NOTES_CONFIRM") {
        if let Some((kind, index)) = value.split_once(':') {
            if let Ok(index) = index.parse::<usize>() {
                match kind {
                    "folder" => {
                        app.notes_panel_confirm_delete_folder(index);
                    }
                    "note" => {
                        app.notes_panel_confirm_delete_note(index);
                    }
                    _ => {}
                }
            }
        }
    }

    // The Maps sheet's card-menu proof: open one map's menu before the first
    // frame, at the card column of the window the run is sized for, so a
    // capture shows the menu a right-click draws without a pointer.
    if let Ok(name) = std::env::var("PLANEWEAVER_GPUI_LIBRARY_MENU") {
        let target = app.library_campaign.as_ref().and_then(|campaign| {
            campaign
                .maps
                .iter()
                .find(|map| {
                    map.name == name
                        || map
                            .path
                            .file_name()
                            .is_some_and(|file| file == std::ffi::OsStr::new(&name))
                })
                .map(|map| map.path.clone())
        });
        if let Some(path) = target {
            if let Some(campaign) = app.library_campaign.as_ref() {
                if let Some(index) = campaign.maps.iter().position(|map| map.path == path) {
                    app.library_selection = index;
                }
            }
            let (width, _) = std::env::var("PLANEWEAVER_GPUI_SIZE")
                .ok()
                .and_then(|value| parse_size(&value))
                .unwrap_or((DM_WIDTH, DM_HEIGHT));
            app.library_open_menu_at(&path, (width as f32 - 360.0, 220.0));
        }
    }

    // The media proof: walk into a folder and put the highlight on a row,
    // through the same methods the pointer and the arrows call.
    if let Ok(folder) = std::env::var("PLANEWEAVER_GPUI_MEDIA_FOLDER") {
        app.media_go_to(Some(&folder));
    }
    if let Ok(row) = std::env::var("PLANEWEAVER_GPUI_MEDIA_ROW") {
        if let Ok(row) = row.parse::<usize>() {
            app.media_select(row);
        }
    }
    // One item filed through the same store call a drag or the move field
    // uses, for the toast proof: `PLANEWEAVER_GPUI_MEDIA_MOVE=name.png>Folder`
    // (an empty folder is the library's root).
    if let Ok(value) = std::env::var("PLANEWEAVER_GPUI_MEDIA_MOVE") {
        if let Some((relative, folder)) = value.split_once('>') {
            let folder = (!folder.is_empty()).then_some(folder);
            if let Err(error) = app.media_move_to(relative, folder) {
                app.media.error = Some(error);
            }
        }
    }
    // The sheet's row menu, for a proof picture: open the shared menu on the
    // selected row. With no pointer position it uses the sheet's own fallback,
    // which is the state the context-menu key draws.
    if std::env::var("PLANEWEAVER_GPUI_MEDIA_MENU").as_deref() == Ok("selected") {
        app.media_open_selected_menu();
    }
    if let Ok(relative) = std::env::var("PLANEWEAVER_GPUI_MEDIA_PRESENT") {
        if let Err(error) = app.media_present(&relative) {
            app.media.error = Some(error);
        }
    }
    // The in-app viewer's proof: open one item through the same method the
    // double click, Enter and the row menu call. Playing here never presents.
    if let Ok(relative) = std::env::var("PLANEWEAVER_GPUI_MEDIA_OPEN") {
        if let Err(error) = app.media_open_viewer(&relative) {
            app.media.error = Some(error);
        }
    }
    // The media window's proof states: a named zoom before the first frame,
    // so a picture can show a zoomed still without driving the pointer. The
    // window's own size is not known yet, so the mode is the scale's name and
    // the draw clamps it to the frame.
    if let Ok(zoom) = std::env::var("PLANEWEAVER_GPUI_MEDIA_ZOOM") {
        let mode = match zoom.trim().to_ascii_lowercase().as_str() {
            "fit" => Some(pw_app::MediaZoom::Fit),
            "actual" | "1:1" => Some(pw_app::MediaZoom::Actual),
            percent => percent
                .parse::<f32>()
                .ok()
                .map(|value| pw_app::MediaZoom::Custom((value / 100.0).max(0.01))),
        };
        if let Some(mode) = mode {
            app.media_set_zoom(mode);
        }
    }
    if let Ok(pan) = std::env::var("PLANEWEAVER_GPUI_MEDIA_PAN") {
        let values: Vec<f32> = pan
            .split(',')
            .filter_map(|part| part.trim().parse::<f32>().ok())
            .collect();
        if values.len() == 2 {
            app.media_set_pan((values[0], values[1]));
        }
    }
    // The delete confirmation's proof: the item is named first; nothing has
    // moved until the panel's button calls `media_confirm_delete`.
    if let Ok(relative) = std::env::var("PLANEWEAVER_GPUI_MEDIA_CONFIRM") {
        app.media_request_delete(&relative);
        if std::env::var("PLANEWEAVER_GPUI_MEDIA_LOG").is_ok() {
            eprintln!(
                "planeweaver: media confirm for {relative}: {:?}",
                app.media_delete_confirm().map(|delete| delete.name.clone())
            );
        }
    }
    // The delete's proof: run the same two calls the panel's button runs, so
    // a picture can show the list after the item left and the trash beside it.
    if let Ok(relative) = std::env::var("PLANEWEAVER_GPUI_MEDIA_DELETE") {
        app.media_request_delete(&relative);
        if let Err(error) = app.media_confirm_delete() {
            app.media.error = Some(error);
        }
    }
    // The presentation proof: the angle the players see, and whether the
    // sound starts on. Both go through the same methods the panel's controls
    // call, so a picture of this state is a picture of that control.
    if let Ok(angle) = std::env::var("PLANEWEAVER_GPUI_MEDIA_ANGLE") {
        if let Ok(angle) = angle.trim().parse::<f32>() {
            app.rotate_presentation(angle);
        }
    }
    if std::env::var("PLANEWEAVER_GPUI_MEDIA_SOUND").as_deref() == Ok("on") {
        app.set_presentation_muted(false);
    }
    if let Ok(volume) = std::env::var("PLANEWEAVER_GPUI_MEDIA_VOLUME") {
        if let Ok(percent) = volume.trim().parse::<f32>() {
            app.set_presentation_volume(percent / 100.0);
        }
    }
    // The DM's own preview, for the same picture: the model adopts the flag
    // with the document's own revision, so the first frame does not leave it.
    if std::env::var("PLANEWEAVER_GPUI_PLAYER_VIEW").as_deref() == Ok("1") {
        app.player_view = true;
    }

    // The picker proof's receivers: the same array `--discover --json`
    // prints, so a picture can show the network destinations without making
    // the proof depend on the LAN. `[]` is the honest empty answer.
    if let Ok(body) = std::env::var("PLANEWEAVER_GPUI_SHARE_FOUND") {
        app.share.discovery = match pw_app::share::parse_discovery(&body) {
            Ok(found) if found.is_empty() => pw_app::share::Discovery::Empty,
            Ok(found) => pw_app::share::Discovery::Found(found),
            Err(error) => pw_app::share::Discovery::Failed(error.to_string()),
        };
    }

    if let Ok(value) = std::env::var("PLANEWEAVER_GPUI_PROBE") {
        let (width, height) = app.document.size();
        let (columns, rows) = app.document.fog_resolution();
        for point in value.split(';') {
            let numbers: Vec<f32> = point
                .split(',')
                .filter_map(|token| token.trim().parse::<f32>().ok())
                .collect();
            if numbers.len() != 2 {
                continue;
            }
            let x = (numbers[0] * columns as f32) as u32;
            let y = (numbers[1] * rows as f32) as u32;
            let state = app
                .document
                .fog
                .get(Cell::new(x.min(columns - 1), y.min(rows - 1)));
            println!(
                "planeweaver: probe {},{} of {width}x{height} ({columns}x{rows} fog): {}",
                numbers[0],
                numbers[1],
                state.map_or("no cell", |fog| if fog.is_visible() {
                    "revealed"
                } else {
                    "shrouded"
                })
            );
        }
    }

    // The Notes tab's proof states run last, so a refresh or a section change
    // above cannot move the highlight they set. Each goes through the method
    // the pointer, the keyboard or the control calls, so a picture is a
    // picture of the product's state, not of a private path.
    if start_at_home {
        if let Ok(row) = std::env::var("PLANEWEAVER_GPUI_NOTE_ROW") {
            if let Ok(row) = row.parse::<usize>() {
                app.home_select_note_row(row);
            }
        }
        // The click choice, for the Settings picture.
        if let Ok(value) = std::env::var("PLANEWEAVER_GPUI_NOTE_OPEN") {
            app.set_note_open(match value.as_str() {
                "double" => crate::NoteOpen::Double,
                _ => crate::NoteOpen::Single,
            });
        }
        // A folder's options menu, at a stable anchor, so the menu's items
        // can be photographed without the pointer.
        if let Ok(row) = std::env::var("PLANEWEAVER_GPUI_FOLDER_MENU") {
            if let Ok(row) = row.parse::<usize>() {
                app.home_open_folder_menu_at(row, (700.0, 320.0));
            }
        }
    }

    app
}
