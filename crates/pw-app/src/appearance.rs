//! The appearance choices a person makes once and expects to keep: the theme,
//! the accent colour, the language and whether the bottom strip of panel
//! buttons carries its labels.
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
//!
//! The accent is stored as a *choice*, not as the colour it happened to
//! resolve to. `theme` means "wear the theme's own accent", which is what a
//! fresh install shows and what makes the accent follow a theme change;
//! `custom` keeps the colour the person picked, fitted to whatever theme is
//! in front of it. An older file wrote only `"accent": "#rrggbb"`, which can
//! only mean a custom colour.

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

/// Where the accent comes from: the theme, or a colour the person picked.
///
/// The distinction is the choice, not the colour it resolves to today. A
/// theme's own accent moves when the theme does; a custom one stays exactly
/// as chosen (fitted for contrast on each theme) until the person picks
/// another or resets to the theme's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AccentChoice {
    /// The theme's own primary, which follows every theme change.
    #[default]
    Theme,
    /// A colour the person chose.
    Custom(AccentColor),
}

impl AccentChoice {
    /// The chosen colour, or `None` when the theme's own accent is in use.
    pub fn custom(self) -> Option<AccentColor> {
        match self {
            Self::Theme => None,
            Self::Custom(accent) => Some(accent),
        }
    }

    /// Whether the accent follows the theme rather than a picked colour.
    pub fn is_theme(self) -> bool {
        matches!(self, Self::Theme)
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
    /// Whether the accent is the theme's own or a picked colour.
    pub accent: AccentChoice,
    /// The accents last put into effect, newest first. Reset to the theme's
    /// own accent is not a colour and does not enter the list.
    pub recent_accents: Vec<AccentColor>,
    /// The chosen language tag (`en`, `es`, `zh-CN`). `None` means "follow the
    /// system locale", resolved on load; it is the state of a first run.
    pub language: Option<String>,
    /// Whether the bottom strip of panel buttons asks for its labels.
    ///
    /// The request, not the drawn state: the strip still falls back to icons
    /// when the window cannot hold the words beside the centred view switch.
    /// Compact is the default, so an absent key means compact and the file
    /// an older build wrote keeps its shape until the DM asks for labels.
    pub nav_expanded: bool,
}

pub const DEFAULT_THEME: &str = "Default Dark";

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: DEFAULT_THEME.to_string(),
            accent: AccentChoice::Theme,
            recent_accents: Vec::new(),
            language: None,
            nav_expanded: false,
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

    /// The picked colour, or `None` while the theme's own accent is in use.
    pub fn accent_color(&self) -> Option<AccentColor> {
        self.accent.custom()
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
    /// Unknown fields are ignored, a missing accent or language is the
    /// default, and a theme that is not a string falls back to the default. A
    /// file from an older version therefore loads with the defaults it never
    /// wrote. An `accent` string is the old writer's custom colour; an
    /// `accent` object says which choice it is; anything else is the theme's
    /// own.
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
            .and_then(parse_accent)
            .unwrap_or(AccentChoice::Theme);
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
        // The strip's request is written only when the DM asked for labels, so
        // a missing key (or any value this build does not know) is compact.
        let nav_expanded = object
            .and_then(|object| object.get("navigation"))
            .and_then(Value::as_str)
            .map(str::trim)
            .is_some_and(|layout| layout.eq_ignore_ascii_case("expanded"));
        Self {
            theme,
            accent,
            recent_accents,
            language,
            nav_expanded,
        }
    }

    /// The exact bytes written to disk.
    pub fn to_json(&self) -> String {
        let mut object = serde_json::Map::new();
        object.insert("theme".to_string(), Value::String(self.theme.clone()));
        object.insert("accent".to_string(), accent_to_json(self.accent));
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
        // Compact is the default and stays absent, exactly as `language`
        // stays absent while it follows the system: a choice that needs no
        // override does not rewrite the rest of the DM's file.
        if self.nav_expanded {
            object.insert(
                "navigation".to_string(),
                Value::String("expanded".to_string()),
            );
        }
        let body = Value::Object(object);
        format!(
            "{}\n",
            serde_json::to_string_pretty(&body).expect("appearance is serialisable")
        )
    }
}

/// The stored form of the accent choice.
///
/// An object rather than a bare string, because the hex alone cannot say
/// whether it was a pick or the theme's own accent at the time.
fn accent_to_json(choice: AccentChoice) -> Value {
    let mut object = serde_json::Map::new();
    match choice {
        AccentChoice::Theme => {
            object.insert("mode".to_string(), Value::String("theme".to_string()));
        }
        AccentChoice::Custom(accent) => {
            object.insert("mode".to_string(), Value::String("custom".to_string()));
            object.insert("hex".to_string(), Value::String(accent.to_hex()));
        }
    }
    Value::Object(object)
}

/// Read either form: the object this writer writes, or the old bare hex.
fn parse_accent(value: &Value) -> Option<AccentChoice> {
    if let Some(text) = value.as_str() {
        // The writer before the choice existed stored only the colour it
        // resolved, so the only honest reading is "a custom colour".
        return AccentColor::parse(text).map(AccentChoice::Custom);
    }
    let object = value.as_object()?;
    let mode = object.get("mode")?.as_str()?.trim();
    if mode.eq_ignore_ascii_case("custom") {
        object
            .get("hex")
            .and_then(Value::as_str)
            .and_then(AccentColor::parse)
            .map(AccentChoice::Custom)
    } else if mode.eq_ignore_ascii_case("theme") {
        Some(AccentChoice::Theme)
    } else {
        None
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
    /// Persist the current theme, accent, language and strip layout.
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
        self.set_accent_choice(match accent {
            Some(accent) => AccentChoice::Custom(accent),
            None => AccentChoice::Theme,
        })
    }

    /// Choose where the accent comes from: the theme, or a picked colour.
    ///
    /// The choice is what is stored, so "the theme's own" survives a restart
    /// as itself and keeps following theme changes instead of freezing the
    /// colour it resolved to once.
    pub fn set_accent_choice(&mut self, choice: AccentChoice) -> bool {
        if self.appearance.accent == choice {
            return false;
        }
        self.appearance.accent = choice;
        if let AccentChoice::Custom(accent) = choice {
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

    /// Ask the bottom strip of panel buttons for its labels, or for icons.
    ///
    /// This is the request the DM made, not the state the strip draws: the
    /// width rule still folds the labels away when they cannot fit beside the
    /// centred view switch. The persistence path is the appearance file, so
    /// the caller saves right after this returns true.
    pub fn set_nav_expanded(&mut self, expanded: bool) -> bool {
        if self.appearance.nav_expanded == expanded {
            return false;
        }
        self.appearance.nav_expanded = expanded;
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
            accent: AccentChoice::Custom(AccentColor::parse("#3B82F6").unwrap()),
            recent_accents: vec![AccentColor::parse("#3B82F6").unwrap()],
            language: Some("es".to_string()),
            nav_expanded: true,
        };
        save_appearance(&path, &chosen).unwrap();

        // A restart is: read the file through the same load path the
        // application uses on start, with no in-memory state carried over.
        let restored = load_appearance(&path);
        assert_eq!(restored.theme, "Default Light");
        assert_eq!(
            restored.accent,
            AccentChoice::Custom(AccentColor::new(0x3b, 0x82, 0xf6)),
            "the custom choice survives, not just the colour"
        );
        assert_eq!(restored.language.as_deref(), Some("es"));
        assert!(
            restored.nav_expanded,
            "the strip's request for labels survives a restart"
        );
        assert_eq!(
            restored.recent_accents,
            vec![AccentColor::new(0x3b, 0x82, 0xf6)],
            "the recent row survives too"
        );
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn the_strip_starts_compact_and_a_labels_choice_survives_a_restart() {
        let path = temporary("navigation");
        // A profile from before the strip had a choice: theme, accent and
        // language only. It starts compact and keeps everything it wrote.
        std::fs::write(
            &path,
            "{\"theme\":\"Default Light\",\"accent\":{\"mode\":\"theme\"},\"language\":\"es\"}\n",
        )
        .unwrap();
        let restored = load_appearance(&path);
        assert!(!restored.nav_expanded, "an old profile starts compact");
        assert_eq!(restored.theme, "Default Light");
        assert_eq!(restored.language.as_deref(), Some("es"));

        // The DM asks for labels: the request is written as its own key and
        // read back through the same load path a restart uses.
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
        app.appearance = restored;
        assert!(!app.set_nav_expanded(false), "compact is already the state");
        assert!(app.set_nav_expanded(true));
        save_appearance(&path, &app.appearance).unwrap();
        let labelled = load_appearance(&path);
        assert!(labelled.nav_expanded);
        assert_eq!(
            labelled.theme, "Default Light",
            "the strip's choice does not disturb the theme beside it"
        );

        // Back to icons: compact is the default, so the key is not left
        // behind claiming a choice that is no longer made.
        assert!(app.set_nav_expanded(false));
        save_appearance(&path, &app.appearance).unwrap();
        assert!(!load_appearance(&path).nav_expanded);
        assert!(!std::fs::read_to_string(&path)
            .unwrap()
            .contains("navigation"));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn the_theme_choice_survives_a_restart_as_following_the_theme() {
        let path = temporary("follow");
        let chosen = Appearance::default();
        save_appearance(&path, &chosen).unwrap();

        let restored = load_appearance(&path);
        assert_eq!(
            restored.accent,
            AccentChoice::Theme,
            "a restart keeps following the theme; it does not freeze today's colour"
        );

        // And the choice comes back from a picked colour to the theme's own.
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
        app.appearance = restored;
        assert!(app.set_accent_choice(AccentChoice::Custom(AccentColor::new(0x14, 0xb8, 0xa6))));
        save_appearance(&path, &app.appearance).unwrap();
        let picked = load_appearance(&path);
        assert_eq!(
            picked.accent,
            AccentChoice::Custom(AccentColor::new(0x14, 0xb8, 0xa6))
        );
        assert!(app.set_accent(None));
        save_appearance(&path, &app.appearance).unwrap();
        assert_eq!(load_appearance(&path).accent, AccentChoice::Theme);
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
    fn a_config_written_before_the_choice_existed_loads_as_a_custom_colour() {
        let path = temporary("older");
        // The older writer knew a theme and nothing else.
        std::fs::write(&path, "{\"theme\":\"Default Light\"}\n").unwrap();
        let restored = load_appearance(&path);
        assert_eq!(restored.theme, "Default Light");
        assert_eq!(
            restored.accent,
            AccentChoice::Theme,
            "an absent accent is the theme's own"
        );
        assert_eq!(
            restored.language, None,
            "an absent language follows the system"
        );

        // The accent-era writer stored the resolved hex as a bare string.
        std::fs::write(
            &path,
            "{\"theme\":\"Default Light\",\"accent\":\"#3B82F6\"}\n",
        )
        .unwrap();
        assert_eq!(
            load_appearance(&path).accent,
            AccentChoice::Custom(AccentColor::new(0x3b, 0x82, 0xf6)),
            "a bare hex from an older build can only have been a picked colour"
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
            r#"{"accent":{"mode":"custom"}}"#,
            r#"{"accent":{"mode":"solar"}}"#,
            r#"{"accent":{}}"#,
        ] {
            let parsed = Appearance::from_json(body);
            assert_eq!(parsed.accent, AccentChoice::Theme, "{body}");
        }
        assert_eq!(
            Appearance::from_json(r##"{"accent":"#f80"}"##).accent,
            AccentChoice::Custom(AccentColor::new(0xff, 0x88, 0x00))
        );
        assert_eq!(
            Appearance::from_json(r##"{"accent":{"mode":"custom","hex":"#10b981"}}"##).accent,
            AccentChoice::Custom(AccentColor::new(0x10, 0xb9, 0x81))
        );
        assert_eq!(
            Appearance::from_json(r##"{"accent":{"mode":"theme"}}"##).accent,
            AccentChoice::Theme
        );
    }

    #[test]
    fn the_file_is_readable_json_with_the_choice_and_its_colour() {
        let text = Appearance {
            theme: "Default Dark".to_string(),
            accent: AccentChoice::Custom(AccentColor::new(0x10, 0xb9, 0x81)),
            recent_accents: vec![AccentColor::new(0x10, 0xb9, 0x81)],
            language: None,
            nav_expanded: false,
        }
        .to_json();
        assert!(text.contains("\"theme\": \"Default Dark\""));
        assert!(text.contains("\"mode\": \"custom\""));
        assert!(text.contains("\"hex\": \"#10b981\""));
        assert!(!text.contains("language"));
        assert!(
            !text.contains("navigation"),
            "compact is the default and is not written as a choice"
        );
        assert!(text.ends_with('\n'));
        assert_eq!(
            Appearance::from_json(&text).accent,
            AccentChoice::Custom(AccentColor::new(0x10, 0xb9, 0x81))
        );

        let theme_text = Appearance::default().to_json();
        assert!(
            theme_text.contains("\"mode\": \"theme\""),
            "the theme's own accent is written as a choice, not omitted"
        );
        assert!(!theme_text.contains("hex"));
        assert_eq!(
            Appearance::from_json(&theme_text).accent,
            AccentChoice::Theme
        );
    }
}
