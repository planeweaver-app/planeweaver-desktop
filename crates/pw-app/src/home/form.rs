//! The new-campaign form and the rules for a campaign's name.
//!
//! A campaign is a directory with a `maps/` subdirectory (see
//! [`pw_store::library`]). The form only decides the name and the optional
//! source folder; [`HomeState::create_campaign`] is the one place that
//! writes, so the name rules, the collision check and the directory layout
//! are tested without a window.
//!
//! Nothing here ever overwrites: a name that is taken is a message in the
//! form, not a silent ` (2)` suffix. The suffix rule belongs to importing an
//! existing folder, where the folder's own name is all the caller gave.

use std::path::Path;

use super::{collect_sources, import_into_campaign, same_path, HomeFocus, HomeSection, HomeState};

/// The form's draft: what the DM has typed and chosen so far.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CampaignForm {
    /// The campaign's name.
    pub name: String,
    /// The optional folder of maps to bring in, as the system dialog left it.
    pub maps_source: String,
    /// The last validation or filesystem error, shown in the form.
    pub error: Option<String>,
}

impl CampaignForm {
    /// The chosen maps folder, when one was chosen.
    pub fn maps_path(&self) -> Option<&Path> {
        let text = self.maps_source.trim();
        (!text.is_empty()).then(|| Path::new(text))
    }
}

/// A campaign name, trimmed, or why it cannot be used.
///
/// The rule itself lives in [`pw_store::library::validate_campaign_name`], so
/// the start screen and the library's own rename cannot drift apart: a rename
/// can never produce a name a create would refuse.
pub fn validate_campaign_name(name: &str) -> Result<String, String> {
    pw_store::library::validate_campaign_name(name).map_err(|error| error.to_string())
}

impl HomeState {
    /// Start a new campaign: clear the form and show it.
    pub fn open_campaign_form(&mut self) {
        self.form = CampaignForm::default();
        self.path = None;
        self.form_open = true;
    }

    /// Create the campaign the form describes.
    ///
    /// The name is validated, a collision is refused, the optional folder is
    /// read *before* anything is written, and then
    /// `<first root>/<name>/maps/` is created. Images from the chosen folder
    /// are copied through the library's existing import, so the rules are
    /// the same ones an import uses: copy, never move, never overwrite.
    pub fn create_campaign(&mut self) -> Result<String, String> {
        let name = validate_campaign_name(&self.form.name)?;
        let root = self
            .library
            .roots()
            .first()
            .cloned()
            .ok_or_else(|| pw_i18n::t("home.form.error.no_folder").to_string())?;

        if self
            .index
            .campaigns
            .iter()
            .any(|campaign| campaign.name.eq_ignore_ascii_case(&name))
        {
            return Err(pw_i18n::t_args(
                "home.form.error.exists",
                &[("name", &name)],
            ));
        }

        let sources = match self.form.maps_path() {
            Some(source) => Some(collect_sources(source)?),
            None => None,
        };

        std::fs::create_dir_all(&root).map_err(|error| {
            pw_i18n::t_args(
                "home.form.error.create_failed",
                &[
                    ("path", &root.display().to_string()),
                    ("error", &error.to_string()),
                ],
            )
        })?;
        let directory = root.join(&name);
        match std::fs::symlink_metadata(&directory) {
            Ok(_) => {
                return Err(pw_i18n::t_args(
                    "home.form.error.exists_in",
                    &[("name", &name), ("root", &root.display().to_string())],
                ))
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(pw_i18n::t_args(
                    "home.form.error.inspect_failed",
                    &[
                        ("path", &directory.display().to_string()),
                        ("error", &error.to_string()),
                    ],
                ))
            }
        }
        std::fs::create_dir(&directory).map_err(|error| {
            pw_i18n::t_args(
                "home.form.error.create_failed",
                &[
                    ("path", &directory.display().to_string()),
                    ("error", &error.to_string()),
                ],
            )
        })?;
        let maps = directory.join("maps");
        if let Err(error) = std::fs::create_dir(&maps) {
            // A half-created campaign is worse than no campaign: remove the
            // directory this call made, and leave anything else alone.
            let _ = std::fs::remove_dir(&directory);
            return Err(pw_i18n::t_args(
                "home.form.error.create_failed",
                &[
                    ("path", &maps.display().to_string()),
                    ("error", &error.to_string()),
                ],
            ));
        }

        let mut message = pw_i18n::t_args(
            "home.form.created",
            &[("path", &directory.display().to_string())],
        );
        let mut first: Option<std::path::PathBuf> = None;
        if let Some(sources) = sources {
            let report = import_into_campaign(&directory, &sources);
            let total = report.outcomes.len();
            message.push_str(&pw_i18n::t_args(
                "home.form.copied",
                &[
                    ("copied", &report.copied_count().to_string()),
                    ("total", &total.to_string()),
                    (
                        "images",
                        &pw_i18n::tn("home.form.images", total as u64, &[]),
                    ),
                    ("path", &report.maps_dir.display().to_string()),
                ],
            ));
            first = report
                .copied()
                .filter_map(|outcome| outcome.destination().map(Path::to_path_buf))
                .next();
        } else {
            message.push_str(pw_i18n::t("home.form.no_maps"));
        }

        self.opened = Some(directory.clone());
        self.section = HomeSection::Maps;
        self.refresh();
        if let Some(first) = first {
            if let Some(index) = self.rows.iter().position(|row| {
                self.map(*row)
                    .is_some_and(|map| same_path(&map.path, &first))
            }) {
                self.selection = index;
            }
        }
        self.focus = if self.rows.is_empty() {
            HomeFocus::Sections
        } else {
            HomeFocus::Cards
        };
        self.notice = Some(message.clone());
        self.notice_action = None;
        self.error = None;
        self.form = CampaignForm::default();
        self.form_open = false;
        Ok(message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Screen;
    use pw_store::library::CampaignLibrary;
    use std::path::PathBuf;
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
                "planeweaver-form-{}-{name}-{stamp}",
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

    fn write_image(path: &Path) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        image::RgbaImage::from_raw(2, 2, vec![120; 16])
            .unwrap()
            .save(path)
            .unwrap();
    }

    fn home(root: &Path) -> HomeState {
        HomeState::new(CampaignLibrary::new(
            vec![root.to_path_buf()],
            root.join("thumbs"),
        ))
    }

    #[test]
    fn a_campaign_name_cannot_be_empty_or_contain_a_separator() {
        assert_eq!(validate_campaign_name("  Tomb  ").unwrap(), "Tomb");
        for bad in ["", "   ", "a/b", "a\\b", ".", ".."] {
            assert!(validate_campaign_name(bad).is_err(), "{bad:?} was accepted");
        }
    }

    #[test]
    fn a_campaign_cannot_collide_with_an_existing_one() {
        let directory = TempDir::new("collision");
        let root = directory.path().join("campaigns");
        std::fs::create_dir_all(root.join("Tomb/maps")).unwrap();
        let mut home = home(&root);

        home.open_campaign_form();
        home.form.name = "Tomb".to_string();
        let error = home.create_campaign().unwrap_err();
        assert!(error.contains("already exists"), "{error}");
        assert!(
            home.form.error.is_none(),
            "the form shows the returned error"
        );
        assert!(home.form_open, "the form stays open");

        // The collision is refused even when the name differs in case: two
        // campaigns whose headings read the same are not a useful library.
        home.form.name = "tomb".to_string();
        let error = home.create_campaign().unwrap_err();
        assert!(error.contains("already exists"), "{error}");
    }

    #[test]
    fn a_new_campaign_creates_its_maps_folder_under_the_root() {
        let directory = TempDir::new("create");
        let root = directory.path().join("campaigns");
        std::fs::create_dir_all(&root).unwrap();
        let mut home = home(&root);

        home.open_campaign_form();
        home.form.name = "Tomb".to_string();
        let message = home.create_campaign().expect("the campaign is created");

        assert!(message.contains("No maps yet"), "{message}");
        assert!(root.join("Tomb/maps").is_dir());
        assert!(!home.form_open, "success closes the form");
        let campaign = home
            .campaigns()
            .iter()
            .find(|campaign| campaign.name == "Tomb")
            .expect("the new campaign is in the list");
        assert!(campaign.maps.is_empty(), "an empty campaign is legitimate");
    }

    #[test]
    fn an_empty_campaign_is_listed_as_having_no_maps() {
        let directory = TempDir::new("empty-listed");
        let root = directory.path().join("campaigns");
        std::fs::create_dir_all(&root).unwrap();
        let mut app = crate::App::new_with_library(
            crate::Args::parse(std::iter::empty()).unwrap().unwrap(),
            CampaignLibrary::new(vec![root.clone()], root.join("thumbs")),
        );
        app.home_open_campaign_form();
        app.home_form_set_name("Quiet Tomb");
        app.home_form_create().expect("the campaign is created");

        assert_eq!(app.screen, Screen::Home);
        let home = app.home().unwrap();
        let campaign = home
            .campaigns()
            .iter()
            .find(|campaign| campaign.name == "Quiet Tomb")
            .expect("the empty campaign is listed");
        assert_eq!(campaign.maps.len(), 0);
        assert!(home.rows.is_empty(), "there is no map card for it");
        assert!(
            home.notice
                .as_deref()
                .is_some_and(|notice| notice.contains("No maps")),
            "the screen says the campaign has no maps yet"
        );
    }

    #[test]
    fn campaign_creation_copies_a_chosen_folder_with_the_import_rules() {
        let directory = TempDir::new("create-with-maps");
        let root = directory.path().join("campaigns");
        let source = directory.path().join("Cave");
        write_image(&source.join("one.png"));
        write_image(&source.join("two.png"));
        std::fs::write(source.join("notes.txt"), b"not a map").unwrap();
        std::fs::create_dir_all(&root).unwrap();
        let mut home = home(&root);

        home.open_campaign_form();
        home.form.name = "Tomb".to_string();
        home.form.maps_source = source.display().to_string();
        let message = home.create_campaign().expect("the campaign is created");

        assert!(message.contains("Copied 2 of 2"), "{message}");
        assert!(root.join("Tomb/maps/one.png").is_file());
        assert!(root.join("Tomb/maps/two.png").is_file());
        assert!(!root.join("Tomb/maps/notes.txt").exists());
        assert!(
            source.join("one.png").is_file(),
            "the source is never moved"
        );
    }
}
