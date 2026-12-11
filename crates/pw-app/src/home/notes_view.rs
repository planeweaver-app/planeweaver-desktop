//! The Notes tab's preferences: a list of rows or a grid of cards, and how a
//! note opens.
//!
//! Both are preferences, not campaign state: a person who prefers the grid
//! wants it for every campaign, and losing the file must never lose a note.
//! They live together beside the other preferences, in one file:
//!
//! * Linux and other Unix: `$XDG_CONFIG_HOME/planeweaver/notes.json`, or
//!   `$HOME/.config/planeweaver/notes.json` when that is unset.
//! * macOS: `$HOME/Library/Application Support/planeweaver/notes.json`.
//! * Windows: `%APPDATA%\planeweaver\notes.json`.
//!
//! `PLANEWEAVER_NOTES_VIEW` overrides the whole path, so tests and capture
//! runs never touch a person's real choice.
//!
//! The file is deliberately tolerant. A missing or damaged file is the list
//! with one click, which is what every build before them showed; a value this
//! build does not know is ignored for the same reason.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The environment variable that overrides the preference's path.
pub const NOTES_VIEW_ENV: &str = "PLANEWEAVER_NOTES_VIEW";

/// How the Notes tab lays its notes out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NoteView {
    /// One row per note, the shape the tab has always had.
    #[default]
    List,
    /// Preview cards, three or four to a row.
    Grid,
}

impl NoteView {
    /// The value written to the preference file.
    pub fn tag(self) -> &'static str {
        match self {
            Self::List => "list",
            Self::Grid => "grid",
        }
    }

    /// Parse the stored value; anything unknown is the list.
    pub fn parse(tag: &str) -> Self {
        match tag.trim().to_ascii_lowercase().as_str() {
            "grid" => Self::Grid,
            _ => Self::List,
        }
    }

    /// The other view.
    pub fn toggled(self) -> Self {
        match self {
            Self::List => Self::Grid,
            Self::Grid => Self::List,
        }
    }
}

/// How many presses a note row takes to open.
///
/// A file manager opens on one click; a person who keeps notes as reference
/// while browsing may set the second press, and the row then selects with the
/// first click the way a desktop's file manager does. Sound and keyboard
/// operation are unaffected: Enter always opens the highlighted note.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NoteOpen {
    /// One click selects the row and opens the note.
    #[default]
    Single,
    /// One click selects; a second click on the row opens the note.
    Double,
}

impl NoteOpen {
    /// The value written to the preference file.
    pub fn tag(self) -> &'static str {
        match self {
            Self::Single => "single",
            Self::Double => "double",
        }
    }

    /// Parse the stored value; anything unknown is one click.
    pub fn parse(tag: &str) -> Self {
        match tag.trim().to_ascii_lowercase().as_str() {
            "double" => Self::Double,
            _ => Self::Single,
        }
    }

    /// Whether a row with this many presses opens the note.
    ///
    /// `presses` is the frame's click count: one for a press, two for the
    /// second press of a double click.
    pub fn opens_on(self, presses: usize) -> bool {
        match self {
            Self::Single => presses >= 1,
            Self::Double => presses >= 2,
        }
    }
}

/// The Notes tab's stored preferences.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NotePreferences {
    pub view: NoteView,
    pub open: NoteOpen,
}

/// The preference file's shape.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct NotesPreference {
    #[serde(default = "version")]
    version: u32,
    #[serde(default)]
    view: NoteView,
    /// Absent from a file an older build wrote: that build opened on one
    /// click, so one click is what it meant.
    #[serde(default)]
    open: NoteOpen,
}

fn version() -> u32 {
    2
}

/// Where the Notes tab's preferences are remembered.
pub fn notes_view_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os(NOTES_VIEW_ENV) {
        return Some(PathBuf::from(path));
    }
    crate::share::preferences::config_directory()
        .map(|directory| directory.join("planeweaver").join("notes.json"))
}

/// Read the preferences at a path. A missing or damaged file is the list and
/// one click.
///
/// Each field is read on its own: an unknown view does not also throw away
/// the click choice stored beside it, and a field this build cannot use
/// falls back to what every build before it meant.
pub fn load(path: &Path) -> NotePreferences {
    let Ok(body) = std::fs::read_to_string(path) else {
        return NotePreferences::default();
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&body) else {
        return NotePreferences::default();
    };
    let field = |name: &str| value.get(name).cloned();
    NotePreferences {
        view: field("view")
            .and_then(|value| serde_json::from_value::<NoteView>(value).ok())
            .unwrap_or_default(),
        open: field("open")
            .and_then(|value| serde_json::from_value::<NoteOpen>(value).ok())
            .unwrap_or_default(),
    }
}

/// Write the preferences atomically, creating the config directory.
///
/// A half-written file would be read as the list on the next start; the
/// temporary lives beside the real file so the rename stays on one
/// filesystem.
pub fn save(path: &Path, preferences: NotePreferences) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let body = serde_json::to_string_pretty(&NotesPreference {
        version: 2,
        view: preferences.view,
        open: preferences.open,
    })
    .map_err(io::Error::other)?;
    let temporary = path.with_extension(format!("json.tmp-{}", std::process::id()));
    std::fs::write(&temporary, format!("{body}\n"))?;
    match std::fs::rename(&temporary, path) {
        Ok(()) => Ok(()),
        Err(error) => {
            let _ = std::fs::remove_file(&temporary);
            Err(error)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let directory = std::env::temp_dir().join(format!(
            "planeweaver-notes-view-{}-{name}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&directory).unwrap();
        directory.join("notes.json")
    }

    #[test]
    fn a_missing_damaged_or_unknown_file_is_the_list_and_one_click() {
        let path = scratch("missing");
        assert_eq!(
            load(&path),
            NotePreferences::default(),
            "a missing file is the list, opened on one click"
        );
        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(
            load(&path).view,
            NoteView::List,
            "a damaged file is the list"
        );
        assert_eq!(load(&path).open, NoteOpen::Single);
        std::fs::write(&path, r#"{"version":1,"view":"carousel"}"#).unwrap();
        assert_eq!(
            load(&path).view,
            NoteView::List,
            "an unknown value is the list"
        );
        assert_eq!(
            load(&path).open,
            NoteOpen::Single,
            "a file from a build before the choice meant one click"
        );
        std::fs::write(&path, r#"{"version":2,"view":"grid","open":"triple"}"#).unwrap();
        assert_eq!(load(&path).view, NoteView::Grid);
        assert_eq!(load(&path).open, NoteOpen::Single, "an unknown open value");

        save(
            &path,
            NotePreferences {
                view: NoteView::Grid,
                open: NoteOpen::Double,
            },
        )
        .unwrap();
        assert_eq!(
            load(&path),
            NotePreferences {
                view: NoteView::Grid,
                open: NoteOpen::Double,
            }
        );
        let body = std::fs::read_to_string(&path).unwrap();
        assert!(body.contains("\"view\": \"grid\""));
        assert!(body.contains("\"open\": \"double\""));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn the_toggle_goes_both_ways() {
        assert_eq!(NoteView::List.toggled(), NoteView::Grid);
        assert_eq!(NoteView::Grid.toggled(), NoteView::List);
        assert_eq!(NoteView::parse("GRID"), NoteView::Grid);
        assert_eq!(NoteView::parse(""), NoteView::List);
    }

    #[test]
    fn the_click_choice_says_which_presses_open_a_note() {
        assert!(NoteOpen::Single.opens_on(1), "one click opens by default");
        assert!(NoteOpen::Single.opens_on(2));
        assert!(
            !NoteOpen::Double.opens_on(1),
            "the double-click choice selects on the first click"
        );
        assert!(NoteOpen::Double.opens_on(2));
        assert_eq!(NoteOpen::parse("DOUBLE"), NoteOpen::Double);
        assert_eq!(NoteOpen::parse(""), NoteOpen::Single);
        assert_eq!(NoteOpen::Single.tag(), "single");
        assert_eq!(NoteOpen::Double.tag(), "double");
    }
}
