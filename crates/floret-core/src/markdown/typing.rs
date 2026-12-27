//! What the editor makes of `Enter` and `Tab` where more than a character is wanted: lists
//! and quotes go on by themselves, items move in and out, and tables are walked through cell
//! by cell.
//!
//! Like [`super::format`], everything here takes the full text and returns the new one
//! together with the selection to show in it.

use std::ops::Range;

use markdown::mdast::Node;

use super::lines::{
    Edit, LineInfo, apply_edits, columns, covered_lines, leading_digits, line_ending, map_offset,
};
use super::{is_in_code, parse};

/// The marker of an item in its parts: `12`, `. ` and `[x] `.
struct Marker<'a> {
    number: Option<u32>,
    /// How long the number is.
    digits: usize,
    bullet: &'a str,
    /// Empty if the item is no task.
    check: &'a str,
}

impl<'a> Marker<'a> {
    /// The marker of `line`, if that is an item. A dash alone may still become a line of
    /// dashes, so there has to be a space behind it.
    fn of(text: &'a str, line: &LineInfo) -> Option<Self> {
        line.list?;
        let marker = &text[line.list_range()];
        let (bullet, check) = marker.split_at(marker.find('[').unwrap_or(marker.len()));
        let digits = leading_digits(bullet.as_bytes());
        let (number, bullet) = bullet.split_at(digits);
        let is_item = bullet.ends_with([' ', '\t']) && !is_thematic_break(text, line);
        is_item.then(|| Self {
            number: number.parse().ok(),
            digits,
            bullet,
            check,
        })
    }

    /// Number and bullet of an item behind this one.
    fn next(&self) -> String {
        match self.number {
            Some(number) => format!("{}{}", number.saturating_add(1), self.bullet),
            None => self.bullet.to_owned(),
        }
    }
}

/// What `Enter` does at `cursor` in a list, a task or a quote. `None` where a plain line
/// break is right: in other text, in code, and in front of the marker.
///
/// - The new line starts with the same prefix. Numbers count on, also those of the items
///   behind it, and the box of a task is open.
/// - An item without text ends the list instead: a nested one moves out to the level above
///   it, any other one loses its marker. The same goes for an empty line of a quote.
pub fn continue_line(text: &str, cursor: usize) -> Option<(String, Range<usize>)> {
    let cursor = place_of(text, cursor);
    let line = line_at(text, cursor);
    if line.list.is_none() && !line.quoted() {
        return None;
    }
    let start = line.range.start;
    let in_code = is_in_code(text, start + line.head);
    let marker = Marker::of(text, &line).filter(|_| !in_code);
    let content_start = match marker {
        Some(_) => line.list_range().end,
        None if line.quoted() => start + line.head,
        None => return None,
    };
    if cursor < content_start {
        return None;
    }

    let head = &text[start..start + line.head];
    if !in_code && text[content_start..line.range.end].trim().is_empty() {
        let prefix = marker.map_or_else(String::new, |_| outer_prefix(text, &line));
        let end = start + prefix.len();
        let edits = [Edit::new(line.range.clone(), prefix)];
        return Some((apply_edits(text, &edits), end..end));
    }

    let prefix = match &marker {
        Some(marker) if marker.check.is_empty() => format!("{head}{}", marker.next()),
        Some(marker) => format!("{head}{}[ ] ", marker.next()),
        // A quote that is written as `>text` goes on as `> `.
        None if head.ends_with('>') => format!("{head} "),
        None => head.to_owned(),
    };
    let insert = format!("{}{prefix}", line_ending(text));
    let end = cursor + insert.len();
    let rest = &text[cursor..line.range.end];
    let spaces = rest.len() - rest.trim_start_matches([' ', '\t']).len();
    let mut edits = vec![Edit::new(cursor..cursor + spaces, insert)];
    if let Some(marker) = &marker {
        edits.extend(renumber_behind(text, &line, marker, 1));
    }
    Some((apply_edits(text, &edits), end..end))
}

/// Where `Tab` moves an item of a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemMove {
    /// Below the item above it.
    In,
    /// Next to the item that it is below of.
    Out,
}

/// Moves the item at `cursor` and everything below it one level. It takes the marker of
/// the items it comes to. Where there is no such level, nothing changes. `None` outside of
/// lists.
pub fn move_item(text: &str, cursor: usize, to: ItemMove) -> Option<(String, Range<usize>)> {
    let cursor = place_of(text, cursor);
    let line = line_at(text, cursor);
    let marker = Marker::of(text, &line)?;
    if is_in_code(text, line.range.start + line.head) {
        return None;
    }
    let indent = indent_of(text, &line);
    let Some((new_indent, bullet)) = (match to {
        ItemMove::In => level_below(text, &line, &marker),
        ItemMove::Out => level_above(text, &line, &marker),
    }) else {
        return Some((text.to_owned(), cursor..cursor));
    };

    let place = line.indent_range().start..line.list_range().end;
    let prefix = format!("{}{bullet}{}", " ".repeat(new_indent), marker.check);
    let mut edits = vec![Edit::new(place, prefix)];
    let behind = covered_lines(text, &(line.range.end..text.len()));
    let below = behind.iter().skip(1).take_while(|other| {
        other.blank || (other.depth == line.depth && indent_of(text, other) > indent)
    });
    for other in below.filter(|other| !other.blank) {
        let moved = (indent_of(text, other) + new_indent).saturating_sub(indent);
        edits.push(Edit::new(other.indent_range(), " ".repeat(moved)));
    }
    if to == ItemMove::In {
        edits.extend(renumber_behind(text, &line, &marker, -1));
    }
    let cursor = map_offset(&edits, cursor);
    Some((apply_edits(text, &edits), cursor..cursor))
}

/// Indentation and bullet of `line` below the item above it. `None` if there is none.
fn level_below(text: &str, line: &LineInfo, marker: &Marker) -> Option<(usize, String)> {
    let indent = indent_of(text, line);
    let (below, others): (Vec<_>, Vec<_>) =
        lines_above(text, line).partition(|other| indent_of(text, other) > indent);
    let parent = others.first()?;
    Marker::of(text, parent)?;
    if indent_of(text, parent) != indent {
        return None;
    }
    let new_indent = indent + parent.content_width(text);
    // The last one of those that are below that item already.
    let sibling = below
        .iter()
        .filter(|other| other.range.start > parent.range.start)
        .find(|other| indent_of(text, other) <= new_indent)
        .and_then(|other| Marker::of(text, other));
    let bullet = match (sibling, marker.number) {
        (Some(sibling), _) => sibling.next(),
        (None, Some(_)) => format!("1{}", marker.bullet),
        (None, None) => marker.bullet.to_owned(),
    };
    Some((new_indent, bullet))
}

/// Indentation and bullet of `line` next to the item that it is below of. `None` if it is
/// not below of anything.
fn level_above(text: &str, line: &LineInfo, marker: &Marker) -> Option<(usize, String)> {
    let indent = indent_of(text, line);
    let above = lines_above(text, line).find(|other| indent_of(text, other) < indent);
    let parent = above.as_ref().and_then(|above| Marker::of(text, above));
    match (above.as_ref(), parent) {
        (Some(above), Some(parent)) => Some((indent_of(text, above), parent.next())),
        _ if indent == 0 => None,
        _ => {
            let bullet = marker.number.map(|number| number.to_string());
            Some((
                0,
                format!("{}{}", bullet.unwrap_or_default(), marker.bullet),
            ))
        }
    }
}

/// `cursor` where it makes sense: between two characters, and not inside of a line break.
fn place_of(text: &str, cursor: usize) -> usize {
    let cursor = text.floor_char_boundary(cursor);
    let is_in_break = text[..cursor].ends_with('\r') && text[cursor..].starts_with('\n');
    cursor - usize::from(is_in_break)
}

fn line_at(text: &str, position: usize) -> LineInfo {
    let start = text[..position].rfind('\n').map_or(0, |i| i + 1);
    let end = text[position..]
        .find('\n')
        .map_or(text.len(), |i| position + i);
    let end = start + text[start..end].trim_suffix('\r').len();
    LineInfo::parse(text, start..end)
}

fn indent_of(text: &str, line: &LineInfo) -> usize {
    columns(&text[line.indent_range()])
}

/// The lines above `line` in the same quote, from the nearest one on, without blank ones.
fn lines_above(text: &str, line: &LineInfo) -> impl Iterator<Item = LineInfo> + use<> {
    let (start, depth) = (line.range.start, line.depth);
    covered_lines(text, &(0..start))
        .into_iter()
        .rev()
        .filter(move |other| other.range.end < start && !other.blank)
        .take_while(move |other| other.depth == depth)
}

/// Whether the line only separates (`- - -`, `***`), though it starts like an item.
fn is_thematic_break(text: &str, line: &LineInfo) -> bool {
    let body = &text[line.range.start + line.head..line.range.end];
    let marks: Vec<u8> = body
        .bytes()
        .filter(|byte| !matches!(byte, b' ' | b'\t'))
        .collect();
    marks.len() >= 3
        && matches!(marks[0], b'-' | b'*' | b'_')
        && marks.iter().all(|mark| *mark == marks[0])
}

/// What an empty item starts with once it has left its list: the marker of the level above
/// it, or only the quote that it stands in.
fn outer_prefix(text: &str, line: &LineInfo) -> String {
    let indent = indent_of(text, line);
    let parent = lines_above(text, line).find(|other| indent_of(text, other) < indent);
    let marker = parent.and_then(|parent| {
        let marker = Marker::of(text, &parent)?;
        let head = &text[parent.range.start..parent.range.start + parent.head];
        let check = if marker.check.is_empty() { "" } else { "[ ] " };
        Some(format!("{head}{}{check}", marker.next()))
    });
    marker.unwrap_or_else(|| {
        let quote = line.range.start..line.range.start + line.indent.min(line.head);
        text[quote].to_owned()
    })
}

/// Changes the numbers of the items behind `line`, which has `marker`, by `by`, as far as
/// they were counted without a gap.
fn renumber_behind(text: &str, line: &LineInfo, marker: &Marker, by: i32) -> Vec<Edit> {
    let Some(mut last) = marker.number else {
        return Vec::new();
    };
    let indent = indent_of(text, line);
    let mut edits = Vec::new();
    let behind = covered_lines(text, &(line.range.end..text.len()));
    for other in behind.iter().skip(1).filter(|other| !other.blank) {
        let other_indent = indent_of(text, other);
        if other.depth == line.depth && other_indent > indent {
            continue;
        }
        let next = Marker::of(text, other).filter(|next| {
            (other.depth, other_indent) == (line.depth, indent)
                && next.number == last.checked_add(1)
                && next.bullet == marker.bullet
        });
        let Some(next) = next else {
            break;
        };
        last = last.saturating_add(1);
        let start = other.list_range().start;
        let number = last.saturating_add_signed(by);
        edits.push(Edit::new(start..start + next.digits, number.to_string()));
    }
    edits
}

/// Which way `Tab` goes through a table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CellStep {
    Next,
    Previous,
}

/// Where `Tab` leads from `cursor` in a table: to the content of the next cell, or of the
/// previous one. Behind the last cell there is a new row. `None` outside of tables.
pub fn step_cell(text: &str, cursor: usize, step: CellStep) -> Option<(String, Range<usize>)> {
    let cursor = place_of(text, cursor);
    let line = line_at(text, cursor);
    // This is asked for every `Tab`, and saying no should cost nothing.
    if !text[line.range.clone()].contains('|') {
        return None;
    }
    let table = table_around(text, cursor, &line)?;
    let lines = covered_lines(text, &table);
    // The second line only says how the columns are aligned.
    let rows: Vec<Vec<Range<usize>>> = lines
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != 1)
        .map(|(_, line)| cells(text, line))
        .collect();
    let all: Vec<&Range<usize>> = rows.iter().flatten().collect();
    let current = all.iter().rposition(|cell| cell.start <= cursor);
    let target = match step {
        CellStep::Next => current.map_or(0, |current| current + 1),
        CellStep::Previous => current.unwrap_or(0).saturating_sub(1),
    };
    if let Some(cell) = all.get(target) {
        return Some((text.to_owned(), content_of(text, cell)));
    }

    let last = lines.last()?;
    let columns = rows.first()?.len();
    let head = &text[last.range.start..last.range.start + last.head];
    let start = format!("{}{head}| ", line_ending(text));
    let row = format!("{start} |{}", "  |".repeat(columns.saturating_sub(1)));
    let end = last.range.end;
    let first_cell = end + start.len();
    let edits = [Edit::new(end..end, row)];
    Some((apply_edits(text, &edits), first_cell..first_cell))
}

/// The table that `position`, which is in `line`, belongs to.
fn table_around(text: &str, position: usize, line: &LineInfo) -> Option<Range<usize>> {
    fn walk(node: &Node, position: usize) -> Option<Range<usize>> {
        let at = node.position()?;
        let range = at.start.offset..at.end.offset;
        if !(range.start..=range.end).contains(&position) {
            return None;
        }
        if matches!(node, Node::Table(_)) {
            return Some(range);
        }
        let mut children = node.children()?.iter();
        children.find_map(|child| walk(child, position))
    }

    // The spaces around a row are not part of the table.
    let end = line.range.start + text[line.range.clone()].trim_end().len();
    let start = line.list_range().end.min(end);
    walk(&parse(text)?, position.clamp(start, end))
}

/// What is between the bars of a row.
fn cells(text: &str, row: &LineInfo) -> Vec<Range<usize>> {
    let start = row.list_range().end;
    let body = text[start..row.range.end].trim_end();
    let mut cells = Vec::new();
    let mut cell_start = start;
    let mut is_escaped = false;
    for (at, byte) in body.bytes().enumerate() {
        if byte == b'|' && !is_escaped {
            // There is no cell in front of a bar that opens the row.
            if at > 0 {
                cells.push(cell_start..start + at);
            }
            cell_start = start + at + 1;
        }
        is_escaped = byte == b'\\' && !is_escaped;
    }
    let end = start + body.len();
    if cell_start < end {
        cells.push(cell_start..end);
    }
    cells
}

/// `cell` without the spaces around it. An empty one is entered behind its first space.
fn content_of(text: &str, cell: &Range<usize>) -> Range<usize> {
    let source = &text[cell.clone()];
    let content = source.trim();
    if content.is_empty() {
        let at = cell.start + usize::from(source.starts_with(' '));
        return at..at;
    }
    let start = cell.start + source.len() - source.trim_start().len();
    start..start + content.len()
}

#[cfg(test)]
mod tests {
    use super::CellStep::{Next, Previous};
    use super::*;

    /// Splits `marked` into its text and the cursor, which is `‸`.
    fn unmark(marked: &str) -> (String, usize) {
        let cursor = marked.find('‸').expect("a cursor");
        (marked.replacen('‸', "", 1), cursor)
    }

    /// The other way round, with a selection in `«»`.
    fn mark((text, selection): (String, Range<usize>)) -> String {
        let (before, after) = (&text[..selection.start], &text[selection.end..]);
        match &text[selection] {
            "" => format!("{before}‸{after}"),
            selected => format!("{before}«{selected}»{after}"),
        }
    }

    fn enter(marked: &str) -> Option<String> {
        let (text, cursor) = unmark(marked);
        continue_line(&text, cursor).map(mark)
    }

    fn assert_enter(marked: &str, expected: &str) {
        assert_eq!(enter(marked).as_deref(), Some(expected), "{marked:?}");
    }

    #[test]
    fn every_place_has_an_answer_that_can_be_shown() {
        let texts = [
            "",
            "\r\n",
            "- a\r\n- [x] 花\r\n\r\n> 1. 引用\r\n> \r\n",
            "| 花 | b |\r\n|---|---|\r\n| 1 | 2",
            "-",
            "1.\n  * * *\n-\t🌸",
        ];
        let steps: [fn(&str, usize) -> Option<(String, Range<usize>)>; 5] = [
            continue_line,
            |text, cursor| move_item(text, cursor, ItemMove::In),
            |text, cursor| move_item(text, cursor, ItemMove::Out),
            |text, cursor| step_cell(text, cursor, Next),
            |text, cursor| step_cell(text, cursor, Previous),
        ];
        for text in texts {
            for cursor in 0..=text.len() + 1 {
                for (out, selection) in steps.iter().filter_map(|step| step(text, cursor)) {
                    assert!(out.get(selection).is_some(), "{text:?} at {cursor}");
                }
            }
        }
        // Inside of a line break is as good as in front of it.
        assert_eq!(
            continue_line("- a\r\n- b", 4),
            continue_line("- a\r\n- b", 3)
        );
    }

    #[test]
    fn items_go_on_with_their_marker() {
        assert_enter("- milk‸", "- milk\n- ‸");
        assert_enter("* milk‸", "* milk\n* ‸");
        assert_enter("- [x] milk‸", "- [x] milk\n- [ ] ‸");
        assert_enter("1. milk‸", "1. milk\n2. ‸");
        assert_enter("9) milk‸", "9) milk\n10) ‸");
        assert_enter("1. [X] milk‸", "1. [X] milk\n2. [ ] ‸");
        assert_enter("- a\n  - b‸\n- c", "- a\n  - b\n  - ‸\n- c");
        assert_enter("> quoted‸", "> quoted\n> ‸");
        assert_enter(">quoted‸", ">quoted\n> ‸");
        assert_enter("> - a‸", "> - a\n> - ‸");
        assert_enter("> > a‸", "> > a\n> > ‸");
        assert_enter("- a‸\r\n- b", "- a\r\n- ‸\r\n- b");
    }

    #[test]
    fn text_behind_the_cursor_moves_to_the_new_item() {
        assert_enter("- oat‸ milk", "- oat\n- ‸milk");
        assert_enter("- ‸milk", "- \n- ‸milk");
        assert_enter("- 買票‸訂位", "- 買票\n- ‸訂位");
        assert_enter("> one‸ two", "> one\n> ‸two");
    }

    #[test]
    fn numbers_behind_a_new_item_count_on() {
        assert_enter(
            "1. a‸\n2. b\n   - x\n\n3. c\n5. e",
            "1. a\n2. ‸\n3. b\n   - x\n\n4. c\n5. e",
        );
        // Of another list, or of another kind.
        assert_enter("1. a‸\n\ntext\n\n2. b", "1. a\n2. ‸\n\ntext\n\n2. b");
        assert_enter("1. a‸\n2) b", "1. a\n2. ‸\n2) b");
        assert_enter("- 1. a‸\n2. b", "- 1. a\n- ‸\n2. b");
    }

    #[test]
    fn an_item_without_text_ends_the_list() {
        assert_enter("- a\n- ‸", "- a\n‸");
        assert_enter("- [ ] a\n- [ ] ‸", "- [ ] a\n‸");
        assert_enter("- [ ] a\n- [ ]‸", "- [ ] a\n‸");
        assert_enter("1. a\n2. ‸\ntext", "1. a\n‸\ntext");
        assert_enter("> a\n> ‸", "> a\n‸");
        assert_enter("> a\n>‸", "> a\n‸");
        assert_enter("> - a\n> - ‸", "> - a\n> ‸");
        // A nested one goes on one level further out.
        assert_enter("- a\n  - b\n  - ‸", "- a\n  - b\n- ‸");
        assert_enter("3. a\n   - b\n   - ‸", "3. a\n   - b\n4. ‸");
        assert_enter("- a\n  - b\n    - ‸", "- a\n  - b\n  - ‸");
        assert_enter("- [x] a\n  - ‸", "- [x] a\n- [ ] ‸");
        assert_enter("> - a\n>   - ‸", "> - a\n> - ‸");
        assert_enter("text\n  - ‸", "text\n‸");
    }

    #[test]
    fn everything_else_keeps_its_plain_line_break() {
        for marked in [
            "‸",
            "text‸",
            "# Title‸",
            "-‸",
            "- - -‸",
            "* * *‸",
            "-text‸",
            "1.5 liters‸",
            "```\n- code\n- code‸",
            "    - code‸",
            // In front of the text of an item.
            "‸- milk",
            "-‸ milk",
            "- [‸ ] milk",
            "‸> text",
        ] {
            assert_eq!(enter(marked), None, "{marked:?}");
        }
        assert_enter("```\ncode\n```\n- a‸", "```\ncode\n```\n- a\n- ‸");
    }

    #[test]
    fn code_in_a_quote_stays_in_it() {
        assert_enter("> ```\n>   - a‸\n> ```", "> ```\n>   - a\n>   ‸\n> ```");
        assert_enter("> ```\n> ‸\n> ```", "> ```\n> \n> ‸\n> ```");
    }

    fn moved(marked: &str, to: ItemMove) -> Option<String> {
        let (text, cursor) = unmark(marked);
        move_item(&text, cursor, to).map(mark)
    }

    #[test]
    fn an_item_moves_below_the_one_above_it() {
        for (before, after) in [
            ("- a\n- ‸", "- a\n  - ‸"),
            ("- a\n- [x] b‸", "- a\n  - [x] b‸"),
            ("- a\n  - b\n- ‸c", "- a\n  - b\n  - ‸c"),
            ("- a\n  1. b\n- ‸c", "- a\n  1. b\n  2. ‸c"),
            ("1. a\n2. b‸\n3. c", "1. a\n   1. b‸\n2. c"),
            ("1. a\n   1. b\n2. c‸", "1. a\n   1. b\n   2. c‸"),
            ("10. a\n11. b‸", "10. a\n    1. b‸"),
            ("> - a\n> - b‸", "> - a\n>   - b‸"),
            // What is below it goes with it.
            (
                "- a\n- b‸\n  - c\n\n  d\n- e",
                "- a\n  - b‸\n    - c\n\n    d\n- e",
            ),
        ] {
            let result = moved(before, ItemMove::In);
            assert_eq!(result.as_deref(), Some(after), "{before:?}");
        }
    }

    #[test]
    fn an_item_moves_out_next_to_the_one_it_was_below_of() {
        for (before, after) in [
            ("- a\n  - ‸", "- a\n- ‸"),
            ("- a\n  - [x] b‸", "- a\n- [x] b‸"),
            ("1. a\n   - b‸", "1. a\n2. b‸"),
            ("- a\n  - b\n    - c‸", "- a\n  - b\n  - c‸"),
            ("- a\n  - b‸\n    - c", "- a\n- b‸\n  - c"),
            ("text\n  - a‸", "text\n- a‸"),
        ] {
            let result = moved(before, ItemMove::Out);
            assert_eq!(result.as_deref(), Some(after), "{before:?}");
        }
    }

    #[test]
    fn an_item_stays_where_there_is_no_other_level() {
        for marked in ["- a‸", "- a\n  - b‸", "text\n- a‸"] {
            let result = moved(marked, ItemMove::In);
            assert_eq!(result.as_deref(), Some(marked));
        }
        let result = moved("- a‸", ItemMove::Out);
        assert_eq!(result.as_deref(), Some("- a‸"));
        for marked in ["text‸", "-‸", "* * *‸", "```\n- a‸\n```"] {
            assert_eq!(moved(marked, ItemMove::In), None, "{marked:?}");
        }
    }

    fn assert_tab(marked: &str, step: CellStep, expected: &str) {
        let (text, cursor) = unmark(marked);
        let result = step_cell(&text, cursor, step).map(mark);
        assert_eq!(result.as_deref(), Some(expected), "{marked:?}");
    }

    #[test]
    fn tab_walks_through_the_cells_of_a_table() {
        let table = |[a, b, c, d]: [&str; 4]| {
            format!("text\n\n|{a}|{b}|\n| --- | --- |\n|{c}|{d}|\n\nmore")
        };
        for (before, step, after) in [
            (
                [" a‸ ", " b ", " c ", " d "],
                Next,
                [" a ", " «b» ", " c ", " d "],
            ),
            (
                [" a ", " b‸ ", " long cell ", " d "],
                Next,
                [" a ", " b ", " «long cell» ", " d "],
            ),
            (
                [" a ", " b ", " ‸c ", "  "],
                Next,
                [" a ", " b ", " c ", " ‸ "],
            ),
            (
                [" a ", " b ", " c‸ ", " d "],
                Previous,
                [" a ", " «b» ", " c ", " d "],
            ),
            (
                [" a‸ ", " b ", " c ", " d "],
                Previous,
                [" «a» ", " b ", " c ", " d "],
            ),
        ] {
            assert_tab(&table(before), step, &table(after));
        }
    }

    #[test]
    fn behind_the_last_cell_there_is_a_new_row() {
        assert_tab(
            "| a | b |\n| - | - |\n| c | d‸ |",
            Next,
            "| a | b |\n| - | - |\n| c | d |\n| ‸ |  |",
        );
        assert_tab(
            "> | a |\n> | - |\n> | b‸ |\n\ntext",
            Next,
            "> | a |\n> | - |\n> | b |\n> | ‸ |\n\ntext",
        );
        // Without the bars around it, and with one that is text.
        assert_tab(
            "a | b\n--- | ---\nc \\| c | d‸",
            Next,
            "a | b\n--- | ---\nc \\| c | d\n| ‸ |  |",
        );
        assert_tab(
            "a | b\n--- | ---\nc \\| c‸ | d",
            Next,
            "a | b\n--- | ---\nc \\| c | «d»",
        );
    }

    #[test]
    fn tab_is_left_alone_outside_of_tables() {
        for marked in ["‸", "text‸", "a | b‸", "```\n| a‸ |\n| - |\n```"] {
            let (text, cursor) = unmark(marked);
            assert_eq!(step_cell(&text, cursor, Next), None, "{marked:?}");
        }
    }
}
