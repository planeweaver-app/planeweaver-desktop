//! A path the system file dialog is choosing, and the typed fallback.
//!
//! The dialog itself is a window and belongs to the shell. This module is the
//! application's half: what a path is for, where the dialog should start, and
//! what a chosen or typed path must be before an import, the new-campaign
//! form or the editor may use it. Nothing here opens a window, which is what
//! keeps the seam testable without a compositor.

use std::path::{Path, PathBuf};

use pw_store::library::is_image_path;

/// What kind of path a target needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathKind {
    /// A directory: importing maps and the form's optional maps folder.
    Folder,
    /// One image file, filtered to the formats the application reads.
    MapFile,
    /// One or more media files: pictures, GIFs and video for the campaign's
    /// media library.
    MediaFiles,
}

impl PathKind {
    /// The dialog's title, which also says what choosing will do.
    pub fn title(self) -> &'static str {
        match self {
            Self::Folder => pw_i18n::t("path.title.folder"),
            Self::MapFile => pw_i18n::t("path.title.map_image"),
            Self::MediaFiles => pw_i18n::t("path.title.media_files"),
        }
    }
}

/// What the chosen path is for, so choosing can finish the action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathTarget {
    /// Copy the chosen folder into a new campaign.
    ImportNewCampaign,
    /// Copy the chosen folder's images into this campaign.
    ImportIntoCampaign(usize),
    /// Copy one chosen image into a new campaign named after its folder.
    ImportImageNewCampaign,
    /// Copy one chosen image into the open campaign's maps folder.
    ImportImageIntoOpened,
    /// Copy the media files the person chooses into the open campaign's
    /// media folder.
    ImportMedia,
    /// Remember the chosen folder in the new-campaign form.
    CampaignFormMaps,
    /// Add the chosen folder to the settings sheet's library roots.
    LibraryRoot,
    /// Open the chosen image as the map.
    OpenMap,
    /// Store the chosen image as one campaign's icon.
    CampaignIcon(usize),
    /// Store the chosen image as the open character's avatar.
    CharacterAvatar,
    /// Copy the chosen image beside the open map as the selected token's
    /// picture.
    TokenImage,
}

impl PathTarget {
    /// The kind of path this target needs.
    pub fn kind(self) -> PathKind {
        match self {
            Self::OpenMap
            | Self::ImportImageNewCampaign
            | Self::ImportImageIntoOpened
            | Self::CampaignIcon(_)
            | Self::CharacterAvatar
            | Self::TokenImage => PathKind::MapFile,
            Self::ImportMedia => PathKind::MediaFiles,
            _ => PathKind::Folder,
        }
    }

    /// The system dialog's title for this target.
    pub fn title(self) -> &'static str {
        match self {
            Self::ImportNewCampaign => pw_i18n::t("path.title.import_folder"),
            Self::ImportIntoCampaign(_) => pw_i18n::t("path.title.maps_folder"),
            Self::ImportImageNewCampaign => pw_i18n::t("path.title.start_campaign"),
            Self::ImportImageIntoOpened => pw_i18n::t("path.title.copy_in"),
            Self::ImportMedia => pw_i18n::t("path.title.media_files"),
            Self::CampaignFormMaps => pw_i18n::t("path.title.campaign_maps"),
            Self::LibraryRoot => pw_i18n::t("path.title.library_root"),
            Self::OpenMap => pw_i18n::t("path.title.map_image"),
            Self::CampaignIcon(_) => pw_i18n::t("path.title.campaign_icon"),
            Self::CharacterAvatar => pw_i18n::t("path.title.character_avatar"),
            Self::TokenImage => pw_i18n::t("path.title.token_image"),
        }
    }
}

/// Where a dialog request stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathState {
    /// The shell was asked to open the system dialog and it is not back yet.
    Opening,
    /// The dialog could not be opened. The typed path is the plain fallback,
    /// and no request of this state is ever automatic.
    Unavailable {
        /// Why the dialog could not open, shown in the UI.
        reason: String,
        /// What the person has typed as a path.
        typed: String,
        /// Why the last typed path was refused, if it was.
        error: Option<String>,
    },
}

impl PathState {
    /// Whether the dialog is still out.
    pub fn is_opening(&self) -> bool {
        matches!(self, Self::Opening)
    }

    /// Whether the typed fallback is showing.
    pub fn is_unavailable(&self) -> bool {
        matches!(self, Self::Unavailable { .. })
    }

    /// Why the dialog could not open.
    pub fn reason(&self) -> Option<&str> {
        match self {
            Self::Unavailable { reason, .. } => Some(reason),
            Self::Opening => None,
        }
    }

    /// What the fallback's field holds.
    pub fn typed(&self) -> &str {
        match self {
            Self::Unavailable { typed, .. } => typed,
            Self::Opening => "",
        }
    }

    /// Why the fallback's last path was refused.
    pub fn error(&self) -> Option<&str> {
        match self {
            Self::Unavailable { error, .. } => error.as_deref(),
            Self::Opening => None,
        }
    }
}

/// A system dialog the shell was asked to open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathRequest {
    /// Identifies this request, so a result from an older dialog is ignored.
    pub id: u64,
    /// What the chosen path is for.
    pub target: PathTarget,
    /// The kind of path to choose.
    pub kind: PathKind,
    /// Where the dialog should open.
    pub start: PathBuf,
    /// Whether the dialog is out, or could not open.
    pub state: PathState,
}

impl PathRequest {
    /// A new request, still opening.
    pub fn new(id: u64, target: PathTarget, start: PathBuf) -> Self {
        Self {
            id,
            target,
            kind: target.kind(),
            start,
            state: PathState::Opening,
        }
    }

    /// The dialog's title.
    pub fn title(&self) -> &'static str {
        self.target.title()
    }

    /// Whether the typed fallback is showing.
    pub fn is_unavailable(&self) -> bool {
        self.state.is_unavailable()
    }
}

/// `~` and `~/...` use HOME; every other path is taken as written.
pub(crate) fn expand_home(text: &str) -> PathBuf {
    if text == "~" {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home);
        }
    }
    if let Some(rest) = text.strip_prefix("~/") {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(rest);
        }
    }
    PathBuf::from(text)
}

/// Check one path against what a target needs.
///
/// The native dialog has already filtered a file, but the typed fallback and
/// a dialog that returns something unexpected use the same rule, so an import
/// can never be handed a folder where it needs an image or the reverse.
pub(crate) fn check_path(kind: PathKind, path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err(pw_i18n::t_args(
            "path.error.missing",
            &[("path", &path.display().to_string())],
        ));
    }
    match kind {
        PathKind::Folder if path.is_dir() => Ok(()),
        PathKind::Folder => Err(pw_i18n::t_args(
            "path.error.not_folder",
            &[("path", &path.display().to_string())],
        )),
        PathKind::MapFile if path.is_file() && is_image_path(path) => Ok(()),
        PathKind::MapFile => Err(pw_i18n::t_args(
            "path.error.not_image",
            &[("path", &path.display().to_string())],
        )),
        // The dialog picks individual files, but the typed fallback may name
        // a folder: a DM pasting a path should not have to list every file
        // in it.
        PathKind::MediaFiles if path.is_file() && pw_store::media::is_media_path(path) => Ok(()),
        PathKind::MediaFiles if path.is_dir() => Ok(()),
        PathKind::MediaFiles => Err(pw_i18n::t_args(
            "path.error.not_media",
            &[("path", &path.display().to_string())],
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    /// A directory that cleans itself up.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0);
            let path = std::env::temp_dir().join(format!(
                "planeweaver-path-{}-{name}-{stamp}",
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

    #[test]
    fn a_folder_target_refuses_a_file_and_a_file_target_refuses_a_folder() {
        let directory = TempDir::new("check");
        let folder = directory.path().join("Cave");
        std::fs::create_dir_all(&folder).unwrap();
        let image = directory.path().join("crypt.png");
        std::fs::write(&image, b"not decoded by this test").unwrap();
        let notes = directory.path().join("notes.txt");
        std::fs::write(&notes, b"not a map").unwrap();

        assert!(check_path(PathKind::Folder, &folder).is_ok());
        assert!(check_path(PathKind::MapFile, &image).is_ok());
        assert!(check_path(PathKind::Folder, &image)
            .unwrap_err()
            .contains("not a folder"));
        assert!(check_path(PathKind::MapFile, &folder)
            .unwrap_err()
            .contains("not a map image"));
        assert!(check_path(PathKind::MapFile, &notes)
            .unwrap_err()
            .contains("not a map image"));
        assert!(check_path(PathKind::Folder, &directory.path().join("gone"))
            .unwrap_err()
            .contains("does not exist"));
    }

    #[test]
    fn a_media_target_takes_several_files_or_the_typed_folder() {
        assert_eq!(PathTarget::ImportMedia.kind(), PathKind::MediaFiles);
        assert!(!PathTarget::ImportMedia.title().is_empty());

        let directory = TempDir::new("media");
        let picture = directory.path().join("tavern.png");
        std::fs::write(&picture, b"not decoded by this test").unwrap();
        let clip = directory.path().join("intro.mp4");
        std::fs::write(&clip, b"not decoded by this test").unwrap();
        let notes = directory.path().join("notes.txt");
        std::fs::write(&notes, b"not media").unwrap();
        let folder = directory.path().join("Chapter 1");
        std::fs::create_dir_all(&folder).unwrap();

        assert!(check_path(PathKind::MediaFiles, &picture).is_ok());
        assert!(
            check_path(PathKind::MediaFiles, &clip).is_ok(),
            "video is media too"
        );
        assert!(
            check_path(PathKind::MediaFiles, &folder).is_ok(),
            "the typed fallback may name a folder"
        );
        assert!(check_path(PathKind::MediaFiles, &notes)
            .unwrap_err()
            .contains("not an image, GIF or video"));
    }

    #[test]
    fn the_typed_path_expands_home_and_keeps_other_paths_as_written() {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        if let Some(home) = home {
            assert_eq!(expand_home("~"), home);
            assert_eq!(expand_home("~/maps"), home.join("maps"));
        }
        assert_eq!(expand_home("/tmp/opencode"), PathBuf::from("/tmp/opencode"));
        assert_eq!(expand_home("relative/path"), PathBuf::from("relative/path"));
    }
}
