//! The structure of single lines, and edits of a text: what the toolbar and the keyboard
//! have in common.

use std::ops::Range;

pub(super) fn line_ending(text: &str) -> &'static str {
    if text.contains("\r\n") { "\r\n" } else { "\n" }
}

pub(super) fn leading_run(s: &str, byte: u8) -> usize {
    s.bytes().take_while(|&b| b == byte).count()
}

/// A replacement of `range` by `insert`. Lists of edits are sorted and
/// non-overlapping.
pub(super) struct Edit {
    pub range: Range<usize>,
    pub insert: String,
}

impl Edit {
    pub fn new(range: Range<usize>, insert: impl Into<String>) -> Self {
        Self {
            range,
            insert: insert.into(),
        }
    }
}

pub(super) fn apply_edits(text: &str, edits: &[Edit]) -> String {
    let mut out = String::with_capacity(text.len() + edits.len() * 8);
    let mut copied = 0;
    for edit in edits {
        out.push_str(&text[copied..edit.range.start]);
        out.push_str(&edit.insert);
        copied = edit.range.end;
    }
    out.push_str(&text[copied..]);
    out
}

/// Maps an offset in the original text to the edited text. An offset inside
/// a replaced range moves to the end of its replacement, and one at an
/// insertion point moves past the insertion, so a cursor at the start of a
/// line ends up after a newly inserted list marker.
pub(super) fn map_offset(edits: &[Edit], pos: usize) -> usize {
    let (mut removed, mut added) = (0, 0);
    for edit in edits {
        if pos < edit.range.start {
            break;
        }
        if pos < edit.range.end {
            return edit.range.start - removed + added + edit.insert.len();
        }
        removed += edit.range.len();
        added += edit.insert.len();
    }
    pos - removed + added
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ListMarker {
    Bullet,
    Ordered,
    Task,
}

/// Structure of one line: `<indent and blockquote markers><list marker><heading marker>text`.
#[derive(Debug)]
pub(super) struct LineInfo {
    /// Absolute range of the line's content, excluding the line break.
    pub range: Range<usize>,
    /// Length of leading whitespace and blockquote markers.
    pub head: usize,
    /// Number of blockquote markers.
    pub depth: usize,
    /// Where the indentation starts: after the blockquote markers and the one
    /// space that belongs to the last of them.
    pub indent: usize,
    pub list: Option<(ListMarker, usize)>,
    /// Heading level and marker length, after any list marker.
    pub heading: Option<(u8, usize)>,
    pub blank: bool,
}

impl LineInfo {
    pub fn parse(text: &str, range: Range<usize>) -> Self {
        let line = &text[range.clone()];
        let bytes = line.as_bytes();
        let mut head = 0;
        let mut depth = 0;
        let mut indent = 0;
        loop {
            while matches!(bytes.get(head), Some(b' ' | b'\t')) {
                head += 1;
            }
            if bytes.get(head) == Some(&b'>') {
                depth += 1;
                head += 1;
                indent = head + usize::from(bytes.get(head) == Some(&b' '));
            } else {
                break;
            }
        }
        let list = parse_list_marker(&line[head..]);
        let list_len = list.map_or(0, |(_, len)| len);
        let heading = parse_heading(&line[head + list_len..]);
        Self {
            range,
            head,
            depth,
            indent,
            list,
            heading,
            blank: line.trim().is_empty(),
        }
    }

    pub fn quoted(&self) -> bool {
        self.depth > 0
    }

    /// Where the text starts, after every block prefix.
    pub fn body_start(&self) -> usize {
        self.list_range().end + self.heading.map_or(0, |(_, len)| len)
    }

    /// Absolute range of the indentation before the list marker or text.
    pub fn indent_range(&self) -> Range<usize> {
        self.range.start + self.indent.min(self.head)..self.range.start + self.head
    }

    /// Columns from the marker to the content that nested lines align with.
    /// A plain line counts like a bullet, so that toggling a list off and on
    /// again keeps its nesting.
    pub fn content_width(&self, text: &str) -> usize {
        if self.list.is_none() {
            return 2;
        }
        match leading_digits(&text.as_bytes()[self.list_range()]) {
            0 => 2,
            digits => digits + 2,
        }
    }

    pub fn list_kind(&self) -> Option<ListMarker> {
        self.list.map(|(kind, _)| kind)
    }

    /// Absolute range of the list marker (empty, at the content start, if
    /// there is none).
    pub fn list_range(&self) -> Range<usize> {
        let start = self.range.start + self.head;
        start..start + self.list.map_or(0, |(_, len)| len)
    }
}

fn parse_list_marker(rest: &str) -> Option<(ListMarker, usize)> {
    let bytes = rest.as_bytes();
    let (kind, marker_len) = match bytes.first()? {
        b'-' | b'*' | b'+' => (ListMarker::Bullet, 1),
        b'0'..=b'9' => {
            let digits = leading_digits(bytes);
            if digits > 9 || !matches!(bytes.get(digits), Some(b'.' | b')')) {
                return None;
            }
            (ListMarker::Ordered, digits + 1)
        }
        _ => return None,
    };
    match bytes.get(marker_len) {
        None => return Some((kind, marker_len)),
        Some(b' ' | b'\t') => {}
        Some(_) => return None,
    }
    let len = marker_len + 1;
    let tail = &bytes[len..];
    let is_task = tail.len() >= 3
        && tail[0] == b'['
        && matches!(tail[1], b' ' | b'x' | b'X')
        && tail[2] == b']'
        && matches!(tail.get(3), None | Some(b' ' | b'\t'));
    if is_task {
        Some((ListMarker::Task, len + 3 + usize::from(tail.len() > 3)))
    } else {
        Some((kind, len))
    }
}

pub(super) fn leading_digits(bytes: &[u8]) -> usize {
    bytes.iter().take_while(|b| b.is_ascii_digit()).count()
}

fn parse_heading(rest: &str) -> Option<(u8, usize)> {
    let hashes = leading_run(rest, b'#');
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let level = u8::try_from(hashes).ok()?;
    match rest.as_bytes().get(hashes) {
        None => Some((level, hashes)),
        Some(b' ' | b'\t') => Some((level, hashes + 1)),
        Some(_) => None,
    }
}

/// Lines touched by `selection`. A non-empty selection ending right at the
/// start of a line does not include that line, matching how editors treat
/// a selection of whole lines.
pub(super) fn covered_lines(text: &str, selection: &Range<usize>) -> Vec<LineInfo> {
    let mut start = text[..selection.start].rfind('\n').map_or(0, |i| i + 1);
    let last = if selection.end > selection.start && text[..selection.end].ends_with('\n') {
        selection.end - 1
    } else {
        selection.end
    };

    let mut lines = Vec::new();
    loop {
        let newline = text[start..].find('\n').map(|i| start + i);
        let end = match newline {
            Some(i) if i > start && text.as_bytes()[i - 1] == b'\r' => i - 1,
            Some(i) => i,
            None => text.len(),
        };
        lines.push(LineInfo::parse(text, start..end));
        match newline {
            Some(i) if i < last => start = i + 1,
            _ => break,
        }
    }
    lines
}

/// Width of indentation, with tab stops every four columns as in CommonMark.
pub(super) fn columns(indentation: &str) -> usize {
    indentation.chars().fold(0, |column, c| {
        if c == '\t' {
            column + 4 - column % 4
        } else {
            column + 1
        }
    })
}
