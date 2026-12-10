//! The drawing code carries keys, not sentences.
//!
//! This is a source test on purpose: a rendered frame cannot prove that a
//! string the current run never reached is untranslated, and the catalogue
//! completeness tests in `pw-i18n` only see keys that were added. The whole
//! point of pass 2 is that a literal cannot quietly reappear in a `child`, a
//! label or a tooltip, so the source is what is read.
//!
//! It scans the desktop chrome and `pw-app`'s panels, stops at each file's
//! test module, and rejects a quoted sentence passed straight to a control.
//! Icon paths and selectors are not sentences and do not match.

use std::path::{Path, PathBuf};

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("the workspace root")
        .to_path_buf()
}

fn rust_files(directory: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            out.push(path);
        }
    }
}

fn production_source(source: &str) -> &str {
    source.split("#[cfg(test)]").next().unwrap_or(source)
}

/// A quotation passed to a control, when it looks like words rather than a
/// path, an id or an icon name.
fn literal_children(source: &str) -> Vec<String> {
    let controls = [
        ".child(",
        ".label(",
        ".tooltip(",
        ".accessibility_label(",
        ".aria_label(",
        ".aria_description(",
        ".placeholder(",
        "panel_hint(",
        "panel_section(",
    ];
    let mut found = Vec::new();
    for (index, line) in source.lines().enumerate() {
        for control in controls {
            let Some(start) = line.find(control) else {
                continue;
            };
            let rest = &line[start + control.len()..];
            let rest = rest.trim_start();
            let Some(rest) = rest.strip_prefix('"') else {
                continue;
            };
            let Some(end) = rest.find('"') else {
                continue;
            };
            let text = &rest[..end];
            let looks_like_words = text.chars().any(|character| character.is_alphabetic());
            let looks_like_data = text.is_empty()
                || text.starts_with("icons/")
                || text.starts_with("pw-")
                || text.ends_with(".svg")
                || text.contains('/')
                || text.contains("{}")
                || text.contains('{');
            if looks_like_words && !looks_like_data {
                found.push(format!("line {}: {control}\"{text}\"", index + 1));
            }
        }
    }
    found
}

#[test]
fn the_chrome_and_pw_app_panels_pass_keys_not_sentences() {
    let root = workspace_root();
    let mut files = Vec::new();
    rust_files(&root.join("crates/pw-desktop/src/gpui_shell"), &mut files);
    files.push(root.join("crates/pw-app/src/panels.rs"));
    files.sort();

    let mut failures = Vec::new();
    for file in files {
        let Ok(source) = std::fs::read_to_string(&file) else {
            continue;
        };
        for found in literal_children(production_source(&source)) {
            failures.push(format!("{}: {found}", file.display()));
        }
    }
    assert!(
        failures.is_empty(),
        "user-visible literals are still drawn directly:\n{}",
        failures.join("\n")
    );
}

#[test]
fn the_character_screen_draws_theme_tokens_not_hex_colours() {
    let root = workspace_root();
    let source =
        std::fs::read_to_string(root.join("crates/pw-desktop/src/gpui_shell/chrome/character.rs"))
            .expect("the character screen");
    for (index, line) in source.lines().enumerate() {
        if line.contains("\"#") {
            panic!(
                "line {}: the character screen names a hex colour; use cx.theme()",
                index + 1
            );
        }
    }
    assert!(
        source.contains("cx.theme()"),
        "the screen reads its colours from the theme"
    );
}

#[test]
fn the_dicecloud_entry_point_is_not_advertised_anywhere() {
    let root = workspace_root();
    for language in ["en", "es", "zh-CN"] {
        let path = root.join(format!("crates/pw-i18n/locales/{language}.json"));
        let source = std::fs::read_to_string(&path).expect("a catalogue");
        assert!(
            !source.to_lowercase().contains("dicecloud"),
            "{} still carries a DiceCloud string",
            path.display()
        );
    }
    let mut files = Vec::new();
    rust_files(&root.join("crates/pw-desktop/src"), &mut files);
    rust_files(&root.join("crates/pw-app/src"), &mut files);
    for file in files {
        let Ok(source) = std::fs::read_to_string(&file) else {
            continue;
        };
        assert!(
            !source.to_lowercase().contains("dicecloud"),
            "{} still names DiceCloud",
            file.display()
        );
    }
    let mut catalogues = Vec::new();
    rust_files(&root.join("crates/pw-i18n/src"), &mut catalogues);
    for file in catalogues {
        let Ok(source) = std::fs::read_to_string(&file) else {
            continue;
        };
        assert!(
            !source.to_lowercase().contains("dicecloud"),
            "{} still names DiceCloud",
            file.display()
        );
    }
}
