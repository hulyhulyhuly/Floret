//! Finding something in the preview: the bar above the text, and the marks behind the words
//! in it. Without the bar, those are marked that the search of all notes looks for.
//!
//! A closed section opens if what is looked for is in there.

use std::ops::Range;
use std::sync::Arc;

use floret_core::model::ViewMode;
use floret_core::search::{SearchQuery, occurrences};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Enter, Escape, Input, InputEvent, InputState};
use gpui_kit::component::text::{RangeHighlight, RenderedText};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, IconName, Sizable as _, h_flex};
use gpui_kit::{
    App, AppContext as _, Context, Entity, Focusable as _, InteractiveElement as _, IntoElement,
    ParentElement as _, Styled as _, Subscription, Window, div,
};

use super::MarkdownPreviewPane;
use crate::markdown_plugins::SectionKey;
use crate::text::{AppText, tr_app};
use crate::theme::match_color;

pub(super) struct FindBar {
    input: Entity<InputState>,
    /// Where the words are in the text as it is shown.
    places: Vec<Range<usize>>,
    /// The one of `places` that the user is at.
    current: usize,
    _events: Subscription,
}

impl FindBar {
    fn new(window: &mut Window, cx: &mut Context<MarkdownPreviewPane>) -> Self {
        let placeholder = tr_app(cx, AppText::FindInNote);
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let events = cx.subscribe(&input, |_, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        Self {
            input,
            places: Vec::new(),
            current: 0,
            _events: events,
        }
    }

    /// `from` is where to start looking; without it, the user stays where they are.
    fn set_places(&mut self, places: Vec<Range<usize>>, from: Option<usize>) {
        if let Some(from) = from {
            self.current = places.partition_point(|place| place.start < from);
        }
        if self.current >= places.len() {
            self.current = 0;
        }
        self.places = places;
    }

    fn step(&mut self, forward: bool) {
        let count = self.places.len();
        if count > 0 {
            let step = if forward { 1 } else { count - 1 };
            self.current = (self.current + step) % count;
        }
    }

    fn position(&self) -> String {
        let number = if self.places.is_empty() {
            0
        } else {
            self.current + 1
        };
        format!("{number}/{}", self.places.len())
    }
}

/// What is marked in the text.
#[derive(Default)]
pub(super) struct Marks {
    words: Vec<String>,
    /// The text in which they were looked for.
    text: Option<RenderedText>,
    /// The note was only just opened. Whoever searches for it wants to see why it was found.
    pub is_first_wanted: bool,
    /// The sections that were opened because one of the words is in there.
    pub opened: Vec<SectionKey>,
}

impl MarkdownPreviewPane {
    /// Opens the bar, or goes back into it.
    pub fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let bar = self.find.get_or_insert_with(|| FindBar::new(window, cx));
        bar.input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        cx.notify();
    }

    fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find = None;
        // The user has found something there, so that stays open.
        self.marks.opened.clear();
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    /// Whether the user is typing in the bar.
    pub fn is_finding(&self, window: &Window, cx: &App) -> bool {
        let bar = self.find.as_ref();
        bar.is_some_and(|bar| bar.input.focus_handle(cx).is_focused(window))
    }

    /// Marks the words in the text that is drawn next.
    pub(super) fn mark_words(&mut self, cx: &mut Context<Self>) {
        if self.laid_out().is_none() {
            // It is still being read.
            return;
        }
        let words: Vec<String> = match &self.find {
            Some(bar) => {
                let word = bar.input.read(cx).value();
                (!word.is_empty())
                    .then(|| word.to_string())
                    .into_iter()
                    .collect()
            }
            None => SearchQuery::parse(self.app.read(cx).search_query()).terms(),
        };
        let text = self.view.read(cx).rendered_text();
        let are_words_new = self.marks.words != words;
        if !are_words_new && self.marks.text.as_ref() == Some(&text) {
            return;
        }
        if (are_words_new || self.marks.is_first_wanted) && self.open_sections_with(&words, cx) {
            // There is more text in a moment.
            return;
        }

        let found = words
            .iter()
            .flat_map(|word| occurrences(text.as_str(), word));
        let mut places: Vec<_> = found.collect();
        places.sort_by_key(|place| place.start);
        let from = self.first_in_sight(&text, cx).filter(|_| are_words_new);
        if let Some(bar) = &mut self.find {
            bar.set_places(places, from);
            self.show_places(are_words_new, cx);
        } else {
            // Next to the editor, that decides what is shown.
            let is_alone = self.app.read(cx).view_mode() == ViewMode::Preview;
            let scrolls_there = self.marks.is_first_wanted && is_alone;
            self.highlight(&places, None, scrolls_there, cx);
        }
        self.marks.words = words;
        self.marks.text = Some(text);
        self.marks.is_first_wanted = false;
    }

    /// Opens the sections in which one of the words is, and closes those again that were only
    /// opened for others. Returns whether there are any.
    fn open_sections_with(&mut self, words: &[String], cx: &mut Context<Self>) -> bool {
        let Some(note_id) = self.text.note_id().filter(|_| !words.is_empty()) else {
            return false;
        };
        let source = Arc::clone(self.text.source());
        let opened = &mut self.marks.opened;
        let mut changes = Vec::new();
        for section in self.text.sections() {
            let (key, content) = (&section.key, &source[section.content.clone()]);
            let is_in_there = words
                .iter()
                .any(|word| !occurrences(content, word).is_empty());
            if is_in_there && !section.is_open {
                opened.push(key.clone());
                changes.push((key.clone(), true));
            } else if !is_in_there && opened.contains(key) {
                opened.retain(|other| other != key);
                if section.is_open {
                    changes.push((key.clone(), false));
                }
            }
        }
        let has_changes = !changes.is_empty();
        if has_changes {
            let app = self.app.clone();
            // Nothing can be drawn again while it is being drawn.
            cx.defer(move |cx| {
                app.update(cx, |state, cx| state.fold_sections(note_id, changes, cx));
            });
        }
        has_changes
    }

    /// Where in `text` the first block starts that can be seen.
    fn first_in_sight(&self, text: &RenderedText, cx: &App) -> Option<usize> {
        let top = self.list(cx).logical_scroll_top().item_ix;
        let block = self.text.prepared().block_range(top)?;
        Some(text.range_for_source(block)?.start)
    }

    fn step_find(&mut self, forward: bool, cx: &mut Context<Self>) {
        if let Some(bar) = &mut self.find {
            bar.step(forward);
            self.show_places(true, cx);
            cx.notify();
        }
    }

    /// Highlights what the bar has found.
    fn show_places(&self, scrolls_there: bool, cx: &mut Context<Self>) {
        if let Some(bar) = &self.find {
            self.highlight(&bar.places, Some(bar.current), scrolls_there, cx);
        }
    }

    /// Highlights `places`, the `current` one more than the others. `scrolls_there` brings
    /// that one, or else the first one, into sight.
    fn highlight(
        &self,
        places: &[Range<usize>],
        current: Option<usize>,
        scrolls_there: bool,
        cx: &mut Context<Self>,
    ) {
        let highlights: Vec<_> = places
            .iter()
            .enumerate()
            .map(|(ix, place)| {
                RangeHighlight::new(place.clone(), match_color(current == Some(ix), cx))
            })
            .collect();
        let target = places.get(current.unwrap_or_default());
        let target = target.filter(|_| scrolls_there).cloned();
        self.view.update(cx, |view, cx| {
            // The places are in the text that it has now, so it does not refuse them.
            let _ = view.set_range_highlights(highlights, cx);
            if let Some(target) = target {
                let _ = view.reveal_range(target, cx);
            }
        });
    }

    pub(super) fn render_find(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let bar = self.find.as_ref()?;
        let theme = cx.theme();
        let has_places = !bar.places.is_empty();
        let button = |id, icon, text| {
            Button::new(id)
                .xsmall()
                .ghost()
                .icon(icon)
                .tooltip(tr_app(cx, text))
        };
        let bar = h_flex()
            .debug_selector(|| "find-bar".into())
            .flex_none()
            .w_full()
            .px_3()
            .py_2()
            .gap_2()
            .items_center()
            .bg(theme.popover)
            .border_b_1()
            .border_color(theme.border)
            .capture_action(cx.listener(|this, action: &Enter, _, cx| {
                this.step_find(!action.shift, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                this.close_find(window, cx);
                cx.stop_propagation();
            }))
            .child(div().flex_1().child(Input::new(&bar.input).small()))
            .child(
                div()
                    .flex_none()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(bar.position()),
            )
            .child(
                button("find-previous", IconName::ChevronUp, AppText::PreviousMatch)
                    .disabled(!has_places)
                    .on_click(cx.listener(|this, _, _, cx| this.step_find(false, cx))),
            )
            .child(
                button("find-next", IconName::ChevronDown, AppText::NextMatch)
                    .disabled(!has_places)
                    .on_click(cx.listener(|this, _, _, cx| this.step_find(true, cx))),
            )
            .child(
                button("find-close", IconName::Close, AppText::CloseFindBar)
                    .on_click(cx.listener(|this, _, window, cx| this.close_find(window, cx))),
            );
        Some(bar)
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::component::input::SelectAll;
    use gpui_kit::{AnyWindowHandle, TestAppContext};

    use super::super::tests::{open_preview, paragraphs, show, top};
    use super::*;
    use crate::actions::FocusSearch;
    use crate::test_app::{TestApp, act_and_type, bounds, press};

    /// Where the bar is, such as "2/3".
    fn position(pane: &Entity<MarkdownPreviewPane>, cx: &TestAppContext) -> Option<String> {
        pane.read_with(cx, |pane, _| pane.find.as_ref().map(FindBar::position))
    }

    fn has_bar(window: AnyWindowHandle, cx: &mut TestAppContext) -> bool {
        bounds(window, "find-bar", cx).is_some()
    }

    #[gpui_kit::test]
    fn the_shortcut_finds_something_in_the_note_that_is_read(cx: &mut TestAppContext) {
        let app = TestApp::start(&[&paragraphs(60), "other"], cx);
        let (window, pane) = open_preview(&app, cx);
        show(&app, 0, cx);
        act_and_type(window, FocusSearch, "paragraph 5", cx);
        // 5 and 50 to 59.
        assert_eq!(position(&pane, cx).as_deref(), Some("1/11"));
        assert_eq!(top(&pane, cx).item_ix, 0);
        press(window, "enter", cx);
        assert_eq!(position(&pane, cx).as_deref(), Some("2/11"));
        assert!(top(&pane, cx).item_ix > 20, "{:?}", top(&pane, cx));
        press(window, "shift-enter", cx);
        press(window, "shift-enter", cx);
        assert_eq!(position(&pane, cx).as_deref(), Some("11/11"));
        press(window, "escape", cx);
        assert!(!has_bar(window, cx));
        // The notes in the sidebar are still all there.
        let visible = app.state.read_with(cx, |s, _| s.visible_notes().count());
        assert_eq!(visible, 2);
    }

    /// Which sections of the note in the pane are open.
    fn open_sections(pane: &Entity<MarkdownPreviewPane>, cx: &TestAppContext) -> Vec<bool> {
        pane.read_with(cx, |pane, _| {
            let sections = pane.text.sections().iter();
            sections.map(|section| section.is_open).collect()
        })
    }

    #[gpui_kit::test]
    fn a_section_opens_if_the_word_is_in_there(cx: &mut TestAppContext) {
        let section = |title: &str, word: &str| {
            format!("<details>\n<summary>{title}</summary>\n\nA {word}\n\n</details>\n")
        };
        let body = [
            section("One", "needle"),
            paragraphs(60),
            section("Two", "needle and a pin"),
            section("Three", "thread"),
        ];
        let app = TestApp::start(&[&body.join("\n"), "other"], cx);
        let (window, pane) = open_preview(&app, cx);
        show(&app, 0, cx);
        assert_eq!(open_sections(&pane, cx), [false, false, false]);
        act_and_type(window, FocusSearch, "need", cx);
        assert_eq!(open_sections(&pane, cx), [true, true, false]);
        assert_eq!(position(&pane, cx).as_deref(), Some("1/2"));
        // With other words, those are closed again that were only opened for the last ones.
        act_and_type(window, SelectAll, "a pin", cx);
        assert_eq!(open_sections(&pane, cx), [false, true, false]);
        assert!(top(&pane, cx).item_ix > 20, "{:?}", top(&pane, cx));
        press(window, "escape", cx);
        assert_eq!(open_sections(&pane, cx), [false, true, false]);

        // The same for a note that was found by a word in a closed one.
        show(&app, 1, cx);
        app.state.update(cx, |state, cx| {
            state.set_search_query("thread", cx);
        });
        show(&app, 0, cx);
        assert_eq!(open_sections(&pane, cx), [false, true, true]);
    }

    #[gpui_kit::test]
    fn from_the_bar_the_shortcut_goes_to_the_search_of_all_notes(cx: &mut TestAppContext) {
        let app = TestApp::start(&["alpha", "beta"], cx);
        let (window, _pane) = open_preview(&app, cx);
        act_and_type(window, FocusSearch, "", cx);
        assert!(has_bar(window, cx));
        act_and_type(window, FocusSearch, "alp", cx);
        let query = app
            .state
            .read_with(cx, |state, _| state.search_query().to_owned());
        assert_eq!(query, "alp");
    }

    #[gpui_kit::test]
    fn a_note_opens_where_the_searched_word_is(cx: &mut TestAppContext) {
        let app = TestApp::start(&[&paragraphs(80), "short"], cx);
        let (window, pane) = open_preview(&app, cx);
        show(&app, 1, cx);
        app.state.update(cx, |state, cx| {
            state.set_search_query("\"paragraph 70\"", cx);
        });
        show(&app, 0, cx);
        // It asks for another frame, now that it knows how high everything is.
        cx.update_window(window, |_, window, _| window.refresh())
            .expect("open");
        cx.run_until_parked();
        assert!(top(&pane, cx).item_ix > 40, "{:?}", top(&pane, cx));
        let marked = |cx: &TestAppContext| pane.read_with(cx, |pane, _| pane.marks.words.clone());
        assert_eq!(marked(cx), ["paragraph 70"]);
        app.state
            .update(cx, |state, cx| state.set_search_query("", cx));
        cx.run_until_parked();
        assert!(marked(cx).is_empty());
    }
}
