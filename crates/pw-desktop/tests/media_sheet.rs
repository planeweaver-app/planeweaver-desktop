//! The Media sheet's rows, selection and delete/restore path.
//!
//! The sheet is the start screen's Media tab, drawn 380 points wide and
//! keeping the presentation section and foot. These tests drive the same
//! `App` the window drives, through the map's Media sheet: the rows the tab
//! and the sheet share, the folder walk, the keyboard selection, the row
//! menu, and the delete that goes to the campaign's trash and comes back.

use std::path::{Path, PathBuf};

use pw_desktop::{App, Args, Key, MediaRow, Screen};
use pw_store::library::CampaignLibrary;

/// A directory that cleans itself up.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "planeweaver-media-sheet-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("a temporary directory");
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

fn write_image(path: &Path, width: u32, height: u32, tone: u8) {
    let pixels: Vec<u8> = (0..width * height)
        .flat_map(|_| [tone, tone.saturating_add(10), tone.saturating_sub(10), 255])
        .collect();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("the image's directory");
    }
    image::RgbaImage::from_raw(width, height, pixels)
        .expect("an image")
        .save(path)
        .expect("the image file");
}

fn args() -> Args {
    Args::parse(std::iter::empty()).unwrap().unwrap()
}

/// An editor over a campaign `Tomb` whose `media/` holds a folder, a still
/// and a video, with the Media sheet open.
fn sheet_app(name: &str) -> (TempDir, App, PathBuf) {
    let directory = TempDir::new(name);
    let root = directory.path().join("campaigns");
    let map = root.join("Tomb/maps/hall.png");
    write_image(&map, 700, 500, 110);
    write_image(&root.join("Tomb/media/altar.png"), 96, 64, 150);
    std::fs::write(root.join("Tomb/media/intro.mp4"), b"pretend video").unwrap();
    write_image(&root.join("Tomb/media/Few/keep.png"), 64, 64, 90);

    let library = CampaignLibrary::new(vec![root.clone()], directory.path().join("thumbs"));
    let mut app = App::new_with_library(args(), library);
    app.open_map(&map).expect("the campaign's map opens");
    app.screen = Screen::Editor;
    app.open_media();
    (directory, app, root)
}

fn row_paths(app: &App) -> Vec<String> {
    app.media
        .rows
        .iter()
        .map(|row| match row {
            MediaRow::Folder { path, .. } => format!("folder:{path}"),
            MediaRow::Item { relative, .. } => format!("item:{relative}"),
        })
        .collect()
}

#[test]
fn the_sheet_lists_the_same_rows_and_walks_folders_with_the_keyboard() {
    let (_directory, mut app, _root) = sheet_app("rows");
    assert!(
        app.media_open(),
        "the editor opens the Media sheet, not the tab"
    );
    assert_eq!(
        row_paths(&app),
        vec![
            "folder:Few".to_string(),
            "item:altar.png".to_string(),
            "item:intro.mp4".to_string(),
        ],
        "folders come first, then the items, like the tab"
    );
    assert_eq!(app.media.selection, 0, "the folder is the first row");

    // The arrows move the shared selection, wrapping at both ends.
    assert!(!app.handle_key(Key::ArrowDown));
    assert_eq!(app.media.selection, 1);
    assert!(matches!(
        app.media.selected_row(),
        Some(MediaRow::Item { relative, .. }) if relative == "altar.png"
    ));
    app.handle_key(Key::ArrowUp);
    app.handle_key(Key::ArrowUp);
    assert_eq!(
        app.media.selection, 2,
        "the keyboard wraps onto the last row"
    );

    // Enter opens the folder, and Backspace walks back up.
    app.media_select(0);
    assert!(!app.handle_key(Key::Enter));
    assert_eq!(row_paths(&app), vec!["item:Few/keep.png".to_string()]);
    assert!(!app.handle_key(Key::Backspace));
    assert_eq!(app.media.selection, 0);
    assert_eq!(row_paths(&app).len(), 3, "the root is back");
}

#[test]
fn the_sheet_selection_opens_the_item_and_the_row_menu_for_the_keyboard() {
    let (_directory, mut app, _root) = sheet_app("menu");
    app.media_select(1);

    // The context-menu key opens the shared row menu on the selected item.
    assert!(!app.handle_key(Key::ContextMenu));
    let menu = app.media.menu.expect("the menu is open");
    assert_eq!(menu.row, 1);
    assert!(menu.at.is_none(), "the keyboard has no pointer position");
    assert_eq!(
        app.media_menu_entry().map(|entry| entry.name.as_str()),
        Some("altar"),
        "the menu acts on the selected row"
    );

    // Escape closes the menu, not the sheet behind it.
    assert!(!app.handle_key(Key::Escape));
    assert!(app.media.menu.is_none(), "the menu closed");
    assert!(app.media_open(), "the sheet stayed open");

    // A pointer menu names the row under it, and selects it.
    app.media_select(2);
    assert!(app.media_open_menu_at(1, (500.0, 300.0)));
    assert_eq!(app.media.selection, 1);
    assert_eq!(
        app.media.menu.and_then(|menu| menu.at),
        Some((500.0, 300.0))
    );
    app.media_close_menu();

    // Enter on an item opens the app's own media window. That is the same
    // action the row's double click and its menu call, and it presents
    // nothing.
    app.media_select(1);
    assert!(!app.handle_key(Key::Enter));
    assert!(app.media_viewer_open(), "the floating window opened");
    assert!(
        app.presenting().is_none(),
        "opening in the app is not presenting"
    );
    app.media_close_viewer();
}

#[test]
fn the_sheet_deletes_to_the_campaign_trash_and_restores_it() {
    let (_directory, mut app, root) = sheet_app("delete");
    let source = root.join("Tomb/media/altar.png");
    let _ = app.media_present("altar.png");
    assert!(app.presenting().is_some(), "the still is on the projector");

    app.media_select(1);
    assert!(!app.handle_key(Key::Delete));
    let delete = app
        .media_delete_confirm()
        .expect("Delete asks before moving anything");
    assert_eq!(delete.name, "altar.png");
    assert!(source.is_file(), "nothing moved before the confirmation");
    assert!(
        app.presenting().is_some(),
        "nothing stopped before it either"
    );

    app.media_confirm_delete().expect("the item is trashed");
    assert!(!source.is_file(), "the item left the campaign's media");
    assert!(
        app.presenting().is_none(),
        "deleting the presented still returns the players to the map"
    );
    assert!(
        !row_paths(&app).contains(&"item:altar.png".to_string()),
        "the scan dropped the row"
    );
    let trash = app.media_trash();
    assert_eq!(trash.len(), 1, "Recently deleted holds it");
    assert_eq!(trash[0].name, "altar.png");

    app.media_restore(&trash[0].id)
        .expect("Restore puts it back");
    assert!(source.is_file(), "the file is back in media/");
    assert!(app.media_trash().is_empty());
    assert!(
        row_paths(&app).contains(&"item:altar.png".to_string()),
        "the row is back in the shared list"
    );
}

#[test]
fn the_sheet_menu_deletes_a_folder_without_its_files_and_keeps_the_files() {
    let (_directory, mut app, root) = sheet_app("folder-delete");
    app.media_select(0);
    app.handle_key(Key::ContextMenu);
    assert_eq!(
        app.media_menu_folder().map(str::to_string),
        Some("Few".to_string()),
        "the menu act on the folder under the selection"
    );
    app.media_delete_folder("Few").expect("the folder goes");
    assert!(
        root.join("Tomb/media/keep.png").is_file(),
        "the folder's files move up one level, never into the trash"
    );
    assert!(!root.join("Tomb/media/Few").exists());
    assert!(
        app.media_trash().is_empty(),
        "deleting a folder is not a destructive delete"
    );
}
