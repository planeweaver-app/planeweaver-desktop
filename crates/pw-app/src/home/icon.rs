//! A campaign's icon: one small PNG inside the campaign's own metadata
//! folder.
//!
//! The file is `.planeweaver/icon.png`, so it travels with the campaign
//! through a rename and into the trash with a delete, and the scan never
//! mistakes it for a map: `.planeweaver` is hidden and only `maps/` holds
//! maps. Choosing an image decodes it and writes a 256 px PNG; the original
//! is never moved or overwritten. A missing or unreadable icon is simply
//! absent, and the screen falls back to the campaign's kind icon.

use std::path::{Path, PathBuf};

use pw_store::library::{Campaign, CAMPAIGN_META_DIR};

/// The icon's file name, inside the campaign's metadata directory.
pub const ICON_FILE: &str = "icon.png";

/// The longest side of the stored icon.
pub const ICON_MAX_EDGE: u32 = 256;

/// One icon a campaign can take without opening a file.
///
/// The pixels are embedded in the binary: a preset is product art, not a
/// campaign file, and it must be there before the DM has chosen anything.
#[derive(Debug, Clone, Copy)]
pub struct CampaignIconPreset {
    pub id: &'static str,
    /// The catalogue key naming the shape, for the tile's accessible name.
    pub label_key: &'static str,
    pub bytes: &'static [u8],
}

/// The deliberate set the icon dialog offers, in drawing order.
pub const CAMPAIGN_ICON_PRESETS: [CampaignIconPreset; 10] = [
    CampaignIconPreset {
        id: "tower",
        label_key: "home.icon.preset.tower",
        bytes: include_bytes!("../../../../assets/campaign-icons/tower.png"),
    },
    CampaignIconPreset {
        id: "book",
        label_key: "home.icon.preset.book",
        bytes: include_bytes!("../../../../assets/campaign-icons/book.png"),
    },
    CampaignIconPreset {
        id: "skull",
        label_key: "home.icon.preset.skull",
        bytes: include_bytes!("../../../../assets/campaign-icons/skull.png"),
    },
    CampaignIconPreset {
        id: "tree",
        label_key: "home.icon.preset.tree",
        bytes: include_bytes!("../../../../assets/campaign-icons/tree.png"),
    },
    CampaignIconPreset {
        id: "eye",
        label_key: "home.icon.preset.eye",
        bytes: include_bytes!("../../../../assets/campaign-icons/eye.png"),
    },
    CampaignIconPreset {
        id: "star",
        label_key: "home.icon.preset.star",
        bytes: include_bytes!("../../../../assets/campaign-icons/star.png"),
    },
    CampaignIconPreset {
        id: "die",
        label_key: "home.icon.preset.die",
        bytes: include_bytes!("../../../../assets/campaign-icons/die.png"),
    },
    CampaignIconPreset {
        id: "flame",
        label_key: "home.icon.preset.flame",
        bytes: include_bytes!("../../../../assets/campaign-icons/flame.png"),
    },
    CampaignIconPreset {
        id: "shield",
        label_key: "home.icon.preset.shield",
        bytes: include_bytes!("../../../../assets/campaign-icons/shield.png"),
    },
    CampaignIconPreset {
        id: "map",
        label_key: "home.icon.preset.map",
        bytes: include_bytes!("../../../../assets/campaign-icons/map.png"),
    },
];

/// The preset with this id, when it is one of the ten.
pub fn campaign_icon_preset(id: &str) -> Option<CampaignIconPreset> {
    CAMPAIGN_ICON_PRESETS
        .iter()
        .copied()
        .find(|preset| preset.id == id)
}

/// Where a campaign's icon lives, whether or not it exists.
pub fn icon_path(campaign: &Campaign) -> PathBuf {
    campaign.path.join(CAMPAIGN_META_DIR).join(ICON_FILE)
}

/// Whether the campaign has an icon file. This is a metadata check; the
/// image is decoded only when a screen draws it.
pub fn has_icon(campaign: &Campaign) -> bool {
    icon_path(campaign).is_file()
}

/// Decode `source` and store it as the campaign's icon.
///
/// The image is scaled to fit 256 × 256, keeping its aspect ratio, and written
/// as PNG beside the campaign's order file. The write is atomic: a half-written
/// icon never replaces a working one.
pub fn set_icon(campaign: &Campaign, source: &Path) -> Result<PathBuf, String> {
    let image = image::open(source).map_err(|error| format!("{}: {error}", source.display()))?;
    store_icon(campaign, image)
}

/// Store an embedded preset's PNG as the campaign's icon.
///
/// It goes through the same decode, scale and atomic replace as a chosen
/// file, so the two paths cannot drift. A preset that will not decode is an
/// error the dialog shows; it never leaves a half-written icon.
pub fn set_icon_from_bytes(campaign: &Campaign, bytes: &[u8]) -> Result<PathBuf, String> {
    let image = image::load_from_memory(bytes)
        .map_err(|error| format!("the preset icon could not be read: {error}"))?;
    store_icon(campaign, image)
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

/// Remove the campaign's icon. Returns whether there was one.
pub fn clear_icon(campaign: &Campaign) -> Result<bool, String> {
    let path = icon_path(campaign);
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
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
    fn the_presets_are_ten_readable_256_px_pngs() {
        assert_eq!(CAMPAIGN_ICON_PRESETS.len(), 10);
        let mut ids = std::collections::BTreeSet::new();
        for preset in CAMPAIGN_ICON_PRESETS {
            assert!(ids.insert(preset.id), "{} appears once", preset.id);
            let image = image::load_from_memory(preset.bytes)
                .unwrap_or_else(|error| panic!("{}: {error}", preset.id));
            assert_eq!((image.width(), image.height()), (256, 256), "{}", preset.id);
        }
        assert!(campaign_icon_preset("tower").is_some());
        assert!(campaign_icon_preset("not-an-icon").is_none());
    }

    #[test]
    fn a_preset_writes_the_same_256_px_icon_a_chosen_file_does() {
        let (_temp, _library, campaign) = campaign("preset");
        let bytes = campaign_icon_preset("star").unwrap().bytes;
        let written = set_icon_from_bytes(&campaign, bytes).unwrap();
        assert_eq!(
            written,
            campaign.path.join(CAMPAIGN_META_DIR).join(ICON_FILE)
        );
        let stored = image::open(&written).unwrap();
        assert_eq!((stored.width(), stored.height()), (256, 256));
        assert!(has_icon(&campaign));
    }

    #[test]
    fn an_unreadable_preset_reports_it_and_writes_nothing() {
        let (_temp, _library, campaign) = campaign("bad-preset");
        let error = set_icon_from_bytes(&campaign, b"not a png").unwrap_err();
        assert!(error.contains("could not be read"), "{error}");
        assert!(!icon_path(&campaign).exists(), "nothing was invented");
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
