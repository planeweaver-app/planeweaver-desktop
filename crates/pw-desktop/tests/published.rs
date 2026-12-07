//! The player window shows what was published, not what is being painted.
//!
//! The legacy application keeps two fog copies: the DM's working copy and
//! the published one the players see. Painting after a publish must not
//! reach the players. That is the whole point of the second copy, and it
//! is the easiest thing in the whole application to get wrong by
//! accident: a copy of the document carries the working fog.

use pw_core::brush::BrushMode;
use pw_core::grid::Cell;
use pw_core::token::HIDDEN_TOKEN_OPACITY;
use pw_core::Point;
use pw_desktop::App;
use pw_viewer::{DrawItem, ViewOptions, Viewer};

/// Whether the fog at a cell is revealed, in a document.
fn revealed(document: &pw_core::map::MapDocument, x: u32, y: u32) -> bool {
    document
        .fog
        .state(Cell::new(x, y))
        .is_some_and(|state| state.is_visible())
}

/// An application with the player window on, and the pointer somewhere.
fn app_with_player_window() -> App {
    let mut app = App::new(pw_desktop::Args {
        image: None,
        grid: 70,
        maps: Vec::new(),
        player_view: false,
        dump: None,
        list_extensions: None,
        token_image: None,
        list_displays: false,
        capture: None,
        player_window: true,
    });
    app.cursor = Some(Point::new(350.0, 350.0));
    app
}

#[test]
fn the_players_see_the_published_fog_and_not_the_working_one() {
    let mut app = app_with_player_window();

    // The DM reveals a cell and publishes.
    app.begin_stroke(BrushMode::Reveal);
    app.paint_to(Point::new(350.0, 350.0));
    app.end_stroke();
    app.publish_to_players();

    assert!(
        revealed(&app.document, 350, 350),
        "the DM's working fog has the cell"
    );
    assert!(
        revealed(&app.player_document, 350, 350),
        "the players see the cell they were shown"
    );
}

#[test]
fn painting_reaches_the_players_when_the_stroke_ends() {
    // The desktop fork publishes at the end of a stroke, so the players
    // see a finished stroke and never half of one. That is the legacy's
    // behaviour and it is what this app does.
    let mut app = app_with_player_window();

    app.cursor = Some(Point::new(350.0, 350.0));
    app.begin_stroke(BrushMode::Reveal);
    app.paint_to(Point::new(350.0, 350.0));
    app.end_stroke();

    assert!(
        revealed(&app.document, 350, 350),
        "the DM's working fog has the new cell"
    );
    assert!(
        revealed(&app.player_document, 350, 350),
        "the players see the finished stroke"
    );
}

#[test]
fn painting_does_not_reach_the_players_before_the_stroke_ends() {
    // The other half of the same rule: a drag in progress is not shown.
    let mut app = app_with_player_window();

    app.publish_to_players();
    app.cursor = Some(Point::new(350.0, 350.0));
    app.begin_stroke(BrushMode::Reveal);
    app.paint_to(Point::new(350.0, 350.0));

    assert!(
        revealed(&app.document, 350, 350),
        "the DM's working fog has the cell already"
    );
    assert!(
        !revealed(&app.player_document, 350, 350),
        "the players do NOT see half of a stroke"
    );
}

#[test]
fn publishing_again_reaches_the_players() {
    let mut app = app_with_player_window();

    app.cursor = Some(Point::new(350.0, 350.0));
    app.begin_stroke(BrushMode::Reveal);
    app.paint_to(Point::new(350.0, 350.0));
    app.end_stroke();
    app.publish_to_players();

    assert!(
        revealed(&app.player_document, 350, 350),
        "the second publish reached the players"
    );
}

#[test]
fn a_publish_leaves_the_players_fog_dirty_for_the_renderer() {
    // The player renderer rebuilds only the region the grid marks dirty,
    // and the app clears that mark after a frame that uploaded it.
    // Clearing it at publish time made the second publish never reach the
    // projector at all: the texture's shape had not changed, so the
    // renderer saw nothing to upload.
    let mut app = app_with_player_window();

    app.cursor = Some(Point::new(350.0, 350.0));
    app.begin_stroke(BrushMode::Reveal);
    app.paint_to(Point::new(350.0, 350.0));
    app.end_stroke();

    let region = app
        .player_document
        .fog
        .dirty_region()
        .expect("the publish left work for the renderer");
    assert!(
        region.min_x <= 350 && region.max_x >= 350 && region.min_y <= 350 && region.max_y >= 350,
        "the dirty region covers the painted cell"
    );

    // A frame clears it. Publishing an unchanged fog then marks nothing:
    // there is nothing to rebuild.
    app.player_document.fog.clear_dirty();
    app.publish_to_players();
    assert!(
        app.player_document.fog.dirty_region().is_none(),
        "an unchanged publish costs the renderer nothing"
    );
}

#[test]
fn the_published_fog_is_never_translucent() {
    let mut app = app_with_player_window();

    app.cursor = Some(Point::new(350.0, 350.0));
    app.begin_stroke(BrushMode::Reveal);
    app.paint_to(Point::new(350.0, 350.0));
    app.end_stroke();
    app.publish_to_players();

    // A cell that was never revealed is hidden in the published fog. The
    // sample map reveals its top third, so this is well below that.
    assert!(
        !revealed(&app.player_document, 100, 600),
        "the published fog hides what was never revealed"
    );
}

/// The marker a draw list would draw for the only token in a document.
fn marker(list: &pw_viewer::DrawList<'_>) -> Option<pw_viewer::Rgba> {
    list.items.iter().find_map(|item| match item {
        DrawItem::Marker { color, .. } => Some(*color),
        _ => None,
    })
}

#[test]
fn a_hidden_token_is_half_opacity_for_the_dm_and_absent_for_the_players() {
    // A new token is the DM's own until it is shown: the model's default
    // is hidden. The projector's draw list must contain no trace of it,
    // while the DM sees it, dimmed, so they know what they are holding
    // back. This is the rule through the application's own published copy,
    // not only through the viewer's own test.
    let mut app = app_with_player_window();
    app.cursor = Some(Point::new(350.0, 350.0));
    app.set_tool(pw_desktop::Tool::Token);
    app.begin_tool();
    let id = app.document.tokens.last().expect("a token").id;
    assert!(
        !app.document.tokens[0].visible_to_players,
        "a new token is hidden from the players"
    );

    app.publish_to_players();
    assert!(
        app.player_document
            .tokens
            .iter()
            .any(|token| token.id == id),
        "the publish carries the token for the model to judge"
    );

    let projection = pw_desktop::view_projection(&app.camera, 1280, 720, 1.0);
    let player = Viewer::new(ViewOptions {
        player_view: true,
        ..Default::default()
    })
    .build(&app.player_document, &projection);
    assert!(
        marker(&player).is_none(),
        "the players' picture has no token in it"
    );

    let dm = Viewer::new(ViewOptions::default()).build(&app.document, &projection);
    let dm_token = marker(&dm).expect("the DM sees the token");
    assert_eq!(
        dm_token.a, HIDDEN_TOKEN_OPACITY,
        "the DM sees it at half opacity"
    );

    // Show it and publish: the players get the token, at full opacity.
    assert!(app.set_token_visible_to_players(id, true));
    app.publish_to_players();
    let player = Viewer::new(ViewOptions {
        player_view: true,
        ..Default::default()
    })
    .build(&app.player_document, &projection);
    let shown = marker(&player).expect("the players now see the token");
    assert_eq!(shown.a, 1.0);
}
