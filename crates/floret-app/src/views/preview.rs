//! The rendered Markdown pane.
//!
//! It shows whatever Markdown its host pushes with [`MarkdownPreviewPane::set_source`]
//! (the main window pushes the live editor text, so Split mode updates while
//! typing). Clicked task checkboxes are reported as
//! [`PreviewEvent::ToggleTask`]; the host decides how to apply them, e.g.
//! saving pending editor text first.
//!
//! `TextView` shows a text as a list of its blocks, and goes back to the start of it
//! whenever their number changes. So the pane tells the list what has become of the blocks
//! ([`MarkdownPreviewPane::keep_place`]). It also remembers where each note was left.

mod find;

use std::collections::HashMap;
use std::sync::Arc;

use floret_core::model::NoteId;
use gpui_kit::component::text::{TextView, TextViewState};
use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, KeyDownEvent, ListOffset, ListState, ParentElement as _,
    Pixels, Rems, Render, Styled as _, Subscription, Task, Window, canvas, div, px, rems,
};

use self::find::{FindBar, Marks};
use crate::markdown_plugins::{PreparedMarkdown, TaskToggleHandler};
use crate::state::{AppState, FloretAppGlobal};
use crate::text::{AppText, tr_app};
use crate::views::note_links::LinkPlace;
use crate::views::note_text::NoteText;
use crate::views::task_adder::TaskAdder;
use crate::views::widgets::empty_state;
use crate::views::{LONG_TEXT, TYPING_PAUSE};

/// The longest line, in multiples of the size of the text. In longer ones it is hard to
/// find the start of the next.
const MAX_LINE: f32 = 48.;
const MIN_MARGIN: Pixels = px(20.);
/// The space above and below the text.
const PADDING: Rems = rems(1.);

/// How far an arrow key scrolls, and how much stays in sight when turning a page.
const KEY_STEP: Pixels = px(48.);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewEvent {
    ToggleTask { note_id: NoteId, task_index: usize },
}

pub struct MarkdownPreviewPane {
    app: Entity<AppState>,
    /// What is shown, as soon as `view` has read it.
    text: NoteText,
    view: Entity<TextViewState>,
    /// What the list in `view` was made for: a note and its text.
    laid_out: Option<(Option<NoteId>, PreparedMarkdown)>,
    /// Where the notes were left that are not shown now.
    places: HashMap<NoteId, ListOffset>,
    adder: Entity<TaskAdder>,
    find: Option<FindBar>,
    marks: Marks,
    pending_read: Option<Task<()>>,
    /// Of the text, without the bar above it.
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<PreviewEvent> for MarkdownPreviewPane {}

impl Focusable for MarkdownPreviewPane {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl MarkdownPreviewPane {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let app = FloretAppGlobal::state(cx);
        let view = cx.new(|cx| TextViewState::markdown("", cx));
        let adder = cx.new(|_| TaskAdder::new(view.clone()));
        let subscriptions = vec![
            // Images are elsewhere once the data folder has moved, and links depend on the
            // titles of other notes.
            cx.observe(&app, |this, _, cx| {
                this.keep_up(cx);
                cx.notify();
            }),
            // It reads long texts in the background.
            cx.observe(&view, |_, _, cx| cx.notify()),
            // It needs more space below the text at times.
            cx.observe(&adder, |_, _, cx| cx.notify()),
        ];
        Self {
            text: NoteText::new(app.read(cx)),
            app,
            view,
            laid_out: None,
            places: HashMap::new(),
            adder,
            find: None,
            marks: Marks::default(),
            pending_read: None,
            focus_handle: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    /// Shows `markdown` as the content of `note_id`.
    pub fn set_source(&mut self, note_id: Option<NoteId>, markdown: &str, cx: &mut Context<Self>) {
        self.pending_read = None;
        let is_other_note = self.text.note_id() != note_id;
        let Some(source) = self.text.newer(note_id, markdown, self.app.read(cx)) else {
            return;
        };
        if is_other_note || markdown.len() <= LONG_TEXT {
            self.show(source.read(), cx);
            return;
        }
        // A section that the user has opened is not typed.
        let is_typed = **self.text.source() != *markdown;
        self.pending_read = Some(cx.spawn(async move |this, cx| {
            if is_typed {
                cx.background_executor().timer(TYPING_PAUSE).await;
            }
            let text = cx.background_spawn(async move { source.read() }).await;
            this.update(cx, |this, cx| {
                this.pending_read = None;
                this.show(text, cx);
                this.keep_up(cx);
            })
            .ok();
        }));
    }

    /// Reads the same text again if something else has changed that decides how it looks.
    fn keep_up(&mut self, cx: &mut Context<Self>) {
        // Text that is on its way is more recent than what is shown.
        if self.pending_read.is_none() {
            let source = Arc::clone(self.text.source());
            self.set_source(self.text.note_id(), &source, cx);
        }
    }

    fn show(&mut self, text: NoteText, cx: &mut Context<Self>) {
        if let Some((note_id, _)) = self.laid_out
            && note_id != text.note_id()
        {
            if let Some(note_id) = note_id {
                let place = self.list(cx).logical_scroll_top();
                self.places.insert(note_id, place);
            }
            self.marks.is_first_wanted = true;
            self.marks.opened.clear();
        }
        self.text = text;
        cx.notify();
    }

    /// The Markdown shown. That of a long text can be a little behind what was pushed last
    /// by [`Self::set_source`].
    pub fn source(&self) -> &str {
        self.text.source()
    }

    /// The blocks of the text, as a list that can be scrolled.
    pub(super) fn list<'a>(&self, cx: &'a App) -> &'a ListState {
        self.view.read(cx).list_state()
    }

    /// The text whose blocks are in [`Self::list`]. `None` while a new one is being read.
    pub(super) fn laid_out(&self) -> Option<&PreparedMarkdown> {
        let (_, laid_out) = self.laid_out.as_ref()?;
        laid_out.is_same(self.text.prepared()).then_some(laid_out)
    }

    /// Whether the user is reading here, or typing in the bar above the text or a task below
    /// a list.
    pub fn contains_focus(&self, window: &Window, cx: &App) -> bool {
        self.focus_handle.contains_focused(window, cx)
            || self.is_finding(window, cx)
            || self.adder.read(cx).is_open()
    }

    /// Tells the list in `view` about new blocks before it is drawn. It goes back to the
    /// start if it finds out by itself.
    fn keep_place(&mut self, cx: &App) {
        let view = self.view.read(cx);
        let (note_id, prepared) = (self.text.note_id(), self.text.prepared());
        if self.laid_out().is_some() || !prepared.is_shown_by(view) {
            return;
        }
        let list = view.list_state();
        match &self.laid_out {
            Some((known, before)) if *known == note_id => {
                let top = list.logical_scroll_top();
                let (replaced, count) = before.replaced_blocks(prepared);
                if replaced.len() != count && list.item_count() == before.block_count() {
                    list.splice(replaced.clone(), count);
                    // That goes to the start of the change.
                    if replaced.contains(&top.item_ix) {
                        let block = before.find_block_in(prepared, top.item_ix);
                        list.scroll_to(ListOffset {
                            item_ix: block.unwrap_or(top.item_ix),
                            ..top
                        });
                    }
                }
            }
            _ => {
                list.reset(prepared.block_count());
                if let Some(place) = note_id.and_then(|id| self.places.get(&id)) {
                    list.scroll_to(*place);
                }
            }
        }
        self.laid_out = Some((note_id, prepared.clone()));
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let list = self.list(cx);
        let page = (list.viewport_bounds().size.height - KEY_STEP).max(KEY_STEP);
        match event.keystroke.key.as_str() {
            "up" => list.scroll_by(-KEY_STEP),
            "down" => list.scroll_by(KEY_STEP),
            "pageup" => list.scroll_by(-page),
            "pagedown" | "space" => list.scroll_by(page),
            "home" => list.scroll_to(ListOffset::default()),
            "end" => list.scroll_to_end(),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }
}

/// `view` with margins that keep its lines from getting longer than `max_line`. They belong
/// to it, so that it can be scrolled there, too, and its scroll bar is at the edge.
fn with_margins(view: TextView, max_line: Pixels) -> impl IntoElement {
    canvas(
        move |bounds, window, cx| {
            let margin = ((bounds.size.width - max_line) / 2.).max(MIN_MARGIN);
            let mut view = view.px(margin).into_any_element();
            view.prepaint_as_root(bounds.origin, bounds.size.into(), window, cx);
            view
        },
        |_, mut view, window, cx| view.paint(window, cx),
    )
    .size_full()
}

impl Render for MarkdownPreviewPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(note_id) = self.text.note_id() else {
            return div()
                .size_full()
                .child(empty_state(tr_app(cx, AppText::SelectOrCreateNote), cx));
        };
        let font_size = crate::theme::note_text_size(self.app.read(cx).config());
        let pane = cx.entity().downgrade();
        let on_toggle: TaskToggleHandler = Arc::new(move |task_index, _, cx| {
            pane.update(cx, |_, cx| {
                cx.emit(PreviewEvent::ToggleTask {
                    note_id,
                    task_index,
                });
            })
            .ok();
        });
        let place = LinkPlace::MainWindow;
        let text = self.text.prepared();
        let room = self.adder.update(cx, |adder, cx| {
            adder.set_text(note_id, text, window, cx);
            adder.room_below(PADDING)
        });
        let view = self
            .text
            .view_in(&self.view, place, Some(Arc::clone(&on_toggle)), window, cx)
            .scrollable(true)
            .size_full()
            .pt(PADDING)
            .pb(room)
            .text_size(font_size);
        let view = with_margins(view, font_size * MAX_LINE);
        let view = text.with_room_for_tasks(view, &self.view, on_toggle);
        self.keep_place(cx);
        self.mark_words(cx);
        div()
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .children(self.render_find(cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .size_full()
                            .track_focus(&self.focus_handle)
                            .on_key_down(cx.listener(Self::on_key_down))
                            .child(view),
                    )
                    // Not in there, where a space turns the page.
                    .child(self.adder.clone()),
            )
    }
}

#[cfg(test)]
mod tests {
    use floret_core::model::ViewMode;
    use gpui_kit::component::text::CaretAffinity;
    use gpui_kit::{AnyWindowHandle, Bounds, TestAppContext, point, size};

    use super::*;
    use crate::test_app::{TestApp, bounds, click, point_at, press, resize, view};
    use crate::views::main_window::MainWindow;

    /// A main window that shows only the preview.
    pub(super) fn open_preview(
        app: &TestApp,
        cx: &mut TestAppContext,
    ) -> (AnyWindowHandle, Entity<MarkdownPreviewPane>) {
        app.state.update(cx, |state, cx| {
            state.set_view_mode(ViewMode::Preview, cx);
        });
        let window = app.open_main(cx);
        let pane = view::<MainWindow>(window, cx).read_with(cx, |main, _| main.preview().clone());
        (window, pane)
    }

    pub(super) fn show(app: &TestApp, note: usize, cx: &mut TestAppContext) {
        app.state.update(cx, |state, cx| {
            state.set_active_note(Some(app.notes[note]), cx);
        });
        cx.run_until_parked();
    }

    pub(super) fn top(pane: &Entity<MarkdownPreviewPane>, cx: &TestAppContext) -> ListOffset {
        pane.read_with(cx, |pane, cx| pane.list(cx).logical_scroll_top())
    }

    pub(super) fn paragraphs(count: usize) -> String {
        let paragraph = |n| format!("Paragraph {n}\n");
        (0..count).map(paragraph).collect::<Vec<_>>().join("\n")
    }

    fn scroll_to(pane: &Entity<MarkdownPreviewPane>, item_ix: usize, cx: &mut TestAppContext) {
        pane.update(cx, |pane, cx| {
            pane.list(cx).scroll_to(ListOffset {
                item_ix,
                offset_in_item: px(5.),
            });
            cx.notify();
        });
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn a_change_leaves_the_text_where_it_is(cx: &mut TestAppContext) {
        // One that is read at once, and one that is read in the background.
        for count in [60, 2_000] {
            let app = TestApp::start(&[&paragraphs(count)], cx);
            let (_window, pane) = open_preview(&app, cx);
            scroll_to(&pane, 20, cx);
            let edit = |from: &str, to: &str, cx: &mut TestAppContext| {
                let text = paragraphs(count).replace(from, to);
                app.edit_elsewhere(app.notes[0], &text, cx);
                app.wait(TYPING_PAUSE, cx);
                let place = top(&pane, cx);
                assert_eq!(place.offset_in_item, px(5.), "{count}");
                place.item_ix
            };
            // Above, below, and right there.
            assert_eq!(edit("Paragraph 3\n", "Paragraph 3\n\nNew\n", cx), 21);
            assert_eq!(edit("Paragraph 40\n\n", "", cx), 20);
            assert_eq!(edit("Paragraph 20\n", "Another\n\nParagraph\n", cx), 20);
        }
    }

    #[gpui_kit::test]
    fn each_note_is_found_where_it_was_left(cx: &mut TestAppContext) {
        let app = TestApp::start(&[&paragraphs(80), "short"], cx);
        let (_window, pane) = open_preview(&app, cx);
        show(&app, 0, cx);
        scroll_to(&pane, 30, cx);
        show(&app, 1, cx);
        assert_eq!(top(&pane, cx).item_ix, 0);
        show(&app, 0, cx);
        assert_eq!(top(&pane, cx).item_ix, 30);
    }

    /// Where the first letter of `word` is in the window.
    fn place_of(
        word: &str,
        pane: &Entity<MarkdownPreviewPane>,
        cx: &TestAppContext,
    ) -> Bounds<Pixels> {
        pane.read_with(cx, |pane, cx| {
            let view = pane.view.read(cx);
            let at = view.rendered_text().source().find(word);
            view.bounds_for_source_offset(at.expect("in the text"), CaretAffinity::Downstream)
                .expect("on display")
        })
    }

    #[gpui_kit::test]
    fn a_click_right_beside_a_checkbox_ticks_it(cx: &mut TestAppContext) {
        let body = "- [ ] one\n- [ ] two\n  - [ ] three\n\nfour\n";
        let app = TestApp::start(&[body], cx);
        let (window, pane) = open_preview(&app, cx);
        for (word, left, ticked) in [
            // Left of the box, on it, and in the gap between it and the text.
            ("two", px(30.), true),
            ("two", px(15.), true),
            ("two", px(3.), true),
            ("three", px(30.), true),
            // The text itself, too far away, and what is no task.
            ("two", px(-3.), false),
            ("two", px(36.), false),
            ("four", px(3.), false),
        ] {
            let text = place_of(word, &pane, cx);
            click(window, point(text.left() - left, text.center().y), cx);
            let expected = if ticked {
                body.replace(&format!("[ ] {word}"), &format!("[x] {word}"))
            } else {
                body.to_owned()
            };
            assert_eq!(app.body_on_disk(app.notes[0]), expected, "{word} {left:?}");
            app.edit_elsewhere(app.notes[0], body, cx);
        }
    }

    /// Moves the pointer to a list and clicks on the plus that this brings up.
    fn open_line(
        word: &str,
        window: AnyWindowHandle,
        pane: &Entity<MarkdownPreviewPane>,
        cx: &mut TestAppContext,
    ) {
        let word = place_of(word, pane, cx);
        point_at(window, word.center(), cx);
        cx.run_until_parked();
        let plus = bounds(window, "add-task", cx).expect("there is a plus");
        click(window, plus.center(), cx);
        cx.run_until_parked();
        assert!(bounds(window, "new-task", cx).is_some());
    }

    #[gpui_kit::test]
    fn a_list_goes_on_below_its_last_task(cx: &mut TestAppContext) {
        let app = TestApp::start(&["- [ ] one\n- [x] two\n\nText\n\n- [ ] far\n"], cx);
        let (window, pane) = open_preview(&app, cx);
        let is_shown = |name, cx: &mut TestAppContext| bounds(window, name, cx).is_some();
        assert!(!is_shown("add-task", cx));
        point_at(window, place_of("Text", &pane, cx).center(), cx);
        cx.run_until_parked();
        assert!(!is_shown("add-task", cx), "that is no list");

        open_line("one", window, &pane, cx);
        assert!(!is_shown("add-task", cx));
        let mut top = bounds(window, "new-task", cx).expect("the line").top();
        assert!(top >= place_of("two", &pane, cx).bottom());
        let mut body = "- [ ] one\n- [x] two\n".to_owned();
        for task in ["a new one", "and another"] {
            cx.simulate_input(window, task);
            press(window, "enter", cx);
            cx.run_until_parked();
            body = format!("{body}- [ ] {task}\n");
            let expected = format!("{body}\nText\n\n- [ ] far\n");
            assert_eq!(app.body_on_disk(app.notes[0]), expected);
            let next = bounds(window, "new-task", cx)
                .expect("it is still there")
                .top();
            assert!(next > top, "below what was just added");
            top = next;
        }
        // An empty line is the end of the list.
        press(window, "enter", cx);
        cx.run_until_parked();
        assert!(!is_shown("new-task", cx));
        assert!(app.body_on_disk(app.notes[0]).starts_with(&body));
        press(window, "pagedown", cx);
    }

    #[gpui_kit::test]
    fn only_escape_forgets_a_new_task(cx: &mut TestAppContext) {
        let app = TestApp::start(&["- [ ] one\n\nText\n\nMore\n", "other"], cx);
        let (window, pane) = open_preview(&app, cx);
        show(&app, 0, cx);
        let is_open = |cx: &mut TestAppContext| bounds(window, "new-task", cx).is_some();
        open_line("one", window, &pane, cx);
        cx.simulate_input(window, "no");
        press(window, "escape", cx);
        cx.run_until_parked();
        assert!(!is_open(cx));
        assert_eq!(
            app.body_on_disk(app.notes[0]),
            "- [ ] one\n\nText\n\nMore\n"
        );

        // The user goes on somewhere else,
        open_line("one", window, &pane, cx);
        cx.simulate_input(window, "two");
        click(window, place_of("More", &pane, cx).center(), cx);
        cx.run_until_parked();
        assert!(!is_open(cx));
        assert_eq!(
            app.body_on_disk(app.notes[0]),
            "- [ ] one\n- [ ] two\n\nText\n\nMore\n"
        );
        // or to another note.
        open_line("one", window, &pane, cx);
        cx.simulate_input(window, "three");
        show(&app, 1, cx);
        assert!(!is_open(cx));
        assert_eq!(
            app.body_on_disk(app.notes[0]),
            "- [ ] one\n- [ ] two\n- [ ] three\n\nText\n\nMore\n"
        );
        assert_eq!(app.body_on_disk(app.notes[1]), "other");
    }

    #[gpui_kit::test]
    fn a_new_task_is_kept_if_its_list_goes(cx: &mut TestAppContext) {
        let app = TestApp::start(&["- [ ] one\n\n* [ ] two\n"], cx);
        let (window, pane) = open_preview(&app, cx);
        open_line("two", window, &pane, cx);
        cx.simulate_input(window, "three");
        app.edit_elsewhere(app.notes[0], "- [ ] one\n", cx);
        cx.run_until_parked();
        assert!(bounds(window, "new-task", cx).is_none());
        assert_eq!(app.body_on_disk(app.notes[0]), "- [ ] one\n- [ ] three\n");
        // Whoever has written it can go on with the keyboard.
        let main = view::<MainWindow>(window, cx);
        cx.update_window(window, |_, window, cx| {
            assert!(main.focus_handle(cx).contains_focused(window, cx));
        })
        .expect("the window is open");
    }

    const FOLDED: &str = "- [ ] zero\n\n<details>\n<summary>More</summary>\n\n- [ ] one\n\
                          - [ ] two\n\n</details>\n\n- [ ] three\n";

    fn click_section(window: AnyWindowHandle, section: &'static str, cx: &mut TestAppContext) {
        let heading = bounds(window, section, cx).expect("on display");
        click(window, heading.center(), cx);
    }

    #[gpui_kit::test]
    fn a_click_opens_and_closes_a_section(cx: &mut TestAppContext) {
        // One that is read at once, and one that is read in the background.
        for more in [String::new(), paragraphs(2_000)] {
            let body = format!("{FOLDED}\n{more}");
            let app = TestApp::start(&[&body], cx);
            let (window, pane) = open_preview(&app, cx);
            let shows = |word: &str, cx: &TestAppContext| {
                pane.read_with(cx, |pane, cx| {
                    let text = pane.view.read(cx).rendered_text();
                    text.as_str().contains(word)
                })
            };
            let tick = |word: &str, cx: &mut TestAppContext| {
                let text = place_of(word, &pane, cx);
                click(window, point(text.left() - px(15.), text.center().y), cx);
                let ticked = body.replace(&format!("[ ] {word}"), &format!("[x] {word}"));
                assert_eq!(app.body_on_disk(app.notes[0]), ticked, "{word}");
                app.edit_elsewhere(app.notes[0], &body, cx);
                app.wait(TYPING_PAUSE, cx);
            };
            assert!(shows("three", cx) && !shows("two", cx));
            // This one is the fourth, although only two of them are to be seen.
            tick("three", cx);
            click_section(window, "section-0", cx);
            assert!(shows("two", cx));
            tick("two", cx);
            tick("three", cx);
            assert!(shows("two", cx), "a change of the note closes nothing");
            click_section(window, "section-0", cx);
            assert!(!shows("two", cx));
            assert_eq!(app.body_on_disk(app.notes[0]), body);
        }
    }

    #[gpui_kit::test]
    fn what_is_in_a_section_is_below_its_heading(cx: &mut TestAppContext) {
        let app = TestApp::start(
            &[
                "- a\n  <details open>\n  <summary>One</summary>\n\n  first\n\n  </details>\n\n\
               > [!tip]+ Two\n> second\n\n> [!note]- Three\n> third\n",
            ],
            cx,
        );
        let (window, pane) = open_preview(&app, cx);
        for (section, word) in [("section-0", "first"), ("section-1", "second")] {
            let heading = bounds(window, section, cx).expect("on display");
            let content = place_of(word, &pane, cx);
            assert!(heading.bottom() <= content.top(), "{word}");
            assert!(content.top() - heading.bottom() < px(8.), "{word}");
        }
    }

    #[gpui_kit::test]
    fn lines_do_not_get_too_long(cx: &mut TestAppContext) {
        let app = TestApp::start(&[&"word ".repeat(400)], cx);
        let (window, pane) = open_preview(&app, cx);
        let width = |to: f32, cx: &mut TestAppContext| {
            resize(window, size(px(to), px(900.)), cx);
            pane.read_with(cx, |pane, cx| pane.list(cx).viewport_bounds().size.width)
        };
        let widest = px(14.) * MAX_LINE;
        assert!((width(2_400., cx) - widest).abs() < px(1.));
        assert!(width(700., cx) < widest);
    }

    #[gpui_kit::test]
    fn keys_scroll_the_text(cx: &mut TestAppContext) {
        let app = TestApp::start(&[&paragraphs(80)], cx);
        let (window, pane) = open_preview(&app, cx);
        window
            .update(cx, |_, window, cx| {
                let handle = pane.focus_handle(cx);
                window.focus(&handle, cx);
            })
            .expect("open");
        let after = |key: &str, cx: &mut TestAppContext| {
            press(window, key, cx);
            pane.read_with(cx, |pane, cx| {
                -pane.list(cx).scroll_px_offset_for_scrollbar().y
            })
        };
        assert_eq!(after("down", cx), KEY_STEP);
        assert_eq!(after("up", cx), px(0.));
        assert!(after("pagedown", cx) > KEY_STEP * 2.);
        assert_eq!(after("home", cx), px(0.));
        assert!(after("end", cx) > KEY_STEP * 10.);
    }
}
