//! What can be done with the tasks of a note without going to their lines: adding one,
//! taking out those that are done, and starting over with all of them open.
//!
//! What is a task is up to the parser, as for [`super::toggle_task_checkbox`]. What is
//! changed are whole lines and single characters of them, so that everything else stays as
//! it was typed.

use std::ops::Range;

use markdown::mdast::{List, ListItem, Node};

use super::lines::{Edit, apply_edits, covered_lines, leading_digits, line_ending};
use super::{find_task_check, parse, task_items};

/// Adds an open task to the end of a list: that with the task `list_of`, counted as
/// [`super::toggle_task_checkbox`] does, or else the last list of tasks. A note without any
/// gets a list at its end. `None` if `text` is blank.
pub fn add_task(source: &str, list_of: Option<usize>, text: &str) -> Option<String> {
    // Of several lines, only the first one would be in the task for sure.
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        return None;
    }
    let root = parse(source)?;
    let list = list_of
        .and_then(|task| list_with(&root, task))
        .or_else(|| last_list(&root));
    let last = list.and_then(|list| Some((list, Item::of(source, list.children.last()?)?)));
    let Some((list, last)) = last else {
        let body = source.trim_end();
        let end = source.get(body.len()..).unwrap_or_default();
        let gap = if body.is_empty() {
            String::new()
        } else {
            line_ending(source).repeat(2)
        };
        let end = if body.is_empty() { "" } else { end };
        return Some(format!("{body}{gap}- [ ] {text}{end}"));
    };

    let end = line_end(source, last.range.end);
    let prefix = last.prefix(source);
    // A list in which the items stand apart goes on like that.
    let gap = if list.spread {
        format!("{}{}", line_ending(source), prefix.trim_end())
    } else {
        String::new()
    };
    let line = format!(
        "{gap}{}{prefix}{}[ ] {text}",
        line_ending(source),
        last.next_marker(source)
    );
    Some(apply_edits(source, &[Edit::new(end..end, line)]))
}

/// Unticks every task. `None` if there is nothing to untick.
pub fn untick_tasks(source: &str) -> Option<String> {
    let root = parse(source)?;
    let edits: Vec<_> = task_items(&root)
        .into_iter()
        .filter(|item| item.checked == Some(true))
        .filter_map(|item| {
            let check = find_task_check(source.as_bytes(), item.position.as_ref()?.start.offset)?;
            Some(Edit::new(check..check + 1, " "))
        })
        .collect();
    (!edits.is_empty()).then(|| apply_edits(source, &edits))
}

/// Takes out the tasks that are done, with everything that is below them. One that has a
/// task in it that is still open stays. The numbers of a list go on without a gap. `None` if
/// there is nothing to take out.
pub fn clear_done_tasks(source: &str) -> Option<String> {
    let root = parse(source)?;
    let mut clearing = Clearing {
        source,
        lines: covered_lines(source, &(0..source.len()))
            .into_iter()
            .map(|line| Line::new(source, line.range))
            .collect(),
        numbers: Vec::new(),
    };
    clearing.walk(&root);
    clearing.finish()
}

/// The list in which the `task`-th task is.
fn list_with(root: &Node, task: usize) -> Option<&List> {
    let item: *const ListItem = *task_items(root).get(task)?;
    let is_it = |node: &Node| matches!(node, Node::ListItem(other) if std::ptr::eq(item, other));
    lists_in(root)
        .into_iter()
        .find(|list| list.children.iter().any(is_it))
}

/// The list to which a task is added if nobody says which: the last one with tasks, but not
/// one below of another task. Without any it is the one that the note ends with.
fn last_list(root: &Node) -> Option<&List> {
    fn outermost<'a>(node: &'a Node, found: &mut Option<&'a List>) {
        if let Node::List(list) = node
            && has_tasks(list)
        {
            *found = Some(list);
            return;
        }
        for child in node.children().into_iter().flatten() {
            outermost(child, found);
        }
    }

    let mut found = None;
    outermost(root, &mut found);
    found.or_else(|| match root.children()?.last()? {
        Node::List(list) => Some(list),
        _ => None,
    })
}

/// Whether the list has tasks of its own, and not only below of its items.
pub(crate) fn has_tasks(list: &List) -> bool {
    let mut items = list.children.iter();
    items.any(|item| matches!(item, Node::ListItem(item) if item.checked.is_some()))
}

fn lists_in(root: &Node) -> Vec<&List> {
    fn walk<'a>(node: &'a Node, lists: &mut Vec<&'a List>) {
        if let Node::List(list) = node {
            lists.push(list);
        }
        for child in node.children().into_iter().flatten() {
            walk(child, lists);
        }
    }

    let mut lists = Vec::new();
    walk(root, &mut lists);
    lists
}

/// Where the line with `at` ends, without its line break.
fn line_end(source: &str, at: usize) -> usize {
    let end = source[at..].find('\n').map_or(source.len(), |i| at + i);
    at + source[at..end].trim_suffix('\r').len()
}

fn line_start(source: &str, at: usize) -> usize {
    source[..at].rfind('\n').map_or(0, |i| i + 1)
}

/// An item of a list in the text.
struct Item {
    /// From its marker to the end of what is in it.
    range: Range<usize>,
}

impl Item {
    fn of(source: &str, node: &Node) -> Option<Self> {
        let Node::ListItem(ListItem {
            position: Some(position),
            ..
        }) = node
        else {
            return None;
        };
        let text = source.get(position.start.offset..position.end.offset)?;
        // Indentation and what makes it a part of a quote can be in front of the marker.
        let marker = text.len() - text.trim_start_matches([' ', '\t', '>']).len();
        let start = position.start.offset + marker;
        let end = position.start.offset + text.trim_end().len();
        Some(Self {
            range: start..end.max(start),
        })
    }

    /// What a line needs in front of a marker to be another item of the same list. An item can
    /// stand behind the marker of the one that it is in.
    fn prefix(&self, source: &str) -> String {
        let before = &source[line_start(source, self.range.start)..self.range.start];
        let keep = |c| if matches!(c, '>' | '\t') { c } else { ' ' };
        before.chars().map(keep).collect()
    }

    /// Whether nothing but indentation and quotes is in front of it in its line.
    fn starts_line(&self, source: &str) -> bool {
        let before = &source[line_start(source, self.range.start)..self.range.start];
        before.trim_matches([' ', '\t', '>']).is_empty()
    }

    /// The number in its marker, and where that is.
    fn number(&self, source: &str) -> Option<(u32, Range<usize>)> {
        let digits = leading_digits(&source.as_bytes()[self.range.clone()]);
        let range = self.range.start..self.range.start + digits;
        Some((source[range.clone()].parse().ok()?, range))
    }

    /// The marker of an item behind this one, with the space that follows it.
    fn next_marker(&self, source: &str) -> String {
        let text = &source[self.range.clone()];
        let digits = leading_digits(text.as_bytes());
        let number = self.number(source).map(|(number, _)| number);
        let number = number.map_or_else(String::new, |n| n.saturating_add(1).to_string());
        let sign = text[digits..].chars().next().unwrap_or('-');
        let rest = &text[digits + sign.len_utf8()..];
        let spaces = rest.len() - rest.trim_start_matches(' ').len();
        // With more than that, a block of code would start.
        format!("{number}{sign}{}", " ".repeat(spaces.clamp(1, 4)))
    }
}

/// A line of the text, and what becomes of it.
struct Line {
    /// Without the line break.
    range: Range<usize>,
    /// How many quotes it is in.
    depth: usize,
    /// Nothing is in it but quotes.
    is_blank: bool,
    fate: Fate,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fate {
    Stays,
    Goes,
    /// Goes, but what is in front of it must not run into what is behind it.
    Separates,
}

impl Line {
    fn new(source: &str, range: Range<usize>) -> Self {
        let rest = source[range.clone()].trim_start_matches([' ', '\t', '>']);
        let quotes = &source[range.start..range.end - rest.len()];
        Self {
            depth: quotes.matches('>').count(),
            is_blank: rest.trim().is_empty(),
            range,
            fate: Fate::Stays,
        }
    }

    /// The quotes that the line is in.
    fn quotes<'a>(&self, source: &'a str) -> &'a str {
        let line = &source[self.range.clone()];
        let rest = line.trim_start_matches([' ', '\t', '>']);
        line[..line.len() - rest.len()].trim_end()
    }
}

/// The work of [`clear_done_tasks`].
struct Clearing<'a> {
    source: &'a str,
    lines: Vec<Line>,
    /// The numbers of items that stay.
    numbers: Vec<Edit>,
}

impl Clearing<'_> {
    fn walk(&mut self, node: &Node) {
        let children = node.children().map_or(&[][..], Vec::as_slice);
        for (index, child) in children.iter().enumerate() {
            if let Node::List(list) = child {
                let is_between = index > 0 && index + 1 < children.len();
                self.walk_list(list, is_between);
            } else {
                self.walk(child);
            }
        }
    }

    /// Lets the items go that are done. The list `is_between` other things if there is
    /// something in front of it and behind it.
    fn walk_list(&mut self, list: &List, is_between: bool) {
        let items: Vec<_> = list
            .children
            .iter()
            .map(|node| {
                let item = Item::of(self.source, node);
                let goes = is_done(node)
                    && item
                        .as_ref()
                        .is_some_and(|item| item.starts_line(self.source));
                (node, item, goes)
            })
            .collect();
        let goes_whole = items.iter().all(|(_, _, goes)| *goes);
        let numbers: Vec<_> = items
            .iter()
            .map(|(_, item, _)| item.as_ref()?.number(self.source).map(|(number, _)| number))
            .collect();
        let mut stayed = 0;
        for (index, (node, item, goes)) in items.iter().enumerate() {
            let Some(item) = item.as_ref().filter(|_| *goes) else {
                // It moves up to the place of the first one that has gone.
                self.renumber(item.as_ref(), numbers[stayed]);
                stayed += 1;
                self.walk(node);
                continue;
            };
            let fate = if goes_whole && is_between && index == 0 {
                Fate::Separates
            } else {
                Fate::Goes
            };
            for line in self.lines_of(item) {
                self.lines[line].fate = Fate::Goes;
            }
            let first = self.lines_of(item).start;
            self.lines[first].fate = fate;
        }
    }

    fn lines_of(&self, item: &Item) -> Range<usize> {
        let line_at = |at| self.lines.partition_point(|line| line.range.end < at);
        line_at(item.range.start)..line_at(item.range.end) + 1
    }

    /// Gives an item the `number`, unless that is longer than its own: what is below it
    /// would not be indented far enough then.
    fn renumber(&mut self, item: Option<&Item>, number: Option<u32>) {
        let own = item.and_then(|item| item.number(self.source));
        if let (Some((own, range)), Some(number)) = (own, number)
            && own != number
            && number.to_string().len() <= range.len()
        {
            self.numbers.push(Edit::new(range, number.to_string()));
        }
    }

    fn finish(mut self) -> Option<String> {
        let goes = |line: &Line| line.fate != Fate::Stays;
        if !self.lines.iter().any(goes) {
            return None;
        }
        let mut at = 0;
        while at < self.lines.len() {
            let gap = self.lines[at..]
                .iter()
                .take_while(|line| line.is_blank || goes(line))
                .count();
            if self.lines[at..at + gap].iter().any(goes) {
                self.close_gap(at..at + gap);
            }
            at += gap + 1;
        }

        let source = self.source;
        let mut edits = self.numbers;
        for (index, line) in self.lines.iter().enumerate() {
            let next = self.lines.get(index + 1);
            match line.fate {
                Fate::Stays => {}
                Fate::Goes => {
                    let end = next.map_or(source.len(), |next| next.range.start);
                    edits.push(Edit::new(line.range.start..end, ""));
                }
                Fate::Separates => {
                    edits.push(Edit::new(line.range.clone(), line.quotes(source)));
                }
            }
        }
        edits.sort_by_key(|edit| edit.range.start);
        let text = apply_edits(source, &edits);
        // The line in front of the last one had a line break.
        if source.ends_with('\n') {
            Some(text)
        } else {
            Some(text.trim_end_matches(['\r', '\n']).to_owned())
        }
    }

    /// Decides what is left of blank lines and those that go, all between two lines that stay:
    /// the blank ones of one side, or a single one if there has to be any.
    fn close_gap(&mut self, gap: Range<usize>) {
        let is_first = gap.start == 0;
        let is_last = self.lines[gap.end..]
            .iter()
            .all(|line| line.range.is_empty());
        let lines = &mut self.lines[gap];
        let goes = |line: &Line| line.fate != Fate::Stays;
        let first = lines.iter().position(goes).unwrap_or_default();
        let last = lines.iter().rposition(goes).unwrap_or_default();
        let depth = |lines: &[Line]| lines.iter().map(|line| line.depth).min();
        let (above, below) = (depth(&lines[..first]), depth(&lines[last + 1..]));
        // What separates more is what is in fewer quotes.
        let keeps_above = match (above, below) {
            (Some(above), Some(below)) => above <= below,
            (above, _) => above.is_some(),
        };
        let separates = lines.iter().any(|line| line.fate == Fate::Separates);
        let has_blank = above.is_some() || below.is_some();
        for (index, line) in lines.iter_mut().enumerate() {
            let is_kept = if index < first {
                keeps_above && !is_first && !is_last
            } else {
                index > last && !keeps_above && !is_first
            };
            line.fate = if is_kept {
                Fate::Stays
            } else if index == first && separates && !has_blank {
                Fate::Separates
            } else {
                Fate::Goes
            };
        }
    }
}

/// Whether an item is a task that is done, and all tasks in it are.
fn is_done(node: &Node) -> bool {
    fn has_open_task(node: &Node) -> bool {
        matches!(node, Node::ListItem(item) if item.checked == Some(false))
            || node.children().into_iter().flatten().any(has_open_task)
    }

    matches!(node, Node::ListItem(item) if item.checked == Some(true)) && !has_open_task(node)
}

#[cfg(test)]
mod tests {
    use super::super::{leaf_block_texts, list_tasks, task_progress};
    use super::*;

    fn added(source: &str, list_of: Option<usize>) -> String {
        add_task(source, list_of, "new").expect("a text")
    }

    #[test]
    fn a_task_is_added_to_the_end_of_its_list() {
        let two_lists = "- [ ] a\n- [x] b\n\nText\n\n* [ ] c\n";
        assert_eq!(
            added(two_lists, Some(0)),
            "- [ ] a\n- [x] b\n- [ ] new\n\nText\n\n* [ ] c\n"
        );
        assert_eq!(
            added(two_lists, Some(1)),
            added(two_lists, Some(0)),
            "whichever task of the list is meant"
        );
        assert_eq!(
            added(two_lists, None),
            "- [ ] a\n- [x] b\n\nText\n\n* [ ] c\n* [ ] new\n"
        );
        assert_eq!(added(two_lists, Some(9)), added(two_lists, None));
    }

    #[test]
    fn what_is_added_looks_like_the_rest_of_the_list() {
        for (source, expected) in [
            ("1. [ ] a\n2. [ ] b", "1. [ ] a\n2. [ ] b\n3. [ ] new"),
            ("9) [ ] a\n", "9) [ ] a\n10) [ ] new\n"),
            ("-   [ ] a", "-   [ ] a\n-   [ ] new"),
            (
                "- [ ] a\r\n- [ ] b\r\n",
                "- [ ] a\r\n- [ ] b\r\n- [ ] new\r\n",
            ),
            // Apart from each other, and in quotes.
            ("- [ ] a\n\n- [ ] b\n", "- [ ] a\n\n- [ ] b\n\n- [ ] new\n"),
            ("> - [ ] a\n\nText", "> - [ ] a\n> - [ ] new\n\nText"),
            (
                "> - [ ] a\n>\n> - [ ] b\n",
                "> - [ ] a\n>\n> - [ ] b\n>\n> - [ ] new\n",
            ),
            // Behind what belongs to the last one, and not in there.
            (
                "- [ ] a\n  - [ ] b\n    more\n\nText",
                "- [ ] a\n  - [ ] b\n    more\n- [ ] new\n\nText",
            ),
            ("- [ ] a\nlazy\n\nText", "- [ ] a\nlazy\n- [ ] new\n\nText"),
            // The last item can be something else.
            ("- [ ] a\n- b\n", "- [ ] a\n- b\n- [ ] new\n"),
            (
                "- a\n  - [ ] b\n- c\n",
                "- a\n  - [ ] b\n  - [ ] new\n- c\n",
            ),
            ("- - [ ] a\n", "- - [ ] a\n  - [ ] new\n"),
        ] {
            assert_eq!(added(source, None), expected, "{source:?}");
        }
    }

    #[test]
    fn a_note_without_tasks_gets_a_list() {
        for (source, expected) in [
            ("", "- [ ] new"),
            ("\n\n", "- [ ] new"),
            ("Text", "Text\n\n- [ ] new"),
            ("Text\n", "Text\n\n- [ ] new\n"),
            ("Text\r\n", "Text\r\n\r\n- [ ] new\r\n"),
            // That is a list already.
            (
                "Buy\n\n- milk\n- eggs\n",
                "Buy\n\n- milk\n- eggs\n- [ ] new\n",
            ),
            ("- milk\n\nText\n", "- milk\n\nText\n\n- [ ] new\n"),
        ] {
            assert_eq!(added(source, None), expected, "{source:?}");
        }
    }

    #[test]
    fn a_task_is_one_line_of_text() {
        assert_eq!(
            add_task("- [ ] a", None, "  two\r\nlines \n").as_deref(),
            Some("- [ ] a\n- [ ] two lines")
        );
        assert_eq!(add_task("- [ ] a", None, " \n"), None);
    }

    #[test]
    fn all_tasks_are_open_again() {
        assert_eq!(
            untick_tasks("- [x] a\r\n  1. [X] b\r\n- [ ] c\n\n```\n- [x] d\n```\n").as_deref(),
            Some("- [ ] a\r\n  1. [ ] b\r\n- [ ] c\n\n```\n- [x] d\n```\n")
        );
        assert_eq!(untick_tasks("- [ ] a\n- b [x]"), None);
        assert_eq!(untick_tasks(""), None);
    }

    fn cleared(source: &str) -> String {
        clear_done_tasks(source).expect("something is done")
    }

    #[test]
    fn what_is_done_goes_with_what_is_in_it() {
        for (source, expected) in [
            ("- [x] a\n- [ ] b\n- [x] c\n- [ ] d\n", "- [ ] b\n- [ ] d\n"),
            (
                "- [ ] a\n- [x] b\n  more\n\n  even more\n  - c\n",
                "- [ ] a\n",
            ),
            ("- [ ] a\n- [x] b\nlazy\n\nText\n", "- [ ] a\n\nText\n"),
            // An open one keeps what it is in.
            (
                "- [x] a\n  - [ ] b\n  - [x] c\n- [x] d",
                "- [x] a\n  - [ ] b",
            ),
            ("- [ ] a\n  - [x] b\n- c\n", "- [ ] a\n- c\n"),
            ("- [x] a\r\n- [ ] b\r\n- [x] c\r\n", "- [ ] b\r\n"),
            ("- [ ] a\r\n- [x] b", "- [ ] a"),
        ] {
            assert_eq!(cleared(source), expected, "{source:?}");
        }
        assert_eq!(clear_done_tasks("- [ ] a\n- b\n"), None);
        assert_eq!(clear_done_tasks("```\n- [x] a\n```\n"), None);
        assert_eq!(
            clear_done_tasks("- - [x] a\n"),
            None,
            "the line belongs to another item, too"
        );
    }

    #[test]
    fn no_gap_is_left() {
        for (source, expected) in [
            ("# Title\n\n- [x] a\n- [x] b\n\nText\n", "# Title\n\nText\n"),
            ("- [x] a\n\nText\n", "Text\n"),
            ("Text\n\n- [x] a\n", "Text\n"),
            ("Text\n\n- [x] a", "Text"),
            ("- [x] a\n", ""),
            ("- [x] a\n\n- [ ] b\n\n- [x] c\n\nText", "- [ ] b\n\nText"),
            ("- [ ] a\n\n- [x] b\n\n- [ ] c\n", "- [ ] a\n\n- [ ] c\n"),
            ("- [x] a\n\n* [x] b\n\nText", "Text"),
            (
                "> [!todo] Trip\n> - [x] a\n\nText",
                "> [!todo] Trip\n\nText",
            ),
            ("> Trip\n>\n> - [x] a\n\nText", "> Trip\n\nText"),
            ("Text\n\n> - [x] a\n>\n> More", "Text\n\n> More"),
        ] {
            assert_eq!(cleared(source), expected, "{source:?}");
        }
    }

    #[test]
    fn what_stood_apart_stays_apart() {
        for (source, expected) in [
            // The first line would become a heading.
            ("Text\n- [x] a\n---\n", "Text\n\n---\n"),
            ("Text\n- [x] a\n\nMore\n", "Text\n\nMore\n"),
            ("> Text\n> - [x] a\n> ---\n", "> Text\n>\n> ---\n"),
        ] {
            assert_eq!(cleared(source), expected, "{source:?}");
        }
    }

    #[test]
    fn numbers_go_on_without_a_gap() {
        for (source, expected) in [
            (
                "1. [x] a\n2. [ ] b\n3. [x] c\n4. [ ] d\n",
                "1. [ ] b\n2. [ ] d\n",
            ),
            ("1. [x] a\n1. [ ] b\n1. [ ] c\n", "1. [ ] b\n1. [ ] c\n"),
            ("9. [x] a\n10. [ ] b\n    more", "9. [ ] b\n    more"),
        ] {
            assert_eq!(cleared(source), expected, "{source:?}");
        }
    }

    /// The text of everything but the tasks that are done.
    fn left_of(node: &Node, texts: &mut Vec<String>) {
        if is_done(node) {
            return;
        }
        let is_container = matches!(
            node,
            Node::Root(_) | Node::List(_) | Node::ListItem(_) | Node::Blockquote(_)
        );
        if is_container {
            for child in node.children().into_iter().flatten() {
                left_of(child, texts);
            }
        } else {
            texts.extend(leaf_block_texts(node));
        }
    }

    /// Two blocks of code are a single one once nothing is between them.
    fn lines(texts: &[String]) -> Vec<&str> {
        let lines = texts.iter().flat_map(|text| text.lines());
        lines.filter(|line| !line.trim().is_empty()).collect()
    }

    /// A note as somebody could write it: items stand next to the one above them, below of
    /// it, or next to one that it is in.
    fn random_note(random: &mut impl FnMut(usize) -> usize) -> String {
        const QUOTES: [&str; 5] = ["", "", "", "", "> "];
        const MARKERS: [&str; 9] = [
            "- [ ] ", "- [x] ", "- [x] ", "* [x] ", "1. [x] ", "1. [ ] ", "- ", "", "# ",
        ];
        let mut source = String::new();
        let mut quote = "";
        // How far the text of the items is indented that the next line can be in.
        let mut levels: Vec<usize> = Vec::new();
        for line in 0..=random(9) {
            let next_quote = QUOTES[random(QUOTES.len())];
            let marker = MARKERS[random(MARKERS.len())];
            let is_apart = random(4) == 0;
            let is_item = marker.starts_with(['-', '*', '1', '2']);
            if quote != next_quote || (!is_item && (is_apart || !marker.is_empty())) {
                levels.clear();
            }
            quote = next_quote;
            if is_apart {
                source.push('\n');
            }
            source.push_str(quote);
            if is_item {
                levels.truncate(random(levels.len() + 1));
                let indent = levels.last().copied().unwrap_or_default();
                source.push_str(&" ".repeat(indent));
                levels.push(indent + marker.find(' ').unwrap_or_default() + 1);
            }
            source.push_str(&format!("{marker}w{line}\n"));
        }
        source
    }

    #[test]
    fn nothing_else_is_lost() {
        // A tiny generator of random numbers, so that a failure happens again.
        let mut seed = 7_u32;
        let mut random = move |below: usize| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            usize::try_from(seed >> 16).unwrap_or_default() % below
        };
        for round in 0..1_000 {
            let source = random_note(&mut random);
            let context = format!("round {round}:\n{source}");
            let before = list_tasks(&source);

            let mut kept = Vec::new();
            left_of(&parse(&source).expect("parses"), &mut kept);
            if let Some(cleared) = clear_done_tasks(&source) {
                let left = leaf_block_texts(&parse(&cleared).expect("parses"));
                assert_eq!(lines(&left), lines(&kept), "{context}\ncleared:\n{cleared}");
                assert!(
                    !cleared.contains("\n\n\n"),
                    "{context}\ncleared:\n{cleared}"
                );
            }

            let open = untick_tasks(&source).unwrap_or_else(|| source.clone());
            assert_eq!(task_progress(&open).done, 0, "{context}");
            assert_eq!(task_progress(&open).total, before.len(), "{context}");

            for list_of in (0..before.len()).map(Some).chain([None]) {
                let after = added(&source, list_of);
                let mut tasks = list_tasks(&after);
                assert_eq!(tasks.len(), before.len() + 1, "{context}\nadded:\n{after}");
                let new = tasks.iter().position(|task| task.text == "new");
                let new = tasks.remove(new.expect("the new one"));
                assert!(!new.checked);
                let texts = |tasks: &[super::super::TaskItem]| -> Vec<_> {
                    let texts = tasks.iter().map(|task| (task.text.clone(), task.checked));
                    texts.collect()
                };
                assert_eq!(texts(&tasks), texts(&before), "{context}\nadded:\n{after}");
            }
        }
    }
}
