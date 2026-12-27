//! Marks what the search of all notes looks for in the text.

use std::ops::Range;

use floret_core::search::occurrences;
use gpui_kit::component::input::{RangeDecoration, RangeDecorationStyle};
use gpui_kit::{App, Context};

use super::NoteEditorPane;
use crate::theme::match_color;

impl NoteEditorPane {
    /// Marks `words` in the notes that are shown from now on.
    pub fn mark_words(&mut self, words: Vec<String>, cx: &mut Context<Self>) {
        if self.marked_words != words {
            self.marked_words = words;
            self.refresh_marks(cx);
        }
    }

    /// Belongs after everything that changes the text, the note or the colors.
    pub(super) fn refresh_marks(&self, cx: &mut Context<Self>) {
        let color = match_color(false, cx);
        let marks = self.places_of_words(cx).map(|place| {
            RangeDecoration::new(place)
                .with_style(RangeDecorationStyle::Fill)
                .with_color(color)
        });
        let marks = marks.collect();
        self.editor.marks.set(marks, cx);
    }

    /// Puts the cursor at the first mark, which also brings that into sight. `false` if there
    /// is none.
    pub fn go_to_first_mark(&self, cx: &mut Context<Self>) -> bool {
        let first = self.places_of_words(cx).map(|place| place.start).min();
        if let Some(first) = first {
            self.editor
                .state
                .update(cx, |editor, cx| editor.set_selected_range(first..first, cx));
        }
        first.is_some()
    }

    fn places_of_words(&self, cx: &App) -> impl Iterator<Item = Range<usize>> + use<> {
        // Most of the time nobody is searching.
        let text = (!self.marked_words.is_empty()).then(|| self.text(cx));
        let words = self.marked_words.clone();
        let find = move |word: String| occurrences(text.as_deref().unwrap_or_default(), &word);
        words.into_iter().flat_map(find)
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;

    use super::super::testing::{open_editor, show};
    use crate::test_app::TestApp;

    #[gpui_kit::test]
    fn words_are_marked_in_every_note_that_is_shown(cx: &mut TestAppContext) {
        let app = TestApp::start(&["Milk and milk", "no\n\nmilk"], cx);
        let (window, pane) = open_editor(app.notes[0], cx);
        let marks = |cx: &TestAppContext| {
            let ranges = pane.read_with(cx, |pane, cx| pane.editor.marks.get_ranges(cx));
            let ends = ranges.into_iter().map(|range| (range.start, range.end));
            ends.collect::<Vec<_>>()
        };
        let go = |cx: &mut TestAppContext| {
            pane.update(cx, |pane, cx| {
                let has_gone = pane.go_to_first_mark(cx);
                (has_gone, pane.state().read(cx).selected_range())
            })
        };
        assert_eq!(go(cx), (false, 0..0));
        pane.update(cx, |pane, cx| pane.mark_words(vec!["milk".into()], cx));
        assert_eq!(marks(cx), [(0, 4), (9, 13)]);
        show(window, &pane, app.notes[1], cx);
        assert_eq!(marks(cx), [(4, 8)]);
        assert_eq!(go(cx), (true, 4..4));

        // What is typed counts, too.
        cx.simulate_input(window, "milk ");
        cx.run_until_parked();
        assert_eq!(marks(cx), [(4, 8), (9, 13)]);
        pane.update(cx, |pane, cx| pane.mark_words(Vec::new(), cx));
        assert!(marks(cx).is_empty());
        show(window, &pane, app.notes[0], cx);
        assert!(marks(cx).is_empty(), "it was left with some");
    }
}
