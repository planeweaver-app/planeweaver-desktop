//! The compositor window rule, as text.
//!
//! This module never opens a file. It says exactly what a rule block looks
//! like and how to replace one block in a config without touching anything
//! outside it; the shell is what confirms with the person and writes the
//! file atomically, with a backup beside it.

use std::fmt;

use super::policy::{Compositor, Platform};

/// The block's first line. Everything after it, up to the end marker, is
/// Planeweaver's; everything outside it is the person's.
pub const RULE_START: &str = "# >>> Planeweaver players' window >>>";
/// The block's last line.
pub const RULE_END: &str = "# <<< Planeweaver players' window <<<";

/// Which compositor's language the block is written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleStyle {
    Niri,
    Hyprland,
}

impl RuleStyle {
    pub fn name(self) -> &'static str {
        match self {
            RuleStyle::Niri => "niri",
            RuleStyle::Hyprland => "Hyprland",
        }
    }

    /// The file a rule belongs in, relative to the config directory.
    pub fn config_relative_path(self) -> &'static str {
        match self {
            RuleStyle::Niri => "niri/config.kdl",
            RuleStyle::Hyprland => "hypr/hyprland.conf",
        }
    }
}

/// Whether this platform has a window rule at all, and in which language.
pub fn rule_style(platform: &Platform) -> Option<RuleStyle> {
    match platform {
        Platform::Wayland(Compositor::Niri) => Some(RuleStyle::Niri),
        Platform::Wayland(Compositor::Hyprland { .. }) => Some(RuleStyle::Hyprland),
        _ => None,
    }
}

/// Why a rule cannot be produced or applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuleError {
    /// The output name cannot be written into a config safely.
    InvalidOutput,
    /// There is a start or an end marker without its pair, so the file is
    /// not in a state Planeweaver may rewrite.
    UnmatchedMarkers,
    /// A rule was asked for on a platform that has none.
    NoRule,
}

impl fmt::Display for RuleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RuleError::InvalidOutput => write!(
                f,
                "the output name contains characters a compositor config cannot carry"
            ),
            RuleError::UnmatchedMarkers => write!(
                f,
                "the file has one Planeweaver marker without its pair; not touching it"
            ),
            RuleError::NoRule => write!(f, "this platform has no compositor window rule"),
        }
    }
}

/// One idempotent edit: the file's new text and whether a block was replaced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleEdit {
    pub text: String,
    pub replaced: bool,
}

fn valid_output(output: &str) -> bool {
    let output = output.trim();
    !output.is_empty()
        && output == output.trim()
        && !output
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
        && !output.contains(['"', '\\', '#', '\''])
}

/// The exact block for one output.
///
/// It names Planeweaver in both markers, matches only the players' window
/// (its app id and its title; the DM's window never says "player view"), and
/// sets only where that window opens.
pub fn rule_block(style: RuleStyle, output: &str) -> Result<String, RuleError> {
    if !valid_output(output) {
        return Err(RuleError::InvalidOutput);
    }
    let body = match style {
        RuleStyle::Niri => format!(
            "window-rule {{\n    match app-id=\"planeweaver\" title=r\"player view \\(players\\)\"\n    open-on-output \"{output}\"\n}}\n"
        ),
        RuleStyle::Hyprland => format!(
            "windowrulev2 = monitor {output}, title:^(Planeweaver.*player view.*)$\n\
             windowrulev2 = fullscreen, title:^(Planeweaver.*player view.*)$\n"
        ),
    };
    Ok(format!(
        "{RULE_START}\n\
         # Managed by Planeweaver's Share panel. The lines between these two\n\
         # markers are replaced when the rule changes; every line outside\n\
         # them is left alone.\n\
         {body}\
         {RULE_END}"
    ))
}

/// Put the block into `original`, replacing an existing one.
///
/// Idempotent: applying the same rule twice leaves the same bytes. A file
/// with one marker and not the other is refused, because it is not a state
/// where appending cannot duplicate or replacing cannot swallow a line.
pub fn apply_rule(original: &str, style: RuleStyle, output: &str) -> Result<RuleEdit, RuleError> {
    let block = rule_block(style, output)?;
    let starts: Vec<usize> = original
        .match_indices(RULE_START)
        .map(|(index, _)| index)
        .collect();
    let ends: Vec<usize> = original
        .match_indices(RULE_END)
        .map(|(index, _)| index)
        .collect();
    match (starts.len(), ends.len()) {
        (0, 0) => {
            let mut text = original.to_string();
            if !text.trim().is_empty() {
                if !text.ends_with('\n') {
                    text.push('\n');
                }
                text.push('\n');
            }
            text.push_str(&block);
            text.push('\n');
            Ok(RuleEdit {
                text,
                replaced: false,
            })
        }
        (1, 1) => {
            let start = starts[0];
            let end = ends[0];
            if end < start {
                return Err(RuleError::UnmatchedMarkers);
            }
            let after = end + RULE_END.len();
            let text = format!("{}{}{}", &original[..start], block, &original[after..]);
            Ok(RuleEdit {
                text,
                replaced: true,
            })
        }
        _ => Err(RuleError::UnmatchedMarkers),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFIG: &str = "\
input {
    keyboard {
        layout \"us\"
    }
}

// The person's own rule.
window-rule { match app-id=\"firefox\"; open-on-output \"DP-3\"; }
";

    #[test]
    fn the_rule_text_names_planeweaver_and_the_output() {
        let block = rule_block(RuleStyle::Niri, "HDMI-A-1").unwrap();
        assert!(block.starts_with(RULE_START));
        assert!(block.trim_end().ends_with(RULE_END));
        assert!(block.contains("Planeweaver"));
        assert!(block.contains("open-on-output \"HDMI-A-1\""));
        assert!(block.contains("player view"));
        // It sets where the window opens, and nothing about the output.
        for forbidden in [" mode ", " scale ", " transform ", " position "] {
            assert!(!block.contains(forbidden), "the rule sets {forbidden:?}");
        }

        let hypr = rule_block(RuleStyle::Hyprland, "DP-1").unwrap();
        assert!(hypr.contains("monitor DP-1"));
        assert!(hypr.contains("fullscreen"));
    }

    #[test]
    fn an_output_that_cannot_be_written_is_refused() {
        assert_eq!(
            rule_block(RuleStyle::Niri, "bad\noutput"),
            Err(RuleError::InvalidOutput)
        );
        assert_eq!(
            rule_block(RuleStyle::Niri, "evil\" ] }"),
            Err(RuleError::InvalidOutput)
        );
        assert_eq!(
            rule_block(RuleStyle::Niri, " "),
            Err(RuleError::InvalidOutput)
        );
    }

    #[test]
    fn applying_twice_is_one_block_and_changes_nothing_else() {
        let first = apply_rule(CONFIG, RuleStyle::Niri, "HDMI-A-1").unwrap();
        assert!(!first.replaced);
        assert!(first.text.starts_with(CONFIG), "the file's text is kept");
        assert_eq!(first.text.matches(RULE_START).count(), 1);

        let second = apply_rule(&first.text, RuleStyle::Niri, "HDMI-A-1").unwrap();
        assert!(second.replaced);
        assert_eq!(second.text, first.text, "pressing twice is idempotent");

        // A different output replaces the block rather than adding a second.
        let moved = apply_rule(&first.text, RuleStyle::Niri, "DP-3").unwrap();
        assert_eq!(moved.text.matches(RULE_START).count(), 1);
        assert!(!moved.text.contains("open-on-output \"HDMI-A-1\""));
        assert!(moved.text.contains("open-on-output \"DP-3\""));
        // The person's own rule is still exactly where it was.
        assert!(moved
            .text
            .contains("// The person's own rule.\nwindow-rule { match app-id=\"firefox\""));
    }

    #[test]
    fn a_half_written_block_is_refused_rather_than_duplicated() {
        let half = format!("{CONFIG}\n{RULE_START}\nwindow-rule {{ }}\n");
        assert_eq!(
            apply_rule(&half, RuleStyle::Niri, "DP-3"),
            Err(RuleError::UnmatchedMarkers)
        );
        let doubled = format!(
            "{}\n{}\n{}\n",
            rule_block(RuleStyle::Niri, "DP-3").unwrap(),
            rule_block(RuleStyle::Niri, "HDMI-A-1").unwrap(),
            ""
        );
        assert_eq!(
            apply_rule(&doubled, RuleStyle::Niri, "DP-3"),
            Err(RuleError::UnmatchedMarkers)
        );
    }

    #[test]
    fn an_empty_config_gets_only_the_block() {
        let edit = apply_rule("", RuleStyle::Niri, "DP-3").unwrap();
        assert!(edit.text.starts_with(RULE_START));
        assert_eq!(edit.text.matches(RULE_START).count(), 1);
        assert!(!edit.text.starts_with('\n'));
    }

    #[test]
    fn only_niri_and_hyprland_have_a_rule() {
        assert_eq!(
            rule_style(&Platform::Wayland(Compositor::Niri)),
            Some(RuleStyle::Niri)
        );
        assert_eq!(
            rule_style(&Platform::Wayland(Compositor::Hyprland { outputs: false })),
            Some(RuleStyle::Hyprland),
            "Hyprland keeps its rule even when the output list failed"
        );
        assert_eq!(rule_style(&Platform::X11), None);
        assert_eq!(
            rule_style(&Platform::Wayland(Compositor::Other("Sway".into()))),
            None
        );
    }
}
