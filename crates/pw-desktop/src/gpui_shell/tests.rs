// No `use super::*` here: the shell module glob-imports GPUI, whose
// `test` macro would shadow the built-in attribute in this module.
use super::chrome::pills::{live_indicator, GlanceTone};
use super::chrome::{ChromeInput, SHARE_MENU_WIDTH};
use super::{
    cells_text, choose_player_output, chrome_layout, hsla_from_token_color, key_code,
    media_row_edge, over_chrome, panel_of, parse_size, parse_steps, press_reaches_map,
    token_color_from_hsla, MediaRowEdge, Panel, Step,
};

/// An open dock with a measured hint: the state the placement tests describe.
fn state(tool: Tool) -> ChromeInput {
    ChromeInput {
        panel_open: false,
        tool,
        rail_collapsed: false,
        nav_expanded: false,
        share_open: false,
        hint_width: 300.0,
    }
}

/// The same state with the DM having asked the panel strip for its labels:
/// the drawn width still answers to the window.
fn labelled(tool: Tool) -> ChromeInput {
    ChromeInput {
        nav_expanded: true,
        ..state(tool)
    }
}

fn collapsed(tool: Tool) -> ChromeInput {
    ChromeInput {
        rail_collapsed: true,
        ..state(tool)
    }
}

fn sheet(tool: Tool) -> ChromeInput {
    ChromeInput {
        panel_open: true,
        ..state(tool)
    }
}

fn sharing(tool: Tool) -> ChromeInput {
    ChromeInput {
        share_open: true,
        ..state(tool)
    }
}
use crate::{brush_disc_diameter, App, Args, GlanceState, Key, Tool};
use gpui_kit::{hsla, Rgba};
use pw_core::token::{TokenColor, TokenSize};
#[test]
fn a_media_list_row_takes_the_radius_of_the_edge_it_touches() {
    // A one-row list owns both corners; the first and last of a longer list
    // own one each, and nothing in the middle inherits either. This is the
    // clip: GPUI's overflow is rectangular, so the row at the edge carries
    // the panel's radius itself and a bottom selection stays inside.
    assert_eq!(media_row_edge(0, 1), MediaRowEdge::Only);
    assert_eq!(media_row_edge(0, 4), MediaRowEdge::First);
    assert_eq!(media_row_edge(1, 4), MediaRowEdge::Middle);
    assert_eq!(media_row_edge(2, 4), MediaRowEdge::Middle);
    assert_eq!(media_row_edge(3, 4), MediaRowEdge::Last);
    assert!(media_row_edge(3, 4).bottom());
    assert!(!media_row_edge(3, 4).top());
    assert!(media_row_edge(0, 4).top());
    assert!(!media_row_edge(1, 4).top());
    assert!(!media_row_edge(1, 4).bottom());
    assert!(media_row_edge(0, 1).top());
    assert!(media_row_edge(0, 1).bottom());
}

#[test]
fn the_only_shell_is_gpui() {
    // No arguments, and the flag older scripts pass, both run GPUI.
    let args = Args::parse(std::iter::empty()).unwrap().unwrap();
    assert!(args.image.is_none());
    assert!(
        Args::parse(["--shell", "gpui"].map(str::to_string).into_iter())
            .unwrap()
            .is_some()
    );

    // The winit shell was removed, and the error says so rather than
    // pretending the flag did something.
    let error = Args::parse(["--shell", "winit"].map(str::to_string).into_iter())
        .err()
        .expect("the winit shell is an error");
    assert!(error.contains("removed"), "{error}");
}

#[test]
fn the_readme_keys_translate_to_the_application_keys() {
    assert_eq!(key_code("1"), Some(Key::Digit1));
    assert_eq!(key_code("5"), Some(Key::Digit5));
    assert_eq!(key_code("6"), Some(Key::Digit6));
    assert_eq!(key_code("7"), Some(Key::Digit7));
    assert_eq!(key_code("8"), Some(Key::Digit8));
    assert_eq!(key_code("q"), Some(Key::Q));
    assert_eq!(key_code("escape"), Some(Key::Escape));
    assert_eq!(key_code("arrowleft"), Some(Key::ArrowLeft));
    assert_eq!(key_code("["), Some(Key::BracketLeft));
    assert_eq!(key_code("numpadadd"), Some(Key::NumpadAdd));
    assert_eq!(key_code("f13"), None);
}

#[test]
fn the_rail_and_the_sheet_own_the_pointer_over_their_pixels() {
    let layout = chrome_layout(1280.0, 720.0, state(Tool::Reveal));
    assert!(over_chrome(
        layout.rail.x + 1.0,
        layout.rail.y + 1.0,
        1280.0,
        720.0,
        state(Tool::Reveal)
    ));
    assert!(over_chrome(
        layout.nav.x + 1.0,
        layout.nav.y + 1.0,
        1280.0,
        720.0,
        state(Tool::Reveal)
    ));
    assert!(!over_chrome(
        640.0,
        360.0,
        1280.0,
        720.0,
        state(Tool::Reveal)
    ));

    let with_panel = chrome_layout(1280.0, 720.0, sheet(Tool::Select));
    let panel = with_panel.panel.expect("a sheet");
    assert!(over_chrome(
        panel.x + panel.width * 0.5,
        panel.y + panel.height * 0.5,
        1280.0,
        720.0,
        sheet(Tool::Select)
    ));
    // The sheet is a 380 point right-hand card, 16 points in.
    assert!((panel.x - (1280.0 - 16.0 - 380.0)).abs() < 1e-4);
    assert!((panel.height - (720.0 - 32.0)).abs() < 1e-4);
}

#[test]
fn the_rail_controls_belong_to_the_tool_in_hand() {
    for tool in Tool::ALL {
        let layout = chrome_layout(1280.0, 720.0, state(tool));
        let expects_controls = tool.uses_brush() || tool == Tool::Measure;
        assert_eq!(
            layout.rail_controls.is_some(),
            expects_controls,
            "{} {} rail controls",
            tool.title(),
            if expects_controls { "has" } else { "has no" }
        );
    }
    // The brush tests below drive the panel's own predicate: size and shape
    // belong to Reveal and Shroud, not to Select or Measure.
    assert!(Tool::Reveal.uses_brush());
    assert!(Tool::Shroud.uses_brush());
    assert!(!Tool::Select.uses_brush());
    assert!(!Tool::Token.uses_brush());
    assert!(!Tool::Viewport.uses_brush());
    assert!(!Tool::Measure.uses_brush());
}

#[test]
fn the_floating_surfaces_are_separate_targets() {
    fn overlaps(a: super::chrome::HudRect, b: super::chrome::HudRect) -> bool {
        a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
    }

    for (width, height) in [(1280.0, 720.0), (1000.0, 620.0)] {
        for tool in [Tool::Select, Tool::Reveal, Tool::Measure] {
            let layout = chrome_layout(width, height, state(tool));
            let surfaces = [
                ("identity", layout.identity),
                ("glance", layout.glance),
                ("view", layout.view),
                ("share", layout.share),
                ("nav", layout.nav),
            ];
            for (index, (name, rect)) in surfaces.iter().enumerate() {
                for (other_name, other) in surfaces.iter().skip(index + 1) {
                    assert!(
                        !overlaps(*rect, *other),
                        "{name} and {other_name} are separate at {width}x{height}"
                    );
                }
                assert!(
                    !overlaps(layout.rail, *rect),
                    "the rail and {name} are separate for {tool:?} at {width}x{height}"
                );
            }
            if let Some(hint) = layout.hint {
                assert!(
                    !overlaps(layout.view, hint),
                    "the hint and view are separate"
                );
                assert!(!overlaps(layout.nav, hint), "the hint and nav are separate");
            }
            if let Some(controls) = layout.rail_controls {
                assert!(
                    !overlaps(layout.rail, controls),
                    "the rail and its controls are separate for {tool:?}"
                );
                assert!(
                    !overlaps(layout.nav, controls),
                    "the nav and the rail controls are separate for {tool:?}"
                );
            }
        }

        // Every surface is reachable and belongs to the chrome.
        let layout = chrome_layout(width, height, state(Tool::Reveal));
        for (rect, name) in [
            (layout.identity, "identity"),
            (layout.glance, "glance"),
            (layout.view, "view"),
            (layout.share, "share"),
            (layout.nav, "nav"),
        ] {
            assert!(
                over_chrome(
                    rect.x + rect.width * 0.5,
                    rect.y + rect.height * 0.5,
                    width,
                    height,
                    state(Tool::Reveal)
                ),
                "{name} is chrome"
            );
        }
    }

    // The hint is the first thing to yield: it is present at the design
    // size, absent with a sheet at the minimum.
    assert!(
        chrome_layout(1280.0, 720.0, state(Tool::Select))
            .hint
            .is_some(),
        "the hint has a place at the design size"
    );
    assert!(
        chrome_layout(1000.0, 620.0, sheet(Tool::Select))
            .hint
            .is_none(),
        "the hint yields before the switch or the sheet collide"
    );

    // An open sheet narrows the map stage but never covers the rail, the
    // view switch or the share control, even at the window's minimum.
    // The switch is persistent chrome drawn above the sheet: at 1000 x 620
    // its right end reaches two points past the sheet's 16 point inset, so
    // the sheet's content keeps a clearance and no line is ever covered.
    for (width, height) in [(1280.0, 720.0), (1000.0, 620.0)] {
        let layout = chrome_layout(width, height, sheet(Tool::Measure));
        let panel = layout.panel.expect("an open sheet");
        assert!(!overlaps(layout.rail, panel));
        assert!(
            layout.view.x + layout.view.width
                <= panel.x
                    + super::chrome::PANEL_INSET
                    + super::chrome::PANEL_SWITCH_CLEARANCE
                    + 1e-4,
            "the centred view only reaches the sheet's inset at {width}"
        );
        assert!(!overlaps(layout.share, panel));
        assert!(!overlaps(layout.nav, panel));
        assert!(
            panel.x > width / 2.0,
            "the sheet keeps the map's centre visible at {width}"
        );
    }
}

#[test]
fn the_dock_starts_collapsed_and_its_controls_wait_for_it() {
    let closed = chrome_layout(1280.0, 720.0, collapsed(Tool::Reveal));
    let open = chrome_layout(1280.0, 720.0, state(Tool::Reveal));
    // The dock narrows; it does not shorten. Every tool stays in place.
    assert_eq!(closed.rail.height, open.rail.height);
    assert!(
        closed.rail.width < open.rail.width,
        "the collapsed dock is an icon column"
    );
    assert!(
        (closed.rail.width - 56.0).abs() < 1e-4,
        "the icon column is one 44 px button plus its 6 px padding"
    );
    let closed_controls = closed
        .rail_controls
        .expect("the brush controls stay with the tool in hand");
    assert!(
        (closed_controls.x - (closed.rail.x + closed.rail.width + 10.0)).abs() < 1e-4,
        "the compact dock's card sits beside it"
    );
    assert!(
        (closed_controls.y - closed.tool_row(Tool::Reveal).y).abs() < 1e-4,
        "the compact dock's card starts at the Reveal row"
    );
    let controls = open.rail_controls.expect("the open dock's brush controls");
    assert!((controls.y - (open.rail.y + open.rail.height + 10.0)).abs() < 1e-4);
    assert!(
        controls.y + controls.height <= open.nav.y,
        "the open dock's controls stay above the navigation"
    );

    // At the minimum height the dock and the brush card no longer stack,
    // so the card moves beside the dock rather than covering the
    // navigation or the dock.
    for state in [state(Tool::Reveal), collapsed(Tool::Reveal)] {
        let tight = chrome_layout(1000.0, 620.0, state);
        let beside = tight.rail_controls.expect("the brush controls");
        assert!(
            beside.x >= tight.rail.x + tight.rail.width + 10.0 - 1e-4,
            "the tight layout puts the controls beside the dock"
        );
        assert!(
            beside.y + beside.height <= tight.nav.y,
            "the tight layout still clears the navigation"
        );
    }
}

#[test]
fn the_compact_tool_card_anchors_to_the_selected_tools_row() {
    // The card belongs to the tool in hand. In the compact dock its top is
    // the top of that tool's row, so choosing Reveal, Shroud or Measure
    // moves the card with the selection; an expanded dock keeps its old
    // place under the rows. Pinned at both window sizes.
    for (width, height) in [(1280.0, 720.0), (1000.0, 620.0)] {
        for tool in [Tool::Reveal, Tool::Shroud, Tool::Measure] {
            let compact = chrome_layout(width, height, collapsed(tool));
            let card = compact.rail_controls.expect("the compact tool's card");
            let row = compact.tool_row(tool);
            assert!(
                (card.x - (compact.rail.x + compact.rail.width + 10.0)).abs() < 1e-4,
                "compact card x at {width}x{height}: {}",
                card.x
            );
            assert!(
                (card.y - row.y).abs() < 1e-4,
                "{} card top {} against its row top {} at {width}x{height}",
                tool.title(),
                card.y,
                row.y
            );
            assert_eq!(
                row.width,
                compact.rail.width - 2.0 * 7.0,
                "the row spans the column inside its border and padding"
            );
            assert!((card.width - 216.0).abs() < 1e-4);
            assert!(card.height > 0.0);
            assert!(
                card.y + card.height <= compact.nav.y,
                "{} card stays above the navigation",
                tool.title()
            );
            assert!(
                !(card.x <= width * 0.5
                    && width * 0.5 <= card.x + card.width
                    && card.y <= height * 0.5
                    && height * 0.5 <= card.y + card.height),
                "the compact card leaves the map's centre visible at {width}x{height}"
            );
        }

        let expanded = chrome_layout(width, height, state(Tool::Measure));
        let card = expanded.rail_controls.expect("the expanded Measure card");
        if height == 720.0 {
            assert!(
                (card.x - expanded.rail.x).abs() < 1e-4
                    && (card.y - (expanded.rail.y + expanded.rail.height + 10.0)).abs() < 1e-4,
                "the expanded card stays under the dock at the design size"
            );
        } else {
            assert!(
                (card.x - (expanded.rail.x + expanded.rail.width + 10.0)).abs() < 1e-4
                    && (card.y - expanded.rail.y).abs() < 1e-4,
                "the short window still moves the expanded card beside the dock"
            );
        }
        assert!(
            !(card.x <= width * 0.5
                && width * 0.5 <= card.x + card.width
                && card.y <= height * 0.5
                && height * 0.5 <= card.y + card.height),
            "the expanded card leaves the map's centre visible at {width}x{height}"
        );
    }
}

#[test]
fn the_new_strip_toggle_does_not_move_the_compact_tool_card() {
    // The strip's toggle changes the bottom card, never the dock's. At a
    // width where both strip forms are possible, the compact dock's card
    // keeps the exact place it landed with: 10 points right of the column and
    // its top on the selected tool's row, a 0 px offset from that row.
    for (width, height) in [(1920.0, 720.0), (1920.0, 620.0)] {
        for tool in [Tool::Reveal, Tool::Shroud, Tool::Measure] {
            let mut icons = collapsed(tool);
            icons.nav_expanded = false;
            let mut words = collapsed(tool);
            words.nav_expanded = true;

            let compact_strip = chrome_layout(width, height, icons);
            let labelled_strip = chrome_layout(width, height, words);
            assert!(
                !compact_strip.nav_expanded && labelled_strip.nav_expanded,
                "the fixture must exercise both strip forms at {width}x{height}"
            );
            assert_ne!(compact_strip.nav.width, labelled_strip.nav.width);

            let card = compact_strip
                .rail_controls
                .expect("the compact tool's card");
            assert_eq!(
                card,
                labelled_strip
                    .rail_controls
                    .expect("the labelled strip's card"),
                "the strip's form moved the {} card at {width}x{height}",
                tool.title()
            );
            assert!(
                (card.x - (compact_strip.rail.x + compact_strip.rail.width + 10.0)).abs() < 1e-4,
                "the card sits to the right of the strip"
            );
            assert!(
                (card.y - compact_strip.tool_row(tool).y).abs() < 1e-4,
                "the card's top is the selected tool's row, 0 px offset"
            );
        }
    }
}

#[test]
fn the_measure_card_reserves_two_mode_rows_and_the_share_toggle() {
    // 12 px padding, a 44 px Line/Circle row, 8 px; a 44 px Cone/Square row,
    // 8 px; and the 32 px Show-to-players toggle. Square shares Cone's row
    // rather than adding a third, so the reservation stays 148 and nothing
    // is clipped. A third row would need 200, which is what this pins
    // against.
    let rows: f32 = 148.0;
    assert!(
        (rows - (12.0 + 44.0 + 8.0 + 44.0 + 8.0 + 32.0)).abs() < 1e-4,
        "the reservation and the drawn rows disagree"
    );
    for state in [state(Tool::Measure), collapsed(Tool::Measure)] {
        for (width, height) in [(1280.0, 720.0), (1000.0, 620.0)] {
            let layout = chrome_layout(width, height, state);
            let card = layout.rail_controls.expect("the Measure card");
            assert!(
                (card.height - rows).abs() < 1e-4,
                "the Measure card is {} high at {width}x{height}",
                card.height
            );
        }
    }
}

#[test]
fn the_view_switch_is_centred_on_the_window_not_on_the_stage() {
    // The switch belongs to the window. Its centre is `width / 2` in both
    // dock states, with no sheet and with one open. The old rule centred it
    // on the space between the navigation and the sheet; at 1000 x 620 with
    // a sheet open that space's centre is 65.5 points left of the window's,
    // which is exactly the drift this pins against.
    for (width, height) in [(1280.0, 720.0), (1000.0, 620.0)] {
        for dock in [false, true] {
            for open in [false, true] {
                let mut input = state(Tool::Select);
                input.rail_collapsed = dock;
                input.panel_open = open;
                let layout = chrome_layout(width, height, input);

                let window_centre = width * 0.5;
                let stage_left = layout.nav.x + layout.nav.width + 10.0;
                let stage_right = match layout.panel {
                    Some(panel) => panel.x - 10.0,
                    None => match layout.hint {
                        Some(hint) => hint.x - 10.0,
                        None => width - 20.0,
                    },
                };
                let stage_centre = (stage_left + stage_right) * 0.5;

                assert!(
                    (layout.view.x + layout.view.width * 0.5 - window_centre).abs() < 1e-4,
                    "the switch is not centred on {width}x{height} \
                     (dock collapsed: {dock}, sheet open: {open}): centre {} against {window_centre}",
                    layout.view.x + layout.view.width * 0.5
                );
                assert!(
                    layout.view.x >= layout.nav.x + layout.nav.width + 10.0 - 1e-4,
                    "the switch cleared the navigation at {width}x{height}"
                );
                if open {
                    let panel = layout.panel.expect("an open sheet");
                    assert!(
                        layout.view.x + layout.view.width
                            <= panel.x
                                + super::chrome::PANEL_INSET
                                + super::chrome::PANEL_SWITCH_CLEARANCE
                                + 1e-4,
                        "the switch only reaches the sheet's inset at {width}x{height}"
                    );
                    assert!(
                        (window_centre - stage_centre).abs() > 1e-4,
                        "the fixture must not equate the window and the stage at {width}"
                    );
                }
            }
        }
    }

    // The two centres really differ in the case that used to drift: a sheet
    // open at the minimum window.
    let layout = chrome_layout(1000.0, 620.0, sheet(Tool::Select));
    let stage_left = layout.nav.x + layout.nav.width + 10.0;
    let stage_centre = (stage_left + layout.panel.expect("a sheet").x - 10.0) * 0.5;
    assert!((layout.view.x + layout.view.width * 0.5 - 500.0).abs() < 1e-4);
    assert!(
        (stage_centre - 500.0).abs() > 1.0,
        "the test must see a stage centre away from the window centre"
    );
}

#[test]
fn the_sheet_buttons_go_compact_before_they_reach_the_centred_switch() {
    // The strip's own floor, with the DM asking for icons: the labelled card
    // ends at 20 + 713.2 = 733.2 and the centred switch starts at
    // `width / 2 - 122`; with the scaffold's 10 points between neighbours,
    // 1730.4 is the exact boundary and 1736 is the rounded one. One point
    // under it the six buttons are icons; at it they keep their words and
    // still clear the switch.
    let compact = chrome_layout(1735.0, 720.0, state(Tool::Select));
    assert!(
        (compact.nav.width - 293.2).abs() < 1e-4,
        "1735 is compact, with no toggle it could act on: {}",
        compact.nav.width
    );
    assert!(!compact.nav_expanded);
    assert!(!compact.nav_toggle, "the expand control is hidden at 1735");
    let labelled = chrome_layout(1736.0, 720.0, labelled(Tool::Select));
    assert!(
        (labelled.nav.width - 713.2).abs() < 1e-4,
        "1736 keeps the words: {}",
        labelled.nav.width
    );
    assert!(labelled.nav_expanded);
    assert!(
        labelled.view.x >= labelled.nav.x + labelled.nav.width + 10.0,
        "the labelled strip still clears the centred switch at 1736"
    );

    // The toggle is part of each card, not a floating square beside it: the
    // six sheet buttons keep the room they had, which is 108.2 points each
    // labelled and 44.2 as icons.
    let inner: f32 = 713.2 - 2.0 * 4.0 - 6.0 * 4.0 - 32.0;
    assert!((inner / 6.0 - 108.2).abs() < 1e-4);
    let icons = chrome_layout(1920.0, 720.0, state(Tool::Select));
    let inner: f32 = 329.2 - 2.0 * 4.0 - 6.0 * 4.0 - 32.0;
    assert!((inner / 6.0 - 44.2).abs() < 1e-4);
    assert!((icons.nav.width - 329.2).abs() < 1e-4);

    // At the minimum window the strip is icon-only on both sides of the
    // sheet: closed and open. Its right edge never reaches the switch's.
    for open in [false, true] {
        for dock in [false, true] {
            let mut input = state(Tool::Select);
            input.panel_open = open;
            input.rail_collapsed = dock;
            let layout = chrome_layout(1000.0, 620.0, input);
            assert!(
                (layout.nav.width - 293.2).abs() < 1e-4,
                "the 1000 x 620 strip is icon-only (sheet open: {open}, collapsed: {dock})"
            );
            assert!(
                layout.nav.x + layout.nav.width + 10.0 <= layout.view.x,
                "the icon strip clears the centred switch at 1000 x 620"
            );
        }
    }
}

#[test]
fn the_panel_strip_follows_the_home_sections_and_then_the_map_only_panels() {
    use super::chrome::navigation::NAV_PANELS;
    use super::chrome::Panel;

    // Maps, Characters, Notes, Media are the home screen's sections in its
    // own order; Tokens and Settings exist only on the map and follow.
    let order: Vec<Panel> = NAV_PANELS.iter().map(|entry| entry.panel).collect();
    assert_eq!(
        order,
        vec![
            Panel::Library,
            Panel::Characters,
            Panel::Notes,
            Panel::Media,
            Panel::Tokens,
            Panel::Settings,
        ]
    );

    // Every button keeps a distinct key and a complete catalogue entry in
    // all three languages, so the strip and the keyboard cannot disagree.
    let keys: Vec<&str> = NAV_PANELS.iter().map(|entry| entry.key).collect();
    let mut unique = keys.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), keys.len(), "two buttons share a key");
    for entry in &NAV_PANELS {
        for language in pw_i18n::Language::ALL {
            pw_i18n::value_for(language, entry.label)
                .unwrap_or_else(|| panic!("{} is missing in {language:?}", entry.label));
        }
    }
}

#[test]
fn the_panel_strip_draws_the_choice_the_window_permits() {
    // Icons are the default at every width, even where the words would fit:
    // the choice is the DM's, and a fresh install has asked for nothing.
    for width in [1000.0, 1280.0, 1736.0, 1920.0] {
        let compact = chrome_layout(width, 720.0, state(Tool::Select));
        assert!(!compact.nav_expanded, "compact at {width}");
        let icons = if width >= 1736.0 { 329.2 } else { 293.2 };
        assert!((compact.nav.width - icons).abs() < 1e-4);
    }

    // An explicit request for the words wins only while they fit. 1280 is
    // not enough for the five words beside the centred switch, and 1000 is
    // far under it: both draw the icon strip and say so.
    for width in [1000.0, 1280.0, 1600.0, 1735.0] {
        let floored = chrome_layout(width, 720.0, labelled(Tool::Select));
        assert!(
            !floored.nav_expanded,
            "the width floor wins at {width}: the labels cannot clear the switch"
        );
        assert!((floored.nav.width - 293.2).abs() < 1e-4);
        assert!(
            !floored.nav_toggle,
            "the control is hidden where it could not expand the strip at {width}"
        );
    }
    let fits = chrome_layout(1736.0, 720.0, labelled(Tool::Select));
    assert!(fits.nav_expanded);
    assert!((fits.nav.width - 713.2).abs() < 1e-4);

    // The helper and the layout answer the same question.
    assert!(super::chrome::nav_shows_labels(true, 1736.0));
    assert!(!super::chrome::nav_shows_labels(true, 1735.999));
    assert!(!super::chrome::nav_shows_labels(false, 1920.0));
}

#[test]
fn the_panel_strips_toggle_names_the_state_a_press_asks_for() {
    use super::chrome::navigation::NavToggleFace;

    // Compact: the icon points at the words; labelled: back to icons.
    let compact = NavToggleFace::of(false);
    assert_eq!(compact, NavToggleFace::Expand);
    assert_eq!(compact.icon(), "icons/chevron-right.svg");
    assert_eq!(compact.key(), "chrome.nav.expand");

    let expanded = NavToggleFace::of(true);
    assert_eq!(expanded, NavToggleFace::Collapse);
    assert_eq!(expanded.icon(), "icons/chevron-left.svg");
    assert_eq!(expanded.key(), "chrome.nav.collapse");

    // Every face's key is complete in the three shipped catalogues.
    for face in [NavToggleFace::Collapse, NavToggleFace::Expand] {
        for language in pw_i18n::Language::ALL {
            pw_i18n::value_for(language, face.key())
                .unwrap_or_else(|| panic!("{} is missing in {language:?}", face.key()));
        }
    }
}

#[test]
fn the_expand_control_is_hidden_where_the_panel_cannot_expand() {
    // The condition is the labelled strip's width floor, not a guess about
    // the panel's content: the six words plus the control need 1736 points
    // to clear the centred view switch. Below it the control is absent,
    // because a press could change nothing on screen; at it and above, the
    // control is present in both of its faces.
    for width in [1000.0, 1280.0, 1600.0, 1730.4, 1735.0] {
        for requested in [false, true] {
            let mut input = state(Tool::Select);
            input.nav_expanded = requested;
            let layout = chrome_layout(width, 720.0, input);
            assert!(
                !layout.nav_toggle,
                "the expand control is drawn at {width} (labels requested: {requested})"
            );
            assert!(
                (layout.nav.width - 293.2).abs() < 1e-4,
                "no control means the six 44.2 px targets and their padding: {}",
                layout.nav.width
            );
        }
    }
    for width in [1736.0, 1920.0, 2560.0] {
        for requested in [false, true] {
            let mut input = state(Tool::Select);
            input.nav_expanded = requested;
            let layout = chrome_layout(width, 720.0, input);
            assert!(
                layout.nav_toggle,
                "the expand control is missing at {width} (labels requested: {requested})"
            );
            if requested {
                assert!((layout.nav.width - 713.2).abs() < 1e-4);
            } else {
                assert!((layout.nav.width - 329.2).abs() < 1e-4);
            }
        }
    }
    // The helper and the layout answer one question.
    assert!(!super::chrome::nav_can_expand(1735.999));
    assert!(super::chrome::nav_can_expand(1736.0));
}

#[test]
fn a_wider_hint_keeps_its_measured_width_instead_of_being_capped() {
    // The panel's width is what the text measured; the stage fit rule is the
    // only ceiling. This pins the old 360-point cap from clipping a wider
    // font's last word.
    let state = ChromeInput {
        hint_width: 400.0,
        ..state(Tool::Select)
    };
    let layout = chrome_layout(1600.0, 720.0, state);
    let hint = layout.hint.expect("the hint fits at 1600");
    assert!((hint.width - 400.0).abs() < 1e-4);
    assert!(hint.x + hint.width <= 1600.0 - 20.0 + 1e-4);
}

#[test]
fn the_share_dropdown_is_chrome_and_stops_above_the_bottom_row() {
    let layout = chrome_layout(1000.0, 620.0, sharing(Tool::Select));
    let menu = layout.share_menu.expect("an open dropdown");
    assert!(
        (menu.x + menu.width - (layout.share.x + layout.share.width)).abs() < 1e-4,
        "the dropdown is right-aligned with its control"
    );
    assert!(menu.y >= layout.share.y + layout.share.height);
    assert!(
        menu.y + menu.height <= layout.nav.y,
        "the dropdown leaves the bottom row its place"
    );
    assert!(over_chrome(
        menu.x + menu.width * 0.5,
        menu.y + 1.0,
        1000.0,
        620.0,
        sharing(Tool::Select)
    ));
    // A dropdown is not a sheet: the right-hand chrome keeps its place.
    let closed = chrome_layout(1000.0, 620.0, state(Tool::Select));
    assert_eq!(closed.share.x, layout.share.x);
    assert_eq!(closed.glance.x, layout.glance.x);
    assert!(layout.panel.is_none());
}

#[test]
fn the_share_picker_sits_between_the_dock_and_an_open_sheet() {
    for (width, height) in [(1280.0, 720.0), (1000.0, 620.0)] {
        let with_sheet = ChromeInput {
            panel_open: true,
            ..sharing(Tool::Select)
        };
        let layout = chrome_layout(width, height, with_sheet);
        let menu = layout.share_menu.expect("the picker beside the sheet");
        let panel = layout.panel.expect("a sheet");
        assert!(
            menu.x + menu.width <= panel.x + 1e-4,
            "the picker does not cover the sheet at {width}x{height}"
        );
        assert!(
            menu.x >= layout.rail.x + layout.rail.width - 1e-4 || menu.width < SHARE_MENU_WIDTH,
            "the picker is clamped to the stage, not laid over the dock"
        );
        assert!(menu.width <= SHARE_MENU_WIDTH + 1e-4);
        assert!(menu.y + menu.height <= layout.nav.y + 1e-4);
    }
}

#[test]
fn the_map_under_an_open_share_picker_still_takes_a_press() {
    let state = sharing(Tool::Select);
    let layout = chrome_layout(1280.0, 720.0, state);
    assert!(layout.share_menu.is_some(), "the picker is open");
    assert!(
        press_reaches_map(640.0, 360.0, 1280.0, 720.0, state),
        "the picker does not make the map modal"
    );
}

#[test]
fn a_live_share_keeps_the_picker_and_a_dead_one_dismisses_it() {
    use super::model::dismisses_share_on_outside_press;
    assert!(dismisses_share_on_outside_press(false));
    assert!(
        !dismisses_share_on_outside_press(true),
        "a live share keeps its progress in view"
    );
}

#[test]
fn a_press_on_the_chrome_never_paints() {
    let mut app = App::new(Args {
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
    });
    app.set_tool(Tool::Reveal);
    let layout = chrome_layout(1280.0, 720.0, state(Tool::Reveal));
    let revision = app.document.revision.counter;
    app.cursor = Some(pw_core::Point::new(640.0, 360.0));

    // The guard `Model::mouse_down` runs before `begin_tool`: a press
    // over the rail belongs to the rail.
    let (x, y) = (layout.rail.x + 2.0, layout.rail.y + 2.0);
    assert!(!press_reaches_map(x, y, 1280.0, 720.0, state(Tool::Reveal)));
    if press_reaches_map(x, y, 1280.0, 720.0, state(Tool::Reveal)) {
        app.begin_tool();
    }
    assert!(app.painting.is_none(), "the rail took the press");
    assert_eq!(app.document.revision.counter, revision);

    // The same press on the map does start the tool, so the guard above
    // is not passing because nothing can paint.
    assert!(press_reaches_map(
        640.0,
        360.0,
        1280.0,
        720.0,
        state(Tool::Reveal)
    ));
    app.begin_tool();
    assert!(app.painting.is_some(), "the map took the press");
}

#[test]
fn the_sizes_are_read_in_the_same_words_as_the_benchmark() {
    assert_eq!(parse_size("1920x1080"), Some((1920, 1080)));
    assert_eq!(parse_size("2560X1440"), Some((2560, 1440)));
    assert_eq!(parse_size("no"), None);
}

#[test]
fn the_round_trip_steps_are_read() {
    let steps = parse_steps("reveal 0.2,0.5 0.8,0.5; undo;save");
    assert_eq!(steps.len(), 3);
    assert!(matches!(steps[0], Step::Reveal(0.2, 0.5, 0.8, 0.5)));
    assert!(matches!(steps[1], Step::Undo));
    assert!(matches!(steps[2], Step::Save));

    // The palette's own steps: a tool by name, a brush, and every ruler
    // mode, so a headless run can drive exactly what the rail offers.
    let steps = parse_steps(
        "tool measure; brush 8 square; measure line 0.2,0.5 0.3,0.5; \
         measure circle 0.5,0.5 0.6,0.5; measure cone 0.2,0.2 0.4,0.2; \
         measure square 0.2,0.2 0.4,0.3",
    );
    assert_eq!(steps.len(), 6);
    assert!(matches!(steps[0], Step::Tool(Tool::Measure)));
    assert!(matches!(
        steps[1],
        Step::Brush(pw_core::brush::BrushShape::Square, 8.0)
    ));
    assert!(matches!(
        steps[2],
        Step::Measure(crate::MeasureMode::Line, 0.2, 0.5, 0.3, 0.5)
    ));
    assert!(matches!(
        steps[3],
        Step::Measure(crate::MeasureMode::Circle, 0.5, 0.5, 0.6, 0.5)
    ));
    assert!(matches!(
        steps[4],
        Step::Measure(crate::MeasureMode::Cone, 0.2, 0.2, 0.4, 0.2)
    ));
    assert!(matches!(
        steps[5],
        Step::Measure(crate::MeasureMode::Square, 0.2, 0.2, 0.4, 0.3)
    ));
}

#[test]
fn the_status_pill_speaks_the_live_state() {
    // The disk is not a word on the chrome; the pill only says what the
    // players see, and names a failed save as an error.
    let app = App::new(Args {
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
    });
    let indicator = live_indicator(&app);
    assert_eq!(indicator.label, "Live");
    assert_eq!(indicator.tone, GlanceTone::Success);
    assert!(!indicator.save_failed);
    assert_eq!(GlanceState::Stale.label(), "Stale");
    assert_eq!(GlanceState::Off.label(), "Off");
}

#[test]
fn a_token_colour_survives_the_pickers_own_type() {
    // The picker works in HSLA and the model stores eight-bit sRGB.
    // A colour the DM picks must come out as the same colour, and a
    // translucent pick must not make a token's body see-through.
    let color = TokenColor::new(12, 200, 91);
    assert_eq!(
        token_color_from_hsla(hsla_from_token_color(color)),
        color,
        "the picker's colour is the token's colour"
    );
    let translucent = hsla(200.0 / 360.0, 0.9, 0.5, 0.25);
    let opaque = token_color_from_hsla(translucent);
    let rgba = Rgba::from(hsla_from_token_color(opaque));
    assert_eq!(rgba.a, 1.0, "a token's colour is opaque");
}

#[test]
fn a_size_is_shown_in_cells_without_trailing_zeros() {
    assert_eq!(cells_text(TokenSize::ONE), "1");
    assert_eq!(cells_text(TokenSize::HALF), "0.5");
    assert_eq!(cells_text(TokenSize::QUARTER), "0.25");
    assert_eq!(cells_text(TokenSize::THREE), "3");
    // A migrated pixel size is not a preset: it keeps both places.
    assert_eq!(cells_text(TokenSize::from_cells(0.8888889)), "0.89");
}

#[test]
fn the_brush_tile_disc_is_the_diameter_the_brush_paints() {
    // The same rule the HUD's brush tile proves: a 30-texel radius on
    // 70 px squares is a 60-texel disc, 0.857 of the 49 px preview, not a
    // 30 px radius mistaken for a diameter.
    let diameter = brush_disc_diameter(30.0, 70.0, 49.0);
    assert!((diameter - 42.0).abs() < 1e-4, "{diameter}");
}

#[test]
fn the_shell_names_the_panel_the_app_has_open() {
    let mut app = App::new(Args {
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
    });
    assert_eq!(panel_of(&app), None);
    app.open_settings();
    assert_eq!(panel_of(&app), Some(Panel::Settings));
    assert_eq!(app.settings_scope(), crate::SettingsScope::Document);
    app.open_tokens();
    assert_eq!(panel_of(&app), Some(Panel::Tokens));
    assert!(!app.settings_open, "Tokens closes the Settings sheet");
    app.open_media();
    assert_eq!(panel_of(&app), Some(Panel::Media));
    assert!(!app.tokens_open, "Media closes the Tokens sheet");
    assert!(!app.presenting().is_some(), "nothing is presented yet");
    app.open_notes_panel();
    assert_eq!(panel_of(&app), Some(Panel::Notes));
    assert!(!app.media_open, "Notes closes the Media sheet");
    app.open_settings();
    assert!(!app.tokens_open, "Settings closes the Tokens sheet");
    assert!(!app.notes_open, "Settings closes the Notes sheet");
    app.close_panels();
    assert_eq!(panel_of(&app), None);
    // Share is a popover, not a sheet: it owns Escape and its own inputs,
    // but it does not take the right-hand column.
    app.open_share();
    assert_eq!(panel_of(&app), None, "share is not a right-hand sheet");
    assert!(!app.panel_open(), "share does not open a sheet");
    assert!(
        !app.handle_key(Key::Escape),
        "Escape closes the popover instead of quitting"
    );
    assert!(!app.share.open, "Escape closes the Share picker");
}

#[test]
fn the_share_picker_and_a_sheet_stay_open_and_usable_together() {
    let mut app = App::new(Args {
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
    });

    // Opening the picker leaves the sheet where it was.
    app.open_tokens();
    app.open_share();
    assert!(app.tokens_open, "Share does not close Tokens");
    assert!(app.share.open);
    assert_eq!(panel_of(&app), Some(Panel::Tokens));

    // Closing the sheet leaves the picker where it was.
    app.close_tokens();
    assert!(app.share.open, "closing Tokens does not close Share");
    assert_eq!(panel_of(&app), None);

    // A sheet can open while the picker is up, and Escape closes the
    // picker first so the sheet is not taken down by the same press.
    app.open_tokens();
    assert!(app.share.open, "opening Tokens does not close Share");
    assert!(!app.handle_key(Key::Escape));
    assert!(!app.share.open);
    assert!(app.tokens_open, "the first Escape belongs to Share only");
    assert!(!app.handle_key(Key::Escape));
    assert!(!app.tokens_open, "the next Escape closes the sheet");

    // Document Settings is a right-hand sheet, so the popover stays open
    // beside it. Escape still belongs to Share first; the next press closes
    // the sheet.
    app.open_share();
    app.open_settings();
    assert!(app.share.open, "Settings sits beside the popover");
    assert!(app.settings_open);
    assert_eq!(panel_of(&app), Some(Panel::Settings));
    assert!(!app.handle_key(Key::Escape));
    assert!(!app.share.open, "the first Escape closes Share");
    assert!(app.settings_open, "the sheet stays open");
    assert!(!app.handle_key(Key::Escape));
    assert!(!app.settings_open, "the next Escape closes Settings");

    // Closing every sheet is not the same command as closing the picker.
    app.open_library();
    app.open_share();
    app.close_panels();
    assert!(app.share.open, "close_panels leaves the popover alone");
    assert!(!app.library_open);
}

#[test]
fn the_sheet_leaves_the_map_s_centre_visible() {
    for (width, height) in [(1280.0, 720.0), (1000.0, 620.0)] {
        let layout = chrome_layout(width, height, sheet(Tool::Select));
        let panel = layout.panel.expect("an open sheet");
        assert!(
            panel.x > width / 2.0,
            "the sheet starts right of the map's centre at {width}"
        );
        assert!(panel.width == 380.0);
    }
}

#[test]
fn the_players_output_is_the_one_that_is_not_the_dm_s() {
    let outputs = vec![
        "DP-3".to_string(),
        "HDMI-A-1".to_string(),
        "DP-5".to_string(),
    ];
    assert_eq!(
        choose_player_output(&outputs, Some("DP-3"), None).as_deref(),
        Some("HDMI-A-1")
    );
    // An explicit, connected output wins.
    assert_eq!(
        choose_player_output(&outputs, Some("DP-3"), Some("DP-5")).as_deref(),
        Some("DP-5")
    );
    // A single output is still an answer: the DM's own screen.
    assert_eq!(
        choose_player_output(&["DP-3".to_string()], Some("DP-3"), None).as_deref(),
        Some("DP-3")
    );
    // A named output that is not connected falls back rather than
    // creating a window with no home.
    assert_eq!(
        choose_player_output(&outputs, Some("DP-3"), Some("HDMI-A-9")).as_deref(),
        Some("HDMI-A-1")
    );
}

mod map_pixels {
    //! The picture follows the document: a second map is its own pixels.
    //!
    //! This is the seam that failed. The renderer caches an uploaded texture
    //! by the asset's name, and the map layer used to call every map `map`,
    //! so the first map's texture was still what the window drew after a
    //! second one was adopted. The state (name, size, id) changed; the
    //! picture did not.

    use crate::{App, Args};
    use std::path::{Path, PathBuf};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "planeweaver-map-pixels-{}-{name}",
                std::process::id()
            ));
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

    /// Adopt a map and read the centre pixel the renderer drew, through the
    /// same viewer and renderer the window uses, with one renderer kept
    /// across both maps as the window keeps it.
    fn centre_pixel(app: &mut App, renderer: &mut pw_render::gpu::Renderer, map: &Path) -> [u8; 4] {
        let loaded = crate::load_map_for_open(map, 70).expect("the map loads");
        app.adopt_loaded(map, loaded, false);
        let (width, height) = (64u32, 64u32);
        let (map_width, map_height) = app.document.size();
        app.camera.center = pw_core::Point::new(map_width / 2.0, map_height / 2.0);
        app.camera.zoom = app.fit_zoom(width as f32, height as f32);
        let projection = crate::view_projection(&app.camera, width, height, 1.0);
        let viewer = pw_viewer::Viewer::new(pw_viewer::ViewOptions::default());
        let list = viewer.build(&app.document, &projection);
        let mut assets = app.assets();
        let pixels = renderer
            .render_to_pixels(&list, width, height, &mut assets)
            .expect("the frame renders");
        let index = (((height / 2) * width + width / 2) * 4) as usize;
        [
            pixels[index],
            pixels[index + 1],
            pixels[index + 2],
            pixels[index + 3],
        ]
    }

    #[test]
    fn opening_a_second_map_draws_the_second_maps_pixels() {
        let temp = TempDir::new("two-maps");
        let a = temp.path().join("a.png");
        let b = temp.path().join("b.png");
        // Two maps of different sizes and unmistakable colours.
        write_map(&a, 300, 200, [20, 40, 220, 255]);
        write_map(&b, 500, 400, [220, 40, 20, 255]);

        let (device, queue, _) = super::super::gpu().expect("a GPU device");
        let mut renderer =
            pw_render::gpu::Renderer::new(device, queue, wgpu::TextureFormat::Rgba8Unorm)
                .expect("a renderer");
        let mut app = app();

        let first = centre_pixel(&mut app, &mut renderer, &a);
        assert!(first[2] > first[0] + 40, "the first map is blue: {first:?}");

        let second = centre_pixel(&mut app, &mut renderer, &b);
        assert_eq!(app.document.name, "b", "the document is the second map");
        assert!(
            second[0] > second[2] + 40,
            "the second frame must be the second map's red pixels, not the first map's cached blue \
             ones: {second:?}"
        );
    }
}
