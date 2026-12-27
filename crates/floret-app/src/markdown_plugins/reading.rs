//! A text the way that Floret reads it, and the way that `TextView` does.

use std::ops::Range;

use markdown::mdast::{ListItem, Node};

pub(super) struct Reading {
    /// Says what is a task, a link or a tag everywhere else in Floret.
    pub stored: Node,
    /// Only if `TextView` reads it differently.
    shown: Option<Node>,
}

impl Reading {
    /// `None` if the parser gives up, which it never should.
    pub fn of(source: &str, raw_html: bool) -> Option<Self> {
        let stored = floret_core::markdown::parse(source)?;
        // Reading takes most of the time, and hardly any note is read differently.
        let is_read_alike = raw_html && !source.contains("$$");
        let shown = if is_read_alike {
            None
        } else {
            read_as_shown(source, raw_html)
        };
        Some(Self { stored, shown })
    }

    pub fn shown(&self) -> &Node {
        self.shown.as_ref().unwrap_or(&self.stored)
    }

    /// Where the tasks start, in document order: the order `toggle_task_checkbox` counts in.
    pub fn task_starts(&self) -> Vec<usize> {
        fn walk(node: &Node, starts: &mut Vec<usize>) {
            if let Node::ListItem(ListItem {
                checked: Some(_),
                position: Some(position),
                ..
            }) = node
            {
                starts.push(position.start.offset);
            }
            for child in node.children().into_iter().flatten() {
                walk(child, starts);
            }
        }

        let mut starts = Vec::new();
        walk(&self.stored, &mut starts);
        starts
    }
}

/// Reads a text only the way that `TextView` does: like the core, with what the renderer
/// changes. `$$` blocks show as source. Inline math stays off because the renderer re-reads an
/// unclaimed `$…$` span as ordinary Markdown.
pub(super) fn read_as_shown(source: &str, raw_html: bool) -> Option<Node> {
    let mut options = floret_core::markdown::parse_options();
    options.constructs.math_flow = true;
    options.constructs.html_flow = raw_html;
    options.constructs.html_text = raw_html;
    markdown::to_mdast(source, &options).ok()
}

/// The bytes of a node.
pub(super) fn range_of(node: &Node) -> Option<Range<usize>> {
    let position = node.position()?;
    Some(position.start.offset..position.end.offset)
}
