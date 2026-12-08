//! Opening maps of one campaign, one after another, in the same session.
//!
//! The start screen's cards, its campaign's map list and the recent list all
//! go through the same application command. The rule the tests pin is one
//! sentence: the map that was asked for is the map that opens, whatever was
//! open before it.
//!
//! The window's own install seam is covered where it lives
//! (`gpui_shell::model`'s `adopt_map`, and the renderer's cached map texture
//! in `gpui_shell::tests`). These tests drive the same `App` the window
//! drives, from the start screen through the document and back.

use std::path::{Path, PathBuf};

use pw_desktop::{App, Args, Screen};
use pw_store::library::CampaignLibrary;

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "planeweaver-map-open-{}-{name}",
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

/// One map, solid black but for its size: the size is the document's own.
fn write_map(path: &Path, width: u32, height: u32) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    let pixels = vec![90u8; (width * height * 4) as usize];
    image::RgbaImage::from_raw(width, height, pixels)
        .unwrap()
        .save(path)
        .unwrap();
}

fn args() -> Args {
    Args::parse(std::iter::empty()).unwrap().unwrap()
}

fn app_with(root: &Path, thumbs: &Path) -> App {
    App::new_with_library(
        args(),
        CampaignLibrary::new(vec![root.to_path_buf()], thumbs.to_path_buf()),
    )
}

/// The back control's path from the editor to the start screen, as
/// `gpui_shell`'s `return_to_home` does it: the same screen, the campaign
/// the map came from and the card the DM left.
fn back_to_home(app: &mut App) {
    app.screen = Screen::Home;
    let campaign = app.library_campaign.clone();
    if let Some(campaign) = campaign {
        app.home_open_campaign_path(&campaign.path);
    }
    let map = app.map_path.clone();
    if let Some(map) = map {
        app.home_select_path(&map);
    }
}

/// Open one card by position, the way a click on it does: select it, then
/// open the selection.
fn click_card(app: &mut App, index: usize) {
    app.set_home_selection(index);
    app.open_home_map().expect("the requested map opens");
}

fn assert_open(app: &App, path: &Path, name: &str, size: (f32, f32)) {
    assert_eq!(app.screen, Screen::Editor);
    assert_eq!(
        app.map_path.as_deref(),
        Some(path),
        "the open map's path is the file that was asked for"
    );
    assert_eq!(app.document.name, name, "the document is the requested map");
    assert_eq!(app.document.size(), size, "the requested map's size");
    assert!(
        app.title().contains(name),
        "the window's title names the requested map: {}",
        app.title()
    );
}

#[test]
fn three_maps_opened_in_sequence_through_back_and_a_closed_campaign_are_each_the_requested_one() {
    let temp = TempDir::new("three");
    let root = temp.path().join("campaigns");
    let crypt = root.join("Tomb/maps/crypt.png");
    let halls = root.join("Tomb/maps/halls.png");
    let lake = root.join("Tomb/maps/lake.png");
    write_map(&crypt, 300, 200);
    write_map(&halls, 500, 400);
    write_map(&lake, 700, 500);
    let mut app = app_with(&root, &temp.path().join("thumbs"));

    assert_eq!(app.screen, Screen::Home);
    assert!(app.home_open_campaign(0), "the campaign opens");
    assert!(app.home().unwrap().is_campaign_open());

    // First card.
    click_card(&mut app, 0);
    assert_open(&app, &crypt, "crypt", (300.0, 200.0));
    let first_id = app.document.id;

    // Back, then a different card: it must be the second map, not the first
    // one again.
    back_to_home(&mut app);
    assert_eq!(app.screen, Screen::Home);
    assert!(
        app.home().unwrap().is_campaign_open(),
        "the campaign the map came from is still open"
    );
    click_card(&mut app, 1);
    assert_open(&app, &halls, "halls", (500.0, 400.0));
    assert_ne!(app.document.id, first_id, "a fresh document");

    // Back, close the campaign, open it again, and open the third card.
    back_to_home(&mut app);
    app.home_close_campaign();
    assert!(!app.home().unwrap().is_campaign_open());
    assert!(app.home_open_campaign(0));
    click_card(&mut app, 2);
    assert_open(&app, &lake, "lake", (700.0, 500.0));

    // Back once more, and back to a map that was already opened in this run:
    // it opens again from its own file, not from anything remembered.
    back_to_home(&mut app);
    click_card(&mut app, 0);
    assert_open(&app, &crypt, "crypt", (300.0, 200.0));
    assert_ne!(
        app.document.id, first_id,
        "the map is rebuilt from its file each time it opens"
    );
}

#[test]
fn a_campaign_with_one_map_still_opens_it() {
    let temp = TempDir::new("one");
    let root = temp.path().join("campaigns");
    let only = root.join("Keep/maps/hall.png");
    write_map(&only, 600, 300);
    let mut app = app_with(&root, &temp.path().join("thumbs"));

    assert!(app.home_open_campaign(0));
    assert_eq!(app.home().unwrap().map_count(), 1);
    click_card(&mut app, 0);
    assert_open(&app, &only, "hall", (600.0, 300.0));

    // Back, open a map of the same campaign through the highlighted card
    // again: the one-map case never had a second entry to get wrong.
    back_to_home(&mut app);
    click_card(&mut app, 0);
    assert_open(&app, &only, "hall", (600.0, 300.0));
}

#[test]
fn the_campaign_list_and_the_recent_list_open_the_map_they_name() {
    let temp = TempDir::new("lists");
    let root = temp.path().join("campaigns");
    let crypt = root.join("Tomb/maps/crypt.png");
    let halls = root.join("Tomb/maps/halls.png");
    write_map(&crypt, 300, 200);
    write_map(&halls, 500, 400);
    let mut app = app_with(&root, &temp.path().join("thumbs"));

    assert!(app.home_open_campaign(0));
    click_card(&mut app, 0);
    assert_open(&app, &crypt, "crypt", (300.0, 200.0));

    // The editor's Map library list is the campaign that owns the open map,
    // and the open map is the row it starts on.
    let campaign = app
        .library_campaign
        .as_ref()
        .expect("the open map's campaign");
    assert_eq!(campaign.name, "Tomb");
    assert_eq!(
        app.library_selected_path().as_deref(),
        Some(crypt.as_path()),
        "the list starts on the map that is open"
    );

    // Enter on the next row opens that map file.
    app.library_move(1);
    assert_eq!(
        app.library_selected_path().as_deref(),
        Some(halls.as_path())
    );
    app.open_selected_map().expect("the selected map opens");
    assert_open(&app, &halls, "halls", (500.0, 400.0));

    // The recent list holds maps, not the session files beside them.
    assert_eq!(
        app.library_recent().first().map(PathBuf::as_path),
        Some(halls.as_path())
    );
    assert!(
        app.library_recent()
            .iter()
            .all(|path| path.extension().is_none_or(|extension| extension != "json")),
        "a session file is never remembered as a map: {:?}",
        app.library_recent()
    );
}
