//! Help while typing: lists that go on by themselves, tables that `Tab` walks through, and
//! the notes that a link can lead to.
//!
//! The rules are in [`floret_core::markdown`] and [`floret_core::links`]. Here they are put
//! in front of what the editor does with the same keys.

use std::ops::Range;

use floret_core::fuzzy::fuzzy_score;
use floret_core::links::{FoundNote, LinkTarget, markdown_link, open_link, wiki_link};
use floret_core::markdown::{CellStep, ItemMove, continue_line, move_item, step_cell};
use floret_core::model::NoteId;
use gpui_kit::component::input::{Enter, IndentInline, OutdentInline, RopeExt as _};
use gpui_kit::{App, Context, Focusable as _, Window};
use lsp_types::{CompletionItem, CompletionTextEdit, TextEdit};

use super::NoteEditorPane;
use crate::views::note_links::shortened;

/// The most notes to offer for a link. Whoever does not find theirs types on.
const MAX_LINK_OFFERS: usize = 50;

/// A note that a link can lead to.
pub(super) struct LinkOffer {
    id: NoteId,
    title: String,
    category: String,
}

impl NoteEditorPane {
    /// Whether keys go to the text and there is a single cursor in it: not to the bar that
    /// searches the text, nor to an input method.
    fn takes_typing(&self, window: &Window, cx: &App) -> bool {
        let editor = self.editor.state.read(cx);
        self.note_id.is_some()
            && editor.focus_handle(cx).is_focused(window)
            && !editor.is_composing()
            && editor.selections().len() == 1
    }

    pub(super) fn on_enter(&mut self, enter: &Enter, window: &mut Window, cx: &mut Context<Self>) {
        // With `Shift` it is always a plain line break.
        if enter.secondary || enter.shift || !self.takes_typing(window, cx) {
            return;
        }
        let editor = self.editor.state.read(cx);
        if editor.completion_menu_state().open || !editor.selected_range().is_empty() {
            return;
        }
        let cursor = editor.cursor();
        self.edit_by_key(|text| continue_line(text, cursor), window, cx);
    }

    pub(super) fn on_tab(&mut self, _: &IndentInline, window: &mut Window, cx: &mut Context<Self>) {
        if self.editor.state.read(cx).completion_menu_state().open {
            let enter = Enter {
                secondary: false,
                shift: false,
            };
            let is_taken = self.editor.state.update(cx, |editor, cx| {
                editor.route_overlay_action(Box::new(enter), window, cx)
            });
            if is_taken {
                cx.stop_propagation();
                return;
            }
        }
        self.move_by_tab(CellStep::Next, ItemMove::In, window, cx);
    }

    pub(super) fn on_shift_tab(
        &mut self,
        _: &OutdentInline,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.move_by_tab(CellStep::Previous, ItemMove::Out, window, cx);
    }

    fn move_by_tab(
        &mut self,
        step: CellStep,
        to: ItemMove,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.takes_typing(window, cx) {
            return;
        }
        let editor = self.editor.state.read(cx);
        // Several lines are indented as they are.
        if editor.selected_value().contains('\n') {
            return;
        }
        let cursor = editor.cursor();
        self.edit_by_key(
            |text| step_cell(text, cursor, step).or_else(|| move_item(text, cursor, to)),
            window,
            cx,
        );
    }

    /// Lets `edit` answer a key. If it has nothing to say, the editor does what it always
    /// does.
    fn edit_by_key(
        &mut self,
        edit: impl FnOnce(&str) -> Option<(String, Range<usize>)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = self.text(cx);
        if let Some((edited, selection)) = edit(&text) {
            self.replace_text(&text, &edited, selection, window, cx);
            cx.stop_propagation();
        }
    }

    /// Offers the notes that fit what stands behind `[[`, if a link is being typed.
    pub(super) fn offer_links(&mut self, window: &Window, cx: &mut Context<Self>) {
        let link = self
            .takes_typing(window, cx)
            .then(|| open_link(&self.text(cx), self.editor.state.read(cx).cursor()))
            .flatten();
        let (Some(link), Some(source)) = (link, self.note_id) else {
            self.link_offers = None;
            return;
        };
        // Titles come from the texts, so they are read once for every link.
        let offers = match self.link_offers.take() {
            Some(offers) => offers,
            None => self.link_offers_for(source, cx),
        };

        let mut fitting: Vec<(i32, &LinkOffer)> = offers
            .iter()
            .filter_map(|offer| Some((fuzzy_score(&link.typed, &offer.title)?, offer)))
            .collect();
        // Those that fit equally well stay in the order of the list.
        fitting.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        fitting.truncate(MAX_LINK_OFFERS);

        let text = self.editor.state.read(cx).text();
        let range = lsp_types::Range::new(
            text.offset_to_position(link.range.start),
            text.offset_to_position(link.range.end),
        );
        let state = self.app.read(cx);
        let items = fitting
            .into_iter()
            .map(|(_, offer)| {
                // Where the title alone does not say which note is meant, the link names it.
                let target = LinkTarget::Title(offer.title.clone());
                let by_title = (state.find_linked(&target, source) == FoundNote::One(offer.id))
                    .then(|| wiki_link(&offer.title))
                    .flatten();
                let link = by_title.unwrap_or_else(|| markdown_link(offer.id, &offer.title));
                CompletionItem {
                    label: shortened(&offer.title).to_string(),
                    detail: (!offer.category.is_empty()).then(|| offer.category.clone()),
                    text_edit: Some(CompletionTextEdit::Edit(TextEdit::new(range, link))),
                    ..CompletionItem::default()
                }
            })
            .collect();
        let start = link.range.start + "[[".len();
        self.editor.state.update(cx, |editor, cx| {
            editor.present_completion_items(start, link.typed, items, cx);
        });
        self.link_offers = Some(offers);
    }

    fn link_offers_for(&self, source: NoteId, cx: &App) -> Vec<LinkOffer> {
        let notes = self.app.read(cx).notes().iter();
        notes
            .filter(|note| note.id != source)
            .map(|note| LinkOffer {
                id: note.id,
                title: note.display_title(""),
                category: note.category.clone(),
            })
            .filter(|offer| !offer.title.is_empty())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{AnyWindowHandle, Entity, TestAppContext};

    use super::*;
    use crate::test_app::TestApp;
    use crate::views::editor::testing::{open_editor, text};

    /// Opens an empty note next to one for each of `others`, and types `keys` into it. A
    /// `⏎` presses Enter, and `⇥` and `⇤` are Tab with and without Shift.
    fn typed(others: &[&str], keys: &str, cx: &mut TestAppContext) -> String {
        let mut bodies = others.to_vec();
        bodies.push("");
        let app = TestApp::start(&bodies, cx);
        let (window, pane) = open_editor(app.notes[others.len()], cx);
        type_keys(window, keys, cx);
        text(&pane, cx)
    }

    fn type_keys(window: AnyWindowHandle, keys: &str, cx: &mut TestAppContext) {
        for key in keys.chars() {
            match key {
                '⏎' => cx.simulate_keystrokes(window, "enter"),
                '⇥' => cx.simulate_keystrokes(window, "tab"),
                '⇤' => cx.simulate_keystrokes(window, "shift-tab"),
                key => cx.simulate_input(window, &key.to_string()),
            }
            cx.run_until_parked();
        }
    }

    fn undo(window: AnyWindowHandle, pane: &Entity<NoteEditorPane>, cx: &mut TestAppContext) {
        cx.simulate_keystrokes(window, "secondary-z");
        cx.run_until_parked();
        assert!(pane.read_with(cx, |pane, _| pane.note_id().is_some()));
    }

    #[gpui_kit::test]
    fn a_list_goes_on_until_an_empty_item(cx: &mut TestAppContext) {
        assert_eq!(
            typed(&[], "- a⏎b⏎⇥c⏎⏎d⏎⏎end", cx),
            "- a\n- b\n  - c\n- d\nend"
        );
    }

    #[gpui_kit::test]
    fn enter_with_shift_is_a_plain_line_break(cx: &mut TestAppContext) {
        let app = TestApp::start(&[""], cx);
        let (window, pane) = open_editor(app.notes[0], cx);
        type_keys(window, "- a", cx);
        cx.simulate_keystrokes(window, "shift-enter");
        type_keys(window, "b", cx);
        assert_eq!(text(&pane, cx), "- a\nb");
    }

    #[gpui_kit::test]
    fn undo_takes_back_the_marker_with_its_line(cx: &mut TestAppContext) {
        let app = TestApp::start(&[""], cx);
        let (window, pane) = open_editor(app.notes[0], cx);
        type_keys(window, "1. a⏎", cx);
        assert_eq!(text(&pane, cx), "1. a\n2. ");
        undo(window, &pane, cx);
        assert_eq!(text(&pane, cx), "1. a");
    }

    #[gpui_kit::test]
    fn tab_goes_on_to_the_next_cell(cx: &mut TestAppContext) {
        let table = "| a | b |\n| - | - |\n| c | d |";
        let app = TestApp::start(&[table], cx);
        let (window, pane) = open_editor(app.notes[0], cx);
        // From the start of the text: a, b, c, d, and a new row.
        type_keys(window, "⇥⇥x⇥⇥⇥y⇤z", cx);
        assert_eq!(text(&pane, cx), "| a | x |\n| - | - |\n| c | z |\n| y |  |");
    }

    #[gpui_kit::test]
    fn tab_still_indents_other_text(cx: &mut TestAppContext) {
        assert_eq!(typed(&[], "a⇥b", cx), "a  b");
    }

    #[gpui_kit::test]
    fn brackets_offer_the_notes_to_link_to(cx: &mut TestAppContext) {
        let others = ["# Shopping", "# Plan B\ntext", "# Budget"];
        assert_eq!(typed(&others, "see [[pla⏎.", cx), "see [[Plan B]].");
        assert_eq!(typed(&others, "[[bud⇥ x", cx), "[[Budget]] x");
        // Nothing fits, so Enter is a line break again. The editor closes brackets itself.
        assert_eq!(typed(&others, "[[zzz⏎", cx), "[[zzz\n]]");
    }

    #[gpui_kit::test]
    fn a_title_that_several_notes_have_is_linked_by_id(cx: &mut TestAppContext) {
        let app = TestApp::start(&["# Same", "# Same", ""], cx);
        let (window, pane) = open_editor(app.notes[2], cx);
        type_keys(window, "[[same⏎", cx);
        let text = text(&pane, cx);
        assert!(text.starts_with("[Same](floret://note/"), "{text}");
    }

    #[gpui_kit::test]
    fn the_offers_are_those_of_the_moment(cx: &mut TestAppContext) {
        let app = TestApp::start(&["# Old", ""], cx);
        let (window, pane) = open_editor(app.notes[1], cx);
        type_keys(window, "[[old⏎ ", cx);
        app.state.update(cx, |state, cx| {
            let note = state.create_note(None, None, cx).expect("created");
            state
                .update_note_body(note, "# Fresh", cx)
                .expect("written");
        });
        cx.run_until_parked();
        type_keys(window, "[[fre⏎", cx);
        assert_eq!(text(&pane, cx), "[[Old]] [[Fresh]]");
    }
}
