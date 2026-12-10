//! Markdown highlighting for the note editor.
//!
//! The editor is a plain multi-line field, not a code editor: it has no
//! syntax-highlighting pipeline. It does accept text decorations — byte
//! ranges with a GPUI `HighlightStyle` — and the element composes them over
//! the text and re-wraps bold runs. This module turns a note body into those
//! ranges.
//!
//! It is a **decoration pass and nothing else**: it reads the body, never
//! writes it, and the editor keeps the platform text input, IME, selection
//! and undo. The ranges follow later edits until the next pass, which runs
//! 150 ms after typing stops.
//!
//! The parser is the same `markdown` crate the store uses, so a heading or a
//! fence is highlighted where the reader would render it.

use gpui_kit::base::input::TextDecoration;
use gpui_kit::{px, FontStyle, FontWeight, HighlightStyle, Hsla, UnderlineStyle};
use markdown::mdast::Node;
use markdown::ParseOptions;

/// The decoration pass for a note body.
///
/// Every range is a UTF-8 byte range into `body`; the function never touches
/// the string. The styles are the theme's own tokens, so the pass changes
/// with the theme like the rest of the chrome.
pub(crate) fn markdown_decorations(body: &str, palette: &Palette) -> Vec<TextDecoration> {
    let Ok(root) = markdown::to_mdast(body, &ParseOptions::gfm()) else {
        return Vec::new();
    };
    let mut decorations = Vec::new();
    walk(&root, body, palette, &mut decorations);
    decorations
}

/// The theme tokens the pass paints with, so the function stays free of GPUI
/// globals and can be tested headlessly.
pub(crate) struct Palette {
    pub foreground: Hsla,
    pub muted: Hsla,
    pub code: Hsla,
    pub link: Hsla,
}

fn style(color: Hsla, weight: Option<FontWeight>, italic: bool) -> HighlightStyle {
    HighlightStyle {
        color: Some(color),
        font_weight: weight,
        font_style: italic.then_some(FontStyle::Italic),
        ..Default::default()
    }
}

fn link_style(color: Hsla) -> HighlightStyle {
    HighlightStyle {
        color: Some(color),
        underline: Some(UnderlineStyle {
            color: Some(color),
            thickness: px(1.0),
            wavy: false,
        }),
        ..Default::default()
    }
}

fn walk(node: &Node, body: &str, palette: &Palette, out: &mut Vec<TextDecoration>) {
    if let Some(position) = node.position() {
        let range = position.start.offset..position.end.offset;
        match node {
            Node::Heading(heading) => {
                if range.end <= body.len() {
                    out.push(TextDecoration::new(
                        range.clone(),
                        style(
                            palette.foreground,
                            Some(if heading.depth <= 2 {
                                FontWeight::BOLD
                            } else {
                                FontWeight::SEMIBOLD
                            }),
                            false,
                        ),
                    ));
                    // The `#` run is a mark, not the heading's word.
                    let line = &body[range.clone()];
                    let marks = line.len() - line.trim_start_matches('#').len();
                    if marks > 0 && range.start + marks <= range.end {
                        out.push(TextDecoration::new(
                            range.start..range.start + marks,
                            style(palette.muted, None, false),
                        ));
                    }
                }
            }
            Node::Code(code) => {
                if range.end <= body.len() {
                    out.push(TextDecoration::new(
                        range.clone(),
                        HighlightStyle {
                            color: Some(palette.muted),
                            background_color: Some(palette.code),
                            ..Default::default()
                        },
                    ));
                    let _ = code;
                }
            }
            Node::InlineCode(_) => {
                if range.end <= body.len() {
                    out.push(TextDecoration::new(
                        range.clone(),
                        HighlightStyle {
                            color: Some(palette.foreground),
                            background_color: Some(palette.code),
                            ..Default::default()
                        },
                    ));
                }
            }
            Node::Strong(_) => {
                if range.end <= body.len() {
                    out.push(TextDecoration::new(
                        range.clone(),
                        style(palette.foreground, Some(FontWeight::SEMIBOLD), false),
                    ));
                }
            }
            Node::Emphasis(_) => {
                if range.end <= body.len() {
                    out.push(TextDecoration::new(
                        range.clone(),
                        style(palette.foreground, None, true),
                    ));
                }
            }
            Node::Link(_) | Node::LinkReference(_) => {
                if range.end <= body.len() {
                    out.push(TextDecoration::new(range.clone(), link_style(palette.link)));
                }
            }
            Node::Text(text) => {
                if range.end <= body.len() {
                    for link in wiki_links(&text.value) {
                        let start = range.start + link.0;
                        let end = range.start + link.1;
                        if end <= body.len() {
                            out.push(TextDecoration::new(start..end, link_style(palette.link)));
                        }
                    }
                }
            }
            Node::Blockquote(_) if range.end <= body.len() => {
                out.push(TextDecoration::new(
                    range.clone(),
                    style(palette.muted, None, false),
                ));
            }
            _ => {}
        }
    }
    if let Some(children) = node.children() {
        for child in children {
            walk(child, body, palette, out);
        }
    }
}

/// The `[[…]]` references inside one text run, as byte ranges.
fn wiki_links(text: &str) -> Vec<(usize, usize)> {
    let mut links = Vec::new();
    let mut rest = 0;
    while let Some(start) = text[rest..].find("[[") {
        let start = rest + start;
        let Some(end) = text[start + 2..].find("]]") else {
            break;
        };
        let end = start + 2 + end + 2;
        links.push((start, end));
        rest = end;
    }
    links
}

#[cfg(test)]
mod tests {
    use super::*;

    fn palette() -> Palette {
        Palette {
            foreground: gpui_kit::rgb(0x111111).into(),
            muted: gpui_kit::rgb(0x777777).into(),
            code: gpui_kit::rgb(0xeeeeee).into(),
            link: gpui_kit::rgb(0x2255ff).into(),
        }
    }

    #[test]
    fn a_pass_covers_headings_code_links_and_wikilinks() {
        let body = "# The Gate\n\nText with `code` and [[Rowan|the captain]].\n\n```rust\nfn main() {}\n```\n\n[site](https://example.com)\n";
        let palette = palette();
        let decorations = markdown_decorations(body, &palette);
        assert!(!decorations.is_empty());
        for decoration in &decorations {
            assert!(!decoration.range.is_empty());
            assert!(decoration.range.end <= body.len());
            assert!(body.is_char_boundary(decoration.range.start));
            assert!(body.is_char_boundary(decoration.range.end));
        }
        let has_bold = decorations
            .iter()
            .any(|decoration| decoration.style.font_weight.is_some());
        let has_code = decorations
            .iter()
            .any(|decoration| decoration.style.background_color.is_some());
        let has_link = decorations
            .iter()
            .any(|decoration| decoration.style.underline.is_some());
        assert!(has_bold, "the heading is bold");
        assert!(
            has_code,
            "the fence and the code span are on the code surface"
        );
        assert!(has_link, "the link and the wikilink are underlined");
    }

    #[test]
    fn the_pass_never_rewrites_the_source() {
        let body = "# Keep\n\nThe gate is [[Rowan|the captain]].\n\n- [x] done\n\n```rust\nfn main() {}\n```\n";
        let before = body.to_string();
        let _ = markdown_decorations(body, &palette());
        assert_eq!(body, before, "the decoration pass is read-only");
        let before_bytes = body.as_bytes().to_vec();
        let _ = markdown_decorations(body, &palette());
        assert_eq!(body.as_bytes(), before_bytes.as_slice());
    }

    #[test]
    fn malformed_markdown_is_decorated_or_left_alone_but_never_panics() {
        for body in ["", "[[unclosed", "```\n", "#", "**"] {
            let _ = markdown_decorations(body, &palette());
        }
    }

    /// The pass on a 100 KB body, timed. Ignored by default: it is a
    /// measurement, not a check. Run with
    /// `cargo test -p pw-desktop --lib the_hundred -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn the_hundred_kilobyte_pass() {
        let mut body = String::new();
        while body.len() < 100_000 {
            body.push_str("## A heading\n\nThe gate is [[Rowan|the captain]] and `code`.\n\n- [ ] a task\n\n```rust\nfn main() {}\n```\n\n");
        }
        let palette = palette();
        let start = std::time::Instant::now();
        let mut count = 0;
        for _ in 0..20 {
            count += markdown_decorations(&body, &palette).len();
        }
        let elapsed = start.elapsed() / 20;
        println!(
            "100 KB body, {} bytes, {} decorations: {:.3} ms per pass",
            body.len(),
            count / 20,
            elapsed.as_secs_f64() * 1000.0
        );
    }
}
