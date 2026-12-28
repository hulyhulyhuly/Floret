//! Callouts: quotes that say on their first line what they are for.

/// The first line of a callout, such as `[!tip]- Title`. GitHub knows five names, and nothing
/// behind the brackets. The rest is what Obsidian has added.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalloutMarker<'a> {
    pub name: &'a str,
    /// Whether the callout is open to begin with. `None` if it cannot be folded.
    pub is_open: Option<bool>,
    /// Markdown, or nothing.
    pub title: &'a str,
}

/// Reads the first line of a quote, without the `>`.
pub fn callout_marker(line: &str) -> Option<CalloutMarker<'_>> {
    let (name, rest) = line.strip_prefix("[!")?.split_once(']')?;
    // Themes for Obsidian have more to say about the look: `[!note|wide]`.
    let name = name.split_once('|').map_or(name, |(name, _)| name).trim();
    let is_name = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | ' ');
    if name.is_empty() || !name.chars().all(is_name) {
        return None;
    }
    let (is_open, title) = match rest.split_at_checked(1) {
        Some(("+", title)) => (Some(true), title),
        Some(("-", title)) => (Some(false), title),
        _ => (None, rest),
    };
    // `[!note](address)` is a link.
    let is_marker = title.is_empty() || title.starts_with(char::is_whitespace);
    is_marker.then(|| CalloutMarker {
        name,
        is_open,
        title: title.trim(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_line_says_what_a_callout_is() {
        let read =
            |line| callout_marker(line).map(|marker| (marker.name, marker.is_open, marker.title));
        assert_eq!(read("[!NOTE]"), Some(("NOTE", None, "")));
        assert_eq!(read("[!tip] A title  "), Some(("tip", None, "A title")));
        assert_eq!(read("[!faq]- Why?"), Some(("faq", Some(false), "Why?")));
        assert_eq!(read("[!todo]+"), Some(("todo", Some(true), "")));
        assert_eq!(
            read("[!info|wide]+ 標題"),
            Some(("info", Some(true), "標題"))
        );
        assert_eq!(read("[!提示]- 標題"), Some(("提示", Some(false), "標題")));
        for line in [
            "",
            "[note]",
            "[!]",
            "[![badge](a.svg)](b)",
            "[!note](address)",
            "[!note]標題",
            "[!note",
            " [!note]",
        ] {
            assert_eq!(read(line), None, "{line}");
        }
    }
}
