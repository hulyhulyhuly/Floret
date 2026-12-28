//! What a row says about a note, in the list of notes and in the command palette.

use std::ops::Range;

use floret_core::markdown::TaskProgress;
use floret_core::model::Note;
use floret_core::search::{excerpt_around, places_of};
use gpui_kit::{App, HighlightStyle, SharedString, StyledText};
use jiff::Timestamp;

use crate::theme::match_color;
use crate::views::widgets::row_excerpt;

/// How much text a row asks for. It shows one line of it, however wide it is.
const EXCERPT_CHARS: usize = 90;

/// What a row says, worked out only when the note changes (it takes to parse the Markdown),
/// or what it is searched for.
#[derive(Default)]
pub(crate) struct RowText {
    updated_at: Timestamp,
    title: SharedString,
    title_marks: Vec<Range<usize>>,
    excerpt: SharedString,
    excerpt_marks: Vec<Range<usize>>,
    pub task_progress: TaskProgress,
}

impl RowText {
    /// Reads `note`, unless that is done. The excerpt shows the first of `words`. A row that
    /// is to look for others has to be made anew.
    pub fn read(&mut self, note: &Note, untitled: &str, words: &[String]) {
        if self.updated_at == note.updated_at && !self.title.is_empty() {
            return;
        }
        let title = note.display_title(untitled);
        let excerpt = if words.is_empty() {
            // Ask for enough text that stripping the title still leaves a full excerpt; the
            // row ellipsizes the rest.
            let excerpt = note.excerpt(EXCERPT_CHARS + title.chars().count());
            row_excerpt(&excerpt, &title)
        } else {
            let text = row_excerpt(&note.excerpt(usize::MAX), &title);
            let around = excerpt_around(&text, words);
            around.chars().take(EXCERPT_CHARS).collect()
        };
        self.updated_at = note.updated_at;
        self.title_marks = places_of(words, &title);
        self.title = title.into();
        self.excerpt_marks = places_of(words, &excerpt);
        self.excerpt = excerpt.into();
        self.task_progress = note.task_progress();
    }

    pub fn title(&self) -> &SharedString {
        &self.title
    }

    /// The title with what is looked for marked in it.
    pub fn marked_title(&self, cx: &App) -> StyledText {
        marked(&self.title, &self.title_marks, cx)
    }

    /// The same for the start of the text, or for the part that shows why it was found.
    /// `None` if there is nothing but the title.
    pub fn marked_excerpt(&self, cx: &App) -> Option<StyledText> {
        (!self.excerpt.is_empty()).then(|| marked(&self.excerpt, &self.excerpt_marks, cx))
    }

    #[cfg(test)]
    pub fn excerpt(&self) -> &str {
        &self.excerpt
    }
}

fn marked(text: &SharedString, marks: &[Range<usize>], cx: &App) -> StyledText {
    let style = HighlightStyle {
        background_color: Some(match_color(false, cx)),
        ..HighlightStyle::default()
    };
    let marks = marks.iter().map(|mark| (mark.clone(), style));
    StyledText::new(text.clone()).with_highlights(marks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_shows_why_its_note_was_found() {
        let note = Note::new(format!("# Title\n\n{}needle and thread", "hay ".repeat(40)));
        let read = |words: &[&str]| {
            let words: Vec<_> = words.iter().map(|&word| word.to_owned()).collect();
            let mut text = RowText::default();
            text.read(&note, "Untitled", &words);
            text
        };
        let plain = read(&[]);
        assert_eq!(plain.title(), "Title");
        assert!(plain.excerpt().starts_with("hay hay"), "without the title");
        assert!(plain.title_marks.is_empty() && plain.excerpt_marks.is_empty());

        let found = read(&["needle", "tit"]);
        assert_eq!(found.excerpt(), "…hay hay needle and thread");
        let marked = |text: &str, marks: &[Range<usize>]| {
            let marks = marks.iter().map(|mark| text[mark.clone()].to_owned());
            marks.collect::<Vec<_>>()
        };
        assert_eq!(marked(found.title(), &found.title_marks), ["Tit"]);
        assert_eq!(marked(found.excerpt(), &found.excerpt_marks), ["needle"]);
    }
}
