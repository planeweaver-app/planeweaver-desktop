//! Writing a compositor's window rule: the confirmed, atomic part.
//!
//! The text itself is `pw_app`'s; this module finds the person's config,
//! writes a copy of it beside the original, and replaces only the marked
//! block. It never changes an output's mode, scale, transform or position,
//! because the edit it writes contains none of those settings and the rest
//! of the file is copied byte for byte.

use super::*;
use std::path::{Path, PathBuf};

use pw_app::share::{apply_rule, RuleError, RuleStyle};

/// Where a compositor keeps its config, or where we looked for it.
pub(crate) enum ConfigLookup {
    Found(PathBuf),
    Missing { looked: Vec<PathBuf> },
}

impl ConfigLookup {
    /// A sentence for the panel when the file is not there.
    pub(crate) fn missing_sentence(looked: &[PathBuf]) -> String {
        if looked.is_empty() {
            pw_i18n::t("share_rule.no_config_dir").to_string()
        } else {
            let paths = looked
                .iter()
                .map(|path| path.display().to_string())
                .collect::<Vec<_>>()
                .join(", ");
            pw_i18n::t_args("share_rule.config_missing", &[("paths", &paths)])
        }
    }
}

/// Find the config file for this compositor.
///
/// An explicit environment override exists for unusual layouts and for the
/// tests; otherwise it is the platform config dir plus the compositor's own
/// relative path.
pub(crate) fn config_lookup(style: RuleStyle) -> ConfigLookup {
    let mut looked = Vec::new();
    if let Some(path) = config_override(style) {
        looked.push(path.clone());
        if path.is_file() {
            return ConfigLookup::Found(path);
        }
    }
    if let Some(base) = pw_app::share::preferences::config_directory() {
        let path = base.join(style.config_relative_path());
        looked.push(path.clone());
        if path.is_file() {
            return ConfigLookup::Found(path);
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        let path = PathBuf::from(home)
            .join(".config")
            .join(style.config_relative_path());
        if !looked.iter().any(|seen| seen == &path) {
            looked.push(path.clone());
            if path.is_file() {
                return ConfigLookup::Found(path);
            }
        }
    }
    ConfigLookup::Missing { looked }
}

fn config_override(style: RuleStyle) -> Option<PathBuf> {
    let variable = match style {
        RuleStyle::Niri => "PLANEWEAVER_NIRI_CONFIG",
        RuleStyle::Hyprland => "PLANEWEAVER_HYPRLAND_CONFIG",
    };
    std::env::var_os(variable).map(PathBuf::from)
}

/// What a successful write did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RuleWrite {
    pub(crate) path: PathBuf,
    pub(crate) backup: PathBuf,
    pub(crate) replaced: bool,
}

/// The exact text a confirmation would write.
pub(crate) fn preview(style: RuleStyle, output: &str) -> Result<String, String> {
    pw_app::share::rule_block(style, output).map_err(|error| error.to_string())
}

/// Replace the marked block in the config, atomically, after a backup.
///
/// The original is copied to `<config>.planeweaver.bak` before anything is
/// replaced. The new text goes to a temporary file in the same directory and
/// is renamed over the original, so a crash leaves either the old file or the
/// complete new one, never half of each.
pub(crate) fn write_rule(style: RuleStyle, path: &Path, output: &str) -> Result<RuleWrite, String> {
    let original = std::fs::read_to_string(path).map_err(|error| {
        pw_i18n::t_args(
            "share_rule.read_failed",
            &[
                ("path", &path.display().to_string()),
                ("error", &error.to_string()),
            ],
        )
    })?;
    let edit =
        apply_rule(&original, style, output).map_err(|error: RuleError| error.to_string())?;
    if edit.text == original {
        // Pressing the same rule twice changes nothing on disk.
        return Ok(RuleWrite {
            path: path.to_path_buf(),
            backup: backup_path(path),
            replaced: edit.replaced,
        });
    }

    let backup = backup_path(path);
    std::fs::write(&backup, original.as_bytes()).map_err(|error| {
        pw_i18n::t_args(
            "share_rule.backup_failed",
            &[
                ("path", &backup.display().to_string()),
                ("error", &error.to_string()),
            ],
        )
    })?;

    let directory = path.parent().unwrap_or_else(|| Path::new("."));
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| "config".to_string());
    let temporary = directory.join(format!(
        ".{file_name}.planeweaver.tmp-{}",
        std::process::id()
    ));
    let write = std::fs::write(&temporary, edit.text.as_bytes()).and_then(|()| {
        // Keep the person's permissions; a config is not a new kind of file.
        if let Ok(metadata) = std::fs::metadata(path) {
            let _ = std::fs::set_permissions(&temporary, metadata.permissions());
        }
        std::fs::rename(&temporary, path)
    });
    if let Err(error) = write {
        let _ = std::fs::remove_file(&temporary);
        return Err(pw_i18n::t_args(
            "share_rule.write_failed",
            &[
                ("path", &path.display().to_string()),
                ("error", &error.to_string()),
            ],
        ));
    }
    Ok(RuleWrite {
        path: path.to_path_buf(),
        backup,
        replaced: edit.replaced,
    })
}

fn backup_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".planeweaver.bak");
    PathBuf::from(name)
}

#[cfg(test)]
mod tests {
    use super::{write_rule, ConfigLookup, RuleStyle};
    use pw_app::share::rule::{RULE_END, RULE_START};
    use std::path::PathBuf;

    fn temporary(name: &str) -> PathBuf {
        let directory = std::env::temp_dir().join(format!(
            "planeweaver-share-rule-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        directory.join("config.kdl")
    }

    const CONFIG: &str = "\
input {
    keyboard { layout \"us\" }
}

// The maintainer's own output settings; never touched.
output \"DP-3\" {
    mode \"2560x1440@164.958\"
    scale 1.0
    transform \"normal\"
}

window-rule { match app-id=\"firefox\"; open-on-output \"DP-3\"; }
";

    #[test]
    fn a_confirmed_write_replaces_only_the_block_and_keeps_a_backup() {
        let path = temporary("write");
        std::fs::write(&path, CONFIG).unwrap();

        let first = write_rule(RuleStyle::Niri, &path, "HDMI-A-1").unwrap();
        assert!(!first.replaced);
        let backup = std::fs::read_to_string(&first.backup).unwrap();
        assert_eq!(backup, CONFIG, "the backup is the original byte for byte");

        let after = std::fs::read_to_string(&path).unwrap();
        assert!(after.starts_with(CONFIG), "every original line is kept");
        assert_eq!(after.matches(RULE_START).count(), 1);
        assert_eq!(after.matches(RULE_END).count(), 1);
        assert!(after.contains("open-on-output \"HDMI-A-1\""));
        // The output's own settings are exactly as they were.
        assert!(after.contains("mode \"2560x1440@164.958\""));
        assert!(after.contains("scale 1.0"));
        assert!(after.contains("transform \"normal\""));

        // Pressing again is idempotent: same bytes, one block.
        let second = write_rule(RuleStyle::Niri, &path, "HDMI-A-1").unwrap();
        assert!(second.replaced);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), after);
        assert_eq!(after.matches(RULE_START).count(), 1);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_half_written_block_is_refused_and_the_file_is_untouched() {
        let path = temporary("half");
        let half = format!("{CONFIG}\n{RULE_START}\n");
        std::fs::write(&path, &half).unwrap();
        let error = write_rule(RuleStyle::Niri, &path, "HDMI-A-1").unwrap_err();
        assert!(error.contains("marker"), "{error}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), half);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn the_missing_config_sentence_names_where_it_looked() {
        let looked = vec![
            PathBuf::from("/home/x/.config/niri/config.kdl"),
            PathBuf::from("/etc/niri/config.kdl"),
        ];
        let sentence = ConfigLookup::missing_sentence(&looked);
        assert!(sentence.contains("~") || sentence.contains("/home/x"));
        assert!(sentence.contains("/etc/niri/config.kdl"));
    }
}
