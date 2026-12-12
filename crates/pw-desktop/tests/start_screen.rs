//! The start screen: what a bare run opens, and what it refuses to do.
//!
//! These tests drive the same `App` the window drives. The screen's drawing
//! is GPUI's, so what is proven here is the state behind it: the campaigns and
//! their thumbnails, the highlight the arrows move, the map Enter opens, the
//! import that copies without moving, and the rule that no editing key
//! reaches the fog until a map has been opened.

use std::path::{Path, PathBuf};

use pw_desktop::{App, Args, Key, PathTarget, Screen, Tool};
use pw_store::library::CampaignLibrary;

/// A directory that cleans itself up.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "planeweaver-start-screen-{}-{name}",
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
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let wall = x % 70 < 2 || y % 70 < 2;
            let value = if wall { tone / 2 } else { tone };
            pixels.extend_from_slice(&[value, value.saturating_add(5), value, 255]);
        }
    }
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

/// A campaign `Tomb` with two maps, under a temporary root.
fn campaign(name: &str, maps: &[(&str, u32, u32)]) -> (TempDir, CampaignLibrary) {
    let directory = TempDir::new(name);
    let root = directory.path().join("campaigns");
    for (file, width, height) in maps {
        write_image(&root.join("Tomb/maps").join(file), *width, *height, 120);
    }
    std::fs::create_dir_all(&root).expect("the campaign root");
    let library = CampaignLibrary::new(vec![root], directory.path().join("thumbnails"));
    (directory, library)
}

fn home_app(library: CampaignLibrary) -> App {
    App::new_with_library(args(), library)
}

#[test]
fn no_argument_opens_the_start_screen_and_a_path_opens_the_editor() {
    // What the arguments mean: the bare run is the start screen; a map, a
    // --maps library run, a player window and --dump are all still the editor
    // paths they were.
    assert!(args().starts_at_home());
    for flag in [
        vec!["dungeon.png"],
        vec!["--maps", "/tmp/maps"],
        vec!["--player-window"],
        vec!["--player-view"],
        vec!["--dump", "out.png"],
    ] {
        let parsed = Args::parse(flag.iter().map(|value| value.to_string())).unwrap();
        assert!(
            !parsed.unwrap().starts_at_home(),
            "{} is not the start screen",
            flag.join(" ")
        );
    }

    let (_directory, library) = campaign("modes", &[("a.png", 300, 200)]);
    let editor = App::new(
        Args::parse(["a-map.png".to_string()].into_iter())
            .unwrap()
            .unwrap(),
    );
    assert_eq!(editor.screen, Screen::Editor);
    assert!(editor.home().is_none());

    let home = home_app(library);
    assert_eq!(home.screen, Screen::Home);
    assert!(home.is_home());
}

#[test]
fn an_empty_campaign_directory_is_the_empty_state_and_not_a_blank_panel() {
    let directory = TempDir::new("empty");
    let empty = directory.path().join("nothing-here");
    std::fs::create_dir_all(&empty).unwrap();

    let library = CampaignLibrary::new(vec![empty.clone()], directory.path().join("thumbs"));
    let mut app = home_app(library);
    let (is_empty, campaigns, map_count, roots) = {
        let home = app.home().expect("the start screen's state");
        (
            home.is_empty(),
            home.campaigns().len(),
            home.map_count(),
            home.roots().to_vec(),
        )
    };

    assert!(is_empty, "no campaign was found");
    assert_eq!(campaigns, 0);
    assert_eq!(map_count, 0);
    // The empty state can say where campaigns are looked for and offer the
    // import; it is not an empty panel with nothing to act on.
    assert_eq!(roots, vec![empty]);
    assert!(app.home_import_new().is_err(), "nothing would be imported");
}

#[test]
fn a_campaign_lists_its_maps_with_the_librarys_thumbnails() {
    let (_directory, library) =
        campaign("lists", &[("crypt.png", 700, 500), ("hall.png", 300, 300)]);
    let mut app = home_app(library);
    {
        let home = app.home().unwrap();
        assert_eq!(home.campaigns().len(), 1);
        assert_eq!(home.campaigns()[0].name, "Tomb");
        assert_eq!(home.map_count(), 0, "nothing is open yet");
        assert!(home.rows.is_empty());
    }
    assert!(app.home_open_campaign(0), "the campaign opens");
    let home = app.home().unwrap();
    assert_eq!(home.map_count(), 2);
    assert_eq!(home.rows.len(), 2);

    // The card was given the library's own 320 px preview, not the map.
    let first = home.rows[0];
    let thumbnail = home.thumbnail(first).expect("a cached preview");
    let (width, height) = image::image_dimensions(&thumbnail.path).expect("a PNG");
    assert_eq!(width.max(height), 320, "the long edge is the cache's 320");
    assert_eq!((width, height), (320, 229), "the map's aspect is kept");
    assert_eq!(thumbnail.path.parent(), Some(home.thumbnail_dir()));
}

#[test]
fn the_arrows_choose_a_map_and_enter_opens_it() {
    let (_directory, library) =
        campaign("open", &[("first.png", 700, 700), ("second.png", 500, 500)]);
    let mut app = home_app(library);
    let names: Vec<String> = app
        .home()
        .unwrap()
        .campaigns()
        .iter()
        .flat_map(|campaign| campaign.maps.iter().map(|map| map.name.clone()))
        .collect();
    assert_eq!(names, vec!["first", "second"]);

    // Opening the campaign is the first Enter; the arrows then choose one of
    // its maps, wrapping at both ends. A cold start selects nothing, so the
    // first Down picks the only campaign.
    app.handle_key(Key::ArrowDown);
    app.handle_key(Key::Enter);
    assert_eq!(app.screen, Screen::Home, "a campaign opened, not a map");
    assert!(app.home().unwrap().is_campaign_open());
    assert_eq!(app.home().unwrap().selection, 0);
    app.handle_key(Key::ArrowDown);
    assert_eq!(app.home().unwrap().selection, 1);
    app.handle_key(Key::ArrowDown);
    assert_eq!(app.home().unwrap().selection, 0, "the list wraps");
    app.handle_key(Key::ArrowUp);
    assert_eq!(app.home().unwrap().selection, 1);

    // Enter opens the highlighted map and only then becomes the editor.
    assert!(!app.handle_key(Key::Enter));
    assert_eq!(app.screen, Screen::Editor);
    assert_eq!(app.document.name, "second");
    assert!(
        app.map_path
            .as_deref()
            .is_some_and(|path| path.ends_with("campaigns/Tomb/maps/second.png")),
        "the opened file is the highlighted card's map"
    );
}

#[test]
fn the_editing_keys_are_inert_until_a_map_is_open() {
    let (_directory, library) = campaign("inert", &[("crypt.png", 700, 700)]);
    let mut app = home_app(library);
    let revision = app.document.revision.counter;
    let fog = format!("{:?}", app.document.fog_resolution());

    for key in [
        Key::Digit1,
        Key::Digit2,
        Key::Digit3,
        Key::Digit4,
        Key::Digit5,
        Key::Digit6,
        Key::Digit7,
        Key::Digit8,
        Key::Space,
        Key::P,
        Key::T,
        Key::M,
        Key::G,
        Key::BracketLeft,
        Key::BracketRight,
        Key::Equal,
        Key::Minus,
        Key::Z,
        Key::S,
        Key::ArrowLeft,
        Key::ArrowRight,
    ] {
        assert!(!app.handle_key(key), "{key:?} does not quit");
        assert_eq!(app.screen, Screen::Home, "{key:?} keeps the start screen");
        assert_eq!(
            app.document.revision.counter, revision,
            "{key:?} changed the document"
        );
        assert_eq!(app.tool, Tool::Reveal, "{key:?} changed the tool");
    }
    assert_eq!(format!("{:?}", app.document.fog_resolution()), fog);

    // Opening the campaign, then opening a map, is the one transition; the
    // same keys now do their work. The cold list points at no row, so an
    // arrow selects one before Enter opens it.
    app.handle_key(Key::ArrowDown);
    app.handle_key(Key::Enter);
    assert_eq!(app.screen, Screen::Home, "the campaign opened");
    app.handle_key(Key::Enter);
    assert_eq!(app.screen, Screen::Editor);
    app.handle_key(Tool::Shroud.key());
    assert_eq!(app.tool, Tool::Shroud, "the tool key works in the editor");

    let before = app.document.revision.counter;
    app.cursor = Some(pw_core::Point::new(350.0, 350.0));
    app.handle_key(Tool::Reveal.key());
    app.begin_tool();
    app.paint_to(pw_core::Point::new(360.0, 350.0));
    app.end_stroke();
    assert!(
        app.document.revision.counter > before,
        "a stroke reaches the fog once the editor is up"
    );
}

#[test]
fn import_copies_a_folder_in_and_never_moves_or_overwrites_it() {
    let directory = TempDir::new("import");
    let root = directory.path().join("campaigns");
    let source = directory.path().join("Cave");
    write_image(&source.join("one.png"), 300, 200, 100);
    write_image(&source.join("two.png"), 300, 200, 140);
    std::fs::write(source.join("notes.txt"), b"not a map").unwrap();

    let library = CampaignLibrary::new(vec![root.clone()], directory.path().join("thumbs"));
    let mut app = home_app(library);
    app.home_mut().unwrap().import_source = source.display().to_string();

    let message = app.home_import_new().expect("the import copies");
    assert!(message.contains("Copied 2 of 2"), "{message}");

    // The images are copied, so the folder they came from is untouched.
    assert!(source.join("one.png").is_file());
    assert!(source.join("two.png").is_file());
    assert_eq!(
        std::fs::read_dir(root.join("Cave/maps")).unwrap().count(),
        2
    );
    let home = app.home().unwrap();
    assert_eq!(home.campaigns().len(), 1);
    assert_eq!(home.map_count(), 2);
    assert_eq!(home.selected().map(|map| map.name.as_str()), Some("one"));

    // Importing the same folder again makes a second campaign: a campaign
    // that exists is never overwritten, and no name in maps/ is either.
    app.home_import_new().expect("the second import");
    assert!(root.join("Cave (2)/maps/one.png").is_file());
    assert!(root.join("Cave/maps/one.png").is_file());
}

#[test]
fn a_modal_owns_the_arrows_and_enter_until_it_closes() {
    let (_directory, library) = campaign(
        "modal",
        &[("first.png", 500, 500), ("second.png", 500, 500)],
    );
    let mut app = home_app(library);
    assert_eq!(app.home().unwrap().selection, 0);

    app.home_open_campaign_form();
    assert!(app.home_modal_open());

    // The screen's arrows cannot move the highlight under the form, Enter
    // cannot open a map, and q cannot quit: the modal has the keyboard.
    app.handle_home_key(Key::ArrowDown);
    assert_eq!(app.home().unwrap().selection, 0, "the card did not move");
    app.handle_home_key(Key::Enter);
    assert_eq!(app.screen, Screen::Home, "Enter created, it did not open");
    assert!(
        app.home_modal_open(),
        "the form stayed open on an empty name"
    );
    assert!(
        !app.handle_home_key(Key::Q),
        "q did not quit through the form"
    );

    app.home_close_modal();
    assert!(!app.home_modal_open());

    // With the modal gone the same keys are the screen's own again: Enter
    // opens the campaign the list points at, and the next Enter opens its
    // first map.
    app.handle_home_key(Key::ArrowDown);
    assert_eq!(
        app.home().unwrap().campaign_selection,
        Some(0),
        "one campaign"
    );
    app.handle_home_key(Key::Enter);
    assert!(app.home().unwrap().is_campaign_open());
    assert_eq!(app.screen, Screen::Home);
    app.handle_home_key(Key::Enter);
    assert_eq!(app.screen, Screen::Editor);
}

#[test]
fn the_tool_palette_is_unreachable_under_a_modal() {
    let (_directory, library) = campaign("modal-tools", &[("first.png", 500, 500)]);
    let mut app = home_app(library);
    let before = app.tool;

    app.home_open_campaign_form();
    for tool in Tool::ALL {
        assert!(
            !app.handle_home_key(tool.key()),
            "a modal key is not a quit"
        );
        assert_eq!(app.tool, before, "{tool:?} was picked under the form");
    }

    app.home_close_modal();
    let id = app
        .home_request_path(PathTarget::ImportNewCampaign)
        .expect("the start screen takes the dialog request");
    for tool in Tool::ALL {
        assert!(
            !app.handle_home_key(tool.key()),
            "a modal key is not a quit"
        );
        assert_eq!(app.tool, before, "{tool:?} was picked under the dialog");
    }
    app.home_path_cancelled(id);
    assert_eq!(app.screen, Screen::Home);
}

#[test]
fn a_cold_start_and_a_return_to_the_library_leave_no_campaign_selected() {
    let directory = TempDir::new("no-selection");
    let root = directory.path().join("campaigns");
    write_image(&root.join("Tomb/maps/crypt.png"), 700, 500, 90);
    write_image(&root.join("Keep/maps/hall.png"), 600, 400, 140);
    let library = CampaignLibrary::new(vec![root.clone()], directory.path().join("thumbs"));

    // Opening the window selects nothing, and a second cold start over the
    // same library restores nothing: the rail is not a session file.
    for _ in 0..2 {
        let app = home_app(library.clone());
        let home = app.home().expect("the start screen");
        assert!(home.campaign_selection.is_none(), "no row is selected");
        assert!(
            home.selected_campaign().is_none(),
            "the rail points at no campaign"
        );
    }

    let mut app = home_app(library.clone());
    // The first arrow picks a row instead of moving from a row the DM never
    // chose: Down the first, Up the last.
    app.handle_home_key(Key::ArrowDown);
    assert_eq!(app.home().unwrap().campaign_selection, Some(0));
    assert_eq!(
        app.home()
            .unwrap()
            .selected_campaign()
            .map(|c| c.name.as_str()),
        Some("Keep")
    );
    app.handle_home_key(Key::ArrowUp);
    assert_eq!(app.home().unwrap().campaign_selection, Some(1));
    assert_eq!(
        app.home()
            .unwrap()
            .selected_campaign()
            .map(|c| c.name.as_str()),
        Some("Tomb"),
        "Up wraps to the last campaign"
    );

    // Enter with nothing selected does nothing; a press opens the campaign
    // it lands on, and closing it returns the list with nothing selected.
    let mut cold = home_app(library);
    assert!(!cold.home_open_selected_campaign());
    assert!(!cold.home().unwrap().is_campaign_open());
    assert!(cold.home_open_campaign(0));
    assert!(cold.home().unwrap().is_campaign_open());
    // Escape is the way out the DM uses; it lands on the same close path.
    assert!(!cold.handle_home_key(Key::Escape));
    let home = cold.home().unwrap();
    assert!(!home.is_campaign_open());
    assert_eq!(home.focus(), pw_desktop::HomeFocus::Campaigns);
    assert!(
        home.campaign_selection.is_none(),
        "a closed campaign leaves no selected row"
    );
    assert!(home.selected_campaign().is_none());
}

#[test]
fn the_start_screen_draws_no_bottom_status_row() {
    let source = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/gpui_shell/home/panes.rs"
    ))
    .expect("the start screen's source");
    let production = source.split("#[cfg(test)]").next().unwrap_or(&source);
    assert!(
        !production.contains("home_hint"),
        "the start screen still draws a bottom hint row"
    );
    assert!(
        !production.contains("home.hint.") && !production.contains("home.note.hint."),
        "the bottom row's sentences are still drawn"
    );
    // Its catalogue keys are gone too, so no later change can bring the row
    // back by reintroducing a sentence from the catalogue.
    for key in [
        "home.hint.actions",
        "home.hint.campaigns",
        "home.hint.maps",
        "home.hint.sections",
        "home.note.hint.list",
        "home.note.hint.read",
        "home.note.hint.edit",
    ] {
        assert!(
            pw_i18n::value_for(pw_i18n::Language::English, key).is_none(),
            "{key} is still in the catalogue"
        );
    }
}

#[test]
fn one_campaign_is_open_at_a_time_and_closing_returns_to_the_list() {
    let directory = TempDir::new("one-open");
    let root = directory.path().join("campaigns");
    write_image(&root.join("Tomb/maps/crypt.png"), 700, 500, 90);
    write_image(&root.join("Keep/maps/hall.png"), 600, 400, 140);
    let library = CampaignLibrary::new(vec![root.clone()], directory.path().join("thumbs"));
    let mut app = home_app(library);

    assert!(!app.home().unwrap().is_campaign_open());
    assert!(app.home_open_campaign(0));
    let first = app.home().unwrap().opened_campaign().unwrap().name.clone();
    assert_eq!(first, "Keep", "campaigns are sorted by name");
    assert_eq!(app.home().unwrap().map_count(), 1);

    // Opening the other campaign replaces the first; there is never a second
    // one open and nothing is written.
    assert!(app.home_open_campaign(1));
    let home = app.home().unwrap();
    assert_eq!(home.opened_campaign().unwrap().name, "Tomb");
    assert_eq!(home.map_count(), 1);
    assert!(home.selected_path().unwrap().ends_with("crypt.png"));

    // Escape closes the open project and leaves the list in charge.
    assert!(!app.handle_home_key(Key::Escape));
    let home = app.home().unwrap();
    assert!(!home.is_campaign_open());
    assert!(home.rows.is_empty());
    assert_eq!(home.focus(), pw_desktop::HomeFocus::Campaigns);
    assert_eq!(app.screen, Screen::Home);

    // Escape on the list itself is inert: it never ends the session.
    assert!(!app.handle_home_key(Key::Escape));
    assert_eq!(app.screen, Screen::Home);
    // Q is the one quit key the screen has.
    assert!(app.handle_home_key(Key::Q));
}

#[test]
fn characters_and_notes_are_read_for_the_open_campaign_only() {
    let directory = TempDir::new("people-and-notes");
    let root = directory.path().join("campaigns");
    write_image(&root.join("Tomb/maps/crypt.png"), 700, 500, 90);
    write_image(&root.join("Keep/maps/hall.png"), 600, 400, 140);
    pw_store::characters::CharacterStore::new(root.join("Tomb"))
        .create("Rowan")
        .expect("a character");
    pw_store::notes::NoteStore::new(root.join("Tomb"))
        .create("The Keep", "# The Keep\n\nThe gate is held by Rowan.")
        .expect("a note");
    let library = CampaignLibrary::new(vec![root.clone()], directory.path().join("thumbs"));
    let mut app = home_app(library);

    assert_eq!(
        app.home().unwrap().characters().len(),
        0,
        "nothing is read until a campaign opens"
    );

    // Keep is first by name; it has no characters or notes.
    assert!(app.home_open_campaign(0));
    assert!(app.home().unwrap().characters().is_empty());
    assert!(app.home().unwrap().notes().is_empty());

    assert!(app.home_open_campaign(1));
    let home = app.home().unwrap();
    assert_eq!(home.opened_campaign().unwrap().name, "Tomb");
    assert_eq!(home.characters().len(), 1);
    assert_eq!(home.characters()[0].character.name(), "Rowan");
    assert_eq!(home.notes().len(), 1);
    assert_eq!(home.notes()[0].note.title, "The Keep");
    assert!(home.notes()[0].note.body.contains("gate is held"));
}

#[test]
fn add_media_takes_several_chosen_files_into_the_campaigns_own_media_folder() {
    let directory = TempDir::new("add-media");
    let root = directory.path().join("campaigns");
    write_image(&root.join("Tomb/maps/crypt.png"), 700, 500, 90);
    std::fs::create_dir_all(root.join("Tomb/media/Chapter 1")).unwrap();
    let still = directory.path().join("shared/still.png");
    write_image(&still, 120, 90, 100);
    let clip = directory.path().join("shared/intro.mp4");
    std::fs::write(&clip, b"pretend video").unwrap();

    let library = CampaignLibrary::new(vec![root.clone()], directory.path().join("thumbs"));
    let mut app = home_app(library);
    assert!(app.home_open_campaign(0));
    let id = app
        .home_request_path(PathTarget::ImportMedia)
        .expect("the screen takes the media request");
    assert!(
        app.home_pending_path()
            .is_some_and(|request| request.kind == pw_app::PathKind::MediaFiles),
        "Add media asks the picker for files, not a folder"
    );

    app.home_paths_chosen(id, &[still.clone(), clip.clone()])
        .expect("the chosen files are added");

    assert!(
        root.join("Tomb/media/still.webp").is_file(),
        "a still is converted to WebP in the campaign's media folder"
    );
    assert!(
        root.join("Tomb/media/intro.mp4").is_file(),
        "the video is copied unchanged"
    );
    assert!(
        !root.join("Tomb/media/Chapter 1/still.webp").exists(),
        "the open folder is not the destination"
    );
    assert!(still.is_file() && clip.is_file(), "nothing is moved");
    assert!(
        app.media
            .notice
            .as_deref()
            .is_some_and(|notice| notice.contains("Added 2")),
        "the Media tab's own status line says what happened: {:?}",
        app.media.notice
    );
}

#[test]
fn an_image_imports_into_the_open_campaign_by_copying_and_never_overwriting() {
    let directory = TempDir::new("import-image");
    let root = directory.path().join("campaigns");
    write_image(&root.join("Tomb/maps/crypt.png"), 700, 500, 90);
    let source = directory.path().join("shared/lake.png");
    write_image(&source, 640, 480, 120);
    let library = CampaignLibrary::new(vec![root.clone()], directory.path().join("thumbs"));
    let mut app = home_app(library);
    assert!(app.home_open_campaign(0));

    let id = app
        .home_request_path(PathTarget::ImportImageIntoOpened)
        .expect("the screen takes the request");
    app.home_path_chosen(id, &source)
        .expect("the image is copied in");

    assert!(root.join("Tomb/maps/lake.png").is_file());
    assert!(source.is_file(), "the original is not moved");
    assert_eq!(app.home().unwrap().map_count(), 2);
    assert_eq!(
        app.home().unwrap().selected().map(|map| map.name.as_str()),
        Some("lake"),
        "the imported map is the one the keyboard lands on"
    );
    assert!(app
        .home()
        .unwrap()
        .notice
        .as_deref()
        .is_some_and(|notice| notice.contains("Copied 1 of 1")));

    // The same image again is a second copy under a free name: neither the
    // first copy nor the source is overwritten.
    let id = app
        .home_request_path(PathTarget::ImportImageIntoOpened)
        .unwrap();
    app.home_path_chosen(id, &source).unwrap();
    assert!(root.join("Tomb/maps/lake (2).png").is_file());
    assert!(root.join("Tomb/maps/lake.png").is_file());
    assert!(source.is_file());
    assert_eq!(app.home().unwrap().map_count(), 3);
}

#[test]
fn importing_an_image_with_nothing_open_starts_a_campaign_around_it() {
    let directory = TempDir::new("image-new-campaign");
    let root = directory.path().join("campaigns");
    std::fs::create_dir_all(&root).unwrap();
    let source = directory.path().join("Pictures/crypt.png");
    write_image(&source, 640, 480, 120);
    let library = CampaignLibrary::new(vec![root.clone()], directory.path().join("thumbs"));
    let mut app = home_app(library);

    let id = app
        .home_request_path(PathTarget::ImportImageNewCampaign)
        .unwrap();
    app.home_path_chosen(id, &source).unwrap();

    assert!(root.join("Pictures/maps/crypt.png").is_file());
    assert!(source.is_file(), "the original is not moved");
    let home = app.home().unwrap();
    assert_eq!(home.campaigns().len(), 1);
    assert_eq!(home.opened_campaign().unwrap().name, "Pictures");
    assert_eq!(home.map_count(), 1);
}

#[test]
fn tab_moves_between_the_list_the_tabs_and_the_cards() {
    let (_directory, library) = campaign("groups", &[("first.png", 500, 500)]);
    let mut app = home_app(library);

    // The top bar's two controls come first; Tab then reaches the list.
    assert_eq!(
        app.home().unwrap().focus(),
        pw_desktop::HomeFocus::Campaigns
    );
    app.handle_home_key(Key::Tab);
    assert_eq!(app.home().unwrap().focus(), pw_desktop::HomeFocus::Actions);
    app.handle_home_key(Key::Tab);
    assert_eq!(
        app.home().unwrap().focus(),
        pw_desktop::HomeFocus::Campaigns
    );

    // Opening the campaign puts the arrows on its cards; Tab then goes to the
    // actions, the list, the tabs, and back to the cards.
    app.home_open_campaign(0);
    assert_eq!(app.home().unwrap().focus(), pw_desktop::HomeFocus::Cards);
    app.handle_home_key(Key::Tab);
    assert_eq!(app.home().unwrap().focus(), pw_desktop::HomeFocus::Actions);
    app.handle_home_key(Key::Tab);
    assert_eq!(
        app.home().unwrap().focus(),
        pw_desktop::HomeFocus::Campaigns
    );
    app.handle_home_key(Key::Tab);
    assert_eq!(app.home().unwrap().focus(), pw_desktop::HomeFocus::Sections);
    app.handle_home_key(Key::Tab);
    assert_eq!(app.home().unwrap().focus(), pw_desktop::HomeFocus::Cards);

    // The tabs answer the arrows only while they have the group.
    app.home_set_focus(pw_desktop::HomeFocus::Sections);
    app.handle_home_key(Key::ArrowRight);
    assert_eq!(
        app.home().unwrap().section(),
        pw_desktop::HomeSection::Characters
    );
    app.handle_home_key(Key::ArrowRight);
    assert_eq!(
        app.home().unwrap().section(),
        pw_desktop::HomeSection::Notes
    );
    app.handle_home_key(Key::ArrowRight);
    assert_eq!(
        app.home().unwrap().section(),
        pw_desktop::HomeSection::Media
    );
    app.handle_home_key(Key::ArrowRight);
    assert_eq!(app.home().unwrap().section(), pw_desktop::HomeSection::Maps);
    app.handle_home_key(Key::ArrowLeft);
    assert_eq!(
        app.home().unwrap().section(),
        pw_desktop::HomeSection::Media
    );
    app.handle_home_key(Key::ArrowLeft);
    assert_eq!(
        app.home().unwrap().section(),
        pw_desktop::HomeSection::Notes
    );

    // Clicking a tab is the same state change the arrows make.
    app.home_set_section(pw_desktop::HomeSection::Characters);
    assert_eq!(
        app.home().unwrap().section(),
        pw_desktop::HomeSection::Characters
    );
}

#[test]
fn the_action_keys_request_the_same_dialogs_as_the_buttons_and_n_is_new_campaign() {
    let (_directory, library) = campaign("keys", &[("first.png", 500, 500)]);
    let mut app = home_app(library);

    // With nothing open, I starts a campaign around the image, O opens a map
    // on its own, and both go through the shell's system dialog.
    assert!(!app.handle_home_key(Key::I));
    assert!(app.home_path_opening());
    assert_eq!(
        app.home_pending_path().map(|path| path.target),
        Some(PathTarget::ImportImageNewCampaign)
    );
    let id = app.home_pending_path().unwrap().id;
    app.home_path_cancelled(id);

    assert!(!app.handle_home_key(Key::O));
    assert_eq!(
        app.home_pending_path().map(|path| path.target),
        Some(PathTarget::OpenMap)
    );
    let id = app.home_pending_path().unwrap().id;
    app.home_path_cancelled(id);

    assert!(!app.handle_home_key(Key::N));
    assert!(app.home_modal_open(), "N opens the new-campaign form");
    app.home_close_modal();

    // With a campaign open, I imports into it instead.
    assert!(app.home_open_campaign(0));
    assert!(!app.handle_home_key(Key::I));
    assert_eq!(
        app.home_pending_path().map(|path| path.target),
        Some(PathTarget::ImportImageIntoOpened)
    );
}
