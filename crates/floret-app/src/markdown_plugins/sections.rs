//! Sections that can be folded: `<details>` in HTML, and callouts the way Obsidian has them,
//! `> [!tip]- Title`.
//!
//! `TextView` knows neither. So before anything else reads a note, its text is written anew
//! for them. A section gets a [`Heading`] of its own, a paragraph with nothing but a link that
//! only Floret understands, and what is in a closed one is left out. Everything else stays as
//! it is, and [`Folded`] knows where in the note it was.
//!
//! Which sections are open is not stored in the note. [`Folds`] says which ones are not the
//! way they are written.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use floret_core::links::link_to;
use floret_core::markdown::{callout_marker, excerpt};
use markdown::mdast::{Blockquote, ListItem, Node};

use super::callouts::AlertKind;
use super::edits::Edits;
use super::html::{self, is_blank};
use super::reading::{Reading, range_of};

/// Which sections of a note are open, as far as that is not the way they are written.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Folds(BTreeMap<SectionKey, bool>);

impl Folds {
    pub fn set(&mut self, section: SectionKey, is_open: bool) {
        self.0.insert(section, is_open);
    }
}

/// What a section is known by, also after the text around it has changed: its title, and how
/// many in front of it have the same one.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct SectionKey {
    title: String,
    before: usize,
}

/// A part of a note that can be folded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    pub key: SectionKey,
    pub is_open: bool,
    /// What is only shown if it is open, in the text of the note.
    pub content: Range<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SectionKind {
    Details,
    Callout(AlertKind),
}

/// The first line of a section, or of a callout that cannot be folded. Without a title, it is
/// called after its kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Heading {
    pub kind: SectionKind,
    /// Whether anything is shown below it that belongs to it.
    pub is_open: bool,
    /// Whether it is part of a list, where there are no gaps between paragraphs.
    pub is_in_list: bool,
    /// Which one of [`Folded::sections`] a click opens or closes.
    pub section: Option<usize>,
}

impl Heading {
    const URL: &str = "floret://section/";
    const DETAILS: &str = "details";
    const OPEN: &str = "open";
    const CLOSED: &str = "closed";
    const IN_LIST: &str = "list";
    const IN_TEXT: &str = "text";

    fn to_url(self) -> String {
        let kind = match self.kind {
            SectionKind::Details => Self::DETAILS,
            SectionKind::Callout(kind) => kind.name(),
        };
        let state = if self.is_open {
            Self::OPEN
        } else {
            Self::CLOSED
        };
        let place = if self.is_in_list {
            Self::IN_LIST
        } else {
            Self::IN_TEXT
        };
        let url = format!("{}{kind}/{state}/{place}", Self::URL);
        match self.section {
            Some(index) => format!("{url}/{index}"),
            None => url,
        }
    }

    fn to_markdown(self, title: &str) -> String {
        link_to(title, &self.to_url())
    }

    pub fn from_url(url: &str) -> Option<Self> {
        let mut parts = url.strip_prefix(Self::URL)?.split('/');
        let kind = match parts.next()? {
            Self::DETAILS => SectionKind::Details,
            name => SectionKind::Callout(AlertKind::from_name(name)?),
        };
        let mut is = |yes: &str, no: &str| match parts.next()? {
            part if part == yes => Some(true),
            part if part == no => Some(false),
            _ => None,
        };
        let is_open = is(Self::OPEN, Self::CLOSED)?;
        let is_in_list = is(Self::IN_LIST, Self::IN_TEXT)?;
        let section = match parts.next() {
            Some(index) => Some(index.parse().ok()?),
            None => None,
        };
        Some(Self {
            kind,
            is_open,
            is_in_list,
            section,
        })
    }

    /// The heading in a paragraph, and its title.
    pub fn of(node: &Node) -> Option<(Self, String)> {
        let Node::Paragraph(paragraph) = node else {
            return None;
        };
        let [Node::Link(link)] = paragraph.children.as_slice() else {
            return None;
        };
        let title = link.children.iter().map(ToString::to_string).collect();
        Some((Self::from_url(&link.url)?, title))
    }
}

/// A note with headings for its sections, and without what is in the closed ones.
pub struct Folded {
    pub text: Arc<str>,
    pub sections: Vec<Section>,
    /// How many lines the note has.
    pub line_count: usize,
    /// `None` if the text is that of the note.
    origin: Option<Origin>,
}

/// What it takes to find something in the note that is somewhere else in the text now.
struct Origin {
    edits: Edits,
    /// Where the lines of the note start.
    lines: Vec<usize>,
    /// Where the tasks of the note start.
    tasks: Vec<usize>,
}

impl Folded {
    /// `folds` is what the user has opened or closed.
    pub fn new(note: &Arc<str>, raw_html: bool, folds: Option<&Folds>) -> Self {
        let line_ends = note.match_indices('\n').map(|(at, _)| at);
        let reading = may_have_sections(note).then(|| Reading::of(note, raw_html));
        let Some(reading) = reading.flatten() else {
            return Self {
                text: Arc::clone(note),
                sections: Vec::new(),
                line_count: line_ends.count() + 1,
                origin: None,
            };
        };
        let mut finder = Finder {
            note,
            folds,
            sections: Vec::new(),
            edits: Vec::new(),
        };
        let blocks = reading.shown().children();
        let place = Place {
            prefix: "",
            is_hidden: false,
        };
        finder.read_blocks(blocks.map_or(&[], Vec::as_slice), place, true);

        let edits = Edits::new(finder.edits);
        let lines: Vec<_> = [0].into_iter().chain(line_ends.map(|at| at + 1)).collect();
        Self {
            text: edits.apply(note).into(),
            sections: finder.sections,
            line_count: lines.len(),
            origin: Some(Origin {
                edits,
                lines,
                tasks: reading.task_starts(),
            }),
        }
    }

    /// The line of the note, counted from zero, of what is on `line` of the text and starts
    /// at the byte `at` there.
    pub fn line_of(&self, line: usize, at: usize) -> usize {
        self.origin.as_ref().map_or(line, |origin| {
            let at = origin.edits.origin(at);
            origin.lines.partition_point(|start| *start <= at) - 1
        })
    }

    /// The index in the note of the task that has `index` in the text and starts at the byte
    /// `at` there.
    pub fn task_of(&self, index: usize, at: usize) -> Option<usize> {
        match &self.origin {
            Some(origin) => origin.tasks.binary_search(&origin.edits.origin(at)).ok(),
            None => Some(index),
        }
    }
}

/// Whether it is worth looking for sections, which hardly any note has.
fn may_have_sections(note: &str) -> bool {
    const TAG: &str = "<details";
    let mut tags = note.match_indices('<');
    note.contains("[!")
        || tags.any(|(at, _)| {
            let tag = note.get(at..at + TAG.len());
            tag.is_some_and(|tag| tag.eq_ignore_ascii_case(TAG))
        })
}

/// Where the blocks are that a [`Finder`] looks at.
#[derive(Clone, Copy)]
struct Place<'a> {
    /// What the lines there start with, so that they belong to the same quote or list.
    prefix: &'a str,
    /// Whether they are in a closed section. What is in there counts all the same, so that
    /// nothing gets another number when it is opened.
    is_hidden: bool,
}

impl Place<'_> {
    fn is_list(self) -> bool {
        !self.prefix.is_empty() && !self.prefix.ends_with("> ")
    }
}

/// A part of the blocks that stand below each other.
enum Part<'a> {
    /// One that is no HTML, or has nothing to do with a section.
    Block(&'a Node),
    /// HTML between the tags of sections.
    Html(Range<usize>),
    /// The start of `<details>`, up to the end of its title.
    Start {
        range: Range<usize>,
        title: String,
        is_open: bool,
    },
    /// `</details>`.
    End(Range<usize>),
}

/// A tag that has to do with sections.
struct SectionTag {
    kind: TagKind,
    range: Range<usize>,
    /// Which one of the blocks it is in.
    block: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TagKind {
    Start { is_open: bool },
    End,
    TitleStart,
    TitleEnd,
}

/// The first line of a callout.
struct Callout {
    kind: AlertKind,
    title: String,
    /// Whether it is open to begin with, if it can be folded.
    is_open: Option<bool>,
    /// From the bracket to the end of the title.
    range: Range<usize>,
    /// Where the same paragraph goes on, on the next line.
    rest: Option<usize>,
}

/// Goes through a note, and writes down what has to change for its sections.
struct Finder<'a> {
    note: &'a str,
    folds: Option<&'a Folds>,
    sections: Vec<Section>,
    edits: Vec<(Range<usize>, String)>,
}

impl Finder<'_> {
    /// `is_first` says that nothing stands in front of the blocks in the same quote or list
    /// item.
    fn read_blocks(&mut self, blocks: &[Node], place: Place<'_>, mut is_first: bool) {
        // The sections that have started, by their index.
        let mut started: Vec<usize> = Vec::new();
        for part in self.parts_of(blocks) {
            let is_hidden = place.is_hidden || self.is_any_closed(&started);
            match part {
                Part::Block(block) => {
                    self.read_block(block, Place { is_hidden, ..place });
                    is_first = false;
                }
                Part::Html(range) => {
                    let html = html_of_its_own(&self.note[range.clone()]);
                    if !is_hidden {
                        let html = html.map(|html| self.apart(&html, place, is_first));
                        is_first &= html.is_none();
                        self.edits.push((range, html.unwrap_or_default()));
                    }
                }
                Part::Start {
                    range,
                    title,
                    is_open,
                } => {
                    let index = self.sections.len();
                    let kind = SectionKind::Details;
                    let is_open = self.start(&title, is_open, range.end);
                    let heading = Heading {
                        kind,
                        is_open,
                        is_in_list: place.is_list(),
                        section: Some(index),
                    };
                    let heading = heading.to_markdown(&title);
                    if !is_hidden {
                        let heading = self.apart(&heading, place, is_first);
                        self.edits.push((range, heading));
                        is_first = false;
                    }
                    started.push(index);
                }
                Part::End(range) => {
                    let ended = started.pop();
                    if let Some(index) = ended {
                        self.sections[index].content.end = range.start;
                    }
                    if !place.is_hidden && !self.is_any_closed(&started) {
                        let from = ended.and_then(|index| self.hidden_from(index));
                        let from = from.unwrap_or(range.start);
                        // What stands behind it on the same line is no part of the title.
                        let line = self.note[range.end..].lines().next();
                        let has_more = line.is_some_and(|line| !is_blank(line));
                        let gap = if has_more { gap(place) } else { String::new() };
                        self.edits.push((from..range.end, gap));
                    }
                }
            }
        }
        // Without an end, they go on as far as what they are in.
        let end = blocks
            .last()
            .and_then(range_of)
            .map_or(0, |range| range.end);
        for (ix, index) in started.iter().enumerate() {
            let content = &mut self.sections[*index].content;
            content.end = end.max(content.start);
            let content = content.clone();
            if !place.is_hidden
                && !self.is_any_closed(&started[..ix])
                && self.hidden_from(*index).is_some()
            {
                self.edits.push((content, String::new()));
            }
        }
    }

    fn is_any_closed(&self, sections: &[usize]) -> bool {
        sections.iter().any(|index| !self.sections[*index].is_open)
    }

    /// Where the content of a section starts, if it is closed.
    fn hidden_from(&self, index: usize) -> Option<usize> {
        let section = &self.sections[index];
        (!section.is_open).then_some(section.content.start)
    }

    fn read_block(&mut self, block: &Node, place: Place<'_>) {
        match block {
            Node::Blockquote(quote) => self.read_quote(quote, place),
            Node::List(list) => {
                for item in &list.children {
                    if let Node::ListItem(item) = item {
                        let indentation = self.indentation_of(item, place);
                        let prefix = format!("{}{}", place.prefix, " ".repeat(indentation));
                        let place = Place {
                            prefix: &prefix,
                            ..place
                        };
                        self.read_blocks(&item.children, place, true);
                    }
                }
            }
            _ => {}
        }
    }

    fn read_quote(&mut self, quote: &Blockquote, place: Place<'_>) {
        let is_top = place.prefix.is_empty();
        let prefix = format!("{}> ", place.prefix);
        let mut inside = Place {
            prefix: &prefix,
            ..place
        };
        let end = quote.position.as_ref().map_or(0, |at| at.end.offset);
        let Some(callout) = self.callout_of(quote, is_top) else {
            self.read_blocks(&quote.children, inside, true);
            return;
        };
        let Callout { kind, title, .. } = &callout;
        let below = &quote.children[1..];
        let is_empty = callout.rest.is_none() && below.is_empty();
        let section = callout.is_open.filter(|_| !is_empty).map(|is_open| {
            let index = self.sections.len();
            let is_open = self.start(title, is_open, callout.range.end);
            self.sections[index].content.end = end;
            (index, is_open)
        });
        let is_open = section.is_none_or(|(_, is_open)| is_open);
        let heading = Heading {
            kind: SectionKind::Callout(*kind),
            is_open: is_open && !is_empty,
            is_in_list: false,
            section: section.map(|(index, _)| index),
        };
        if !place.is_hidden {
            // `TextView` draws the box for a quote with this line, if nothing is around it.
            let mut text = if is_top {
                format!("[!{}]{}", kind.box_name(), gap(inside))
            } else {
                String::new()
            };
            text.push_str(&heading.to_markdown(title));
            let Range { start, mut end } = callout.range;
            if !is_open {
                end = quote.position.as_ref().map_or(end, |at| at.end.offset);
            } else if let Some(rest) = callout.rest {
                text.push_str(&gap(inside));
                end = rest;
            }
            self.edits.push((start..end, text));
        }
        inside.is_hidden |= !is_open;
        self.read_blocks(below, inside, false);
    }

    /// Reads the first line of a quote. `None` if that makes no callout of it, or one that
    /// `TextView` can draw on its own: at the top, GitHub's without a title.
    fn callout_of(&self, quote: &Blockquote, is_top: bool) -> Option<Callout> {
        let Some(first @ Node::Paragraph(paragraph)) = quote.children.first() else {
            return None;
        };
        let start = range_of(paragraph.children.first()?)?.start;
        let end = range_of(first)?.end;
        // An escaped bracket is part of the text, which starts behind the backslash then.
        if self.note[..start].ends_with('\\') {
            return None;
        }
        let line = self.note.get(start..end)?.lines().next()?;
        let marker = callout_marker(line)?;
        let kind = match AlertKind::from_name(marker.name) {
            Some(_) if is_top && marker.is_open.is_none() && marker.title.is_empty() => {
                return None;
            }
            Some(kind) => kind,
            None => {
                let known = AlertKind::from_other_name(marker.name);
                // Any other name can be a mistake, unless there is more that Obsidian writes.
                known.or_else(|| marker.is_open.map(|_| AlertKind::Note))?
            }
        };
        let title = if !marker.title.is_empty() {
            line_of_text(marker.title)
        } else if AlertKind::from_name(marker.name).is_some() {
            String::new()
        } else {
            capitalized(marker.name)
        };
        let title_end = start + line.len();
        let rest = &self.note[title_end..end];
        let rest_start = rest.find(|c: char| !c.is_whitespace() && c != '>');
        Some(Callout {
            kind,
            title,
            is_open: marker.is_open,
            range: start..title_end,
            rest: rest_start.map(|at| title_end + at),
        })
    }

    /// Notes down a section whose content starts at `content`, and returns whether it is open.
    /// `is_open` is what the note says about that.
    fn start(&mut self, title: &str, is_open: bool, content: usize) -> bool {
        let same = self.sections.iter();
        let key = SectionKey {
            title: title.to_owned(),
            before: same.filter(|section| section.key.title == title).count(),
        };
        let changed = self.folds.and_then(|folds| folds.0.get(&key));
        let is_open = changed.copied().unwrap_or(is_open);
        self.sections.push(Section {
            key,
            is_open,
            content: content..content,
        });
        is_open
    }

    /// A block on its own lines, unless nothing is in front of it.
    fn apart(&self, block: &str, place: Place<'_>, is_first: bool) -> String {
        if is_first {
            block.to_owned()
        } else {
            format!("{}{block}", gap(place))
        }
    }

    /// How far everything in a list item is indented, in addition to what the list is in. A
    /// little more than it has to be does no harm.
    fn indentation_of(&self, item: &ListItem, place: Place<'_>) -> usize {
        let is_space = |c: char| c == ' ' || c == '\t';
        // A tab goes on to the next multiple of this.
        let width = |spaces: &str| -> usize {
            let widths = spaces.chars().map(|c| if c == '\t' { 4 } else { 1 });
            widths.sum()
        };
        let start = item.position.as_ref().map_or(0, |at| at.start.offset);
        let text = self.note[start..].trim_start_matches([' ', '\t', '>']);
        let before = &self.note[..self.note.len() - text.len()];
        let before = &before[before.trim_end_matches(is_space).len()..];
        let around = place.prefix.len() - place.prefix.trim_end().len();
        let marker = text.find(char::is_whitespace).unwrap_or(text.len());
        let behind = &text[marker..];
        let behind = &behind[..behind.len() - behind.trim_start_matches(is_space).len()];
        // More space than that belongs to a block of code.
        let gap = match width(behind) {
            gap @ 1..=4 => gap,
            _ => 1,
        };
        width(before).saturating_sub(around) + marker + gap
    }

    /// Takes the blocks apart at the tags of their sections.
    fn parts_of<'n>(&self, blocks: &'n [Node]) -> Vec<Part<'n>> {
        let tags: Vec<_> = blocks
            .iter()
            .enumerate()
            .flat_map(|(ix, block)| self.tags_in(ix, block))
            .collect();
        let mut tags = tags.as_slice();
        let mut parts = Vec::new();
        // Everything in front of this is in `parts`.
        let mut done = 0;
        for (ix, block) in blocks.iter().enumerate() {
            let Some(range) = range_of(block) else {
                continue;
            };
            let count = tags.iter().take_while(|tag| tag.block == ix).count();
            let has_section = tags[..count]
                .iter()
                .any(|tag| matches!(tag.kind, TagKind::Start { .. } | TagKind::End));
            let is_begun = range.start < done;
            if matches!(block, Node::Html(_)) && (has_section || is_begun) {
                let mut at = range.start.max(done);
                for (nth, tag) in tags[..count].iter().enumerate() {
                    let is_done = tag.range.start < at;
                    match tag.kind {
                        TagKind::Start { is_open } if !is_done => {
                            let (title, end) = self.title_behind(tag, &tags[nth + 1..], blocks);
                            self.push_html(at..tag.range.start, &mut parts);
                            parts.push(Part::Start {
                                range: tag.range.start..end,
                                title,
                                is_open,
                            });
                            at = end;
                        }
                        TagKind::End if !is_done => {
                            self.push_html(at..tag.range.start, &mut parts);
                            parts.push(Part::End(tag.range.clone()));
                            at = tag.range.end;
                        }
                        // Without a section, a title is nothing special.
                        _ => {}
                    }
                }
                self.push_html(at..range.end.max(at), &mut parts);
                done = at.max(range.end);
            } else if !is_begun {
                parts.push(Part::Block(block));
                let ends = tags[..count].iter();
                let ends = ends.filter(|tag| tag.kind == TagKind::End);
                parts.extend(ends.map(|tag| Part::End(tag.range.clone())));
            }
            tags = &tags[count..];
        }
        parts
    }

    fn push_html(&self, range: Range<usize>, parts: &mut Vec<Part<'_>>) {
        if !is_blank(&self.note[range.clone()]) {
            parts.push(Part::Html(range));
        }
    }

    /// The tags of sections in a block of HTML. One can also end right behind the text of a
    /// paragraph.
    fn tags_in(&self, ix: usize, block: &Node) -> Vec<SectionTag> {
        match block {
            Node::Html(_) => range_of(block).map_or_else(Vec::new, |range| {
                let html = &self.note[range.clone()];
                section_tags(html)
                    .map(|(tag, kind)| SectionTag {
                        kind,
                        range: range.start + tag.start..range.start + tag.end,
                        block: ix,
                    })
                    .collect()
            }),
            Node::Paragraph(paragraph) => {
                // One that starts in the text is not taken for a section.
                let mut in_text = 0_usize;
                let mut ends = Vec::new();
                for child in &paragraph.children {
                    let Node::Html(html) = child else {
                        continue;
                    };
                    match section_tags(&html.value).next() {
                        Some((_, TagKind::Start { .. })) => in_text += 1,
                        Some((_, TagKind::End)) if in_text > 0 => in_text -= 1,
                        Some((_, TagKind::End)) => ends.extend(range_of(child)),
                        _ => {}
                    }
                }
                let ends = ends.into_iter().map(|range| SectionTag {
                    kind: TagKind::End,
                    range,
                    block: ix,
                });
                ends.collect()
            }
            _ => Vec::new(),
        }
    }

    /// The title right behind the `start` of a section, and where that ends. `next` are the
    /// tags that follow.
    fn title_behind(
        &self,
        start: &SectionTag,
        next: &[SectionTag],
        blocks: &[Node],
    ) -> (String, usize) {
        let title_start = next.first().filter(|tag| {
            tag.kind == TagKind::TitleStart
                && is_blank(&self.note[start.range.end..tag.range.start])
        });
        let Some(title_start) = title_start else {
            return (String::new(), start.range.end);
        };
        let from = title_start.range.end;
        let title_end = next.get(1).filter(|tag| tag.kind == TagKind::TitleEnd);
        let (text, end) = match title_end {
            Some(end) => (&self.note[from..end.range.start], end.range.end),
            // Nobody has closed it.
            None => {
                let block = range_of(&blocks[title_start.block]);
                let end = block.map_or(from, |block| block.end);
                (&self.note[from..end], end)
            }
        };
        // With empty lines around it, it is Markdown.
        let is_markdown = title_end.is_some_and(|end| end.block != title_start.block);
        let title = is_markdown.then(|| excerpt(text, usize::MAX));
        let title = title.filter(|title| !title.is_empty());
        (title.unwrap_or_else(|| html::text_of(text)), end)
    }
}

/// An empty line, and the start of the next one.
fn gap(place: Place<'_>) -> String {
    let prefix = place.prefix;
    format!("\n{prefix}\n{prefix}")
}

/// The tags of sections in a piece of HTML, and where they are. A table would fall apart
/// without its own tags, so whatever is in one stays there, and so does what is no HTML.
fn section_tags(html: &str) -> impl Iterator<Item = (Range<usize>, TagKind)> {
    let mut tables = 0_usize;
    let mut tags = html::tags(html).peekable();
    let is_text = tags.peek().is_some_and(|tag| {
        let texts = ["pre", "script", "style", "textarea"];
        texts.iter().any(|name| tag.is(name, html))
    });
    tags.filter_map(move |tag| {
        if tag.is("table", html) {
            tables = if tag.is_end {
                tables.saturating_sub(1)
            } else {
                tables + 1
            };
        }
        let is_details = tag.is("details", html);
        let kind = match (is_details || tag.is("summary", html), tag.is_end) {
            (true, false) if is_details => TagKind::Start {
                is_open: tag.has("open", html),
            },
            (true, true) if is_details => TagKind::End,
            (true, false) => TagKind::TitleStart,
            (true, true) => TagKind::TitleEnd,
            (false, _) => return None,
        };
        (tables == 0 && !is_text).then_some((tag.range, kind))
    })
}

/// What to write for the HTML between the tags of sections, so that it is a block of its own
/// and nothing in it becomes Markdown. `None` if there is nothing to see.
fn html_of_its_own(html: &str) -> Option<String> {
    let text = html.trim_start_matches(|c: char| c.is_whitespace() || c == '>');
    let starts_with = |tag: &str| {
        let start = text.get(..tag.len());
        start.is_some_and(|start| start.eq_ignore_ascii_case(tag))
    };
    if starts_with("<div") || starts_with("</div") {
        // `TextView` aligns the Markdown between the two.
        return Some(html.to_owned());
    }
    html::is_visible(html).then(|| format!("<div>{html}</div>"))
}

/// What there is to read of the Markdown in a line.
fn line_of_text(markdown: &str) -> String {
    // Something in front of it keeps a sign at the start from making a list of it.
    let text = excerpt(&format!("x {markdown}"), usize::MAX);
    text.trim_start_matches('x').trim_start().to_owned()
}

fn capitalized(name: &str) -> String {
    let mut chars = name.chars();
    let first = chars.next().map(char::to_uppercase);
    first.into_iter().flatten().chain(chars).collect()
}

#[cfg(test)]
mod tests {
    use floret_core::markdown::list_tasks;

    use super::super::reading::read_as_shown;
    use super::*;

    /// Folds a note in which the sections with these titles are not the way they are written.
    fn folded(note: &str, raw_html: bool, changed: &[&str]) -> Folded {
        let note = Arc::from(note);
        let mut folds = Folds::default();
        for section in Folded::new(&note, raw_html, None).sections {
            if changed.contains(&section.key.title.as_str()) {
                folds.set(section.key, !section.is_open);
            }
        }
        Folded::new(&note, raw_html, Some(&folds))
    }

    /// The blocks of a text: what is in a quote or in a list item is in brackets. A heading
    /// has a sign that says whether its section is closed, open, or cannot be folded.
    fn outline(blocks: &[Node]) -> String {
        let blocks = blocks.iter().map(|block| match block {
            Node::Blockquote(quote) => format!(">({})", outline(&quote.children)),
            Node::List(list) => {
                let items = list.children.iter().filter_map(|item| match item {
                    Node::ListItem(item) => {
                        let sign = match item.checked {
                            Some(true) => "[x]",
                            Some(false) => "[ ]",
                            None => "-",
                        };
                        Some(format!("{sign}({})", outline(&item.children)))
                    }
                    _ => None,
                });
                items.collect()
            }
            _ => match Heading::of(block) {
                Some((heading, title)) => {
                    let sign = match (heading.section, heading.is_open) {
                        (Some(_), false) => "▸",
                        (Some(_), true) => "▾",
                        (None, _) => "•",
                    };
                    let name = match heading.kind {
                        SectionKind::Details => "",
                        SectionKind::Callout(kind) => kind.name(),
                    };
                    format!("{sign}{name} {title}")
                }
                None => match block {
                    Node::Html(html) => html.value.trim().to_owned(),
                    // The parser leaves tabs in front of the text of a list.
                    _ => block.to_string().trim().to_owned(),
                },
            },
        });
        blocks.collect::<Vec<_>>().join(" | ")
    }

    fn outline_of(text: &str, raw_html: bool) -> String {
        let root = read_as_shown(text, raw_html).expect("reads");
        outline(root.children().expect("a root"))
    }

    /// The [`outline`] of a note with raw HTML, first as it is written, then with everything
    /// the other way round.
    fn both(note: &str) -> [String; 2] {
        let sections = folded(note, true, &[]).sections;
        let titles: Vec<_> = sections
            .iter()
            .map(|section| section.key.title.as_str())
            .collect();
        [&[], titles.as_slice()].map(|changed| outline_of(&folded(note, true, changed).text, true))
    }

    #[track_caller]
    fn check(note: &str, closed: &str, open: &str) {
        assert_eq!(both(note), [closed, open], "{note}");
        // The lines of a file from Windows end differently.
        let windows = both(&note.replace('\n', "\r\n"));
        assert_eq!(windows.map(|text| text.replace('\r', "")), [closed, open]);
    }

    #[test]
    fn details_are_closed_until_somebody_opens_them() {
        for note in [
            "a\n\n<details>\n<summary>T</summary>\n\nb\n\n</details>\n\nc\n",
            "a\n<details><summary>T</summary>\n\nb\n</details>\n\nc\n",
            "a\n\n<details>\n\n<summary>T</summary>\n\nb\n\n</details>\n\nc\n",
            "a\n\n<details>\n<summary>\n\n## T\n\n</summary>\n\nb\n\n</details>\n\nc\n",
            "a\n\n<DETAILS id='<x>'>\n  <summary><h2>T</h2></summary>\n\nb\n\n</Details>\n\nc\n",
            // On the same line as the text.
            "a\n\n<details>\n<summary>T</summary>\n\nb</details>\n\nc\n",
            "a\n\n<details>\n<summary>T</summary>\n\nb</details> c\n",
        ] {
            check(note, "a | ▸ T | c", "a | ▾ T | b | c");
        }
        // Nobody has closed it, or given it a title.
        check("<details>\n\nb\n\nc\n", "▸ ", "▾  | b | c");
        check("<details><summary>T\n\nb", "▸ T", "▾ T | b");
        check("<details></details>", "▸ ", "▾ ");
        check(
            "<details open>\n<summary>T</summary>\n\nb\n\n</details>",
            "▾ T | b",
            "▸ T",
        );
        // One that ends without a start.
        let note = "</details>\n<details>\n<summary>T</summary>\n\nb\n\n</details></details>";
        check(note, "▸ T", "▾ T | b");
    }

    #[test]
    fn html_between_the_tags_stays_html() {
        check(
            "<details><summary>T</summary>\n- [ ] <b>x</b>\n</details>\n<i>y</i>\n\nc",
            "▸ T | <div>\n<i>y</i></div> | c",
            "▾ T | <div>\n- [ ] <b>x</b>\n</div> | <div>\n<i>y</i></div> | c",
        );
        // Tags without anything in them would only leave a gap.
        check(
            "<p><details><summary>T</summary><p>\n\nb\n\n</p></details></p>\n\nc",
            "▸ T | c",
            "▾ T | b | c",
        );
        check(
            "<div align=\"center\">\n<details>\n<summary>T</summary>\n\nb\n\n</details>\n</div>\n",
            "<div align=\"center\"> | ▸ T | </div>",
            "<div align=\"center\"> | ▾ T | b | </div>",
        );
        for note in [
            "<table><tr><td><details><summary>T</summary>x</details></td></tr></table>",
            "<pre>\n<details>\n</pre>",
            "<!-- <details> -->",
            "```\n<details>\n> [!note]- T\n```",
            "text <details><summary>T</summary>x</details> text",
            "a < b",
        ] {
            let folded = folded(note, true, &[]);
            assert_eq!((&*folded.text, folded.sections), (note, Vec::new()));
        }
    }

    #[test]
    fn sections_stand_in_each_other_and_in_a_row() {
        let note = "<details>\n<summary>A</summary>\n\na\n\n<details open>\n<summary>B</summary>\n\
                    \nb\n\n</details>\n\nA\n\n</details>\n\nc\n";
        let outline = |changed: &[&str]| outline_of(&folded(note, true, changed).text, true);
        assert_eq!(outline(&[]), "▸ A | c");
        assert_eq!(outline(&["A"]), "▾ A | a | ▾ B | b | A | c");
        assert_eq!(outline(&["A", "B"]), "▾ A | a | ▸ B | A | c");
        assert_eq!(outline(&["B"]), "▸ A | c");
        check(
            "<details><summary>A</summary>a</details>\n<details><summary>B</summary>b</details>",
            "▸ A | ▸ B",
            "▾ A | <div>a</div> | ▾ B | <div>b</div>",
        );
    }

    #[test]
    fn sections_stay_in_their_list_or_quote() {
        let details = |prefix: &str| {
            let details = "<details>\n<summary>T</summary>\n\nb\n\n</details>";
            details.replace('\n', &format!("\n{prefix}"))
        };
        for (first, prefix) in [
            ("- a\n  ", "  "),
            ("- a\n\n  ", "  "),
            ("+   a\n\n    ", "    "),
            ("-\ta\n\n\t", "\t"),
            ("  - a\n\n    ", "    "),
        ] {
            let note = format!("{first}{}\n- c", details(prefix));
            let note = note.replace("+   a", "-   a");
            check(&note, "-(a | ▸ T)-(c)", "-(a | ▾ T | b)-(c)");
        }
        for (marker, prefix) in [("- ", "  "), ("10. ", "    "), ("-    ", "     ")] {
            let note = format!("{marker}{}\n\nd", details(prefix));
            check(&note, "-(▸ T) | d", "-(▾ T | b) | d");
        }
        let nested = format!("1. a\n   - b\n\n     {}\n2. d", details("     "));
        check(
            &nested,
            "-(a | -(b | ▸ T))-(d)",
            "-(a | -(b | ▾ T | b))-(d)",
        );
        let quoted = format!("> a\n>\n> {}\n>\n> c\n\nd", details("> "));
        check(&quoted, ">(a | ▸ T | c) | d", ">(a | ▾ T | b | c) | d");
        let deeper = format!("> - a\n>\n>   {}\n>\n> c", details(">   "));
        check(&deeper, ">(-(a | ▸ T) | c)", ">(-(a | ▾ T | b) | c)");
        // Without the space that usually stands behind the sign.
        let narrow = format!(">- a\n>\n>   {}\n>\n>c", details(">   "));
        check(&narrow, ">(-(a | ▸ T) | c)", ">(-(a | ▾ T | b) | c)");
    }

    #[test]
    fn callouts_have_a_box_and_a_heading() {
        check(
            "> [!note]- T\n> b\n>\n> c\n\nd",
            ">([!box-note] | ▸note T) | d",
            ">([!box-note] | ▾note T | b | c) | d",
        );
        check(
            ">[!Tip]+ T\nlazy\nlines\n\nd",
            ">([!box-tip] | ▾tip T | lazy\nlines) | d",
            ">([!box-tip] | ▸tip T) | d",
        );
        check(
            "> [!todo]- **To** [do](x) `now` & then\n> - [ ] a\n> - [x] b",
            ">([!box-note] | ▸note To do now & then)",
            ">([!box-note] | ▾note To do now & then | [ ](a)[x](b))",
        );
        // This would be part of the title otherwise.
        check(
            "> [!warning]- T\n> 2. b",
            ">([!box-warning] | ▸warning T)",
            ">([!box-warning] | ▾warning T | -(b))",
        );
        // With other ones, and with details, around them and in them.
        check(
            "> [!note]- A\n> > [!bug]- B\n> > b\n>\n> <details>\n> <summary>C</summary>\n>\n\
             > c\n> </details>\n>\n> d",
            ">([!box-note] | ▸note A)",
            ">([!box-note] | ▾note A | >(▾caution B | b) | ▾ C | c | d)",
        );
        check(
            "- a\n\n  > [!note]- T\n  > b\n- c",
            "-(a | >(▸note T))-(c)",
            "-(a | >(▾note T | b))-(c)",
        );
    }

    #[test]
    fn callouts_that_cannot_be_folded_have_a_title() {
        for (note, outline) in [
            ("> [!warning] T\n> b", ">([!box-warning] | •warning T | b)"),
            ("> [!note]- T", ">([!box-note] | •note T)"),
            ("> [!faq]\n> b", ">([!box-important] | •important Faq | b)"),
            ("- > [!TIP]\n  > b", "-(>(•tip  | b))"),
            ("> [!recipe]+ T", ">([!box-note] | •note T)"),
        ] {
            check(note, outline, outline);
            assert_eq!(folded(note, true, &[]).sections, [], "{note}");
        }
        for note in [
            // `TextView` draws GitHub's own ones.
            "> [!NOTE]\n> b",
            "> [!note]",
            "> [!recipe] T\n> b",
            "> \\[!note]- T\n> b",
            "> a [!note]- T\n> b",
            "[!note]- T",
        ] {
            assert_eq!(&*folded(note, true, &[]).text, note);
        }
    }

    #[test]
    fn without_html_only_callouts_are_sections() {
        let note = "<details>\n<summary>T</summary>\n\nb\n\n</details>\n\n> [!note]- T\n> b";
        let folded = folded(note, false, &[]);
        assert_eq!(folded.sections.len(), 1);
        assert_eq!(
            outline_of(&folded.text, false),
            "<details>\n<summary>T</summary> | b | </details> | >([!box-note] | ▸note T)"
        );
    }

    #[test]
    fn a_section_is_known_by_its_title() {
        let note = "> [!note]- A\n> a\n\n> [!note]- B\n> b\n\n<details>\n<summary>A</summary>\n\n\
                    c\n\n</details>";
        let keys = |note: &str| -> Vec<_> {
            let sections = folded(note, true, &[]).sections.into_iter();
            sections
                .map(|section| (section.key.title, section.key.before))
                .collect()
        };
        let key = |title: &str, before| (title.to_owned(), before);
        assert_eq!(keys(note), [key("A", 0), key("B", 0), key("A", 1)]);
        // Something above it is no reason to open another one.
        let mut folds = Folds::default();
        folds.set(folded(note, true, &[]).sections[1].key.clone(), true);
        let edited = format!("> [!tip]- New\n> n\n\n{note}");
        let sections = Folded::new(&edited.into(), true, Some(&folds)).sections;
        let open: Vec<_> = sections.iter().map(|section| section.is_open).collect();
        assert_eq!(open, [false, false, true, false]);
        // What is in there can be looked through.
        let sections = folded(note, true, &[]).sections;
        assert_eq!(note[sections[1].content.clone()].trim(), "> b");
        assert_eq!(note[sections[2].content.clone()].trim(), "c");
    }

    #[test]
    fn headings_survive_every_title() {
        for title in [
            "",
            "a](b) \\ [c] *d* `e` <f> &amp; #g [[h]] www.i.j",
            "標題 🎉",
        ] {
            for (section, is_open) in [(None, true), (Some(0), true), (Some(12), false)] {
                let kinds = AlertKind::ALL.map(SectionKind::Callout);
                for kind in kinds.into_iter().chain([SectionKind::Details]) {
                    let heading = Heading {
                        kind,
                        is_open,
                        is_in_list: section == Some(0),
                        section,
                    };
                    let text = heading.to_markdown(title);
                    let root = read_as_shown(&text, true).expect("reads");
                    let [paragraph] = root.children().expect("a root").as_slice() else {
                        panic!("{text} is not one paragraph");
                    };
                    let expected = Some((heading, title.to_owned()));
                    assert_eq!(Heading::of(paragraph), expected);
                }
            }
        }
        for url in [
            "floret://section/",
            "floret://section/note/open",
            "floret://section/other/open/text",
            "floret://section/note/x/text",
            "floret://section/note/open/text/x",
            "floret://note/note/open/text",
        ] {
            assert_eq!(Heading::from_url(url), None, "{url}");
        }
    }

    /// Blocks of a note, one in the other. Every word in it is there only once.
    fn random_blocks(random: &mut impl FnMut(usize) -> usize, depth: usize, out: &mut String) {
        for _ in 0..=random(3) {
            let word = format!("w{}", random(1_000_000_000));
            let start = out.len();
            let kind = if depth == 0 { random(4) } else { random(9) };
            let (first, prefix, last) = match kind {
                0 => (format!("{word}\n"), "", ""),
                1 => (format!("- [ ] {word}\n- [x] x{word}\n"), "", ""),
                2 => (format!("{word}\n{word}b\n\n"), "", ""),
                3 => (format!("```\n<details>\n{word}\n```\n"), "", ""),
                4 => (format!("- [ ] {word}\n\n"), "  ", ""),
                5 => (format!("> {word}\n>\n"), "> ", ""),
                6 => {
                    let sign = ["-", "+", ""][random(3)];
                    let name = ["note", "bug"][random(2)];
                    (format!("> [!{name}]{sign} {word}\n"), "> ", "")
                }
                _ => {
                    let open = ["", " open"][random(2)];
                    let break_line = ["", "\n"][random(2)];
                    (
                        format!("<details{open}>{break_line}<summary>{word}</summary>\n\n"),
                        "",
                        "\n</details>\n",
                    )
                }
            };
            out.push_str(&first);
            if kind >= 4 {
                let mut inside = String::new();
                random_blocks(random, depth - 1, &mut inside);
                for line in inside.lines() {
                    let line = format!("{prefix}{line}");
                    out.push_str(line.trim_end());
                    out.push('\n');
                }
            }
            out.push_str(last);
            out.push('\n');
            assert!(out.len() > start);
        }
    }

    #[test]
    fn nothing_gets_lost_or_mixed_up() {
        let mut state = 7_u64;
        let mut random = |below: usize| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            usize::try_from(state >> 33).expect("small") % below
        };
        for _ in 0..400 {
            let mut note = String::new();
            random_blocks(&mut random, 4, &mut note);
            let note: Arc<str> = note.into();
            let sections = Folded::new(&note, true, None).sections;
            let tasks = list_tasks(&note);
            let mut folds = Folds::default();
            for all_open in [true, false] {
                for section in &sections {
                    folds.set(section.key.clone(), all_open || random(2) == 0);
                }
                let folded = Folded::new(&note, true, Some(&folds));
                // The same ones, whatever is open.
                let keys = |sections: &[Section]| -> Vec<_> {
                    let sections = sections.iter();
                    sections
                        .map(|section| (section.key.clone(), section.content.clone()))
                        .collect()
                };
                assert_eq!(keys(&folded.sections), keys(&sections), "{note}");
                let closed: Vec<_> = folded.sections.iter().filter(|s| !s.is_open).collect();
                let text = outline_of(&folded.text, true);
                assert!(!text.contains("<summary"), "{note}\n---\n{text}");
                for word in note.split(|c: char| !c.is_ascii_alphanumeric()) {
                    let is_word = word.starts_with(['w', 'x']) && word.len() > 1;
                    let at = note.find(word).expect("there");
                    let is_hidden = closed.iter().any(|section| section.content.contains(&at));
                    if is_word {
                        assert_eq!(
                            text.contains(word),
                            !is_hidden,
                            "{word}\n{note}\n---\n{text}"
                        );
                    }
                }
                let shown = Reading::of(&folded.text, true).expect("reads");
                let shown_tasks = list_tasks(&folded.text);
                for (nth, start) in shown.task_starts().into_iter().enumerate() {
                    let index = folded.task_of(nth, start).expect("in the note");
                    let own = |text: &str| text.split(' ').next().map(str::to_owned);
                    let expected = own(&tasks[index].text);
                    assert_eq!(own(&shown_tasks[nth].text), expected, "{note}");
                }
                // The lines go on in the same order.
                let mut line = 0;
                for block in shown.shown().children().expect("a root") {
                    let start = &block.position().expect("somewhere").start;
                    let next = folded.line_of(start.line - 1, start.offset);
                    assert!((line..folded.line_count).contains(&next), "{note}");
                    line = next;
                }
            }
        }
    }
}
