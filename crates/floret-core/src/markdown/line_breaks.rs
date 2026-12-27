//! Lines that stay lines.
//!
//! Markdown joins the lines of a paragraph. Someone who writes one thing per line does not
//! expect that, so what is shown can be told to break where the text does.

use markdown::mdast::Node;

/// What makes a line break one that Markdown keeps.
pub const HARD_BREAK: &str = "  ";

/// Where [`HARD_BREAK`] has to go into the source of `root` so that every line of a
/// paragraph is shown as one. Sorted, and always in front of a line break.
pub fn soft_breaks(root: &Node, source: &str) -> Vec<usize> {
    fn walk(node: &Node, source: &str, breaks: &mut Vec<usize>) {
        if let Node::Text(_) = node
            && let Some(position) = node.position()
            && let Some(text) = source.get(position.start.offset..position.end.offset)
        {
            let ends = text.match_indices('\n').map(|(at, _)| {
                let at = position.start.offset + at;
                at - usize::from(source[..at].ends_with('\r'))
            });
            breaks.extend(ends);
        }
        for child in node.children().into_iter().flatten() {
            walk(child, source, breaks);
        }
    }

    let mut breaks = Vec::new();
    walk(root, source, &mut breaks);
    breaks
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdown::parse;

    /// `source` with its hard breaks, and every paragraph as it is shown then.
    fn shown(source: &str) -> (String, Vec<String>) {
        fn text_of(node: &Node, out: &mut String) {
            match node {
                Node::Text(text) => out.push_str(&text.value),
                Node::InlineCode(code) => out.push_str(&code.value),
                Node::Break(_) => out.push('⏎'),
                _ => {}
            }
            for child in node.children().into_iter().flatten() {
                text_of(child, out);
            }
        }
        fn paragraphs(node: &Node, found: &mut Vec<String>) {
            if matches!(node, Node::Paragraph(_)) {
                let mut text = String::new();
                text_of(node, &mut text);
                found.push(text);
                return;
            }
            for child in node.children().into_iter().flatten() {
                paragraphs(child, found);
            }
        }

        let mut out = source.to_owned();
        let breaks = soft_breaks(&parse(source).expect("Markdown"), source);
        assert!(breaks.is_sorted());
        for at in breaks.into_iter().rev() {
            out.insert_str(at, HARD_BREAK);
        }
        let mut found = Vec::new();
        paragraphs(&parse(&out).expect("Markdown"), &mut found);
        (out, found)
    }

    #[test]
    fn every_line_of_a_paragraph_stays_one() {
        assert_eq!(shown("買票\n訂位").1, ["買票⏎訂位"]);
        assert_eq!(
            shown("a\r\nb\r\nc"),
            ("a  \r\nb  \r\nc".into(), vec!["a⏎b⏎c".into()])
        );
        assert_eq!(shown("**a**\n`b`\n[c\nd](x)").1, ["a⏎b⏎c⏎d"]);
        assert_eq!(shown("> a\n> b\n\n- c\n  d").1, ["a⏎b", "c⏎d"]);
        // The parser starts a text behind a backslash that opens it.
        assert_eq!(shown("\\*a\nb").1, ["*a⏎b"]);
    }

    #[test]
    fn what_is_no_paragraph_stays_as_it_is() {
        for source in [
            "",
            "one line\n",
            "a  \nb",
            "a\\\nb",
            "a\n\nb",
            "- a\n- b",
            "```\na\nb\n```",
            "    a\n    b",
            "| a |\n| - |\n| b |",
            "---\ntags: a\n---\n",
        ] {
            assert_eq!(shown(source).0, source, "{source:?}");
        }
    }
}
