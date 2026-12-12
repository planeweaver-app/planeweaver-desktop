//! Map categories: the subfolders of a campaign's `maps/` directory.
//!
//! A category **is** a folder on disk. Creating one creates the folder;
//! moving a map into it moves the file (and its session) with the library's
//! own rules; deleting one moves its maps back to the top level and removes
//! only the empty folder. The display order is a preference in
//! `.planeweaver/folders.json`; the scan still reads the folders from disk, so
//! a folder that appears or disappears is reflected without an index that
//! could drift.

use std::path::{Path, PathBuf};

use pw_store::library::{Campaign, CampaignLibrary, MapEntry, CAMPAIGN_META_DIR};
use serde::{Deserialize, Serialize};

/// The file, inside the campaign's metadata, that records the category order.
pub const FOLDERS_FILE: &str = "folders.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct FolderOrder {
    #[serde(default = "order_version")]
    version: u32,
    /// The map categories, in display order.
    #[serde(default)]
    order: Vec<String>,
    /// The character categories, in display order. The two sections share
    /// one preference file so a category change is one shape of write, and a
    /// file written before this field existed still reads as maps-only.
    #[serde(default)]
    characters: Vec<String>,
}

fn order_version() -> u32 {
    1
}

/// The files inside `.planeweaver/` that record the items' own order. A
/// renamed category must rewrite the keys that name it, or the preference
/// silently falls back to the scan's order.
const MAP_ORDER_FILE: &str = "order.json";
const CHARACTER_ORDER_FILE: &str = "characters-order.json";

/// One order file's shape, as the store writes it.
#[derive(Serialize, Deserialize)]
struct OrderFile {
    #[serde(default = "order_version")]
    version: u32,
    #[serde(default)]
    order: Vec<String>,
}

/// Where the category order lives.
pub fn order_path(campaign: &Campaign) -> PathBuf {
    campaign.path.join(CAMPAIGN_META_DIR).join(FOLDERS_FILE)
}

/// The stored order, ignoring a file that is missing or damaged. The scan's
/// own alphabetical order is the fallback, so a bad preference never hides a
/// folder.
pub fn read_order(campaign: &Campaign) -> Vec<String> {
    read_folder_order(campaign).order
}

/// The whole preference file, or its empty shape when it is missing or bad.
fn read_folder_order(campaign: &Campaign) -> FolderOrder {
    let Ok(body) = std::fs::read_to_string(order_path(campaign)) else {
        return FolderOrder {
            version: 1,
            order: Vec::new(),
            characters: Vec::new(),
        };
    };
    serde_json::from_str::<FolderOrder>(&body).unwrap_or(FolderOrder {
        version: 1,
        order: Vec::new(),
        characters: Vec::new(),
    })
}

/// The folders in display order: the stored ones first, then any folder the
/// scan found that the file does not name, alphabetically.
pub fn ordered_folders(campaign: &Campaign) -> Vec<String> {
    let mut ordered: Vec<String> = Vec::new();
    for name in read_order(campaign) {
        if campaign.folders.contains(&name) && !ordered.contains(&name) {
            ordered.push(name);
        }
    }
    for name in &campaign.folders {
        if !ordered.contains(name) {
            ordered.push(name.clone());
        }
    }
    ordered
}

/// Persist a category order. Names that no longer exist are harmless: the
/// scan ignores them, and `ordered_folders` drops them.
pub fn write_order(campaign: &Campaign, order: &[String]) -> Result<(), String> {
    let mut file = read_folder_order(campaign);
    file.version = 1;
    file.order = order.to_vec();
    write_folder_order(campaign, &file)
}

/// Write the whole preference file, map order and character order together.
fn write_folder_order(campaign: &Campaign, file: &FolderOrder) -> Result<(), String> {
    let path = order_path(campaign);
    let body = serde_json::to_string_pretty(file).map_err(|error| error.to_string())?;
    let parent = path
        .parent()
        .ok_or_else(|| format!("{} has no parent", path.display()))?;
    std::fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
    let temporary = parent.join(format!(
        "folders.tmp-{}-{}",
        std::process::id(),
        next_temporary()
    ));
    std::fs::write(&temporary, format!("{body}\n"))
        .map_err(|error| format!("{}: {error}", temporary.display()))?;
    let replaced = match std::fs::rename(&temporary, &path) {
        Ok(()) => Ok(()),
        Err(error)
            if error.kind() == std::io::ErrorKind::AlreadyExists
                || error.kind() == std::io::ErrorKind::PermissionDenied =>
        {
            std::fs::remove_file(&path).map_err(|error| format!("{}: {error}", path.display()))?;
            std::fs::rename(&temporary, &path)
        }
        Err(error) => Err(error),
    };
    if let Err(error) = replaced {
        let _ = std::fs::remove_file(&temporary);
        return Err(format!("{}: {error}", path.display()));
    }
    Ok(())
}

/// The character category order: the stored names first, then any folder the
/// scan found that the file does not name, alphabetically.
pub fn ordered_character_folders(campaign: &Campaign, folders: &[String]) -> Vec<String> {
    let mut ordered: Vec<String> = Vec::new();
    for name in read_folder_order(campaign).characters {
        if folders.contains(&name) && !ordered.contains(&name) {
            ordered.push(name);
        }
    }
    for name in folders {
        if !ordered.contains(name) {
            ordered.push(name.clone());
        }
    }
    ordered
}

/// Put a new character category at the end of its order.
pub fn append_character_folder(campaign: &Campaign, name: &str) -> Result<String, String> {
    let name = name.trim().to_string();
    let mut file = read_folder_order(campaign);
    file.version = 1;
    file.characters.retain(|existing| existing != &name);
    file.characters.push(name.clone());
    write_folder_order(campaign, &file)?;
    Ok(name)
}

/// Drop a character category from its order.
pub fn remove_character_folder(campaign: &Campaign, folder: &str) -> Result<(), String> {
    let mut file = read_folder_order(campaign);
    file.version = 1;
    file.characters.retain(|name| name != folder);
    write_folder_order(campaign, &file)
}

/// Move a character category from one place in the order to another.
pub fn reorder_character(
    campaign: &Campaign,
    folders: &[String],
    from: usize,
    to: usize,
) -> Result<(), String> {
    let mut order = ordered_character_folders(campaign, folders);
    if from >= order.len() || to >= order.len() {
        return Err(format!(
            "category {from} or {to} is not in a list of {}",
            order.len()
        ));
    }
    if from == to {
        return Ok(());
    }
    let name = order.remove(from);
    order.insert(to, name);
    let mut file = read_folder_order(campaign);
    file.version = 1;
    file.characters = order;
    write_folder_order(campaign, &file)
}

/// Create a category folder and put it at the end of the order.
pub fn create_folder(
    library: &CampaignLibrary,
    campaign: &Campaign,
    name: &str,
) -> Result<String, String> {
    library
        .create_folder(campaign, name)
        .map_err(|error| error.to_string())?;
    let name = name.trim().to_string();
    let mut order = read_order(campaign);
    order.retain(|existing| existing != &name);
    order.push(name.clone());
    write_order(campaign, &order)?;
    Ok(name)
}

/// Move one map into a category, or back to the top level.
///
/// The library moves the image and its session, refuses an existing file, and
/// checks that both are inside the campaign.
pub fn move_map(
    library: &CampaignLibrary,
    campaign: &Campaign,
    path: &Path,
    folder: Option<&str>,
) -> Result<PathBuf, String> {
    let map = campaign
        .maps
        .iter()
        .find(|map| crate::same_path(&map.path, path))
        .ok_or_else(|| format!("{} is not in this campaign", path.display()))?;
    library
        .move_to_folder(campaign, map, folder)
        .map_err(|error| error.to_string())
}

/// Delete a category by moving its maps to the top level first, then removing
/// the now-empty folder. Returns how many maps moved.
///
/// The maps are never deleted. If a move fails, the operation stops and the
/// folder stays; if the folder holds files that are not maps, `remove_dir`
/// refuses and says so. Both are reported rather than swallowed.
pub fn remove_folder(
    library: &CampaignLibrary,
    campaign: &Campaign,
    folder: &str,
) -> Result<usize, String> {
    if !campaign.folders.iter().any(|name| name == folder) {
        return Err(format!("{folder:?} is not a category of this campaign"));
    }
    let directory = campaign.maps_dir.join(folder);
    if !directory.is_dir() {
        return Err(format!("{} is not a category folder", directory.display()));
    }
    let maps: Vec<MapEntry> = campaign
        .maps
        .iter()
        .filter(|map| map.folder.as_deref() == Some(folder))
        .cloned()
        .collect();
    for map in &maps {
        library
            .move_to_folder(campaign, map, None)
            .map_err(|error| error.to_string())?;
    }
    // The library writes the map order once per move; with several maps its
    // snapshot is stale. Rewrite the order from the maps that were there,
    // replacing each moved key with its top-level one.
    let mut order: Vec<PathBuf> = campaign
        .maps
        .iter()
        .map(|map| map.relative.clone())
        .collect();
    for map in &maps {
        let top = PathBuf::from(map.path.file_name().unwrap_or_default());
        if let Some(slot) = order.iter_mut().find(|key| **key == map.relative) {
            *slot = top;
        } else {
            order.push(top);
        }
    }
    library
        .set_order(campaign, &order)
        .map_err(|error| error.to_string())?;
    std::fs::remove_dir(&directory).map_err(|error| format!("{}: {error}", directory.display()))?;
    let mut order = read_order(campaign);
    order.retain(|name| name != folder);
    write_order(campaign, &order)?;
    Ok(maps.len())
}

/// Move a category from one place in the order to another.
pub fn reorder(campaign: &Campaign, from: usize, to: usize) -> Result<(), String> {
    let mut order = ordered_folders(campaign);
    if from >= order.len() || to >= order.len() {
        return Err(format!(
            "category {from} or {to} is not in a list of {}",
            order.len()
        ));
    }
    if from == to {
        return Ok(());
    }
    let name = order.remove(from);
    order.insert(to, name);
    write_order(campaign, &order)
}

/// Rename one map category's folder, keeping every map, session and the
/// category's place in the order.
pub fn rename_map_folder(
    campaign: &Campaign,
    folder: &str,
    new_name: &str,
) -> Result<String, String> {
    if !campaign.folders.iter().any(|name| name == folder) {
        return Err(format!("{folder:?} is not a category of this campaign"));
    }
    let renamed = rename_category_dir(&campaign.maps_dir, folder, new_name, &["tokens"])?;
    let mut file = read_folder_order(campaign);
    file.version = 1;
    file.order = rename_in_order(&file.order, folder, &renamed);
    write_folder_order(campaign, &file)?;
    rename_order_keys(campaign, MAP_ORDER_FILE, folder, &renamed)?;
    Ok(renamed)
}

/// Rename one character category's folder, keeping every character file and
/// the category's place in the order.
pub fn rename_character_folder(
    campaign: &Campaign,
    folder: &str,
    new_name: &str,
) -> Result<String, String> {
    let characters_dir = campaign.path.join("characters");
    if !characters_dir.join(folder).is_dir() {
        return Err(format!("{folder:?} is not a category of this campaign"));
    }
    let renamed = rename_category_dir(&characters_dir, folder, new_name, &["avatars", "imports"])?;
    let mut file = read_folder_order(campaign);
    file.version = 1;
    file.characters = rename_in_order(&file.characters, folder, &renamed);
    write_folder_order(campaign, &file)?;
    rename_order_keys(campaign, CHARACTER_ORDER_FILE, folder, &renamed)?;
    Ok(renamed)
}

/// Rename a category directory after checking that the name is a plain,
/// unused folder name. The contents move with the directory.
fn rename_category_dir(
    parent: &Path,
    folder: &str,
    new_name: &str,
    reserved: &[&str],
) -> Result<String, String> {
    let name = validate_category_name(new_name, reserved)?;
    let source = parent.join(folder);
    if !source.is_dir() {
        return Err(format!("{} is not a category folder", source.display()));
    }
    if name == folder {
        return Ok(name);
    }
    let destination = parent.join(&name);
    if destination.exists() {
        return Err(format!("{} already exists", destination.display()));
    }
    std::fs::rename(&source, &destination)
        .map_err(|error| format!("{}: {error}", destination.display()))?;
    Ok(name)
}

/// A category name is one folder name: no path, no reserved folder, no
/// hidden directory.
fn validate_category_name(name: &str, reserved: &[&str]) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("a category name cannot be empty".to_string());
    }
    if name == "." || name == ".." {
        return Err(format!("{name:?} is not a usable category name"));
    }
    if name.starts_with('.') {
        return Err("a category name cannot start with a dot".to_string());
    }
    if name.contains(['/', '\\', '\0']) {
        return Err(format!("{name:?} is not a single folder name"));
    }
    if reserved.contains(&name) {
        return Err(format!("{name:?} is reserved for token or attachment art"));
    }
    Ok(name.to_string())
}

fn rename_in_order(order: &[String], folder: &str, renamed: &str) -> Vec<String> {
    let mut changed: Vec<String> = Vec::new();
    for name in order {
        let name = if name == folder {
            renamed
        } else {
            name.as_str()
        };
        if !changed.iter().any(|existing| existing == name) {
            changed.push(name.to_string());
        }
    }
    changed
}

/// Move every order key under one category to its new name. A key is either
/// the category itself or `<category>/<file>`.
fn rename_order_keys(
    campaign: &Campaign,
    file: &str,
    folder: &str,
    renamed: &str,
) -> Result<(), String> {
    let path = campaign.path.join(CAMPAIGN_META_DIR).join(file);
    if !path.is_file() {
        return Ok(());
    }
    let body =
        std::fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    let mut order = serde_json::from_str::<OrderFile>(&body)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    for key in order.order.iter_mut() {
        if key == folder {
            *key = renamed.to_string();
        } else if let Some(rest) = key.strip_prefix(&format!("{folder}/")) {
            *key = format!("{renamed}/{rest}");
        }
    }
    order.version = 1;
    let body = serde_json::to_string_pretty(&order).map_err(|error| error.to_string())?;
    std::fs::write(&path, format!("{body}\n"))
        .map_err(|error| format!("{}: {error}", path.display()))
}

fn next_temporary() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pw_store::library::CampaignLibrary;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "planeweaver-categories-{}-{name}-{}",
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

    fn write_image(path: &Path) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        image::RgbaImage::from_raw(4, 4, vec![80; 64])
            .unwrap()
            .save(path)
            .unwrap();
    }

    fn campaign(name: &str) -> (TempDir, CampaignLibrary) {
        let temp = TempDir::new(name);
        let root = temp.path().join("campaigns");
        let maps = root.join("Tomb/maps");
        write_image(&maps.join("top.png"));
        write_image(&maps.join("Ruins/altar.png"));
        write_image(&maps.join("Ruins/stair.png"));
        write_image(&maps.join("Wilds/forest.png"));
        let library = CampaignLibrary::new(vec![root], temp.path().join("thumbs"));
        (temp, library)
    }

    fn rescan(library: &CampaignLibrary) -> Campaign {
        library.scan().campaign("Tomb").cloned().expect("Tomb")
    }

    #[test]
    fn the_order_is_a_preference_and_new_folders_join_the_end() {
        let (_temp, library) = campaign("order");
        let tomb = rescan(&library);
        assert_eq!(tomb.folders, vec!["Ruins", "Wilds"], "the scan is sorted");

        write_order(&tomb, &["Wilds".to_string(), "Ruins".to_string()]).unwrap();
        assert_eq!(ordered_folders(&tomb), vec!["Wilds", "Ruins"]);
        assert_eq!(
            rescan(&library).folders,
            vec!["Ruins", "Wilds"],
            "the scan itself still reads the disk"
        );
        assert_eq!(
            ordered_folders(&rescan(&library)),
            vec!["Wilds", "Ruins"],
            "the preference survives a scan"
        );

        create_folder(&library, &tomb, "Caves").unwrap();
        let tomb = rescan(&library);
        assert_eq!(ordered_folders(&tomb), vec!["Wilds", "Ruins", "Caves"]);
        assert!(tomb.maps_dir.join("Caves").is_dir());
    }

    #[test]
    fn moving_a_map_moves_the_file_and_its_session() {
        let (_temp, library) = campaign("move");
        let tomb = rescan(&library);
        let map = tomb.maps.iter().find(|map| map.name == "top").unwrap();
        let session = pw_store::library::session_path(&map.path);
        std::fs::write(&session, b"{}").unwrap();

        let moved = move_map(&library, &tomb, &map.path, Some("Ruins")).unwrap();
        assert_eq!(moved, tomb.maps_dir.join("Ruins/top.png"));
        assert!(moved.is_file());
        assert!(!map.path.exists());
        assert!(
            pw_store::library::session_path(&moved).is_file(),
            "the fog moves with the map"
        );
        assert!(!session.exists(), "the old session is gone");

        let tomb = rescan(&library);
        assert_eq!(
            tomb.maps
                .iter()
                .find(|map| map.name == "top")
                .unwrap()
                .folder,
            Some("Ruins".to_string())
        );
    }

    #[test]
    fn deleting_a_category_moves_its_maps_instead_of_deleting_them() {
        let (_temp, library) = campaign("delete");
        let tomb = rescan(&library);
        let moved = remove_folder(&library, &tomb, "Ruins").unwrap();
        assert_eq!(moved, 2);
        assert!(!tomb.maps_dir.join("Ruins").exists());
        assert!(tomb.maps_dir.join("altar.png").is_file());
        assert!(tomb.maps_dir.join("stair.png").is_file());
        let tomb = rescan(&library);
        assert_eq!(tomb.maps.len(), 4, "no map was lost");
        assert_eq!(
            tomb.maps.iter().filter(|map| map.folder.is_none()).count(),
            3,
            "the two maps are at the top, beside the one already there"
        );
        assert_eq!(ordered_folders(&tomb), vec!["Wilds"]);
    }

    #[test]
    fn deleting_a_missing_category_or_a_folder_with_other_files_is_reported() {
        let (_temp, library) = campaign("missing");
        let tomb = rescan(&library);
        assert!(remove_folder(&library, &tomb, "Nowhere").is_err());
        assert!(
            remove_folder(&library, &tomb, "../Tomb").is_err(),
            "a path is never a category name"
        );

        // A non-map file in the folder means the directory is not empty after
        // the maps move; the folder stays and the error names it.
        std::fs::write(tomb.maps_dir.join("Wilds/notes.txt"), b"keep me").unwrap();
        let error = remove_folder(&library, &tomb, "Wilds").unwrap_err();
        assert!(error.contains("Wilds"), "{error}");
        assert!(tomb.maps_dir.join("Wilds").is_dir());
        assert!(
            tomb.maps_dir.join("forest.png").is_file(),
            "the map is at the top"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_read_only_campaign_reports_the_failed_category_write() {
        use std::os::unix::fs::PermissionsExt;
        let (_temp, library) = campaign("read-only");
        let tomb = rescan(&library);
        let maps = tomb.maps_dir.clone();
        let meta = tomb.path.join(CAMPAIGN_META_DIR);
        std::fs::create_dir_all(&meta).unwrap();
        for directory in [&maps, &meta] {
            let mut permissions = std::fs::metadata(directory).unwrap().permissions();
            permissions.set_mode(0o555);
            std::fs::set_permissions(directory, permissions).unwrap();
        }

        assert!(create_folder(&library, &tomb, "Caves").is_err());
        assert!(write_order(&tomb, &["Ruins".to_string()]).is_err());

        for directory in [&maps, &meta] {
            let mut permissions = std::fs::metadata(directory).unwrap().permissions();
            permissions.set_mode(0o755);
            std::fs::set_permissions(directory, permissions).unwrap();
        }
    }
}
