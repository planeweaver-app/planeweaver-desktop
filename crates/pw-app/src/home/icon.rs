//! A campaign's icon: one small file inside the campaign's own metadata
//! folder.
//!
//! A chosen image becomes `.planeweaver/icon.png`, decoded and written as a
//! 256 px PNG; a shipped preset becomes `.planeweaver/icon.svg`, the Tabler
//! outline file as vendored. Both travel with the campaign through a rename
//! and into the trash with a delete, and the scan never mistakes either for
//! a map: `.planeweaver` is hidden and only `maps/` holds maps. A campaign
//! has at most one of the two files. A missing or unreadable icon is simply
//! absent, and the screen falls back to the campaign's kind icon.

use std::path::{Path, PathBuf};

use pw_store::library::{Campaign, CAMPAIGN_META_DIR};

/// The chosen image's file name, inside the campaign's metadata directory.
pub const ICON_FILE: &str = "icon.png";

/// A shipped preset's file name, inside the campaign's metadata directory.
pub const ICON_SVG_FILE: &str = "icon.svg";

/// The longest side of the stored icon.
pub const ICON_MAX_EDGE: u32 = 256;

/// One icon a campaign can take without opening a file.
///
/// The SVG is embedded in the binary: a preset is product art, not a
/// campaign file, and it must be there before the DM has chosen anything.
#[derive(Debug, Clone, Copy)]
pub struct CampaignIconPreset {
    pub id: &'static str,
    /// The catalogue key naming the shape, for the tile's accessible name.
    pub label_key: &'static str,
    /// The vendored Tabler SVG. It is drawn with the theme's ink, so the
    /// same bytes work on both themes and at every size.
    pub svg: &'static [u8],
}

/// The deliberate set the icon dialog offers, in drawing order.
pub const CAMPAIGN_ICON_PRESETS: [CampaignIconPreset; 10] = [
    CampaignIconPreset {
        id: "tower",
        label_key: "home.icon.preset.tower",
        svg: include_bytes!("../../../../assets/campaign-icons/tower.svg"),
    },
    CampaignIconPreset {
        id: "book",
        label_key: "home.icon.preset.book",
        svg: include_bytes!("../../../../assets/campaign-icons/book.svg"),
    },
    CampaignIconPreset {
        id: "skull",
        label_key: "home.icon.preset.skull",
        svg: include_bytes!("../../../../assets/campaign-icons/skull.svg"),
    },
    CampaignIconPreset {
        id: "tree",
        label_key: "home.icon.preset.tree",
        svg: include_bytes!("../../../../assets/campaign-icons/tree.svg"),
    },
    CampaignIconPreset {
        id: "eye",
        label_key: "home.icon.preset.eye",
        svg: include_bytes!("../../../../assets/campaign-icons/eye.svg"),
    },
    CampaignIconPreset {
        id: "star",
        label_key: "home.icon.preset.star",
        svg: include_bytes!("../../../../assets/campaign-icons/star.svg"),
    },
    CampaignIconPreset {
        id: "die",
        label_key: "home.icon.preset.die",
        svg: include_bytes!("../../../../assets/campaign-icons/die.svg"),
    },
    CampaignIconPreset {
        id: "flame",
        label_key: "home.icon.preset.flame",
        svg: include_bytes!("../../../../assets/campaign-icons/flame.svg"),
    },
    CampaignIconPreset {
        id: "shield",
        label_key: "home.icon.preset.shield",
        svg: include_bytes!("../../../../assets/campaign-icons/shield.svg"),
    },
    CampaignIconPreset {
        id: "map",
        label_key: "home.icon.preset.map",
        svg: include_bytes!("../../../../assets/campaign-icons/map.svg"),
    },
];

/// The preset with this id, when it is one of the ten.
pub fn campaign_icon_preset(id: &str) -> Option<CampaignIconPreset> {
    CAMPAIGN_ICON_PRESETS
        .iter()
        .copied()
        .find(|preset| preset.id == id)
}

/// Where a chosen image icon lives, whether or not it exists.
pub fn icon_path(campaign: &Campaign) -> PathBuf {
    campaign.path.join(CAMPAIGN_META_DIR).join(ICON_FILE)
}

/// Where a shipped preset's SVG lives, whether or not it exists.
pub fn icon_svg_path(campaign: &Campaign) -> PathBuf {
    campaign.path.join(CAMPAIGN_META_DIR).join(ICON_SVG_FILE)
}

/// The one icon file the campaign has, chosen image first and preset second.
/// `None` is the campaign's kind icon, never an empty tile.
pub fn icon_file(campaign: &Campaign) -> Option<PathBuf> {
    [icon_path(campaign), icon_svg_path(campaign)]
        .into_iter()
        .find(|path| path.is_file())
}

/// Whether the campaign has an icon file. This is a metadata check; the
/// image is decoded only when a screen draws it.
pub fn has_icon(campaign: &Campaign) -> bool {
    icon_file(campaign).is_some()
}

/// Decode `source` and store it as the campaign's icon.
///
/// The image is scaled to fit 256 × 256, keeping its aspect ratio, and written
/// as PNG beside the campaign's order file. The write is atomic: a half-written
/// icon never replaces a working one. A preset SVG the campaign had is removed
/// once the PNG is in place, so the campaign never has two icons.
pub fn set_icon(campaign: &Campaign, source: &Path) -> Result<PathBuf, String> {
    let image = image::open(source).map_err(|error| format!("{}: {error}", source.display()))?;
    let destination = store_icon(campaign, image)?;
    remove_svg(campaign)?;
    Ok(destination)
}

/// Store a vendored preset's SVG as the campaign's icon.
///
/// The SVG is written byte for byte, so the app draws the same file Tabler
/// published and the theme tints it with `currentColor`. The write is atomic
/// and a chosen PNG the campaign had is removed once the SVG is in place. A
/// payload that is not an SVG is an error the dialog shows; it never leaves a
/// half-written icon.
pub fn set_preset_icon(campaign: &Campaign, svg: &[u8]) -> Result<PathBuf, String> {
    if !looks_like_svg(svg) {
        return Err("the preset icon is not an SVG".to_string());
    }
    let directory = campaign.path.join(CAMPAIGN_META_DIR);
    std::fs::create_dir_all(&directory)
        .map_err(|error| format!("{}: {error}", directory.display()))?;
    let destination = directory.join(ICON_SVG_FILE);
    let temporary = directory.join(format!(
        "icon.tmp-{}-{}",
        std::process::id(),
        next_temporary()
    ));
    if let Err(error) = std::fs::write(&temporary, svg) {
        let _ = std::fs::remove_file(&temporary);
        return Err(format!("{}: {error}", temporary.display()));
    }
    if let Err(error) = replace_file(&temporary, &destination) {
        let _ = std::fs::remove_file(&temporary);
        return Err(format!("{}: {error}", destination.display()));
    }
    remove_png(campaign)?;
    Ok(destination)
}

/// Whether the bytes start with an `<svg` element, allowing an XML
/// declaration or a comment before it. The check keeps a corrupt download
/// from becoming a campaign's icon; the renderer is the second line.
fn looks_like_svg(bytes: &[u8]) -> bool {
    let text = String::from_utf8_lossy(bytes);
    text.contains("<svg") && !text.contains("<script")
}

fn store_icon(campaign: &Campaign, image: image::DynamicImage) -> Result<PathBuf, String> {
    let thumbnail = image.thumbnail(ICON_MAX_EDGE, ICON_MAX_EDGE);
    let directory = campaign.path.join(CAMPAIGN_META_DIR);
    std::fs::create_dir_all(&directory)
        .map_err(|error| format!("{}: {error}", directory.display()))?;
    let destination = directory.join(ICON_FILE);
    let temporary = directory.join(format!(
        "icon.tmp-{}-{}",
        std::process::id(),
        next_temporary()
    ));
    if let Err(error) = thumbnail.save_with_format(&temporary, image::ImageFormat::Png) {
        let _ = std::fs::remove_file(&temporary);
        return Err(format!("{}: {error}", temporary.display()));
    }
    if let Err(error) = replace_file(&temporary, &destination) {
        let _ = std::fs::remove_file(&temporary);
        return Err(format!("{}: {error}", destination.display()));
    }
    Ok(destination)
}

fn remove_png(campaign: &Campaign) -> Result<(), String> {
    remove_if_present(&icon_path(campaign))
}

fn remove_svg(campaign: &Campaign) -> Result<(), String> {
    remove_if_present(&icon_svg_path(campaign))
}

fn remove_if_present(path: &Path) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

/// Remove the campaign's icon, whichever of the two files it has. Returns
/// whether there was one.
pub fn clear_icon(campaign: &Campaign) -> Result<bool, String> {
    let existed = icon_path(campaign).is_file() || icon_svg_path(campaign).is_file();
    remove_png(campaign)?;
    remove_svg(campaign)?;
    Ok(existed)
}

fn next_temporary() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// Rename over an existing file, removing the old one first on platforms
/// where a rename refuses to replace.
fn replace_file(temporary: &Path, destination: &Path) -> std::io::Result<()> {
    match std::fs::rename(temporary, destination) {
        Ok(()) => Ok(()),
        Err(error)
            if error.kind() == std::io::ErrorKind::AlreadyExists
                || error.kind() == std::io::ErrorKind::PermissionDenied =>
        {
            std::fs::remove_file(destination)?;
            std::fs::rename(temporary, destination)
        }
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pw_store::library::CampaignLibrary;
    use std::path::PathBuf;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "planeweaver-icon-{}-{name}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|duration| duration.as_nanos())
                    .unwrap_or(0)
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

    fn write_image(path: &Path, width: u32, height: u32, rgba: [u8; 4]) {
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

    /// A campaign with one map, as the scan sees it.
    fn campaign(name: &str) -> (TempDir, CampaignLibrary, Campaign) {
        let temp = TempDir::new(name);
        let root = temp.path().join("campaigns");
        let directory = root.join("Tomb");
        write_image(&directory.join("maps/crypt.png"), 8, 8, [30, 60, 90, 255]);
        let library = CampaignLibrary::new(vec![root], temp.path().join("thumbs"));
        let campaign = library.scan().campaigns.into_iter().next().unwrap();
        (temp, library, campaign)
    }

    #[test]
    fn an_icon_is_written_inside_the_campaign_and_survives_a_rename() {
        let (temp, library, campaign) = campaign("round-trip");
        let source = temp.path().join("crest.png");
        write_image(&source, 800, 400, [200, 80, 40, 255]);

        let written = set_icon(&campaign, &source).unwrap();
        assert_eq!(
            written,
            campaign.path.join(CAMPAIGN_META_DIR).join(ICON_FILE)
        );
        assert!(written.is_file());
        let stored = image::open(&written).unwrap();
        assert!(
            stored.width() <= ICON_MAX_EDGE && stored.height() <= ICON_MAX_EDGE,
            "the icon is scaled to fit 256: {}x{}",
            stored.width(),
            stored.height()
        );
        assert!(has_icon(&campaign));
        assert_eq!(
            library.scan().campaigns[0].maps.len(),
            1,
            "the icon is not a map"
        );

        let renamed = campaign.path.with_file_name("Tomb Renamed");
        std::fs::rename(&campaign.path, &renamed).unwrap();
        let campaign = library.scan().campaigns.into_iter().next().unwrap();
        assert_eq!(campaign.path, renamed);
        assert!(
            icon_path(&campaign).is_file(),
            "the icon travels with the campaign folder"
        );
        assert!(clear_icon(&campaign).unwrap());
        assert!(!has_icon(&campaign));
        assert!(!clear_icon(&campaign).unwrap(), "clearing twice is a no-op");
    }

    #[test]
    fn a_missing_or_unreadable_source_is_reported_and_changes_nothing() {
        let (temp, _library, campaign) = campaign("missing-source");
        let before = icon_path(&campaign);
        let error = set_icon(&campaign, &temp.path().join("not-there.png")).unwrap_err();
        assert!(error.contains("not-there.png"), "{error}");
        assert!(!before.exists(), "no icon was invented");

        let text = temp.path().join("not-an-image.png");
        std::fs::write(&text, b"not an image").unwrap();
        assert!(set_icon(&campaign, &text).is_err());
        assert!(!before.exists());
    }

    #[test]
    fn the_presets_are_ten_tabler_svgs_on_a_24_grid() {
        assert_eq!(CAMPAIGN_ICON_PRESETS.len(), 10);
        let mut ids = std::collections::BTreeSet::new();
        for preset in CAMPAIGN_ICON_PRESETS {
            assert!(ids.insert(preset.id), "{} appears once", preset.id);
            let svg = std::str::from_utf8(preset.svg)
                .unwrap_or_else(|error| panic!("{}: {error}", preset.id));
            assert!(svg.contains("<svg"), "{} is an SVG", preset.id);
            assert!(
                svg.contains("viewBox=\"0 0 24 24\""),
                "{} is drawn on the 24 grid",
                preset.id
            );
            assert!(
                svg.contains("stroke=\"currentColor\""),
                "{} is tinted by the theme",
                preset.id
            );
            assert!(
                svg.contains("stroke-width=\"2\""),
                "{} keeps the set's 2 px stroke",
                preset.id
            );
            assert!(!svg.contains("<script"), "{} is a plain icon", preset.id);
        }
        assert!(campaign_icon_preset("tower").is_some());
        assert!(campaign_icon_preset("not-an-icon").is_none());
    }

    #[test]
    fn a_preset_writes_an_svg_and_replaces_a_chosen_png() {
        let (temp, _library, campaign) = campaign("preset");
        let source = temp.path().join("crest.png");
        write_image(&source, 32, 32, [10, 20, 30, 255]);
        set_icon(&campaign, &source).unwrap();
        assert!(icon_path(&campaign).is_file());

        let svg = campaign_icon_preset("star").unwrap().svg;
        let written = set_preset_icon(&campaign, svg).unwrap();
        assert_eq!(
            written,
            campaign.path.join(CAMPAIGN_META_DIR).join(ICON_SVG_FILE)
        );
        assert!(written.is_file());
        assert_eq!(std::fs::read(&written).unwrap(), svg, "byte for byte");
        assert!(has_icon(&campaign));
        assert_eq!(icon_file(&campaign).as_deref(), Some(written.as_path()));
        assert!(
            !icon_path(&campaign).exists(),
            "the old PNG is gone, so the campaign has one icon"
        );
    }

    #[test]
    fn a_chosen_image_replaces_a_preset_svg() {
        let (temp, _library, campaign) = campaign("replace-preset");
        set_preset_icon(&campaign, campaign_icon_preset("map").unwrap().svg).unwrap();
        assert!(icon_svg_path(&campaign).is_file());
        let source = temp.path().join("crest.png");
        write_image(&source, 40, 20, [200, 30, 40, 255]);
        set_icon(&campaign, &source).unwrap();
        assert!(icon_path(&campaign).is_file());
        assert!(
            !icon_svg_path(&campaign).exists(),
            "the preset SVG is gone, so the campaign has one icon"
        );
    }

    #[test]
    fn an_unreadable_preset_reports_it_and_writes_nothing() {
        let (_temp, _library, campaign) = campaign("bad-preset");
        let error = set_preset_icon(&campaign, b"not an svg").unwrap_err();
        assert!(error.contains("not an SVG"), "{error}");
        assert!(!icon_path(&campaign).exists(), "nothing was invented");
        assert!(!icon_svg_path(&campaign).exists(), "nothing was invented");
    }

    #[test]
    fn clearing_removes_whichever_file_the_campaign_has() {
        let (_temp, _library, campaign) = campaign("clear-both");
        set_preset_icon(&campaign, campaign_icon_preset("eye").unwrap().svg).unwrap();
        assert!(clear_icon(&campaign).unwrap());
        assert!(!icon_svg_path(&campaign).exists());
        assert!(!has_icon(&campaign));
    }

    #[cfg(unix)]
    #[test]
    fn a_read_only_campaign_reports_the_write_instead_of_pretending() {
        use std::os::unix::fs::PermissionsExt;
        let (temp, _library, campaign) = campaign("read-only");
        let source = temp.path().join("crest.png");
        write_image(&source, 32, 32, [10, 200, 120, 255]);
        let meta = campaign.path.join(CAMPAIGN_META_DIR);
        std::fs::create_dir_all(&meta).unwrap();
        let mut permissions = std::fs::metadata(&meta).unwrap().permissions();
        permissions.set_mode(0o555);
        std::fs::set_permissions(&meta, permissions).unwrap();

        let error = set_icon(&campaign, &source).unwrap_err();
        assert!(!error.is_empty(), "the failure has a reason");
        assert!(!icon_path(&campaign).exists());

        let mut permissions = std::fs::metadata(&meta).unwrap().permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&meta, permissions).unwrap();
    }
}
