//! A tag that names the session a window belongs to.
//!
//! Several agents can run the application at once in nested compositors. A
//! window title alone ("Planeweaver — campañas") cannot tell whose run it is,
//! and the compositor tools that clean a run up need to find its window
//! without guessing from focus. `PLANEWEAVER_GPUI_TAG=abc123` appends
//! ` [abc123]` to every title the shell writes, and nothing else changes.
//!
//! The tag is a test hook, like `PLANEWEAVER_GPUI_SIZE` and
//! `PLANEWEAVER_GPUI_THEME`; a normal run leaves it unset and the titles are
//! exactly what the product shows.

/// The environment variable that carries the tag.
pub(crate) const TAG_ENV: &str = "PLANEWEAVER_GPUI_TAG";

/// Append the tag to a title, if there is one.
///
/// The suffix always ends the title, so a reader can find the owner with a
/// plain `ends_with(" [tag]")` test. A blank tag is the same as no tag: an
/// empty `[]` would be an identifier that identifies nothing.
pub(crate) fn with_tag(title: &str, tag: Option<&str>) -> String {
    match tag.map(str::trim).filter(|tag| !tag.is_empty()) {
        Some(tag) => format!("{title} [{tag}]"),
        None => title.to_string(),
    }
}

/// [`with_tag`] with the tag read from the environment.
pub(crate) fn tagged(title: &str) -> String {
    with_tag(title, std::env::var(TAG_ENV).ok().as_deref())
}

#[cfg(test)]
mod tests {
    use super::with_tag;

    #[test]
    fn the_tag_ends_the_title() {
        assert_eq!(
            with_tag("Planeweaver", Some("abc123")),
            "Planeweaver [abc123]"
        );
    }

    #[test]
    fn a_blank_tag_does_not_add_empty_brackets() {
        assert_eq!(with_tag("Planeweaver", Some("")), "Planeweaver");
        assert_eq!(with_tag("Planeweaver", Some("   ")), "Planeweaver");
        assert_eq!(with_tag("Planeweaver", None), "Planeweaver");
    }

    #[test]
    fn the_tag_is_trimmed() {
        assert_eq!(with_tag("A note", Some("  nest-1  ")), "A note [nest-1]");
    }
}
