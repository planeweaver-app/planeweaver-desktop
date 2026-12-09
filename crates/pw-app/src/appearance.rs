//! The appearance choices a person makes once and expects to keep: the theme,
//! the accent colour and the language.
//!
//! They are per-user, not document state, so they live in the platform's
//! config directory beside the Share preferences:
//!
//! * Linux and other Unix: `$XDG_CONFIG_HOME/planeweaver/appearance.json`,
//!   or `$HOME/.config/planeweaver/appearance.json` when that is unset.
//! * macOS: `$HOME/Library/Application Support/planeweaver/appearance.json`.
//! * Windows: `%APPDATA%\planeweaver\appearance.json`.
//!
//! `PLANEWEAVER_APPEARANCE` overrides the whole path; the tests and the
//! capture runs use it so they never touch a person's real choices.
//!
//! The file is deliberately tolerant. A build from before the accent existed
//! wrote only a theme; a build from before the language existed wrote a theme
//! and an accent. Both must load, with the fields they did not know about
//! taking their defaults, because a preference file is a convenience and a
//! bad one must never stop the application.

use std::io;
use std::path::{Path, PathBuf};

use serde_json::Value;

/// The accent colour a person picked, as eight-bit sRGB.
///
/// It is stored in the file as `#rrggbb`; the application adds no colour
/// science here, because the theme's own space is where an accent is fitted
/// for contrast. This type only knows how to survive a restart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccentColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl AccentColor {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Parse `#rrggbb`, `rrggbb`, `#rgb` or `rgb`.
    ///
    /// Anything else is `None`: a typo in a preference file leaves the theme's
    /// own accent in place rather than painting an arbitrary colour.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim().trim_start_matches('#');
        match text.len() {
            6 => {
                let value = u32::from_str_radix(text, 16).ok()?;
                Some(Self::new(
                    ((value >> 16) & 0xff) as u8,
                    ((value >> 8) & 0xff) as u8,
                    (value & 0xff) as u8,
                ))
            }
            3 => {
                let value = u16::from_str_radix(text, 16).ok()?;
                let nibble = |shift: u16| {
                    let part = ((value >> shift) & 0xf) as u8;
                    part * 17
                };
                Some(Self::new(nibble(8), nibble(4), nibble(0)))
            }
            _ => None,
        }
    }

    /// The exact lowercase form written to disk.
    pub fn to_hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
}

/// How many recently used accents the settings screen remembers.
///
/// The row wraps, so the count is also what keeps it from growing without
/// bound as a DM tries colours; eight is what the 800 px column shows on one
/// line at the 30 px swatch size.
pub const RECENT_ACCENTS_MAX: usize = 8;

/// Where the theme and accent are read from and written to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Appearance {
    /// The gpui-kit theme's registered name, so a named theme survives a
    /// restart as well as the Dark / Light pair does.
    pub theme: String,
    /// `None` means the theme's own accent, which is what a fresh install
    /// shows.
    pub accent: Option<AccentColor>,
    /// The accents last put into effect, newest first. Reset to the theme's
    /// own accent is not a colour and does not enter the list.
    pub recent_accents: Vec<AccentColor>,
    /// The chosen language tag (`en`, `es`, `zh-CN`). `None` means "follow the
    /// system locale", resolved on load; it is the state of a first run.
    pub language: Option<String>,
}

pub const DEFAULT_THEME: &str = "Default Dark";

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: DEFAULT_THEME.to_string(),
            accent: None,
            recent_accents: Vec::new(),
            language: None,
        }
    }
}

impl Appearance {
    /// Put an accent at the front of the recent list, once.
    ///
    /// Re-picking a colour moves it to the front instead of adding a second
    /// copy, and the list is capped so the row stays a row.
    pub fn remember_accent(&mut self, accent: AccentColor) {
        self.recent_accents.retain(|recent| *recent != accent);
        self.recent_accents.insert(0, accent);
        self.recent_accents.truncate(RECENT_ACCENTS_MAX);
    }
    /// The language the app should draw in: an explicit choice, else the
    /// system locale when it is one of the three, else English.
    pub fn resolved_language(&self) -> pw_i18n::Language {
        self.resolved_language_from(pw_i18n::system_language())
    }

    /// The same rule with the system locale passed in, so a test can pin
    /// "first run follows the system" without changing the process
    /// environment under other tests.
    pub fn resolved_language_from(&self, system: Option<pw_i18n::Language>) -> pw_i18n::Language {
        self.language
            .as_deref()
            .and_then(pw_i18n::Language::parse)
            .or(system)
            .unwrap_or(pw_i18n::Language::English)
    }

    /// Parse a file that may be older, newer or damaged.
    ///
    /// Unknown fields are ignored, a missing accent or language is `None`,
    /// and a theme that is not a string falls back to the default. A file
    /// from an older version therefore loads with the defaults it never
    /// wrote.
    pub fn from_json(body: &str) -> Self {
        let Ok(value) = serde_json::from_str::<Value>(body) else {
            return Self::default();
        };
        let object = value.as_object();
        let theme = object
            .and_then(|object| object.get("theme"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|theme| !theme.is_empty())
            .unwrap_or(DEFAULT_THEME)
            .to_string();
        let accent = object
            .and_then(|object| object.get("accent"))
            .and_then(Value::as_str)
            .and_then(AccentColor::parse);
        let recent_accents = object
            .and_then(|object| object.get("recent_accents"))
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .filter_map(AccentColor::parse)
                    .take(RECENT_ACCENTS_MAX)
                    .collect()
            })
            .unwrap_or_default();
        let language = object
            .and_then(|object| object.get("language"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|tag| !tag.is_empty())
            .map(str::to_string);
        Self {
            theme,
            accent,
            recent_accents,
            language,
        }
    }

    /// The exact bytes written to disk.
    pub fn to_json(&self) -> String {
        let mut object = serde_json::Map::new();
        object.insert("theme".to_string(), Value::String(self.theme.clone()));
        if let Some(accent) = self.accent {
            object.insert("accent".to_string(), Value::String(accent.to_hex()));
        }
        if !self.recent_accents.is_empty() {
            object.insert(
                "recent_accents".to_string(),
                Value::Array(
                    self.recent_accents
                        .iter()
                        .map(|accent| Value::String(accent.to_hex()))
                        .collect(),
                ),
            );
        }
        if let Some(language) = &self.language {
            object.insert("language".to_string(), Value::String(language.clone()));
        }
        let body = Value::Object(object);
        format!(
            "{}\n",
            serde_json::to_string_pretty(&body).expect("appearance is serialisable")
        )
    }
}

/// Where the appearance file belongs on this platform.
pub fn appearance_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("PLANEWEAVER_APPEARANCE") {
        return Some(PathBuf::from(path));
    }
    crate::share::preferences::config_directory()
        .map(|directory| directory.join("planeweaver").join("appearance.json"))
}

/// Read the appearance at a path. A missing or damaged file is the default.
pub fn load_appearance(path: &Path) -> Appearance {
    std::fs::read_to_string(path)
        .map(|body| Appearance::from_json(&body))
        .unwrap_or_default()
}

/// Write the appearance atomically, creating the config directory.
///
/// A half-written file would be read as the default on the next start, which
/// silently loses the choice; the temporary lives beside the real file so the
/// rename stays on the same filesystem.
pub fn save_appearance(path: &Path, appearance: &Appearance) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension(format!("json.tmp-{}", std::process::id()));
    std::fs::write(&temporary, appearance.to_json())?;
    match std::fs::rename(&temporary, path) {
        Ok(()) => Ok(()),
        Err(error) => {
            let _ = std::fs::remove_file(&temporary);
            Err(error)
        }
    }
}

impl crate::App {
    /// Persist the current theme, accent and language.
    ///
    /// Called the moment one of them changes, not on quit: a DM who picks a
    /// theme and then loses the session to a crash still has the theme.
    pub fn save_appearance(&self) -> io::Result<()> {
        match &self.appearance_path {
            Some(path) => save_appearance(path, &self.appearance),
            None => Ok(()),
        }
    }

    /// Choose a registered theme by name; returns whether it changed.
    pub fn set_theme_name(&mut self, theme: impl Into<String>) -> bool {
        let theme = theme.into();
        if self.appearance.theme == theme {
            return false;
        }
        self.appearance.theme = theme;
        true
    }

    /// Choose an accent, or `None` for the theme's own.
    ///
    /// A chosen colour is remembered for the recent row; resetting to the
    /// theme's own accent is not a colour and leaves the row alone.
    pub fn set_accent(&mut self, accent: Option<AccentColor>) -> bool {
        if self.appearance.accent == accent {
            return false;
        }
        self.appearance.accent = accent;
        if let Some(accent) = accent {
            self.appearance.remember_accent(accent);
        }
        true
    }

    /// Choose a language tag, or `None` to follow the system locale.
    pub fn set_language_tag(&mut self, language: Option<String>) -> bool {
        if self.appearance.language == language {
            return false;
        }
        self.appearance.language = language;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temporary(name: &str) -> PathBuf {
        let directory = std::env::temp_dir().join(format!(
            "planeweaver-appearance-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        directory.join("appearance.json")
    }

    #[test]
    fn the_language_follows_the_system_only_when_it_is_one_of_the_three() {
        let mut appearance = Appearance::default();
        assert_eq!(
            appearance.resolved_language_from(Some(pw_i18n::Language::Spanish)),
            pw_i18n::Language::Spanish,
            "a first run follows a Spanish system"
        );
        assert_eq!(
            appearance.resolved_language_from(Some(pw_i18n::Language::Chinese)),
            pw_i18n::Language::Chinese
        );
        assert_eq!(
            appearance.resolved_language_from(None),
            pw_i18n::Language::English,
            "a system whose language is not shipped falls back to English"
        );
        appearance.language = Some("es".to_string());
        assert_eq!(
            appearance.resolved_language_from(Some(pw_i18n::Language::Chinese)),
            pw_i18n::Language::Spanish,
            "an explicit choice wins over the system"
        );
        appearance.language = Some("fr".to_string());
        assert_eq!(
            appearance.resolved_language_from(Some(pw_i18n::Language::Chinese)),
            pw_i18n::Language::Chinese,
            "an unknown stored tag is not a guess: the system decides"
        );
    }

    #[test]
    fn a_chosen_theme_and_accent_survive_a_restart() {
        let path = temporary("restart");
        let chosen = Appearance {
            theme: "Default Light".to_string(),
            accent: Some(AccentColor::parse("#3B82F6").unwrap()),
            recent_accents: vec![AccentColor::parse("#3B82F6").unwrap()],
            language: Some("es".to_string()),
        };
        save_appearance(&path, &chosen).unwrap();

        // A restart is: read the file through the same load path the
        // application uses on start, with no in-memory state carried over.
        let restored = load_appearance(&path);
        assert_eq!(restored.theme, "Default Light");
        assert_eq!(restored.accent, Some(AccentColor::new(0x3b, 0x82, 0xf6)));
        assert_eq!(restored.accent.unwrap().to_hex(), "#3b82f6");
        assert_eq!(restored.language.as_deref(), Some("es"));
        assert_eq!(
            restored.recent_accents,
            vec![AccentColor::new(0x3b, 0x82, 0xf6)],
            "the recent row survives too"
        );
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn recent_accents_are_deduplicated_capped_and_reset_is_not_a_colour() {
        let mut appearance = Appearance::default();
        for value in 0u8..12 {
            appearance.remember_accent(AccentColor::new(value, value, value));
        }
        assert_eq!(appearance.recent_accents.len(), RECENT_ACCENTS_MAX);
        assert_eq!(
            appearance.recent_accents[0],
            AccentColor::new(11, 11, 11),
            "newest first"
        );

        appearance.remember_accent(AccentColor::new(11, 11, 11));
        assert_eq!(
            appearance.recent_accents.len(),
            RECENT_ACCENTS_MAX,
            "picking the same colour again moves it, it does not duplicate it"
        );
        assert_eq!(appearance.recent_accents[0], AccentColor::new(11, 11, 11));

        let mut app = crate::App::new(crate::Args {
            image: None,
            grid: 70,
            maps: Vec::new(),
            player_view: false,
            player_window: false,
            token_image: None,
            list_displays: false,
            capture: None,
            dump: None,
            list_extensions: None,
        });
        assert!(app.set_accent(Some(AccentColor::new(1, 2, 3))));
        assert_eq!(app.appearance.recent_accents[0], AccentColor::new(1, 2, 3));
        assert!(app.set_accent(None), "reset changes the accent");
        assert_eq!(
            app.appearance.recent_accents[0],
            AccentColor::new(1, 2, 3),
            "reset to the theme's accent does not enter the recent row"
        );
        assert!(
            !app.set_accent(None),
            "reset is a no-op when the theme's accent is already in use"
        );
    }

    #[test]
    fn a_config_written_before_the_accent_existed_loads_with_the_default() {
        let path = temporary("older");
        // The older writer knew a theme and nothing else.
        std::fs::write(&path, "{\"theme\":\"Default Light\"}\n").unwrap();
        let restored = load_appearance(&path);
        assert_eq!(restored.theme, "Default Light");
        assert_eq!(restored.accent, None, "an absent accent is the theme's own");
        assert_eq!(
            restored.language, None,
            "an absent language follows the system"
        );

        // Even a file from before the theme field existed is not fatal.
        std::fs::write(&path, "{}\n").unwrap();
        assert_eq!(load_appearance(&path), Appearance::default());
        std::fs::write(&path, "not json at all").unwrap();
        assert_eq!(load_appearance(&path), Appearance::default());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn an_unreadable_accent_is_ignored_rather_than_painted() {
        for body in [
            r#"{"accent":"chartreuse"}"#,
            r##"{"accent":"#12345"}"##,
            r#"{"accent":42}"#,
            r#"{"accent":""}"#,
        ] {
            let parsed = Appearance::from_json(body);
            assert_eq!(parsed.accent, None, "{body}");
        }
        assert_eq!(
            Appearance::from_json(r##"{"accent":"#f80"}"##).accent,
            Some(AccentColor::new(0xff, 0x88, 0x00))
        );
    }

    #[test]
    fn the_file_is_readable_json_with_the_accent_as_hex() {
        let text = Appearance {
            theme: "Default Dark".to_string(),
            accent: Some(AccentColor::new(0x10, 0xb9, 0x81)),
            recent_accents: vec![AccentColor::new(0x10, 0xb9, 0x81)],
            language: None,
        }
        .to_json();
        assert!(text.contains("\"theme\": \"Default Dark\""));
        assert!(text.contains("\"accent\": \"#10b981\""));
        assert!(!text.contains("language"));
        assert!(text.ends_with('\n'));
        assert_eq!(
            Appearance::from_json(&text).accent,
            Some(AccentColor::new(0x10, 0xb9, 0x81))
        );
    }
}
