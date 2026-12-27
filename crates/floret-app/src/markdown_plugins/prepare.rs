//! What `TextView` gets to read in place of the text of a note.
//!
//! It only knows ordinary Markdown, and takes some of it differently than Floret does. So
//! the text is written differently at a few places, which are all found in the text as it
//! is stored and changed at once:
//!
//! - **Front matter** is left out. `TextView` shows it as a code block, and a plugin
//!   claiming the node would still leave a paragraph gap in its place.
//! - **Local images.** Notes reference pasted images as `images/<file>`, relative to the
//!   data folder. They become absolute `file:` URLs, which [`super::images`] loads.
//! - **Links by title and tags** become ordinary links.
//! - **Line breaks** become ones that Markdown keeps, if the settings say so.
//!
//! Before that, [`super::sections`] has written headings for what can be folded.

use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;
use std::sync::OnceLock;

use floret_core::config::AppConfig;
use floret_core::links::{LinkTarget, plain_links};
use floret_core::markdown::{HARD_BREAK, soft_breaks};
use floret_core::storage::IMAGES_DIR_NAME;
use gpui_kit::SharedString;
use gpui_kit::component::text::TaskToggleEvent;
use markdown::mdast::{List, Node};

use super::edits::Edits;
use super::html::image_sources;
use super::images::{local_image_name, path_to_file_url};
use super::reading::{Reading, range_of, read_as_shown};
use super::sections::Folded;

/// What the settings say about how notes are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MarkdownOptions {
    /// HTML is drawn, instead of shown as it was typed.
    pub raw_html: bool,
    /// Every line of a paragraph stays one, instead of being joined with the next.
    pub keeps_lines: bool,
}

impl MarkdownOptions {
    pub const fn of(config: &AppConfig) -> Self {
        Self {
            raw_html: config.render_raw_html,
            keeps_lines: config.keep_line_breaks,
        }
    }
}

/// The text handed to `TextView`, and where to find in it what stands in the note.
pub(super) struct Rendered {
    pub text: SharedString,
    /// In document order.
    tasks: Vec<Task>,
    pub task_lists: Vec<TaskList>,
    pub blocks: Vec<Block>,
    /// How many lines the note has.
    pub line_count: usize,
    raw_html: bool,
    /// Only once somebody has asked for them; see [`Self::link_at`].
    links: OnceLock<Vec<(Range<usize>, SharedString)>>,
}

/// A task in the text that is shown.
struct Task {
    /// Which one of the note it is. Those in closed sections count, too.
    index: usize,
    /// Where it starts.
    item: usize,
    /// Where its `[` is.
    marker: usize,
}

impl Task {
    /// The end of its marker, where its own text begins.
    const fn text(&self) -> usize {
        self.marker + "[ ]".len()
    }
}

/// A list of tasks in the text that is shown. Those in another list are left out: they end
/// where the next item of that one follows without a gap.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskList {
    /// The index of its first task in the note.
    pub first: usize,
    /// Its bytes in the text.
    pub range: Range<usize>,
    /// Where the text of its last task starts.
    pub last_text: usize,
}

/// One of the parts that `TextView` shows below each other, such as a paragraph or a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Block {
    /// The line of the note it starts on, counted from zero.
    pub first_line: usize,
    /// Its bytes in the text that is shown.
    pub range: Range<usize>,
}

impl Rendered {
    /// Shows what is in front of the byte `end` of a note. `is_link` says of a title in
    /// double brackets whether it is that of another one.
    pub fn new(
        note: &Folded,
        end: usize,
        data_dir: &Path,
        options: MarkdownOptions,
        is_link: impl Fn(&LinkTarget) -> bool,
    ) -> Self {
        let source = &note.text[..end];
        let rendered = Self {
            text: SharedString::default(),
            tasks: Vec::new(),
            task_lists: Vec::new(),
            blocks: Vec::new(),
            line_count: note.line_count,
            raw_html: options.raw_html,
            links: OnceLock::new(),
        };
        let Some(reading) = Reading::of(source, options.raw_html) else {
            return Self {
                text: SharedString::new(source),
                ..rendered
            };
        };
        let (stored, shown) = (&reading.stored, reading.shown());

        let mut edits = plain_links(stored, source, is_link);
        edits.extend(front_matter(stored).map(|range| (range, String::new())));
        let images_dir = data_dir.join(IMAGES_DIR_NAME);
        collect_image_edits(shown, source, &images_dir, &mut edits);
        if options.keeps_lines {
            let breaks = soft_breaks(shown, source).into_iter();
            edits.extend(breaks.map(|at| (at..at, HARD_BREAK.to_owned())));
        }
        let edits = Edits::new(edits);
        let tasks = reading.task_starts().into_iter().enumerate();
        let tasks: Vec<_> = tasks
            .filter_map(|(nth, start)| {
                // Only indentation, quote markers and the list marker precede the task marker,
                // none of which contain `[`.
                let marker = source[start..].find('[').map_or(start, |at| start + at);
                Some(Task {
                    index: note.task_of(nth, start)?,
                    item: edits.moved(start),
                    marker: edits.moved(marker),
                })
            })
            .collect();
        Self {
            text: edits.apply(source).into(),
            task_lists: task_lists(stored, &tasks, &edits),
            tasks,
            blocks: blocks(shown, note, source.len(), &edits),
            ..rendered
        }
    }

    /// The address that the link at a byte of `text` leads to.
    pub fn link_at(&self, at: usize) -> Option<SharedString> {
        let links = self.links.get_or_init(|| {
            let root = read_as_shown(&self.text, self.raw_html);
            root.map_or_else(Vec::new, |root| links_in(&root))
        });
        let mut links = links.iter();
        let (_, url) = links.find(|(range, _)| range.contains(&at))?;
        Some(url.clone())
    }

    /// The task index a checkbox click refers to.
    pub fn task_index(&self, event: &TaskToggleEvent) -> Option<usize> {
        self.task_index_at(event.marker_range().start, event.item_range().start)
    }

    fn task_index_at(&self, marker_start: usize, item_start: usize) -> Option<usize> {
        let mut tasks = self.tasks.iter();
        let task = tasks.find(|task| task.marker == marker_start);
        let task = task.or_else(|| self.tasks.iter().find(|task| task.item == item_start))?;
        Some(task.index)
    }

    /// The last task that starts at or before `at` in `text`: its index, and the end of its
    /// marker, where its own text begins.
    pub fn task_before(&self, at: usize) -> Option<(usize, usize)> {
        let count = self.tasks.partition_point(|task| task.marker <= at);
        let task = &self.tasks[count.checked_sub(1)?];
        Some((task.index, task.text()))
    }

    /// The blocks that `new` has others for, and how many it has there.
    pub fn replaced_blocks(&self, new: &Self) -> (Range<usize>, usize) {
        let (old_count, new_count) = (self.blocks.len(), new.blocks.len());
        let is_same = |old: usize, at: usize| self.block_text(old) == new.block_text(at);
        let common = old_count.min(new_count);
        let before = (0..common).take_while(|ix| is_same(*ix, *ix)).count();
        let after = (1..=common - before)
            .take_while(|ix| is_same(old_count - ix, new_count - ix))
            .count();
        (before..old_count - after, new_count - after - before)
    }

    /// Where a block is in `new`: the nearest one that has the same text.
    pub fn find_block_in(&self, new: &Self, block: usize) -> Option<usize> {
        let text = self.block_text(block);
        let same = (0..new.blocks.len()).filter(|at| new.block_text(*at) == text);
        same.min_by_key(|at| at.abs_diff(block))
    }

    /// The lines of the note that a block stands for, with the empty ones behind it. What is
    /// not shown in front of the first one belongs to that.
    fn lines_of(&self, block: usize) -> Range<usize> {
        let start = match block {
            0 => 0,
            _ => self.blocks[block].first_line,
        };
        let next = self.blocks.get(block + 1);
        start..next.map_or(self.line_count, |next| next.first_line)
    }

    /// See [`super::PreparedMarkdown::line_in`].
    pub fn line_in(&self, block: usize, part: f64) -> f64 {
        let lines = self.lines_of(block);
        lines.start as f64 + part * lines.len() as f64
    }

    /// See [`super::PreparedMarkdown::block_at`].
    pub fn block_at(&self, line: f64) -> Option<(usize, f64)> {
        let last = self.blocks.len().checked_sub(1)?;
        if line >= self.line_count as f64 {
            return Some((last, 1.));
        }
        let before = |block: &Block| block.first_line as f64 <= line;
        let block = self.blocks.partition_point(before).saturating_sub(1);
        let lines = self.lines_of(block);
        let part = (line - lines.start as f64) / lines.len().max(1) as f64;
        Some((block, part.clamp(0., 1.)))
    }

    fn block_text(&self, ix: usize) -> &str {
        &self.text[self.blocks[ix].range.clone()]
    }
}

/// See [`TaskList`]. `tasks` are those of the text.
fn task_lists(root: &Node, tasks: &[Task], edits: &Edits) -> Vec<TaskList> {
    fn walk<'a>(node: &'a Node, lists: &mut Vec<&'a List>) {
        if let Node::List(list) = node {
            lists.push(list);
            return;
        }
        for child in node.children().into_iter().flatten() {
            walk(child, lists);
        }
    }

    let mut lists = Vec::new();
    walk(root, &mut lists);
    let of_list = |list: &List| {
        let own = list.children.iter().filter_map(|item| match item {
            Node::ListItem(item) if item.checked.is_some() => {
                let start = edits.moved(item.position.as_ref()?.start.offset);
                tasks.iter().find(|task| task.item == start)
            }
            _ => None,
        });
        let own: Vec<_> = own.collect();
        let position = list.position.as_ref()?;
        Some(TaskList {
            first: own.first()?.index,
            range: edits.moved(position.start.offset)..edits.moved(position.end.offset),
            last_text: own.last()?.text(),
        })
    };
    lists.into_iter().filter_map(of_list).collect()
}

const fn is_front_matter(node: &Node) -> bool {
    matches!(node, Node::Yaml(_) | Node::Toml(_))
}

/// The leading YAML / TOML block.
fn front_matter(root: &Node) -> Option<Range<usize>> {
    let first = root.children()?.first()?;
    range_of(first).filter(|_| is_front_matter(first))
}

/// The blocks that `TextView` makes of a note, in the order in which it numbers them.
/// Footnotes are not shown where they are written, but at the end, and only if anything
/// refers to one.
fn blocks(root: &Node, note: &Folded, len: usize, edits: &Edits) -> Vec<Block> {
    fn refers_to_footnote(node: &Node) -> bool {
        match node {
            Node::FootnoteReference(_) => true,
            Node::FootnoteDefinition(_) => false,
            _ => {
                let mut children = node.children().into_iter().flatten();
                children.any(refers_to_footnote)
            }
        }
    }

    let nodes = root.children().into_iter().flatten();
    let mut blocks: Vec<_> = nodes
        .filter(|node| !is_front_matter(node) && !matches!(node, Node::FootnoteDefinition(_)))
        .filter_map(|node| {
            let start = &node.position()?.start;
            let range = range_of(node)?;
            Some(Block {
                first_line: note.line_of(start.line - 1, start.offset),
                range: edits.moved(range.start)..edits.moved(range.end),
            })
        })
        .collect();
    if refers_to_footnote(root) {
        let end = edits.moved(len);
        blocks.push(Block {
            first_line: note.line_count,
            range: end..end,
        });
    }
    blocks
}

/// Where the links are, and where they lead.
fn links_in(root: &Node) -> Vec<(Range<usize>, SharedString)> {
    fn walk<'a>(node: &'a Node, visit: &mut impl FnMut(&'a Node)) {
        visit(node);
        for child in node.children().into_iter().flatten() {
            walk(child, visit);
        }
    }

    let mut definitions = HashMap::new();
    walk(root, &mut |node| {
        if let Node::Definition(definition) = node {
            // The first one counts.
            let url = definitions.entry(definition.identifier.as_str());
            url.or_insert(definition.url.as_str());
        }
    });
    let mut links = Vec::new();
    walk(root, &mut |node| {
        let url = match node {
            Node::Link(link) => Some(link.url.as_str()),
            Node::LinkReference(link) => definitions.get(link.identifier.as_str()).copied(),
            _ => None,
        };
        if let (Some(url), Some(range)) = (url, range_of(node)) {
            links.push((range, SharedString::new(url)));
        }
    });
    links
}

/// Finds `images/<file>` in Markdown images, reference definitions and HTML `<img src>`.
/// Code is never touched, and other URLs (web, `data:`, absolute paths) are kept as
/// written. With raw HTML off, HTML shows as text, so its `src` attributes stay as typed.
fn collect_image_edits(
    node: &Node,
    source: &str,
    images_dir: &Path,
    edits: &mut Vec<(Range<usize>, String)>,
) {
    if let Some(span) = range_of(node).filter(|span| span.end <= source.len()) {
        let found = match node {
            Node::Image(_) => find_after(source, span.clone(), "](")
                .into_iter()
                .filter_map(|start| destination_at(source, start, span.end))
                .find(|range| local_image_name(&source[range.clone()]).is_some())
                .map(|range| vec![range]),
            Node::Definition(_) => find_after(source, span.clone(), "]:")
                .into_iter()
                .next()
                .and_then(|start| destination_at(source, start, span.end))
                .map(|range| vec![range]),
            Node::Html(_) => {
                let sources = image_sources(&source[span.clone()]).into_iter();
                let in_note = |at: Range<usize>| span.start + at.start..span.start + at.end;
                Some(sources.map(in_note).collect())
            }
            _ => None,
        };
        for range in found.into_iter().flatten() {
            let raw = &source[range.clone()];
            if let Some(name) = local_image_name(raw) {
                let path = images_dir.join(name);
                edits.push((range, path_to_file_url(&path.to_string_lossy())));
            }
        }
    }
    for child in node.children().into_iter().flatten() {
        collect_image_edits(child, source, images_dir, edits);
    }
}

/// Offsets just past each occurrence of `needle` within `span`.
fn find_after(source: &str, span: Range<usize>, needle: &str) -> Vec<usize> {
    let slice = &source[span.clone()];
    slice
        .match_indices(needle)
        .map(|(index, _)| span.start + index + needle.len())
        .collect()
}

/// The link destination starting at `start` (after optional whitespace):
/// `<…>` including the brackets, or a run without spaces and with balanced
/// parentheses.
fn destination_at(source: &str, start: usize, end: usize) -> Option<Range<usize>> {
    let bytes = source.as_bytes();
    let mut i = start;
    while i < end && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    if i >= end {
        return None;
    }
    let begin = i;
    if bytes[i] == b'<' {
        let close = source[i..end].find('>')?;
        return Some(begin..i + close + 1);
    }
    let mut depth = 0usize;
    while i < end {
        match bytes[i] {
            b' ' | b'\t' | b'\r' | b'\n' => break,
            b'(' => depth += 1,
            b')' if depth == 0 => break,
            b')' => depth -= 1,
            b'\\' => i += 1,
            _ => {}
        }
        i += 1;
    }
    (i > begin).then_some(begin..i.min(end))
}

#[cfg(test)]
mod tests {
    use std::assert_matches;

    use floret_core::links::tag_in_url;
    use gpui_kit::component::text::{TextView, TextViewState};
    use gpui_kit::{
        AppContext as _, Context, Entity, IntoElement, Render, Styled as _, TestAppContext, Window,
    };

    use super::*;
    use crate::markdown_plugins::floret_markdown_extensions;
    use crate::test_app::TestApp;

    const UNIX_DATA: &str = "/home/ann/.local/share/floret";
    const WINDOWS_DATA: &str = r"C:\Users\Ann Lee\AppData\Roaming\floret";

    #[test]
    fn a_task_can_be_added_to_the_lists_that_are_shown() {
        let source = "# [[Known]]\n\n- [x] a\n  - [ ] b\n- [ ] c [[Known]]\n- d\n\n\
                      <details>\n\n- [ ] e\n\n</details>\n\n> 1. [ ] f\n\n- g\n  - [ ] h\n";
        let rendered = rendered(source, true, false);
        let text = &rendered.text;
        let lists: Vec<_> = rendered
            .task_lists
            .iter()
            .map(|list| {
                let last = text[list.last_text..].trim_start();
                (list.first, text[list.range.clone()].len(), &last[..1])
            })
            .collect();
        let [first, second] = lists[..] else {
            panic!("the one in the closed section is not shown: {lists:?}");
        };
        assert_eq!((first.0, first.2), (0, "c"));
        let whole = &text[rendered.task_lists[0].range.clone()];
        assert!(whole.trim_end().ends_with("- d"), "{whole:?}");
        assert_eq!((second.0, second.2), (4, "f"));
    }

    /// A note in which brackets are links if they stand around `Known`.
    fn rendered(source: &str, raw_html: bool, keeps_lines: bool) -> Rendered {
        let options = MarkdownOptions {
            raw_html,
            keeps_lines,
        };
        let known = LinkTarget::Title("Known".into());
        let note = Folded::new(&source.into(), raw_html, None);
        let end = note.text.len();
        Rendered::new(&note, end, Path::new(UNIX_DATA), options, |link| {
            *link == known
        })
    }

    fn prepare(markdown: &str, data_dir: &str) -> String {
        let options = MarkdownOptions {
            raw_html: true,
            keeps_lines: false,
        };
        let note = Folded::new(&markdown.into(), options.raw_html, None);
        let end = note.text.len();
        Rendered::new(&note, end, Path::new(data_dir), options, |_| false)
            .text
            .to_string()
    }

    #[test]
    fn rewrites_images_to_unix_file_urls() {
        assert_eq!(
            prepare("![cat](images/cat.png)", UNIX_DATA),
            "![cat](file:///home/ann/.local/share/floret/images/cat.png)"
        );
        assert_eq!(
            prepare("![c](./images/cat%20b.png \"Title\")", UNIX_DATA),
            "![c](file:///home/ann/.local/share/floret/images/cat%20b.png \"Title\")"
        );
    }

    #[test]
    fn rewrites_images_to_windows_file_urls() {
        assert_eq!(
            prepare("![](<images/a b.png>)", WINDOWS_DATA),
            "![](file:///C:/Users/Ann%20Lee/AppData/Roaming/floret/images/a%20b.png)"
        );
    }

    #[test]
    fn rewrites_reference_definitions_and_html() {
        let source =
            "![x][pic]\n\n[pic]: images/p.png\n\n<img src=\"images/q.png\" width=\"40\">\n";
        let out = prepare(source, UNIX_DATA);
        assert!(out.contains("[pic]: file:///home/ann/.local/share/floret/images/p.png"));
        assert!(out.contains(
            "<img src=\"file:///home/ann/.local/share/floret/images/q.png\" width=\"40\">"
        ));
    }

    #[test]
    fn leaves_code_and_other_urls_alone() {
        let source = "```\n![x](images/a.png)\n#tag [[Known]]\n```\n\n`![y](images/b.png)`\n\n\
                      ![web](https://example.com/images/c.png)\n\n![d](data:image/png;base64,AAAA)\n\n\
                      ![up](images/../secret.png)\n";
        assert_eq!(rendered(source, true, true).text, source);
        assert_eq!(rendered(source, false, true).text, source);
    }

    #[test]
    fn only_image_file_names_are_rewritten() {
        for source in [
            "![](images/notes.txt)",
            "![](images/CON.png)",
            "![](images/a%2Fb.png)",
            "![](images/a%5Cb.png)",
            "![](images/)",
        ] {
            assert_eq!(prepare(source, UNIX_DATA), source, "{source}");
        }
    }

    #[test]
    fn task_indices_survive_everything_that_is_rewritten() {
        let source = "---\ntags: [a]\n---\n![a](images/a.png)\nline #tag [[Known]]\n\n\
                      - [ ] one\n  - [x] two\n> - [ ] three\n";
        let rendered = rendered(source, true, true);
        let markers: Vec<usize> = rendered
            .text
            .match_indices("- [")
            .map(|(at, _)| at + 2)
            .collect();
        assert_eq!(markers.len(), 3);
        for (index, marker) in markers.into_iter().enumerate() {
            assert_eq!(rendered.task_index_at(marker, usize::MAX), Some(index));
            assert_eq!(rendered.task_index_at(0, marker - 2), Some(index));
        }
        assert_eq!(rendered.task_index_at(0, 0), None);
    }

    #[test]
    fn front_matter_is_not_part_of_the_rendered_document() {
        for source in [
            "---\ntitle: 標題\ntags: [a]\n---\n\n- [ ] one\n![p](images/p.png)\n",
            "+++\ntitle = \"T\"\n+++\n- [ ] one\n![p](images/p.png)\n",
            "---\r\ntitle: T\r\n---\r\n- [ ] one\r\n![p](images/p.png)\r\n",
            // What looks like another one stays where it is.
            "---\ntitle: T\n---\n---\n- [ ] one\n![p](images/p.png)\n",
        ] {
            for raw_html in [false, true] {
                let rendered = rendered(source, raw_html, false);
                let root = floret_core::markdown::parse(&rendered.text).expect("parses");
                let children = root.children().expect("root");
                assert_matches!(
                    children.as_slice(),
                    [Node::List(_)] | [Node::ThematicBreak(_), Node::List(_)],
                    "{source:?} {children:?}"
                );
                let marker = rendered.text.find("[ ]").expect("task");
                assert_eq!(rendered.task_index_at(marker, usize::MAX), Some(0));
                assert!(rendered.text.contains("/images/p.png)"));
            }
        }
        // A thematic break later in the note is not front matter.
        let source = "text\n\n---\nmore\n---\n";
        assert_eq!(prepare(source, UNIX_DATA), source);
    }

    #[test]
    fn html_shown_as_text_keeps_its_paths() {
        let source = "<img src=\"images/q.png\">\n\ntext <img src=\"images/r.png\"> here\n";
        assert_eq!(rendered(source, false, false).text, source);
        let drawn = rendered(source, true, false);
        assert_eq!(drawn.text.matches("file:///").count(), 2);
        // With HTML off a Markdown image inside an HTML block is a real image.
        let wrapped = "<div>\n![a](images/a.png)\n</div>\n";
        let shown = rendered(wrapped, false, false);
        assert!(shown.text.contains("](file:///"));
        assert_eq!(rendered(wrapped, true, false).text, wrapped);
    }

    #[test]
    fn math_blocks_are_source_but_dollar_prose_keeps_its_images() {
        let block = "$$\n![a](images/a.png)\nb\n$$\n";
        assert_eq!(rendered(block, true, true).text, block);
        let prose = rendered("costs $5 ![a](images/a.png) or $10\n", true, true);
        assert!(prose.text.contains("](file:///"));
    }

    #[test]
    fn links_tags_and_line_breaks_are_written_so_that_the_view_knows_them() {
        let source = "a [[Known]]\n#Work [[Other]]\n\n[#no](x) \\#no\n";
        let shown = rendered(source, true, true).text;
        assert_eq!(
            shown,
            "a [Known](floret://title/Known)  \n[\\#Work](floret://tag/Work) [[Other]]\n\n\
             [#no](x) \\#no\n"
        );
        assert_eq!(tag_in_url("floret://tag/Work").as_deref(), Some("Work"));
        assert!(!rendered(source, true, false).text.contains("  \n"));
    }

    #[test]
    fn links_are_found_where_they_are_shown() {
        let source = "a [[Known]] #tag [b](https://b.example) <https://c.example>\n\n\
                      - https://d.example and [e][ref]\n\n`[no](x)` [neither][none]\n\n\
                      [ref]: https://e.example\n[ref]: https://f.example\n";
        let shown = rendered(source, true, true);
        let link_at = |text: &str| {
            let at = shown.text.find(text).expect("in the text");
            shown.link_at(at).map(|url| url.to_string())
        };
        let to = |url: &str| Some(url.to_owned());
        assert_eq!(link_at("Known]"), to("floret://title/Known"));
        assert_eq!(link_at("#tag"), to("floret://tag/tag"));
        assert_eq!(link_at("b]("), to("https://b.example"));
        assert_eq!(link_at("c.example"), to("https://c.example"));
        assert_eq!(link_at("d.example"), to("https://d.example"));
        assert_eq!(link_at("e]["), to("https://e.example"));
        for text in ["a [", " and", "no](x", "neither"] {
            assert_eq!(link_at(text), None, "{text}");
        }
    }

    #[test]
    fn blocks_know_their_lines_and_what_has_become_of_others() {
        let source = "---\na: b\n---\n# One\n\ntwo #tag\nlines\n\n- three\n- four\n\n[^1]: note\n";
        let before = rendered(source, true, true);
        let lines = |rendered: &Rendered| -> Vec<usize> {
            rendered.blocks.iter().map(|b| b.first_line).collect()
        };
        assert_eq!((lines(&before), before.line_count), (vec![3, 5, 8], 13));
        assert_eq!(before.block_text(0), "# One");
        assert_eq!(before.block_text(2).trim_end(), "- three\n- four");
        // With something that refers to it, the footnote is shown at the end.
        let after = rendered(&source.replace("lines", "lines[^1]"), true, true);
        assert_eq!(lines(&after), [3, 5, 8, 13]);

        let replaced = |old: &str, new: &str| {
            rendered(old, true, true).replaced_blocks(&rendered(new, true, true))
        };
        assert_eq!(replaced("a\n\nb\n\nc", "a\n\nb\n\nc"), (3..3, 0));
        assert_eq!(replaced("a\n\nb\n\nc", "a\n\nx\n\nc"), (1..2, 1));
        assert_eq!(replaced("a\n\nb\n\nc", "a\n\nb\n\nx\n\nc"), (2..2, 1));
        assert_eq!(replaced("a\n\na\n\na", "a\n\na"), (2..3, 0));
        assert_eq!(replaced("", "a\n\nb"), (0..0, 2));
        assert_eq!(replaced("a\n\nb", ""), (0..2, 0));

        let find = |old: &str, new: &str, block| {
            rendered(old, true, true).find_block_in(&rendered(new, true, true), block)
        };
        assert_eq!(find("a\n\nb\n\nc", "x\n\ny\n\nb", 1), Some(2));
        assert_eq!(find("a\n\nb", "b\n\nx\n\nb", 1), Some(0));
        assert_eq!(find("a\n\nb", "a", 1), None);
    }

    #[test]
    fn lines_and_blocks_find_each_other() {
        // Lines:  0  1  2   3   4 5   6 7 8  9
        let source = "---\na\n---\n\none\n\ntwo\ntwo\n\nthree";
        let note = rendered(source, true, true);
        assert_eq!((note.blocks.len(), note.line_count), (3, 10));
        assert_eq!(note.block_at(0.), Some((0, 0.)));
        assert_eq!(note.block_at(3.), Some((0, 0.5)));
        assert_eq!(note.block_at(7.5), Some((1, 0.5)));
        assert_eq!(note.block_at(10.), Some((2, 1.)));
        for line in [0., 1.5, 5.9, 6., 8., 9.5, 10.] {
            let (block, part) = note.block_at(line).expect("a block");
            assert!((note.line_in(block, part) - line).abs() < 1e-9, "{line}");
        }
        assert_eq!(rendered("", true, true).block_at(0.), None);
    }

    /// Shows a note so that it can be scrolled, which makes a list of its blocks.
    struct Page(Entity<TextViewState>, bool);

    impl Render for Page {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            TextView::new(&self.0)
                .markdown_extensions(floret_markdown_extensions(self.1, None))
                .scrollable(true)
                .size_full()
        }
    }

    #[gpui_kit::test]
    fn the_view_makes_as_many_blocks(cx: &mut TestAppContext) {
        let _app = TestApp::start(&[], cx);
        for source in [
            "",
            "one\ntwo\n\n---\n\n```\ncode\n```\n",
            "---\na: b\n---\n\n# Title\n\ntext\n",
            "a[^1] and [^2]\n\n[^1]: one\n[^2]: two\n\nb\n",
            "a\n\n[^1]: nothing refers to it\n",
            "[a]: https://example.com\n\n[a]\n\n> [!NOTE]\n> text\n\n- a\n\n  b\n",
            "<div align=\"center\">\n\n# Title\n\n</div>\n\n<b>x</b>\n\ntext <i>y</i>\n",
            "$$\nx\n$$\n\ncosts $5 or $10\n\n| a |\n| - |\n| b |\n",
        ] {
            for raw_html in [false, true] {
                let rendered = rendered(source, raw_html, true);
                let state =
                    cx.update(|cx| cx.new(|cx| TextViewState::markdown(&rendered.text, cx)));
                let page = state.clone();
                cx.add_window(|_, _| Page(page, raw_html));
                cx.run_until_parked();
                let count = state.read_with(cx, |state, _| state.list_state().item_count());
                assert_eq!(count, rendered.blocks.len(), "{source:?} {raw_html}");
            }
        }
    }
}
