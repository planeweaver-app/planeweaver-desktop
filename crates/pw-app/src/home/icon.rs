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
