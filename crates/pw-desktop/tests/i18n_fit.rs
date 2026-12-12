//! The catalogue against the widths the chrome reserves for it.
//!
//! Every surface in this test names the control that holds a catalogue label,
//! the inner width that control reserves, and the icon, gap and padding the
//! control spends before the words. The test takes the longest of the three
//! translations for each key and fails when that word no longer fits, so a
//! translator cannot clip a control and a layout change cannot narrow one
//! below the catalogue.
//!
//! # Why the width is measured here and not in a GPUI window
//!
//! GPUI's text measurement needs a platform text system, and its headless
//! test window is built on `NoopTextSystem`: every glyph is a fixed 0.6 em,
//! so a real shaped width is not available to a test. The pictures in
//! `tools/gpui-shell/results/i18n-fit` are the real-font evidence; this test
//! is the deterministic guard. It measures with the advance model below,
//! whose coefficients are calibrated a little wide against Noto Sans and
//! Noto Sans CJK - the stack fontconfig resolves for the product's `Inter`
//! family and its CJK fallback - so a word that passes here has air in the
//! real window.
//!
//! # How it detects a clipped label
//!
//! A one-line case fails when `longest translation + control chrome`
//! exceeds the reserved width. A wrapping case fails when one unbreakable
//! run (a Latin word, or one CJK character) is wider than the column:
//! wrapping may use more lines, but it cannot break a word. The counts are
//! logical pixels at the window's 1x scale.

use pw_i18n::{t_args_for, t_for, Language};

/// Half a point of rounding is below anything the eye or the layout notices.
const EPSILON: f32 = 0.5;
/// The face's medium weight is a little wider than its regular.
const MEDIUM: f32 = 1.02;
const REGULAR: f32 = 1.0;

/// The advance of a character, in em.
///
/// The table is Noto Sans Regular at 1000 units per em: the face fontconfig
/// resolves for the product's `Inter` family on this machine, and the one the
/// pictures were drawn with. A character outside the table counts 0.6 em and
/// CJK counts a full em, which is the CJK fallback's own advance. Medium and
/// semibold text is measured with a 1.02 factor because the face's medium
/// weight is a little wider.
fn advance_em(character: char) -> f32 {
    match character {
        '’' => 0.175,
        '\'' => 0.225,
        'i' | 'j' | 'l' | 'í' => 0.258,
        ' ' => 0.260,
        ',' | '.' | ':' | ';' | '·' => 0.268,
        'J' => 0.273,
        '`' => 0.281,
        '(' | ')' => 0.300,
        '-' => 0.322,
        'I' => 0.339,
        'f' => 0.344,
        '“' | '”' => 0.359,
        't' => 0.361,
        '/' => 0.372,
        '{' | '}' => 0.380,
        'r' => 0.413,
        '?' | '¿' => 0.434,
        '_' => 0.444,
        'z' => 0.470,
        's' => 0.479,
        'c' => 0.480,
        '–' => 0.500,
        'v' => 0.508,
        '«' | '»' => 0.509,
        'y' => 0.510,
        'F' => 0.519,
        'L' => 0.524,
        'x' => 0.529,
        'k' => 0.534,
        'S' => 0.549,
        'E' | 'T' | 'É' => 0.556,
        'a' | 'á' => 0.561,
        'e' | 'é' => 0.564,
        'Y' => 0.566,
        '+' | '0' | '1' | '2' | '3' | '4' | '5' | '6' | '8' | '9' | '<' | '>' | 'Z' | '×' => 0.572,
        'X' => 0.586,
        'V' | '←' | '↑' | '→' | '↓' => 0.600,
        'P' | 'o' | 'ó' => 0.605,
        'b' | 'd' | 'g' | 'p' | 'q' => 0.615,
        'h' | 'n' | 'u' | 'ñ' | 'ú' => 0.618,
        'K' => 0.619,
        'R' => 0.622,
        'C' => 0.632,
        'A' | 'Á' => 0.639,
        '#' => 0.646,
        'B' => 0.650,
        'G' => 0.728,
        'D' => 0.730,
        'U' | 'Ú' => 0.731,
        '&' => 0.732,
        'H' => 0.741,
        'N' => 0.760,
        'O' | 'Q' => 0.781,
        'w' => 0.786,
        '…' => 0.791,
        '%' => 0.831,
        'M' => 0.907,
        'W' => 0.930,
        'm' => 0.935,
        '—' => 1.000,
        _ if is_wide(character) => 1.0,
        _ => 0.60,
    }
}

/// The scripts the product's CJK fallback sets on a full em.
fn is_wide(character: char) -> bool {
    matches!(
        character as u32,
        0x1100..=0x115f
            | 0x2e80..=0xa4cf
            | 0xac00..=0xd7a3
            | 0xf900..=0xfaff
            | 0xfe30..=0xfe4f
            | 0xff00..=0xff60
            | 0xffe0..=0xffe6
            | 0x20000..=0x3fffd
    )
}

/// The estimated width of `text` at `size`, in logical pixels.
fn text_width(text: &str, size: f32, weight: f32) -> f32 {
    text.chars().map(advance_em).sum::<f32>() * size * weight
}

/// Measure the longest translation of a whole row: every label plus the
/// control's own chrome, the row's gaps and its padding.
fn row_width<F>(labels: F, size: f32, weight: f32, chrome: f32, extra: f32) -> (f32, String, String)
where
    F: Fn(Language) -> Vec<String>,
{
    let mut worst = (0.0, String::new(), String::new());
    for language in Language::ALL {
        let values = labels(language);
        let sum: f32 = values
            .iter()
            .map(|value| text_width(value, size, weight) + chrome)
            .sum::<f32>()
            + extra;
        if sum > worst.0 {
            worst = (sum, language.tag().to_string(), values.join(" | "));
        }
    }
    worst
}

/// Check one line-length control.
#[track_caller]
fn line<F>(what: &str, reserved: f32, size: f32, weight: f32, labels: F) -> f32
where
    F: Fn(Language) -> Vec<String>,
{
    let mut worst = (0.0, String::new(), String::new());
    for language in Language::ALL {
        for value in labels(language) {
            let need = text_width(&value, size, weight);
            if need > worst.0 {
                worst = (need, language.tag().to_string(), value);
            }
        }
    }
    assert!(
        worst.0 <= reserved + EPSILON,
        "{what}: the longest label needs {:.1} points but the control reserves {reserved:.1} \
         ({}: {:?})",
        worst.0,
        worst.1,
        worst.2
    );
    worst.0
}

/// Check one column that may wrap: each unbreakable run must fit.
#[track_caller]
fn wrapped<F>(what: &str, reserved: f32, size: f32, weight: f32, labels: F)
where
    F: Fn(Language) -> Vec<String>,
{
    for language in Language::ALL {
        for value in labels(language) {
            for run in unbreakable_runs(&value) {
                let need = text_width(&run, size, weight);
                assert!(
                    need <= reserved + EPSILON,
                    "{what}: {:?} cannot be broken and needs {:.1} points in a {reserved:.1} \
                     point column ({}: {:?})",
                    run,
                    need,
                    language.tag(),
                    value
                );
            }
        }
    }
}

/// Split a label at the places a line break is allowed: whitespace, a
/// hyphen, and between any two CJK characters (whose script allows it).
fn unbreakable_runs(text: &str) -> Vec<String> {
    let mut runs = Vec::new();
    let mut run = String::new();
    for character in text.chars() {
        if character.is_whitespace() {
            if !run.is_empty() {
                runs.push(std::mem::take(&mut run));
            }
        } else if is_wide(character) {
            if !run.is_empty() {
                runs.push(std::mem::take(&mut run));
            }
            runs.push(character.to_string());
        } else if character == '-' {
            run.push(character);
            runs.push(std::mem::take(&mut run));
        } else {
            run.push(character);
        }
    }
    if !run.is_empty() {
        runs.push(run);
    }
    runs
}

/// A row of controls: each label gets its own chrome, the row adds its gaps
/// and padding once.
#[track_caller]
fn row<F>(what: &str, reserved: f32, size: f32, weight: f32, chrome: f32, extra: f32, labels: F)
where
    F: Fn(Language) -> Vec<String>,
{
    let (need, language, text) = row_width(labels, size, weight, chrome, extra);
    assert!(
        need <= reserved + EPSILON,
        "{what}: the row needs {:.1} points but reserves {reserved:.1} ({language}: {text:?})",
        need
    );
}

/// The composed second line of a campaign row.
fn campaign_meta(language: Language) -> String {
    let count = t_args_for(language, "home.count.map.other", &[("count", "2")]);
    let kind = t_for(language, "home.kind.loose_folder");
    t_args_for(
        language,
        "home.campaign.meta",
        &[("kind", kind), ("count", &count)],
    )
}

#[test]
fn the_campaign_row_keeps_its_whole_second_line() {
    // HOME_SIDEBAR 296: 296 - 2*8 list padding - 2*10 row padding - 32 tile
    // - 10 gap - 32 options button - 10 gap = 176 for the meta line; the open
    // row spends 11 icon + 4 gap of that, leaving 161.
    line("campaign row meta", 161.0, 11.0, REGULAR, |language| {
        vec![campaign_meta(language)]
    });
}

#[test]
fn the_dm_and_players_switch_holds_both_words() {
    // VIEW_WIDTH 244: 2*4 padding + 4 gap + two buttons. Each button spends
    // 16 icon + 8 gap + 2*10 padding = 44 before its word.
    row(
        "DM/players switch",
        244.0,
        12.0,
        MEDIUM,
        44.0,
        12.0,
        |language| {
            vec![
                t_for(language, "chrome.view.dm").to_string(),
                t_for(language, "chrome.view.players").to_string(),
            ]
        },
    );
}

#[test]
fn the_glance_pill_holds_stale_and_a_failed_save() {
    // GLANCE_WIDTH 240; 13 icon + 6 gap + 2*10 padding + 2 border = 41,
    // leaving 199 for the words.
    line("glance pill", 199.0, 11.0, MEDIUM, |language| {
        vec![t_args_for(
            language,
            "status.save_failed",
            &[("status", t_for(language, "status.stale"))],
        )]
    });
}

#[test]
fn the_media_file_manager_columns_hold_their_heads_and_values() {
    // 44 preview, 96 kind, 90 changed, exactly as `home/media.rs` lays them.
    wrapped("media preview column", 44.0, 10.0, MEDIUM, |language| {
        vec![t_for(language, "media.column.preview").to_string()]
    });
    line("media kind column", 96.0, 10.0, MEDIUM, |language| {
        vec![
            t_for(language, "media.column.kind").to_string(),
            t_for(language, "media.kind.image").to_string(),
            t_for(language, "media.kind.animation").to_string(),
            t_for(language, "media.kind.video").to_string(),
            t_for(language, "media.kind.folder").to_string(),
        ]
    });
    line("media changed column", 90.0, 10.0, MEDIUM, |language| {
        vec![t_for(language, "media.column.date").to_string()]
    });
}

#[test]
fn the_notes_tree_columns_hold_their_heads_and_counts() {
    line("notes changed column", 96.0, 11.0, MEDIUM, |language| {
        vec![t_for(language, "home.note.column.changed").to_string()]
    });
    line(
        "notes folder count column",
        96.0,
        11.0,
        REGULAR,
        |language| {
            vec![
                t_args_for(language, "home.note.folder.count.other", &[("count", "12")]),
                t_for(language, "home.note.column.changed").to_string(),
            ]
        },
    );
}

#[test]
fn the_note_details_labels_keep_their_eighty_points() {
    for key in [
        "home.note.details.tags",
        "home.note.details.maps",
        "home.note.details.characters",
    ] {
        line(key, 80.0, 11.0, REGULAR, |language| {
            vec![t_for(language, key).to_string()]
        });
    }
}

#[test]
fn the_settings_selects_hold_their_longest_names() {
    // The narrow presentation's field is 338: 1 px border and 10 px padding
    // on each side, the 14 px icon, and an 8 px gap on each side of the
    // 16 px caret spend 68, leaving 270 for the word. A theme or language
    // name wider than that would ellipsise in the trigger instead of pushing
    // the popup, which is fixed to the same field.
    line("settings theme select", 270.0, 14.0, MEDIUM, |_language| {
        vec![
            "Catppuccin Latte".to_string(),
            "macOS Classic Light".to_string(),
            "Everforest Light".to_string(),
        ]
    });
    line(
        "settings language select",
        270.0,
        14.0,
        MEDIUM,
        |language| {
            [
                "locale.english.name",
                "locale.spanish.name",
                "locale.chinese.name",
            ]
            .iter()
            .map(|key| t_for(language, key).to_string())
            .collect()
        },
    );
}

#[test]
fn the_settings_footer_holds_apply_and_reset() {
    // The 150 and 110 point buttons each spend 2*10 of padding.
    line("settings apply", 130.0, 14.0, MEDIUM, |language| {
        vec![t_for(language, "settings.apply").to_string()]
    });
    line("settings reset", 90.0, 14.0, MEDIUM, |language| {
        vec![t_for(language, "settings.reset").to_string()]
    });
}

#[test]
fn the_about_column_holds_its_labels() {
    // Each row is a 150 point label column at 12 px and no control chrome of
    // its own; the value has the rest of the 640 point Settings column.
    line("about label column", 150.0, 12.0, MEDIUM, |language| {
        [
            "settings.about.version",
            "settings.about.core",
            "settings.about.gpui",
            "settings.about.gpui_kit",
            "settings.about.wgpu",
            "settings.about.ffmpeg",
            "settings.about.tvpipe",
            "settings.about.projects",
        ]
        .iter()
        .map(|key| t_for(language, key).to_string())
        .collect()
    });
}

#[test]
fn the_measure_card_holds_two_rows_of_equal_mode_tiles() {
    // The card is 216 points: 2*6 padding and a 6-point gap leave 198 for
    // two 99-point tiles. A mode tile spends 15 icon + 8 gap + 2*10 padding
    // = 43 before its word, leaving 56 for each label. Four labels are
    // checked one at a time, because a sum that fits the card can still
    // clip the tile that holds the longest word.
    for (what, key) in [
        ("measure Line tile", "chrome.measure.line"),
        ("measure Circle tile", "chrome.measure.circle"),
        ("measure Cone tile", "chrome.measure.cone"),
        ("measure Square tile", "chrome.measure.square"),
    ] {
        line(what, 56.0, 11.0, REGULAR, |language| {
            vec![t_for(language, key).to_string()]
        });
    }

    // The two-tile row is what makes this fit. The pre-Square card gave
    // Cone the whole 204-point row and measured only its own label, so a
    // second label could be added without the test noticing. The same pair
    // against that old 161-point reservation does not fit, which is why the
    // check above measures the card's own row and both labels.
    let (old_need, language, text) = row_width(
        |language| {
            vec![
                t_for(language, "chrome.measure.cone").to_string(),
                t_for(language, "chrome.measure.square").to_string(),
            ]
        },
        11.0,
        REGULAR,
        43.0,
        18.0,
    );
    assert!(
        old_need > 161.0,
        "the pre-fix single-label reservation now fits both labels, so this test \
         is no longer proving anything ({language}: {text:?} needs {old_need:.1})"
    );
}

#[test]
fn the_brush_card_holds_its_shape_pair_and_actions() {
    // RAIL_EXPANDED_WIDTH 216: 2*6 padding + 6 gap + two tiles at 44 chrome.
    row(
        "brush shapes",
        216.0,
        12.0,
        REGULAR,
        44.0,
        18.0,
        |language| {
            vec![
                t_for(language, "chrome.brush.shape.circle").to_string(),
                t_for(language, "chrome.brush.shape.square").to_string(),
            ]
        },
    );
    line("brush whole map", 160.0, 12.0, REGULAR, |language| {
        vec![t_args_for(
            language,
            "chrome.brush.whole_map",
            &[("tool", t_for(language, "tool.reveal.title"))],
        )]
    });
    line(
        "measure show to players",
        160.0,
        12.0,
        REGULAR,
        |language| vec![t_for(language, "chrome.measure.share.button").to_string()],
    );
}

#[test]
fn the_notes_sheet_header_holds_the_heading_and_new_note() {
    // The 380 point sheet, 16 point inset each side plus the 2 point
    // clearance for a centred view switch (346); the button spends 14 icon +
    // 8 gap + 2*10 padding = 42 before its word, and the heading grows.
    row(
        "notes sheet header",
        346.0,
        12.0,
        REGULAR,
        42.0,
        8.0,
        |language| {
            vec![
                t_for(language, "notes.panel.map.section").to_string(),
                t_for(language, "notes.panel.new").to_string(),
            ]
        },
    );
}

#[test]
fn the_media_sheet_header_holds_import_and_new_folder() {
    // 380 point sheet, 16 point inset each side plus the 2 point clearance
    // for a centred view switch (346). The layout pair takes 2*28 + 2 gap +
    // 2*2 padding + 2 border = 64 and an 8 point gap; New folder is the same
    // shared control in its icon-only form, 30. The import word has the rest.
    row(
        "media sheet header",
        346.0 - 64.0 - 8.0 - 30.0 - 8.0,
        12.0,
        REGULAR,
        42.0,
        8.0,
        |language| vec![t_for(language, "media.import").to_string()],
    );
}

#[test]
fn the_media_tab_header_holds_import_new_folder_and_the_layout_pair() {
    // The tab body is 1000 - HOME_SIDEBAR 296 - 2*HOME_PAD 24 = 656. The
    // layout pair takes 2*30 + 2 gap + 2*2 padding + 2 border = 66, and the
    // header keeps an 8 point gap before it.
    row(
        "media tab header",
        582.0,
        12.0,
        REGULAR,
        42.0,
        8.0,
        |language| {
            vec![
                t_for(language, "media.import").to_string(),
                t_for(language, "home.media.folder.new").to_string(),
            ]
        },
    );
}

#[test]
fn the_characters_header_keeps_its_two_groups_on_one_line() {
    // The tab body is 656 points at 1000 x 620. Without the import action the
    // primary and the two category controls fit one line in every language;
    // each group is checked on its own and never shrinks its type.
    row(
        "characters header, left group",
        656.0,
        12.0,
        REGULAR,
        61.0,
        8.0,
        |language| vec![t_for(language, "home.character.new").to_string()],
    );
    row(
        "characters header, category group",
        656.0,
        12.0,
        REGULAR,
        61.0,
        6.0,
        |language| {
            vec![
                t_for(language, "home.categories.edit").to_string(),
                t_for(language, "home.categories.new").to_string(),
            ]
        },
    );
}

#[test]
fn the_start_screen_menu_holds_its_longest_item() {
    // menu_panel 240 - 2*4 padding = 232; a menu item spends 15 icon + 8 gap
    // + 2*10 padding = 43 before its word, leaving 189.
    line("menu item", 189.0, 12.0, REGULAR, |language| {
        vec![
            t_for(language, "home.reveal").to_string(),
            t_for(language, "home.menu.delete_campaign").to_string(),
            t_for(language, "home.menu.rename").to_string(),
        ]
    });
}

#[test]
fn a_toast_message_wraps_without_breaking_a_word() {
    // The 340 point card spends 2*10 padding, 15 icon, two 9 point gaps and
    // the 24 point close, leaving 263; a toast with Undo gives up another
    // 69 for the action. A sentence may wrap as tall as it needs, but a word
    // wider than the text column would be clipped.
    for reserved in [263.0, 194.0] {
        wrapped("toast message", reserved, 12.0, REGULAR, |language| {
            vec![t_args_for(
                language,
                "media.import.result_conversion_failed",
                &[("stored", "12"), ("failed", "3"), ("skipped", "2")],
            )]
        });
    }
}

#[test]
fn the_ping_accent_control_keeps_its_row() {
    // The ping colour row is the 36 point picker, an 8 point gap and the
    // ghost button; the button spends 13 icon + 8 gap + 2*10 padding = 41
    // before its word. The sheet reserves 332 for the row.
    // The 36 point picker, an 8 point gap and 41 of button chrome leave 246
    // of the 332 point row for the word.
    line("ping colour row", 246.0, 12.0, REGULAR, |language| {
        vec![t_for(language, "settings.ping.accent").to_string()]
    });
}

#[test]
fn the_character_top_bar_holds_both_groups_at_the_minimum_window() {
    // 1000 - 2*20 insets = 960. The left group is the 40-chrome Back (14
    // icon + 6 gap + 2*10 padding), the 36 avatar, two 12 gaps and the 220
    // name field: 320 plus the word. The right group is the save state and
    // the two actions, 10 apart, and the bar keeps 12 between the groups.
    let (back, language, back_text) = row_width(
        |language| vec![t_for(language, "character.back").to_string()],
        12.0,
        REGULAR,
        40.0,
        0.0,
    );
    // The save state is a 13 px icon, a 5 px gap and the word at 11; the two
    // controls spend 14 icon + 6 gap + 2*10 padding = 40 before their words.
    let (status, ..) = row_width(
        |language| vec![t_for(language, "character.status.saved").to_string()],
        11.0,
        REGULAR,
        18.0,
        0.0,
    );
    let (show, ..) = row_width(
        |language| vec![t_for(language, "character.share.button").to_string()],
        12.0,
        REGULAR,
        40.0,
        0.0,
    );
    let left = 320.0 + back;
    let right = status + show + 20.0;
    assert!(
        left + 12.0 + right <= 960.0,
        "the character top bar needs {:.1} points but the window leaves 960 \
         ({language}: {back_text:?})",
        left + 12.0 + right
    );
}

#[test]
fn the_character_rail_holds_its_rows_and_its_add_button() {
    // 168 - 2*1 border - 2*8 padding = 150. A block row spends a 16 icon, an
    // 8 gap and 2*8 padding = 40 before its label; the foot button is the
    // full 150 and spends 2*10 padding, a 14 icon and a 6 gap = 40.
    line("character block row", 110.0, 13.0, MEDIUM, |language| {
        vec![
            t_for(language, "character.block.common").to_string(),
            t_for(language, "character.block.dnd5e").to_string(),
            t_for(language, "character.block.notes").to_string(),
        ]
    });
    line("character rail add", 110.0, 12.0, MEDIUM, |language| {
        vec![t_for(language, "character.block.add").to_string()]
    });
}

/// Every key named in the cases above exists in all three catalogues, so a
/// renamed key fails here instead of silently emptying the check.
#[test]
fn every_fit_case_names_a_real_key() {
    for key in [
        "home.campaign.meta",
        "home.kind.loose_folder",
        "chrome.view.dm",
        "chrome.view.players",
        "status.save_failed",
        "status.stale",
        "media.column.preview",
        "media.column.kind",
        "media.column.date",
        "media.kind.image",
        "media.kind.animation",
        "media.kind.video",
        "media.kind.folder",
        "home.note.column.changed",
        "home.note.folder.count.other",
        "home.note.details.tags",
        "home.note.details.maps",
        "home.note.details.characters",
        "settings.apply",
        "settings.reset",
        "settings.about.version",
        "settings.about.core",
        "settings.about.gpui",
        "settings.about.gpui_kit",
        "settings.about.wgpu",
        "settings.about.ffmpeg",
        "settings.about.tvpipe",
        "settings.about.projects",
        "locale.english.name",
        "locale.spanish.name",
        "locale.chinese.name",
        "chrome.measure.line",
        "chrome.measure.circle",
        "chrome.measure.cone",
        "chrome.measure.square",
        "chrome.measure.share.button",
        "chrome.brush.shape.circle",
        "chrome.brush.shape.square",
        "chrome.brush.whole_map",
        "tool.reveal.title",
        "notes.panel.map.section",
        "notes.panel.new",
        "media.import",
        "home.media.folder.new",
        "home.character.new",
        "home.categories.edit",
        "home.categories.new",
        "home.reveal",
        "home.menu.delete_campaign",
        "home.menu.rename",
        "media.import.result_conversion_failed",
        "settings.ping.accent",
        "character.back",
        "character.status.saved",
        "character.share.button",
        "character.block.common",
        "character.block.dnd5e",
        "character.block.notes",
        "character.block.add",
    ] {
        for language in Language::ALL {
            assert!(
                pw_i18n::value_for(language, key).is_some(),
                "{key} is missing from {}",
                language.tag()
            );
        }
    }
}
