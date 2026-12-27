//! The list of notes in the sidebar.
//!
//! The window is drawn anew with every key that is typed. However many notes there are,
//! only the rows in sight are built for that, which takes rows of one height.
//!
//! One note is open, next to the list. Besides that, rows can be selected ([`Selection`]) to
//! do something with several notes.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;

use floret_core::i18n::TextKey;
use floret_core::model::NoteId;
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Empty, FocusHandle, Focusable as _,
    InteractiveElement as _, IntoElement as _, KeyDownEvent, Modifiers, ParentElement as _, Pixels,
    ScrollStrategy, StatefulInteractiveElement as _, Styled as _, UniformListScrollHandle, Window,
    div, point, px, uniform_list,
};

use super::MainWindow;
use super::selection::Selection;
use crate::actions::{DeleteActiveNote, ImportMarkdown, NewNote};
use crate::assets::Lucide;
use crate::text::{AppText, tr, tr_app, tr_app_fmt};
use crate::theme::{note_palette_for, sidebar_muted, ui_rems};
use crate::views::dragged_notes::DraggedNotes;
use crate::views::note_actions;
use crate::views::row_text::RowText;
use crate::views::widgets::{color_dot, empty_state, relative_time, task_progress_badge};

/// How high a row is at 100 % UI scale, with the space below it.
const ROW_HEIGHT: f32 = 52.;
/// How wide the dot is that shows the color of a note, and the space after it.
const DOT_SIZE: f32 = 9.;
const DOT_GAP: f32 = 8.;

/// Which rows there are, and where they are scrolled to.
pub(super) struct NoteList {
    pub focus: FocusHandle,
    pub selection: Selection,
    scroll: UniformListScrollHandle,
    /// The notes with a row, in their order.
    notes: Vec<NoteId>,
    /// The text size that the rows were laid out for.
    rem: Pixels,
    texts: HashMap<NoteId, RowText>,
    /// What the notes are searched for.
    words: Vec<String>,
}

impl NoteList {
    pub fn new(cx: &App) -> Self {
        Self {
            focus: cx.focus_handle().tab_stop(true),
            selection: Selection::default(),
            scroll: UniformListScrollHandle::new(),
            notes: Vec::new(),
            rem: px(0.),
            texts: HashMap::new(),
            words: Vec::new(),
        }
    }

    /// Has all texts worked out again, for example in another language.
    pub fn forget_texts(&mut self) {
        self.texts.clear();
    }

    /// Marks `words` in the rows.
    pub fn look_for(&mut self, words: Vec<String>) {
        if self.words != words {
            self.words = words;
            self.forget_texts();
        }
    }

    /// Scrolls no further than it takes to see the whole row.
    pub fn scroll_to(&self, index: usize) {
        self.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
    }

    /// How high a row was drawn, if any was.
    fn row_height(&self) -> Option<Pixels> {
        let size = self.scroll.0.borrow().last_item_size?;
        let count = self.notes.len();
        (count > 0).then(|| size.contents.height / count.min(usize::from(u16::MAX)) as f32)
    }

    fn rows_in_sight(&self) -> usize {
        let height = self.scroll.0.borrow().base_handle.bounds().size.height;
        let rows = self.row_height().map_or(1., |row| height / row);
        rows.max(1.) as usize
    }

    /// Takes over which notes there are now, for a text size of `rem`. What is in sight stays
    /// in sight.
    fn set_notes(&mut self, notes: &[NoteId], active: Option<NoteId>, rem: Pixels) {
        if self.notes == notes && self.rem == rem {
            return;
        }
        let scroll = self.scroll.0.borrow().base_handle.clone();
        if let Some(row) = self.row_height()
            && scroll.offset().y < px(0.)
        {
            let rows = -scroll.offset().y / row;
            let top = index_after(&self.notes, notes, rows as usize, active);
            let rows = top.map_or(0., |top| top as f32 + rows.fract());
            scroll.set_offset(point(px(0.), -row * (rem / self.rem) * rows));
        }
        self.rem = rem;
        self.notes = notes.to_vec();
        let known: HashSet<_> = notes.iter().copied().collect();
        self.texts.retain(|note, _| known.contains(note));
        self.selection.keep_only(&known);
    }
}

/// Which row is to be the first one in sight, after that was the one at `top`. `None` if
/// it is another list altogether.
///
/// The active note does not count: it goes to the start of the list when it is edited,
/// and the list should not go there with it.
fn index_after(
    before: &[NoteId],
    after: &[NoteId],
    top: usize,
    active: Option<NoteId>,
) -> Option<usize> {
    let rows = before.iter().enumerate().skip(top);
    let (old, note) = rows.into_iter().find(|(_, note)| Some(**note) != active)?;
    let new = after.iter().position(|other| other == note)?;
    Some((new + top).saturating_sub(old))
}

/// A move through the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    /// So many rows down, or up if there is a minus.
    By(isize),
    First,
    Last,
}

impl Step {
    /// Where a key leads if there are so many rows `in_sight`.
    fn of_key(key: &str, in_sight: usize) -> Option<Self> {
        Some(match key {
            "up" => Self::By(-1),
            "down" => Self::By(1),
            "pageup" => Self::By(-in_sight.cast_signed()),
            "pagedown" => Self::By(in_sight.cast_signed()),
            "home" => Self::First,
            "end" => Self::Last,
            _ => return None,
        })
    }

    /// The index that this leads to from `current` in `items`, no further than to either
    /// end. Without a current item, or with one the list does not show (e.g. filtered out by
    /// a search), it enters the list from the near end. `None` for an empty list.
    fn from<T: PartialEq>(self, items: &[T], current: Option<&T>) -> Option<usize> {
        let last = items.len().checked_sub(1)?;
        let position = current.and_then(|current| items.iter().position(|item| item == current));
        Some(match (self, position) {
            (Self::First, _) | (Self::By(0..), None) => 0,
            (Self::Last, _) | (Self::By(_), None) => last,
            (Self::By(rows), Some(index)) => index.saturating_add_signed(rows).min(last),
        })
    }
}

impl MainWindow {
    // ----- What is open, and what is selected ----------------------------------

    /// Opens a note, by which none is selected any more.
    pub(super) fn open_note(&mut self, id: NoteId, cx: &mut Context<Self>) {
        self.note_list.selection.clear();
        self.app
            .update(cx, |state, cx| state.set_active_note(Some(id), cx));
        self.show_active_note(cx);
        cx.notify();
    }

    /// Opens the note that a step leads to.
    pub(super) fn go(&mut self, step: Step, cx: &mut Context<Self>) {
        let state = self.app.read(cx);
        let (rows, open) = (state.visible_note_ids(), state.active_note_id());
        let head = self.note_list.selection.head().or(open);
        let Some(index) = step.from(rows, head.as_ref()) else {
            return;
        };
        let id = rows[index];
        self.note_list.scroll_to(index);
        if open == Some(id) {
            self.forget_selection(cx);
        } else {
            self.open_note(id, cx);
        }
    }

    fn extend_selection(&mut self, step: Step, cx: &Context<Self>) {
        let state = self.app.read(cx);
        let (rows, open) = (state.visible_note_ids(), state.active_note_id());
        let selection = &mut self.note_list.selection;
        let head = selection.head().or(open);
        if let Some(index) = step.from(rows, head.as_ref()) {
            selection.extend_to(rows[index], open, rows);
            self.note_list.scroll_to(index);
        }
    }

    pub(super) fn forget_selection(&mut self, cx: &mut Context<Self>) {
        if !self.note_list.selection.is_empty() {
            self.note_list.selection.clear();
            cx.notify();
        }
    }

    /// The notes that a command is for: those selected in the list or on the board while that
    /// has the focus, or else the one that is open.
    pub(super) fn commanded(&self, window: &Window, cx: &App) -> Vec<NoteId> {
        let state = self.app.read(cx);
        if let Some(board) = self.board_view()
            && board.focus_handle(cx).is_focused(window)
        {
            let selected = board.read(cx).selected_notes();
            if !selected.is_empty() {
                return selected.to_vec();
            }
        }
        if self.note_list.focus.is_focused(window) {
            let selected = self.note_list.selection.in_order(state.visible_note_ids());
            if !selected.is_empty() {
                return selected;
            }
        }
        state.active_note_id().into_iter().collect()
    }

    /// The notes that the menu of a row is for, which is one of several selected ones, or else
    /// the only one from now on. So everybody sees what the menu is for.
    fn select_for_menu(&mut self, id: NoteId, cx: &mut Context<Self>) -> Vec<NoteId> {
        let selection = &mut self.note_list.selection;
        if !selection.contains(id) {
            selection.select(id);
            cx.notify();
        }
        selection.in_order(self.app.read(cx).visible_note_ids())
    }

    /// Goes on from the list, or the search, to the text of the open note.
    fn go_to_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.active_id(cx).filter(|_| self.board.is_some()) {
            Some(note) => self.edit_beside_board(note, window, cx),
            None => self.focus_text(window, cx),
        }
    }

    // ----- The search ----------------------------------------------------------

    /// Opens the first note that was found and goes to its text. If nothing is searched for,
    /// it goes to that of the open note.
    pub(super) fn on_search_entered(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.app.read(cx);
        if !state.search_query().trim().is_empty() {
            let Some(first) = state.visible_note_ids().first().copied() else {
                return;
            };
            self.note_list.scroll_to(0);
            if self.active_id(cx) == Some(first) {
                self.show_first_mark(cx);
            } else {
                self.open_note(first, cx);
            }
        }
        self.go_to_text(window, cx);
    }

    /// Goes on from the search to the list, and there to the first note that was found.
    pub(super) fn go_to_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.app.read(cx);
        let rows = state.visible_note_ids();
        let Some(first) = rows.first().copied() else {
            return;
        };
        let open = state.active_note_id();
        let is_open_shown = open.is_some_and(|open| rows.contains(&open));
        if !is_open_shown || !state.search_query().trim().is_empty() {
            self.note_list.scroll_to(0);
            self.open_note(first, cx);
        }
        window.focus(&self.note_list.focus, cx);
        cx.notify();
    }

    // ----- Keys and the pointer ------------------------------------------------

    fn on_list_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (key, modifiers) = (event.keystroke.key.as_str(), event.keystroke.modifiers);
        let step = Step::of_key(key, self.note_list.rows_in_sight());
        if modifiers == Modifiers::secondary_key(cx) && key == "a" {
            let rows = self.app.read(cx).visible_note_ids();
            self.note_list.selection.select_all(rows);
        } else if modifiers == Modifiers::shift()
            && let Some(step) = step
        {
            self.extend_selection(step, cx);
        } else if modifiers.modified() {
            return;
        } else if let Some(step) = step {
            self.go(step, cx);
        } else {
            match key {
                "enter" => self.go_to_text(window, cx),
                "delete" | "backspace" => self.on_delete(&DeleteActiveNote, window, cx),
                "escape" if !self.note_list.selection.is_empty() => self.forget_selection(cx),
                _ => return,
            }
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn on_row_clicked(
        &mut self,
        id: NoteId,
        event: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let modifiers = event.modifiers();
        let state = self.app.read(cx);
        let open = state.active_note_id();
        if modifiers.shift {
            let rows = state.visible_note_ids();
            self.note_list.selection.extend_to(id, open, rows);
            cx.notify();
        } else if modifiers.secondary(cx) {
            self.note_list.selection.toggle(id, open);
            cx.notify();
        } else {
            self.open_note(id, cx);
            if event.click_count() > 1 {
                self.go_to_text(window, cx);
            }
        }
    }

    // ----- Rendering -----------------------------------------------------------

    pub(super) fn render_note_list(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let state = self.app.read(cx);
        let notes = state.visible_note_ids();
        if notes.is_empty() {
            let is_search = !state.search_query().trim().is_empty();
            let message = if is_search {
                tr(cx, TextKey::NoSearchResults)
            } else {
                tr(cx, TextKey::NoNotes)
            };
            return div()
                .flex_1()
                .min_h_0()
                .child(empty_state(message, cx))
                .into_any_element();
        }
        self.note_list
            .set_notes(notes, state.active_note_id(), cx.theme().font_size);
        let selected: Rc<[NoteId]> = self.note_list.selection.in_order(notes).into();
        let rows = uniform_list(
            "note-rows",
            notes.len(),
            cx.processor(move |this, rows: Range<usize>, window, cx| {
                let row = |index| {
                    let row = this.render_note_row(index, &selected, window, cx);
                    row.unwrap_or_else(|| Empty.into_any_element())
                };
                rows.map(row).collect()
            }),
        );
        let this = cx.entity().downgrade();
        div()
            .id("note-list")
            .debug_selector(|| "note-list".into())
            .relative()
            .flex_1()
            .min_h_0()
            .py_1()
            .track_focus(&self.note_list.focus)
            .on_key_down(cx.listener(Self::on_list_key))
            .child(rows.track_scroll(&self.note_list.scroll).size_full())
            .vertical_scrollbar(&self.note_list.scroll)
            // For what is not a row: the key that opens a menu, and the space below them.
            .context_menu(move |menu, window, cx| {
                let commanded = this.read_with(cx, |this, cx| this.commanded(window, cx));
                match commanded {
                    Ok(notes) if window.last_input_was_keyboard() && !notes.is_empty() => {
                        note_actions::notes_menu(menu, notes, window, cx)
                    }
                    _ => empty_space_menu(menu, cx),
                }
            })
            .into_any_element()
    }

    /// `None` for a note that has gone since the list was laid out.
    fn render_note_row(
        &mut self,
        index: usize,
        selected: &Rc<[NoteId]>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let state = self.app.read(cx);
        let id = *self.note_list.notes.get(index)?;
        let note = state.note(id)?;
        let text = self.note_list.texts.entry(id).or_default();
        text.read(note, tr(cx, TextKey::Untitled), &self.note_list.words);

        let is_open = state.active_note_id() == Some(id);
        let is_selected = self.note_list.selection.contains(id);
        let has_tile = note.tile_open || state.windows.tile_windows.contains_key(&id);
        let theme = cx.theme();
        let muted = sidebar_muted(theme);
        let palette = note_palette_for(note.color, cx);
        let shows_board = self.board.is_some();
        let this = cx.entity().downgrade();
        let is_at_keys = is_open
            && self.note_list.selection.is_empty()
            && self.note_list.focus.is_focused(window)
            && window.last_input_was_keyboard();
        let ring = match (is_selected, is_at_keys) {
            (true, _) => Some(theme.link),
            (false, true) => Some(theme.ring),
            (false, false) => None,
        };
        let dragged = if is_selected && selected.len() > 1 {
            DraggedNotes {
                ids: Rc::clone(selected),
                label: tr_app_fmt(cx, AppText::NotesSelected, &[("count", &selected.len())]).into(),
            }
        } else {
            DraggedNotes {
                ids: [id].into(),
                label: text.title().clone(),
            }
        };

        let headline = h_flex()
            .h(ui_rems(23.))
            .gap(ui_rems(DOT_GAP))
            .items_center()
            .child(color_dot(note.color, ui_rems(DOT_SIZE), cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .font_medium()
                    .child(text.marked_title(cx)),
            )
            .child(
                h_flex()
                    .flex_none()
                    .gap_1()
                    .items_center()
                    .when(text.task_progress.has_tasks(), |this| {
                        this.child(task_progress_badge(text.task_progress, &palette, false, cx))
                    })
                    .when(note.pinned, |this| {
                        this.child(Icon::new(Lucide::Pin).xsmall().text_color(muted))
                    })
                    .when(has_tile, |this| {
                        this.child(
                            div()
                                .flex_none()
                                .px_1()
                                .rounded(ui_rems(4.))
                                .text_xs()
                                .bg(palette.header_bg)
                                .text_color(palette.accent)
                                .child(tr_app(cx, AppText::TileBadge)),
                        )
                    }),
            );
        let details = h_flex()
            .h(ui_rems(20.))
            .pl(ui_rems(DOT_SIZE + DOT_GAP))
            .gap_1()
            .items_center()
            .text_xs()
            .text_color(muted)
            .child(div().flex_none().child(relative_time(note.updated_at, cx)))
            .when_some(text.marked_excerpt(cx), |this, excerpt| {
                this.child("·")
                    .child(div().flex_1().min_w_0().truncate().child(excerpt))
            });
        let row = v_flex()
            .id(("note", index))
            .debug_selector(move || format!("row-{id}"))
            .relative()
            .size_full()
            .px_2()
            .justify_center()
            .rounded(theme.radius)
            .cursor_pointer()
            .border_l_2()
            .border_color(if is_open {
                palette.dot
            } else {
                gpui_kit::transparent_black()
            })
            .when(is_selected, |this| this.bg(theme.link.opacity(0.1)))
            .when(is_open, |this| this.bg(theme.list_active))
            .hover(|this| this.bg(theme.list_hover))
            .child(headline)
            .child(details)
            .when_some(ring, |this, color| {
                this.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(theme.radius)
                        .border_1()
                        .border_color(color),
                )
            })
            .on_click(cx.listener(move |this, event, window, cx| {
                this.on_row_clicked(id, event, window, cx);
            }))
            .on_drag(dragged, |dragged, _, _, cx| cx.new(|_| dragged.clone()))
            // Somebody has moved the pointer a little while clicking.
            .on_drop(cx.listener(move |this, dragged: &DraggedNotes, _, cx| {
                if *dragged.ids == [id] {
                    this.open_note(id, cx);
                }
            }))
            .context_menu(move |menu, window, cx| {
                let notes = this.update(cx, |this, cx| this.select_for_menu(id, cx));
                let notes = notes.unwrap_or_default();
                let menu = menu.when(shows_board, |menu| {
                    let (this, notes) = (this.clone(), notes.clone());
                    let item = PopupMenuItem::new(tr_app(cx, AppText::AddToBoard))
                        .icon(Icon::new(Lucide::Workflow))
                        .on_click(move |_, _, cx| {
                            this.update(cx, |this, cx| this.add_to_board(&notes, cx))
                                .ok();
                        });
                    menu.item(item).separator()
                });
                note_actions::notes_menu(menu, notes, window, cx)
            });
        let row = div()
            .w_full()
            .h(ui_rems(ROW_HEIGHT))
            .px_1()
            .pb_0p5()
            .child(row);
        Some(row.into_any_element())
    }
}

fn empty_space_menu(menu: PopupMenu, cx: &App) -> PopupMenu {
    menu.item(
        PopupMenuItem::new(tr(cx, TextKey::NewNote))
            .icon(Icon::new(Lucide::SquarePen))
            .action(Box::new(NewNote)),
    )
    .item(
        PopupMenuItem::new(tr(cx, TextKey::ImportMarkdown))
            .icon(Icon::new(Lucide::Download))
            .action(Box::new(ImportMarkdown)),
    )
}

#[cfg(test)]
mod tests {
    use gpui_kit::{AnyWindowHandle, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext};

    use super::*;
    use crate::actions::{FocusSearch, SelectNextNote, SelectPreviousNote};
    use crate::test_app::{
        TestApp, act_and_type, bounds, click, click_with, close, double_click, drag, press, view,
    };

    /// The app with so many notes and its main window. The last one is on top of the list.
    fn start(count: usize, cx: &mut TestAppContext) -> (TestApp, AnyWindowHandle) {
        let bodies: Vec<_> = (0..count).map(|n| format!("# Note {n}\n\ntext")).collect();
        let bodies: Vec<_> = bodies.iter().map(String::as_str).collect();
        let app = TestApp::start(&bodies, cx);
        let window = app.open_main(cx);
        (app, window)
    }

    fn row_bounds(
        app: &TestApp,
        window: AnyWindowHandle,
        note: usize,
        cx: &mut TestAppContext,
    ) -> Option<gpui_kit::Bounds<Pixels>> {
        let selector: &'static str = format!("row-{}", app.notes[note]).leak();
        bounds(window, selector, cx)
    }

    /// The top of the row of a note, if it is drawn.
    fn row(
        app: &TestApp,
        window: AnyWindowHandle,
        note: usize,
        cx: &mut TestAppContext,
    ) -> Option<Pixels> {
        Some(row_bounds(app, window, note, cx)?.top())
    }

    fn scroll(window: AnyWindowHandle, lines: f32, cx: &mut TestAppContext) {
        let list = bounds(window, "note-list", cx).expect("drawn");
        let event = ScrollEvent {
            position: list.center(),
            delta: ScrollDelta::Lines(point(0., lines)),
            ..ScrollEvent::default()
        };
        VisualTestContext::from_window(window, cx).simulate_event(event);
        cx.run_until_parked();
    }

    /// The numbers of the notes that are selected, those on top of the list first.
    fn selected(app: &TestApp, window: AnyWindowHandle, cx: &mut TestAppContext) -> Vec<usize> {
        let main = view::<MainWindow>(window, cx);
        let ids = main.read_with(cx, |main, cx| {
            let rows = main.app.read(cx).visible_note_ids();
            main.note_list.selection.in_order(rows)
        });
        let number = |id| app.notes.iter().position(|note| *note == id);
        ids.into_iter().filter_map(number).collect()
    }

    fn click_row(
        app: &TestApp,
        window: AnyWindowHandle,
        note: usize,
        modifiers: Modifiers,
        cx: &mut TestAppContext,
    ) {
        let row = row_bounds(app, window, note, cx).expect("drawn");
        click_with(window, row.center(), modifiers, cx);
    }

    fn keys(window: AnyWindowHandle, keys: &[&str], cx: &mut TestAppContext) {
        for key in keys {
            press(window, key, cx);
            cx.run_until_parked();
        }
    }

    #[test]
    fn the_first_row_in_sight_stays_the_same() {
        let notes: Vec<_> = (0..6).map(|_| NoteId::new()).collect();
        let [a, b, c, d, e, f] = notes[..] else {
            unreachable!()
        };
        let before = [a, b, c, d, e];
        // A new note on top, and one that is gone.
        assert_eq!(index_after(&before, &[f, a, b, c, d, e], 2, None), Some(3));
        assert_eq!(index_after(&before, &[b, c, d, e], 2, None), Some(1));
        // The active one is edited, and goes to the top: from below, and from the first
        // row in sight, whose place the one before it takes.
        assert_eq!(index_after(&before, &[e, a, b, c, d], 2, Some(e)), Some(3));
        assert_eq!(index_after(&before, &[c, a, b, d, e], 2, Some(c)), Some(2));
        // Another category, with none of these notes.
        assert_eq!(index_after(&before, &[f], 2, None), None);
        assert_eq!(index_after(&[], &before, 0, None), None);
    }

    #[test]
    fn a_step_goes_no_further_than_to_the_ends() {
        let rows = [10, 20, 30];
        assert_eq!(Step::By(1).from(&rows, Some(&20)), Some(2));
        assert_eq!(Step::By(-1).from(&rows, Some(&20)), Some(0));
        // No wrap-around.
        assert_eq!(Step::By(1).from(&rows, Some(&30)), Some(2));
        assert_eq!(Step::By(-7).from(&rows, Some(&30)), Some(0));
        assert_eq!(Step::First.from(&rows, Some(&20)), Some(0));
        assert_eq!(Step::Last.from(&rows, Some(&20)), Some(2));
    }

    #[test]
    fn a_step_enters_the_list_from_the_near_end() {
        let rows = [10, 20, 30];
        assert_eq!(Step::By(1).from(&rows, None), Some(0));
        assert_eq!(Step::By(-1).from(&rows, None), Some(2));
        // The active note is hidden by a search or category filter.
        assert_eq!(Step::By(7).from(&rows, Some(&99)), Some(0));
        assert_eq!(Step::By(-7).from(&rows, Some(&99)), Some(2));
        assert_eq!(Step::By(1).from::<i32>(&[], None), None);
        assert_eq!(Step::Last.from(&[], Some(&1)), None);
    }

    #[gpui_kit::test]
    fn only_the_rows_in_sight_are_built(cx: &mut TestAppContext) {
        let (app, window) = start(60, cx);
        assert!(row(&app, window, 59, cx).is_some());
        assert!(row(&app, window, 0, cx).is_none());
        scroll(window, -1_000., cx);
        assert!(row(&app, window, 59, cx).is_none());
        assert!(row(&app, window, 0, cx).is_some());
    }

    #[gpui_kit::test]
    fn all_rows_are_of_one_height(cx: &mut TestAppContext) {
        let app = TestApp::start(&["", "- [ ] a task", "# Title\n\ntext", "one"], cx);
        app.open_tile(app.notes[1], cx);
        app.state.update(cx, |state, cx| {
            state.toggle_notes_pinned(&app.notes[..2], cx);
        });
        let window = app.open_main(cx);
        for scale in [1., 1.1, 1.5] {
            app.zoom(scale, cx);
            let mut rows: Vec<_> = (0..4)
                .map(|note| row_bounds(&app, window, note, cx).expect("drawn"))
                .collect();
            rows.sort_by_key(|row| row.top());
            for [above, below] in rows.array_windows() {
                let step = below.top() - above.top();
                assert!((step - px(ROW_HEIGHT * scale)).abs() <= px(1.), "{step:?}");
                assert!(above.bottom() <= below.top());
            }
        }
    }

    #[gpui_kit::test]
    fn the_wheel_scrolls_by_lines_of_text(cx: &mut TestAppContext) {
        let (app, window) = start(60, cx);
        let line = cx
            .update_window(window, |_, window, _| window.line_height())
            .expect("the window is open");
        let before = row(&app, window, 58, cx).expect("drawn");
        scroll(window, -2., cx);
        let moved = before - row(&app, window, 58, cx).expect("drawn");
        assert!((moved - line * 2.).abs() < px(1.), "{moved:?} for {line:?}");
        // Also at once over many rows that have not been in sight yet.
        scroll(window, -40., cx);
        let offset = view::<MainWindow>(window, cx).read_with(cx, |main, _| {
            main.note_list.scroll.0.borrow().base_handle.offset().y
        });
        assert!(
            (offset + line * 42.).abs() < px(1.),
            "{offset:?} for {line:?}"
        );
    }

    #[gpui_kit::test]
    fn keys_bring_the_open_row_into_sight(cx: &mut TestAppContext) {
        let (app, window) = start(40, cx);
        let list = bounds(window, "note-list", cx).expect("drawn");
        let is_in_sight = |note: usize, cx: &mut TestAppContext| {
            let row = row_bounds(&app, window, note, cx);
            row.is_some_and(|row| row.top() >= list.top() && row.bottom() <= list.bottom())
        };
        for note in (0..39).rev() {
            cx.dispatch_action(window, SelectNextNote);
            cx.run_until_parked();
            assert!(is_in_sight(note, cx), "down to {note}");
        }
        for note in 1..40 {
            cx.dispatch_action(window, SelectPreviousNote);
            cx.run_until_parked();
            assert!(is_in_sight(note, cx), "up to {note}");
        }
    }

    #[gpui_kit::test]
    fn the_list_stays_where_it_is_when_a_note_is_edited(cx: &mut TestAppContext) {
        let (app, window) = start(60, cx);
        scroll(window, -40., cx);
        let places = |cx: &mut TestAppContext| {
            let rows = (0..60).map(|note| row(&app, window, note, cx));
            rows.collect::<Vec<_>>()
        };
        let before = places(cx);
        let shown = before.iter().filter(|place| place.is_some()).count();
        assert!((5..30).contains(&shown), "{shown}");
        // The oldest one, far below, goes to the top.
        app.edit_elsewhere(app.notes[0], "edited", cx);
        for (before, after) in before.iter().zip(places(cx)) {
            assert_eq!(before.is_some(), after.is_some());
            let moved = before
                .zip(after)
                .map(|(before, after)| (before - after).abs());
            assert!(moved.is_none_or(|moved| moved < px(0.5)), "{moved:?}");
        }
        // At the start of the list, one sees it coming.
        scroll(window, 1_000., cx);
        app.edit_elsewhere(app.notes[1], "edited", cx);
        assert!(row(&app, window, 1, cx).is_some());
    }

    #[gpui_kit::test]
    fn the_same_rows_are_in_sight_after_a_zoom(cx: &mut TestAppContext) {
        let (app, window) = start(60, cx);
        scroll(window, -40., cx);
        let first_row = |cx: &mut TestAppContext| {
            let main = view::<MainWindow>(window, cx);
            main.read_with(cx, |main, _| {
                let list = &main.note_list;
                let offset = list.scroll.0.borrow().base_handle.offset().y;
                -offset / list.row_height().expect("drawn")
            })
        };
        let before = first_row(cx);
        app.zoom(1.5, cx);
        let after = first_row(cx);
        assert!(
            before > 5. && (before - after).abs() < 0.1,
            "{before} {after}"
        );
    }

    #[gpui_kit::test]
    fn the_keys_go_through_the_list(cx: &mut TestAppContext) {
        let (app, window) = start(40, cx);
        click_row(&app, window, 38, Modifiers::none(), cx);
        assert_eq!(app.active(cx), app.notes[38]);
        keys(window, &["down", "down", "up"], cx);
        assert_eq!(app.active(cx), app.notes[37]);
        keys(window, &["end"], cx);
        assert_eq!(app.active(cx), app.notes[0]);
        keys(window, &["pageup"], cx);
        let page = app.notes.iter().position(|note| *note == app.active(cx));
        assert!(page.is_some_and(|page| (3..20).contains(&page)), "{page:?}");
        keys(window, &["home", "enter"], cx);
        cx.simulate_input(window, "Typed ");
        close(window, cx);
        assert!(app.body_on_disk(app.notes[39]).starts_with("Typed "));
    }

    #[gpui_kit::test]
    fn several_rows_can_be_selected(cx: &mut TestAppContext) {
        let (app, window) = start(8, cx);
        let secondary = cx.read(Modifiers::secondary_key);
        click_row(&app, window, 6, Modifiers::none(), cx);
        assert!(selected(&app, window, cx).is_empty());
        click_row(&app, window, 3, secondary, cx);
        assert_eq!(selected(&app, window, cx), [6, 3]);
        assert_eq!(app.active(cx), app.notes[6], "it is still open");
        click_row(&app, window, 1, Modifiers::shift(), cx);
        assert_eq!(selected(&app, window, cx), [3, 2, 1]);
        keys(window, &["shift-up"], cx);
        assert_eq!(selected(&app, window, cx), [3, 2]);
        keys(window, &["escape"], cx);
        assert!(selected(&app, window, cx).is_empty());
        keys(window, &["shift-down", "shift-down"], cx);
        assert_eq!(selected(&app, window, cx), [6, 5, 4]);
        keys(window, &["down"], cx);
        assert!(selected(&app, window, cx).is_empty());
        assert_eq!(app.active(cx), app.notes[3]);
        keys(window, &["secondary-a"], cx);
        assert_eq!(selected(&app, window, cx).len(), 8);
        // Somebody goes on with the open note.
        click_row(&app, window, 3, Modifiers::none(), cx);
        keys(window, &["shift-down", "enter"], cx);
        assert!(selected(&app, window, cx).is_empty());
    }

    #[gpui_kit::test]
    fn commands_are_for_the_selected_notes_while_the_list_has_the_focus(cx: &mut TestAppContext) {
        let (app, window) = start(5, cx);
        let is_pinned = |cx: &TestAppContext| {
            app.state.read_with(cx, |state, _| {
                app.notes
                    .iter()
                    .map(|note| state.note(*note).is_some_and(|note| note.pinned))
                    .collect::<Vec<_>>()
            })
        };
        click_row(&app, window, 3, Modifiers::none(), cx);
        keys(window, &["shift-down"], cx);
        cx.dispatch_action(window, crate::actions::TogglePinNote);
        cx.run_until_parked();
        assert_eq!(is_pinned(cx), [false, false, true, true, false]);
        // They are still selected, and are asked about together.
        keys(window, &["delete", "enter"], cx);
        assert_eq!(app.state.read_with(cx, |state, _| state.notes().len()), 3);
        assert_eq!(is_pinned(cx), [false; 5]);
    }

    #[gpui_kit::test]
    fn the_menu_of_a_row_shows_what_it_is_for(cx: &mut TestAppContext) {
        let (app, window) = start(5, cx);
        let press_right = |note: usize, cx: &mut TestAppContext| {
            let row = row_bounds(&app, window, note, cx).expect("drawn");
            let mut visual = VisualTestContext::from_window(window, cx);
            let button = gpui_kit::MouseButton::Right;
            visual.simulate_mouse_down(row.center(), button, Modifiers::none());
            visual.simulate_mouse_up(row.center(), button, Modifiers::none());
            cx.run_until_parked();
        };
        press_right(2, cx);
        assert_eq!(selected(&app, window, cx), [2]);
        assert_eq!(app.active(cx), app.notes[4]);
        keys(window, &["escape"], cx);
        // One of several.
        click_row(&app, window, 3, Modifiers::shift(), cx);
        let several = selected(&app, window, cx);
        assert_eq!(several.len(), 2);
        press_right(several[0], cx);
        assert_eq!(selected(&app, window, cx), several);
    }

    #[gpui_kit::test]
    fn a_click_can_be_a_little_unsteady(cx: &mut TestAppContext) {
        let (app, window) = start(5, cx);
        let place = row_bounds(&app, window, 2, cx).expect("drawn").center();
        drag(window, place, place + point(px(6.), px(3.)), cx);
        assert_eq!(app.active(cx), app.notes[2]);
    }

    #[gpui_kit::test]
    fn a_double_click_leads_to_the_text(cx: &mut TestAppContext) {
        let (app, window) = start(3, cx);
        let place = row_bounds(&app, window, 1, cx).expect("drawn").center();
        double_click(window, place, cx);
        cx.simulate_input(window, "Typed ");
        close(window, cx);
        assert!(app.body_on_disk(app.notes[1]).starts_with("Typed "));
    }

    #[gpui_kit::test]
    fn what_was_found_is_a_key_away(cx: &mut TestAppContext) {
        let bodies = ["other needle", "a needle, too", "hay"];
        let app = TestApp::start(&bodies, cx);
        let window = app.open_main(cx);
        act_and_type(window, FocusSearch, "needle", cx);
        assert_eq!(
            app.active(cx),
            app.notes[2],
            "nobody has asked for another one yet"
        );
        keys(window, &["down"], cx);
        assert_eq!(app.active(cx), app.notes[1]);
        keys(window, &["down"], cx);
        assert_eq!(app.active(cx), app.notes[0]);

        cx.dispatch_action(window, FocusSearch);
        keys(window, &["enter"], cx);
        assert_eq!(app.active(cx), app.notes[1]);
        cx.simulate_input(window, "big ");
        close(window, cx);
        assert_eq!(app.body_on_disk(app.notes[1]), "a big needle, too");
    }

    #[gpui_kit::test]
    fn a_row_shows_why_its_note_was_found(cx: &mut TestAppContext) {
        let long = format!("# Shopping\n\n{} needle and thread", "hay ".repeat(60));
        let app = TestApp::start(&[&long, "Needles"], cx);
        let window = app.open_main(cx);
        let excerpt = |cx: &mut TestAppContext| {
            let main = view::<MainWindow>(window, cx);
            main.read_with(cx, |main, _| {
                main.note_list.texts[&app.notes[0]].excerpt().to_owned()
            })
        };
        assert!(excerpt(cx).starts_with("hay hay"));
        act_and_type(window, FocusSearch, "needle", cx);
        assert_eq!(excerpt(cx), "…hay hay needle and thread");
    }

    #[gpui_kit::test]
    fn the_space_below_the_rows_has_a_menu_of_its_own(cx: &mut TestAppContext) {
        let (app, window) = start(2, cx);
        let list = bounds(window, "note-list", cx).expect("drawn");
        let place = point(list.center().x, list.bottom() - px(12.));
        click(window, place, cx);
        let mut visual = VisualTestContext::from_window(window, cx);
        let button = gpui_kit::MouseButton::Right;
        visual.simulate_mouse_down(place, button, Modifiers::none());
        visual.simulate_mouse_up(place, button, Modifiers::none());
        cx.run_until_parked();
        keys(window, &["down", "enter"], cx);
        assert_eq!(app.state.read_with(cx, |state, _| state.notes().len()), 3);
    }
}
