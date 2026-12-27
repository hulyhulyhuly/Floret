//! The text of a note the way windows show it: rendered Markdown in which the links to
//! other notes work.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use floret_core::links::{FoundNote, LinkTarget, titles_in};
use floret_core::markdown::derive_title;
use floret_core::model::{Note, NoteId};
use gpui_kit::component::text::{TextView, TextViewState};
use gpui_kit::{App, ElementId, Entity, Window};

use crate::markdown_plugins::{MarkdownOptions, PreparedMarkdown, TaskToggleHandler};
use crate::state::AppState;
use crate::views::note_links::{LinkPlace, follow_link};

/// The text of one note, which is only read again if something in it has changed.
pub(crate) struct NoteText {
    source: NoteSource,
    prepared: PreparedMarkdown,
}

/// Everything that the look of a text depends on. Reading a long one takes a while, which
/// can be done on another thread with this.
pub(crate) struct NoteSource {
    note_id: Option<NoteId>,
    markdown: Arc<str>,
    data_dir: PathBuf,
    options: MarkdownOptions,
    /// The titles in double brackets that other notes have.
    links: HashSet<LinkTarget>,
    /// Of the library, when `links` were looked up.
    links_version: u64,
}

impl NoteSource {
    fn of(note_id: Option<NoteId>, markdown: &str, state: &AppState) -> Self {
        let is_link = |target: &LinkTarget| {
            note_id.is_some_and(|id| state.find_linked(target, id) != FoundNote::Nothing)
        };
        let titles = titles_in(markdown).into_iter().map(LinkTarget::Title);
        Self {
            note_id,
            markdown: Arc::from(markdown),
            data_dir: state.store().data_dir().to_path_buf(),
            options: MarkdownOptions::of(state.config()),
            links: titles.filter(is_link).collect(),
            links_version: state.links_version(),
        }
    }

    pub fn read(self) -> NoteText {
        let is_link = |target: &LinkTarget| self.links.contains(target);
        NoteText {
            prepared: PreparedMarkdown::new(&self.markdown, &self.data_dir, self.options, is_link),
            source: self,
        }
    }
}

impl NoteText {
    pub fn new(state: &AppState) -> Self {
        NoteSource::of(None, "", state).read()
    }

    /// What to read to show `markdown`, the text of `note_id`, or `None` if this looks the
    /// same. Costs little then, so it can be asked for every frame.
    pub fn newer(
        &mut self,
        note_id: Option<NoteId>,
        markdown: &str,
        state: &AppState,
    ) -> Option<NoteSource> {
        let source = &mut self.source;
        let is_same = source.note_id == note_id
            && *source.markdown == *markdown
            && source.data_dir == state.store().data_dir()
            && source.options == MarkdownOptions::of(state.config());
        // What a title in brackets means depends on the other notes.
        if is_same && (source.links_version == state.links_version() || !markdown.contains("[[")) {
            return None;
        }
        let newer = NoteSource::of(note_id, markdown, state);
        if is_same && newer.links == source.links {
            source.links_version = newer.links_version;
            return None;
        }
        Some(newer)
    }

    /// Takes `markdown` for the text of `note_id`, and returns whether that shows
    /// anything new. Costs little if it does not, so it can be done for every frame.
    pub fn set(&mut self, note_id: Option<NoteId>, markdown: &str, state: &AppState) -> bool {
        let newer = self.newer(note_id, markdown, state);
        let has_changed = newer.is_some();
        if let Some(source) = newer {
            *self = source.read();
        }
        has_changed
    }

    /// The note whose text this is.
    pub const fn note_id(&self) -> Option<NoteId> {
        self.source.note_id
    }

    /// The Markdown as it is stored, not as it is shown.
    pub const fn source(&self) -> &Arc<str> {
        &self.source.markdown
    }

    /// The Markdown as it is shown.
    pub const fn prepared(&self) -> &PreparedMarkdown {
        &self.prepared
    }

    /// The text as an element; see [`PreparedMarkdown::view`]. `place` is where it is
    /// shown, which decides where links lead.
    pub fn view(
        &self,
        id: impl Into<ElementId>,
        place: LinkPlace,
        on_toggle_task: Option<TaskToggleHandler>,
        window: &Window,
        cx: &App,
    ) -> TextView {
        let view = self.prepared.view(id, on_toggle_task, window, cx);
        self.with_links(view, place)
    }

    /// [`Self::view`] that is scrolled as far as the last time; see
    /// [`PreparedMarkdown::view_in`].
    pub fn view_in(
        &self,
        state: &Entity<TextViewState>,
        place: LinkPlace,
        on_toggle_task: Option<TaskToggleHandler>,
        window: &Window,
        cx: &mut App,
    ) -> TextView {
        let view = self.prepared.view_in(state, on_toggle_task, window, cx);
        self.with_links(view, place)
    }

    fn with_links(&self, view: TextView, place: LinkPlace) -> TextView {
        let source = self.source.note_id;
        view.on_link_click(move |url, event, window, cx| {
            follow_link(url, source, place, event, window, cx);
        })
    }
}

/// The text without the line that the title is taken from, if that is a heading or a line
/// of its own. A list or a table would miss its first line.
pub(crate) fn text_below_title(note: &Note) -> &str {
    let has_own_title = note
        .title_override
        .as_deref()
        .is_some_and(|title| !title.trim().is_empty());
    if has_own_title {
        return &note.body;
    }
    let body = note.body.trim_start_matches(['\r', '\n']);
    let (first, rest) = body.split_once('\n').unwrap_or((body, ""));
    let heading = first.trim_start_matches('#');
    let is_heading = heading.len() < first.len() && heading.starts_with([' ', '\t']);
    let is_line_of_its_own = first.starts_with(char::is_alphanumeric)
        && rest
            .lines()
            .next()
            .is_none_or(|next| next.trim().is_empty());
    // One that is too long for a title has to be shown.
    let is_whole = || derive_title(first).is_some_and(|title| !title.ends_with('…'));
    if (is_heading || is_line_of_its_own) && is_whole() {
        rest
    } else {
        &note.body
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_title_is_not_shown_twice() {
        let below = |body: &str| text_below_title(&Note::new(body)).to_owned();
        assert_eq!(below("# Trip\n\nPack the bags"), "\nPack the bags");
        assert_eq!(below("\n\n## Trip\nPack"), "Pack");
        assert_eq!(below("Trip\n\nPack"), "\nPack");
        assert_eq!(below("Trip"), "");
        assert_eq!(below("旅行\r\n\r\n打包"), "\r\n打包");
        assert_eq!(below(""), "");
    }

    #[test]
    fn a_line_that_belongs_to_the_text_stays() {
        for body in [
            "- [ ] milk\n- [x] eggs",
            "Two lines\nof one paragraph",
            "#tag\n\ntext",
            "| a | b |\n|---|---|",
            "```\ncode\n```",
        ] {
            assert_eq!(text_below_title(&Note::new(body)), body);
        }
        let long = format!("{}\n\nmore", "word ".repeat(80));
        assert_eq!(
            text_below_title(&Note::new(&long)),
            long,
            "cut in the title"
        );

        let mut named = Note::new("# Trip\n\nPack");
        named.title_override = Some("Summer".to_owned());
        assert_eq!(text_below_title(&named), named.body);
    }
}
