//! The Share panel's small, per-user preferences file.
//!
//! It lives in the platform's config directory so it survives a restart and
//! belongs to the person, not to a map: the tab a DM last used is not
//! document state and must never be written into a map or its session.
//!
//! * Linux and other Unix: `$XDG_CONFIG_HOME/planeweaver/preferences.json`,
//!   or `$HOME/.config/planeweaver/preferences.json` when that is unset.
//! * macOS: `$HOME/Library/Application Support/planeweaver/preferences.json`.
//! * Windows: `%APPDATA%\planeweaver\preferences.json`.
//!
//! `PLANEWEAVER_PREFERENCES` overrides the whole path; the tests use it.

use std::io;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::ShareTab;

/// What is remembered between runs.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SharePreferences {
    /// The tab last used.
    pub tab: ShareTab,
    /// Addresses that have connected before, most recent first.
    pub recent_addresses: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
struct Wire {
    #[serde(default)]
    tab: Option<String>,
    #[serde(default)]
    recent_addresses: Option<Vec<String>>,
}

impl SharePreferences {
    /// Parse a file that may be older, newer or damaged.
    ///
    /// A preferences file is a convenience: a bad one must not stop the
    /// application, so anything unreadable falls back to the defaults.
    pub fn from_json(body: &str) -> Self {
        let Ok(wire) = serde_json::from_str::<Wire>(body) else {
            return Self::default();
        };
        let tab = match wire.tab.as_deref() {
            Some("chromecast") => ShareTab::Chromecast,
            _ => ShareTab::Screen,
        };
        let recent_addresses = wire
            .recent_addresses
            .unwrap_or_default()
            .into_iter()
            .map(|address| address.trim().to_string())
            .filter(|address| !address.is_empty())
            .collect();
        Self {
            tab,
            recent_addresses,
        }
    }

    /// The exact bytes written to disk.
    pub fn to_json(&self) -> String {
        let tab = match self.tab {
            ShareTab::Screen => "screen",
            ShareTab::Chromecast => "chromecast",
        };
        let body = serde_json::json!({
            "tab": tab,
            "recent_addresses": self.recent_addresses,
        });
        format!(
            "{}\n",
            serde_json::to_string_pretty(&body).expect("preferences are serialisable")
        )
    }
}

/// Where the preferences file belongs on this platform.
pub fn preferences_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("PLANEWEAVER_PREFERENCES") {
        return Some(PathBuf::from(path));
    }
    config_directory().map(|directory| directory.join("planeweaver").join("preferences.json"))
}

#[cfg(windows)]
pub fn config_directory() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(PathBuf::from).or_else(|| {
        std::env::var_os("USERPROFILE")
            .map(|home| PathBuf::from(home).join("AppData").join("Roaming"))
    })
}

#[cfg(target_os = "macos")]
pub fn config_directory() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|home| {
        PathBuf::from(home)
            .join("Library")
            .join("Application Support")
    })
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn config_directory() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
}

#[cfg(not(any(windows, unix)))]
pub fn config_directory() -> Option<PathBuf> {
    None
}

/// Read the preferences at a path. A missing or damaged file is the default.
pub fn load_preferences(path: &Path) -> SharePreferences {
    std::fs::read_to_string(path)
        .map(|body| SharePreferences::from_json(&body))
        .unwrap_or_default()
}

/// Write the preferences atomically, creating the config directory.
///
/// A half-written file is not a preference; the temporary lives beside the
/// real one so the rename stays on the same filesystem.
pub fn save_preferences(path: &Path, preferences: &SharePreferences) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension(format!("json.tmp-{}", std::process::id()));
    std::fs::write(&temporary, preferences.to_json())?;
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

    fn temporary(name: &str) -> PathBuf {
        let directory = std::env::temp_dir().join(format!(
            "planeweaver-share-preferences-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        directory.join("preferences.json")
    }

    #[test]
    fn the_tab_survives_a_restart() {
        // A restart is: write the file, drop the value, read it back.
        let path = temporary("restart");
        let preferences = SharePreferences {
            tab: ShareTab::Chromecast,
            recent_addresses: vec!["192.168.1.51".to_string()],
        };
        save_preferences(&path, &preferences).unwrap();
        let restored = load_preferences(&path);
        assert_eq!(restored.tab, ShareTab::Chromecast);
        assert_eq!(restored.recent_addresses, preferences.recent_addresses);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_damaged_or_missing_file_falls_back_to_defaults() {
        let path = temporary("damaged");
        assert_eq!(load_preferences(&path), SharePreferences::default());
        std::fs::write(&path, "not json").unwrap();
        assert_eq!(load_preferences(&path), SharePreferences::default());
        std::fs::write(
            &path,
            r#"{"tab":"nonsense","recent_addresses":[" 1.2.3.4 ",""]}"#,
        )
        .unwrap();
        let parsed = load_preferences(&path);
        assert_eq!(parsed.tab, ShareTab::Screen);
        assert_eq!(parsed.recent_addresses, vec!["1.2.3.4".to_string()]);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn the_file_is_readable_json_with_the_tab_as_a_word() {
        let text = SharePreferences {
            tab: ShareTab::Chromecast,
            recent_addresses: vec![],
        }
        .to_json();
        assert!(text.contains("\"chromecast\""));
        assert!(text.ends_with('\n'));
        assert_eq!(SharePreferences::from_json(&text).tab, ShareTab::Chromecast);
    }
}
