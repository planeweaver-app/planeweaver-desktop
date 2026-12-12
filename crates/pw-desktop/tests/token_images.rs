//! The token picker: a DM's token art is a directory, and the picker finds it.
//!
//! The legacy application keeps its token images in a media library beside
//! the maps, and a DM's tokens travel with the map. So the `tokens`
//! directory beside the map is the library, and the picker is a cycle so
//! that the marker stays reachable without a flag or a file.

use pw_desktop::App;
use std::path::{Path, PathBuf};

/// A scratch directory, named for this process so two test runs cannot
/// collide.
fn scratch(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "planeweaver-token-images-{}-{name}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(path.join("tokens")).unwrap();
    path
}

/// An application whose map lives in `directory`.
///
/// The map itself is the sample document: the picker only looks at the
/// directory, so a real image would be a slower way to test the same
/// thing.
fn app(directory: &Path, token_image: Option<PathBuf>) -> App {
    let mut app = App::new(pw_desktop::Args {
        image: None,
        grid: 70,
        maps: Vec::new(),
        player_view: false,
        player_window: false,
        dump: None,
        list_extensions: None,
        token_image,
        list_displays: false,
        capture: None,
    });
    app.map_directory = Some(directory.to_path_buf());
    app.scan_token_images();
    app
}

#[test]
fn the_token_images_beside_the_map_are_found_in_order() {
    let directory = scratch("scan");
    std::fs::write(directory.join("tokens/ogre.png"), b"not really a png").unwrap();
    std::fs::write(directory.join("tokens/archer.jpg"), b"not really a jpg").unwrap();
    // Something that is not an image: a DM's directory is a directory.
    std::fs::write(directory.join("tokens/notes.txt"), b"level 4").unwrap();
    std::fs::create_dir_all(directory.join("tokens/subdir")).unwrap();

    let app = app(&directory, None);
    let names: Vec<&str> = app.token_images.iter().map(|a| a.as_str()).collect();
    assert_eq!(names, vec!["archer.jpg", "ogre.png"], "sorted, images only");

    std::fs::remove_dir_all(&directory).ok();
}

#[test]
fn a_map_with_no_token_directory_has_no_images_and_still_runs() {
    let directory = std::env::temp_dir().join(format!(
        "planeweaver-token-images-{}-empty",
        std::process::id()
    ));
    std::fs::create_dir_all(&directory).unwrap();

    let app = app(&directory, None);
    assert!(app.token_images.is_empty());

    std::fs::remove_dir_all(&directory).ok();
}

#[test]
fn the_picker_cycles_through_the_images_and_back_to_the_marker() {
    let directory = scratch("cycle");
    std::fs::write(directory.join("tokens/archer.jpg"), b"not really a jpg").unwrap();
    std::fs::write(directory.join("tokens/ogre.png"), b"not really a png").unwrap();

    let mut app = app(&directory, None);
    // A token with no image is a marker, which is where the cycle starts.
    assert!(app.token_asset.is_none(), "the marker is the start");

    app.cycle_token_image();
    assert_eq!(
        app.token_asset.as_ref().map(|a| a.as_str()),
        Some("archer.jpg")
    );

    app.cycle_token_image();
    assert_eq!(
        app.token_asset.as_ref().map(|a| a.as_str()),
        Some("ogre.png")
    );

    // And around again: the marker is part of the cycle, so a DM can
    // always get back to a plain disc.
    app.cycle_token_image();
    assert!(app.token_asset.is_none(), "the cycle wraps to the marker");

    std::fs::remove_dir_all(&directory).ok();
}

#[test]
fn a_token_image_named_on_the_command_line_starts_the_picker_there() {
    let directory = scratch("flag");
    std::fs::write(directory.join("tokens/archer.jpg"), b"not really a jpg").unwrap();
    std::fs::write(directory.join("tokens/ogre.png"), b"not really a png").unwrap();

    // The flag names a file; only its name matters, because the picker
    // looks for it beside the map.
    let named = directory.join("tokens/ogre.png");
    let mut app = app(&directory, Some(named));

    assert_eq!(
        app.token_asset.as_ref().map(|a| a.as_str()),
        Some("ogre.png")
    );
    // And the picker continues from there rather than from the marker.
    app.cycle_token_image();
    assert!(
        app.token_asset.is_none(),
        "after the last image, the marker"
    );

    std::fs::remove_dir_all(&directory).ok();
}

#[test]
fn an_image_chosen_with_change_image_is_drawn_as_a_circle() {
    // The token's ring and its colour-only marker are discs, so a picture
    // chosen with Change image must reach the map as a disc too. The shape
    // is decided in the draw list; this follows the desktop's own import
    // path to the item the renderer executes.
    let directory = scratch("change-image-circle");
    let source = directory.join("portrait.png");
    image::RgbaImage::from_pixel(8, 8, image::Rgba([200, 120, 90, 255]))
        .save(&source)
        .unwrap();

    let mut app = app(&directory, None);
    let mut token = pw_core::token::Token::new(
        uuid::Uuid::new_v4(),
        pw_core::Point::new(350.0, 350.0),
        pw_core::token::TokenSize::ONE,
    );
    token.label = "Rowan".into();
    let id = token.id;
    app.document.tokens.push(token);
    app.select_token(id);
    let asset = app
        .token_image_import(&source)
        .expect("the picture is copied beside the map");

    let projection = pw_core::projection::Projection::new(
        pw_core::projection::Camera {
            center: pw_core::Point::new(350.0, 350.0),
            zoom: 1.0,
        },
        pw_core::projection::Viewport {
            width: 700.0,
            height: 700.0,
            device_pixel_ratio: 1.0,
        },
    );
    let list =
        pw_viewer::Viewer::new(pw_viewer::ViewOptions::default()).build(&app.document, &projection);
    let shape = list
        .items
        .iter()
        .find_map(|item| match item {
            pw_viewer::DrawItem::Image {
                asset: drawn,
                shape,
                ..
            } if drawn == &asset => Some(*shape),
            _ => None,
        })
        .expect("the token's picture is in the draw list");
    assert_eq!(
        shape,
        pw_viewer::ImageShape::Circle,
        "a Change image picture is a disc, not the file's rectangle"
    );

    std::fs::remove_dir_all(&directory).ok();
}

#[test]
fn a_token_image_picked_from_the_gallery_is_the_one_the_renderer_reads() {
    // The gallery lists `tokens/`, and the token it creates names only the
    // file. The renderer has to look where the gallery looked, or the DM
    // picks a token image and the map draws nothing for it.
    let directory = scratch("asset");
    let image = image::RgbaImage::from_pixel(8, 8, image::Rgba([200, 40, 40, 255]));
    image.save(directory.join("tokens/goblin.png")).unwrap();
    let mut app = app(&directory, None);
    app.select_token_image(1);
    let asset = app.token_asset.clone().expect("the picked image");

    let mut assets = app.assets();
    let pixels = pw_render::gpu::AssetSource::pixels(&mut assets, &asset)
        .expect("the renderer finds the token image beside the map");
    assert_eq!((pixels.width, pixels.height), (8, 8));

    std::fs::remove_dir_all(&directory).ok();
}
