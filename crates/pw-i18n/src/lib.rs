//! The Planeweaver message catalogue.
//!
//! Every user-visible string in the product comes from one of three JSON
//! files: `locales/en.json` (the source), `locales/es.json` and
//! `locales/zh-CN.json`. They are embedded in the binary, so a client needs
//! no files beside it, and they are plain JSON so a future wasm client, a
//! mobile binding or a translator's tool can read the same catalogue.
//!
//! # Named keys, not source strings
//!
//! A call site names what the text is for, never what it says:
//! `t("chrome.settings.appearance.title")`. That is what makes a wording
//! change a catalogue edit instead of a search through the drawing code, and
//! it is why a missing key is detectable: the key's existence is the
//! contract, not the English sentence.
//!
//! # English is the source and the fallback
//!
//! English is complete by definition. A key missing from Spanish or Chinese
//! falls back to the English sentence and is logged once, so a half-finished
//! translation shows real words instead of a key or an empty control. A test
//! fails when the three catalogues do not have the same keys, so the fallback
//! is a safety net and not a shipping state.
//!
//! # Placeholders
//!
//! A value may contain `{name}` placeholders. [`t_args`] fills them. The same
//! placeholders must appear in every language's value for that key, which the
//! tests check, so a translator cannot drop the number out of a sentence.
//!
//! # Plural forms
//!
//! [`tn`] asks for `<key>.one` or `<key>.other`; Chinese uses `.other` in
//! both cases, which is correct for Chinese and costs one extra key. A
//! language with more plural categories would need a richer selector; the
//! format is deliberately simple because the product's three languages do
//! not need one.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};

use serde::Deserialize;

/// The languages the product ships.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Language {
    English = 0,
    Spanish = 1,
    Chinese = 2,
}

impl Language {
    pub const ALL: [Language; 3] = [Language::English, Language::Spanish, Language::Chinese];

    /// The tag used in the appearance file and in file names.
    pub const fn tag(self) -> &'static str {
        match self {
            Language::English => "en",
            Language::Spanish => "es",
            Language::Chinese => "zh-CN",
        }
    }

    /// Parse a stored or system tag (`en`, `es`, `zh-CN`, `es_ES.UTF-8`).
    pub fn parse(tag: &str) -> Option<Self> {
        let tag = tag
            .split(['.', '@'])
            .next()
            .unwrap_or(tag)
            .replace('_', "-")
            .to_ascii_lowercase();
        match tag.as_str() {
            "en" | "en-us" | "en-gb" | "en-ca" | "en-au" => Some(Language::English),
            "es" | "es-es" | "es-mx" | "es-ar" | "es-419" => Some(Language::Spanish),
            "zh" | "zh-cn" | "zh-hans" | "zh-sg" => Some(Language::Chinese),
            _ => None,
        }
    }
}

/// The locale the desktop session is running in, when it is one of ours.
///
/// The POSIX variables are the portable answer on Linux and macOS. Windows
/// sets no `LANG`; a desktop build that wants the Windows UI language there
/// can pass it in [`set_language`] from its own platform layer, and the file
/// remembers an explicit choice. A locale that is not one of the three is not
/// a guess: the caller falls back to English.
pub fn system_language() -> Option<Language> {
    for variable in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(value) = std::env::var(variable) {
            if value.trim().is_empty() {
                continue;
            }
            return Language::parse(&value);
        }
    }
    None
}

/// The language the process is drawing in.
static CURRENT: AtomicU8 = AtomicU8::new(Language::English as u8);

pub fn language() -> Language {
    match CURRENT.load(Ordering::Relaxed) {
        1 => Language::Spanish,
        2 => Language::Chinese,
        _ => Language::English,
    }
}

/// Set the process language. Returns whether it changed.
pub fn set_language(language: Language) -> bool {
    let previous = CURRENT.swap(language as u8, Ordering::Relaxed);
    previous != language as u8
}

/// One catalogue file. The `strings` object is the contract; `language` is
/// metadata for translators and for the language picker.
#[derive(Debug, Deserialize)]
struct File {
    #[allow(dead_code)]
    language: String,
    strings: BTreeMap<String, String>,
}

/// A catalogue after a one-time parse, kept for the life of the process.
struct Catalogue {
    strings: BTreeMap<String, String>,
}

static ENGLISH: OnceLock<Catalogue> = OnceLock::new();
static SPANISH: OnceLock<Catalogue> = OnceLock::new();
static CHINESE: OnceLock<Catalogue> = OnceLock::new();

fn parse(body: &str) -> Catalogue {
    let file: File = serde_json::from_str(body)
        .unwrap_or_else(|error| panic!("the embedded catalogue is not valid JSON: {error}"));
    Catalogue {
        strings: file.strings,
    }
}

fn catalogue(language: Language) -> &'static Catalogue {
    match language {
        Language::English => ENGLISH.get_or_init(|| parse(include_str!("../locales/en.json"))),
        Language::Spanish => SPANISH.get_or_init(|| parse(include_str!("../locales/es.json"))),
        Language::Chinese => CHINESE.get_or_init(|| parse(include_str!("../locales/zh-CN.json"))),
    }
}

/// The words a person sees when a developer removed even the English text.
/// It is deliberately not the key: a key in the interface is a bug report,
/// an empty control is a broken screen, and neither is a fallback.
pub const MISSING: &str = "Missing translation";

/// The keys that have already been reported, so a missing string logs once
/// per process instead of once per frame.
static REPORTED: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

fn report(key: &str, language: Language) {
    let fresh = REPORTED
        .lock()
        .map(|mut reported| reported.insert(key.to_string()))
        .unwrap_or(false);
    if fresh {
        eprintln!(
            "planeweaver i18n: {key} is missing from {}; showing English",
            language.tag()
        );
    }
}

/// Resolve a key through English when the active catalogue lacks it.
///
/// `None` means the key is not even in English; callers use [`MISSING`].
fn resolve(language: Language, key: &str) -> Option<&'static str> {
    let active = catalogue(language).strings.get(key);
    match active {
        Some(value) => Some(value.as_str()),
        None => {
            report(key, language);
            catalogue(Language::English)
                .strings
                .get(key)
                .map(String::as_str)
        }
    }
}

/// The fallback rule itself, over any two maps.
///
/// Kept separate from [`resolve`] so a test can prove English is used when
/// the active language lacks a key without shipping an incomplete catalogue.
#[cfg(test)]
fn resolve_in<'a>(
    active: &'a BTreeMap<String, String>,
    english: &'a BTreeMap<String, String>,
    key: &str,
) -> Option<&'a str> {
    active
        .get(key)
        .or_else(|| english.get(key))
        .map(String::as_str)
}

/// The active language's text for `key`, falling back to English.
pub fn t(key: &str) -> &'static str {
    resolve(language(), key).unwrap_or(MISSING)
}

/// The text for `key` in `language`, falling back to English.
pub fn t_for(language: Language, key: &str) -> &'static str {
    resolve(language, key).unwrap_or(MISSING)
}

/// Fill `{name}` placeholders in a template.
pub fn fill(template: &str, args: &[(&str, &str)]) -> String {
    let mut text = template.to_string();
    for (name, value) in args {
        text = text.replace(&format!("{{{name}}}"), value);
    }
    text
}

/// The text for `key` with placeholders filled.
pub fn t_args(key: &str, args: &[(&str, &str)]) -> String {
    fill(t(key), args)
}

/// The text for `key` in `language` with placeholders filled.
pub fn t_args_for(language: Language, key: &str, args: &[(&str, &str)]) -> String {
    fill(t_for(language, key), args)
}

/// The key for a count: `<base>.one` for exactly one, `<base>.other` else.
pub fn plural_key(base: &str, count: u64) -> String {
    format!("{base}.{}", if count == 1 { "one" } else { "other" })
}

/// The active language's text for a counted phrase.
pub fn tn(base: &str, count: u64, args: &[(&str, &str)]) -> String {
    let key = plural_key(base, count);
    let mut all = Vec::with_capacity(args.len() + 1);
    let count_text = count.to_string();
    all.push(("count", count_text.as_str()));
    all.extend_from_slice(args);
    t_args(&key, &all)
}

/// Every key in a catalogue, for the completeness tests and for a future
/// translation tool.
pub fn keys(language: Language) -> BTreeSet<&'static str> {
    catalogue(language)
        .strings
        .keys()
        .map(String::as_str)
        .collect()
}

/// The value of a key in a language, for tests and tools that must see the
/// source text rather than the active fallback.
pub fn value_for(language: Language, key: &str) -> Option<&'static str> {
    catalogue(language).strings.get(key).map(String::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The source is the contract: a key that exists only in English would
    /// silently ship untranslated, so it fails here.
    #[test]
    fn every_english_key_exists_in_spanish_and_chinese() {
        let english = keys(Language::English);
        assert!(!english.is_empty());
        for language in [Language::Spanish, Language::Chinese] {
            let translated = keys(language);
            let missing: Vec<_> = english.difference(&translated).copied().collect();
            assert!(
                missing.is_empty(),
                "{} is missing {} keys: {missing:?}",
                language.tag(),
                missing.len()
            );
            let extra: Vec<_> = translated.difference(&english).copied().collect();
            assert!(
                extra.is_empty(),
                "{} has keys English does not: {extra:?}",
                language.tag()
            );
        }
    }

    /// A placeholder dropped in translation is a sentence with a hole.
    #[test]
    fn every_translation_keeps_the_english_placeholders() {
        fn placeholders(text: &str) -> BTreeSet<&str> {
            let mut names = BTreeSet::new();
            let mut rest = text;
            while let Some(start) = rest.find('{') {
                let after = &rest[start + 1..];
                let Some(end) = after.find('}') else { break };
                names.insert(&after[..end]);
                rest = &after[end + 1..];
            }
            names
        }
        for key in keys(Language::English) {
            let source = value_for(Language::English, key).unwrap();
            assert!(!source.trim().is_empty(), "{key} is empty in English");
            for language in [Language::Spanish, Language::Chinese] {
                let text = value_for(language, key).unwrap();
                assert!(
                    !text.trim().is_empty(),
                    "{key} is empty in {}",
                    language.tag()
                );
                assert_eq!(
                    placeholders(text),
                    placeholders(source),
                    "{key} in {} has different placeholders",
                    language.tag()
                );
            }
        }
    }

    #[test]
    fn a_locale_tag_resolves_to_a_language() {
        assert_eq!(Language::parse("en_US.UTF-8"), Some(Language::English));
        assert_eq!(Language::parse("es_ES.UTF-8"), Some(Language::Spanish));
        assert_eq!(Language::parse("zh_CN.UTF-8"), Some(Language::Chinese));
        assert_eq!(Language::parse("zh-CN"), Some(Language::Chinese));
        assert_eq!(Language::parse("fr_FR.UTF-8"), None);
        assert_eq!(Language::parse("C"), None);
    }

    #[test]
    fn switching_language_changes_the_same_key() {
        // The active language is what the chrome reads. A change is visible
        // on the next draw without rebuilding a window: both calls below
        // resolve the same key.
        set_language(Language::English);
        let english = t("panel.settings.title");
        set_language(Language::Spanish);
        let spanish = t("panel.settings.title");
        set_language(Language::Chinese);
        let chinese = t("panel.settings.title");
        set_language(Language::English);
        assert_eq!(english, "Settings");
        assert_eq!(spanish, "Ajustes");
        assert_eq!(chinese, "设置");
    }

    #[test]
    fn a_missing_spanish_key_shows_english() {
        // Build the same shape the embedded files have and resolve through
        // the private path, so the fallback is tested without shipping a
        // deliberately incomplete catalogue.
        let english: BTreeMap<String, String> =
            [("greeting".to_string(), "Hello".to_string())].into();
        let spanish: BTreeMap<String, String> = [("other".to_string(), "Otro".to_string())].into();
        assert_eq!(
            resolve_in(&spanish, &english, "greeting"),
            Some("Hello"),
            "a key the active language lacks falls back to English"
        );
        assert_eq!(
            resolve_in(&spanish, &english, "other"),
            Some("Otro"),
            "a translated key wins over English"
        );
    }

    #[test]
    fn a_missing_key_is_reported_once_and_never_shows_its_name() {
        let key = "__i18n_test_missing_key__";
        let _ = t(key);
        let _ = t(key);
        {
            let reported = REPORTED.lock().unwrap();
            assert_eq!(
                reported.iter().filter(|reported| *reported == key).count(),
                1,
                "the key is reported once, not once per frame"
            );
        }
        assert_eq!(t(key), MISSING);
        assert!(
            !t(key).contains(key),
            "a raw key must never reach the screen"
        );
    }
}
