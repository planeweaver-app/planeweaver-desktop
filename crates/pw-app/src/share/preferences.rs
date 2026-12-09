//! The Share picker's small, per-user preferences file.
//!
//! It lives in the platform's config directory so it survives a restart and
//! belongs to the person, not to a map: the destination a DM used last is not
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

use super::{CastKind, CastTarget, ScreenTarget, ShareDestination};

/// What is remembered between runs.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SharePreferences {
    /// The destination last used: a screen or a receiver.
    pub last_destination: Option<ShareDestination>,
    /// Addresses that have connected before, most recent first.
    pub recent_addresses: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
struct Wire {
    #[serde(default)]
    last_destination: Option<WireDestination>,
    #[serde(default)]
    recent_addresses: Option<Vec<String>>,
    /// The tab an older build wrote. It is read and ignored, so a file from
    /// before the picker keeps its remembered addresses instead of being
    /// thrown away.
    #[serde(default)]
    #[allow(dead_code)]
    tab: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum WireDestination {
    Screen {
        id: String,
        label: String,
    },
    Cast {
        name: String,
        address: String,
        protocol: String,
    },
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
        let last_destination = wire
            .last_destination
            .and_then(|destination| match destination {
                WireDestination::Screen { id, label } => {
                    let id = id.trim().to_string();
                    if id.is_empty() {
                        return None;
                    }
                    let label = label.trim();
                    let label = if label.is_empty() {
                        id.clone()
                    } else {
                        label.to_string()
                    };
                    Some(ShareDestination::Screen(ScreenTarget::new(id, label)))
                }
                WireDestination::Cast {
                    name,
                    address,
                    protocol,
                } => {
                    let address = address.trim().to_string();
                    if address.is_empty() {
                        return None;
                    }
                    let name = name.trim();
                    let name = if name.is_empty() {
                        address.clone()
                    } else {
                        name.to_string()
                    };
                    let kind = match protocol.trim().to_ascii_lowercase().as_str() {
                        "airplay" => CastKind::AirPlay,
                        _ => CastKind::Cast,
                    };
                    Some(ShareDestination::Cast(CastTarget::new(name, address, kind)))
                }
            });
        let recent_addresses = wire
            .recent_addresses
            .unwrap_or_default()
            .into_iter()
            .map(|address| address.trim().to_string())
            .filter(|address| !address.is_empty())
            .collect();
        Self {
            last_destination,
            recent_addresses,
        }
    }

    /// The exact bytes written to disk.
    pub fn to_json(&self) -> String {
        let last_destination =
            self.last_destination
                .as_ref()
                .map(|destination| match destination {
                    ShareDestination::Screen(screen) => serde_json::json!({
                        "type": "screen",
                        "id": screen.id,
                        "label": screen.label,
                    }),
                    ShareDestination::Cast(target) => serde_json::json!({
                        "type": "cast",
                        "name": target.name,
                        "address": target.address,
                        "protocol": match target.kind {
                            CastKind::Cast => "cast",
                            CastKind::AirPlay => "airplay",
                        },
                    }),
                });
        let body = serde_json::json!({
            "last_destination": last_destination,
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
    fn the_last_destination_survives_a_restart() {
        // A restart is: write the file, drop the value, read it back.
        let path = temporary("restart");
        let preferences = SharePreferences {
            last_destination: Some(ShareDestination::Cast(CastTarget::new(
                "Smart Projector",
                "192.168.1.51",
                CastKind::Cast,
            ))),
            recent_addresses: vec!["192.168.1.51".to_string()],
        };
        save_preferences(&path, &preferences).unwrap();
        let restored = load_preferences(&path);
        assert_eq!(restored, preferences);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_remembered_screen_keeps_its_id_and_label() {
        let path = temporary("screen");
        let preferences = SharePreferences {
            last_destination: Some(ShareDestination::Screen(ScreenTarget::new("DP-3", "DP-3"))),
            recent_addresses: Vec::new(),
        };
        save_preferences(&path, &preferences).unwrap();
        assert_eq!(load_preferences(&path), preferences);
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
            r#"{"last_destination":{"type":"screen","id":"  ","label":"x"},"recent_addresses":[" 1.2.3.4 ",""]}"#,
        )
        .unwrap();
        let parsed = load_preferences(&path);
        assert_eq!(parsed.last_destination, None);
        assert_eq!(parsed.recent_addresses, vec!["1.2.3.4".to_string()]);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn an_older_file_keeps_its_addresses_and_ignores_its_tab() {
        let path = temporary("older");
        std::fs::write(
            &path,
            r#"{"tab":"chromecast","recent_addresses":["192.168.1.51"]}"#,
        )
        .unwrap();
        let parsed = load_preferences(&path);
        assert_eq!(parsed.last_destination, None);
        assert_eq!(parsed.recent_addresses, vec!["192.168.1.51".to_string()]);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn the_file_is_readable_json_with_a_named_destination() {
        let text = SharePreferences {
            last_destination: Some(ShareDestination::Cast(CastTarget::new(
                "Salón",
                "192.168.1.12",
                CastKind::Cast,
            ))),
            recent_addresses: vec![],
        }
        .to_json();
        assert!(text.contains("\"last_destination\""));
        assert!(text.contains("\"type\": \"cast\""));
        assert!(text.ends_with('\n'));
        assert_eq!(
            SharePreferences::from_json(&text).last_destination,
            Some(ShareDestination::Cast(CastTarget::new(
                "Salón",
                "192.168.1.12",
                CastKind::Cast
            )))
        );
    }
}
