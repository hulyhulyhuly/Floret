//! The list of notes in the sidebar.
//!
//! The window is drawn anew with every key that is typed. However many notes there are,
//! only the rows in sight are built for that.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use floret_core::i18n::TextKey;
use floret_core::markdown::TaskProgress;
use floret_core::model::{Note, NoteId};
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenuItem};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext as _, Context, Empty, InteractiveElement as _, IntoElement as _,
    ListAlignment, ListOffset, ListState, ParentElement as _, Pixels, ScrollEvent, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, list, px,
};

use super::MainWindow;
use crate::assets::Lucide;
use crate::text::{AppText, tr, tr_app};
use crate::theme::{note_palette_for, sidebar_muted, ui_rems};
use crate::views::board::DraggedNote;
use crate::views::note_actions;
use crate::views::widgets::{
    color_dot, empty_state, relative_time, row_excerpt, task_progress_badge,
};

/// How much text a row asks for. It shows one line of it, however wide the sidebar is.
const EXCERPT_CHARS: usize = 90;
/// How far out of sight rows are built already.
const OVERDRAW: f32 = 200.;

/// Which rows there are, and where they are scrolled to.
pub(super) struct NoteList {
    state: ListState,
    /// The notes with a row, in their order.
    notes: Vec<NoteId>,
    /// The text size that the heights of the rows are for.
    rem: Pixels,
    texts: HashMap<NoteId, RowText>,
}

/// Title, excerpt and task progress of a row, worked out only when the note changes (all
/// three parse Markdown).
#[derive(Default)]
struct RowText {
    updated_at: DateTime<Utc>,
    title: SharedString,
    excerpt: SharedString,
    task_progress: TaskProgress,
}

impl RowText {
    fn read(&mut self, note: &Note, untitled: &str) {
        if self.updated_at == note.updated_at && !self.title.is_empty() {
            return;
        }
        let title = note.display_title(untitled);
        // Ask for enough text that stripping the title still leaves a full excerpt; the
        // row ellipsizes the rest.
        let excerpt = note.excerpt(EXCERPT_CHARS + title.chars().count());
        self.updated_at = note.updated_at;
        self.excerpt = row_excerpt(&excerpt, &title).into();
        self.title = title.into();
        self.task_progress = note.task_progress();
    }
}

impl NoteList {
    pub fn new() -> Self {
        // A row without a known height counts for nothing. Scrolling fast would end far
        // from where it should, so all are measured once, and again when that changes.
        let state = ListState::new(0, ListAlignment::Top, px(OVERDRAW)).measure_all();
        Self {
            state,
            notes: Vec::new(),
            rem: px(0.),
            texts: HashMap::new(),
        }
    }

    /// Has all texts worked out again, for example in another language.
    pub fn forget_texts(&mut self) {
        self.texts.clear();
    }

    /// Scrolls no further than it takes to see the whole row.
    pub fn scroll_to(&self, index: usize) {
        self.state.scroll_to_reveal_item(index);
    }

    /// Takes over which notes there are now. What is in sight stays in sight.
    fn set_notes(&mut self, notes: &[NoteId], active: Option<NoteId>, rem: Pixels) {
        if self.rem != rem {
            self.rem = rem;
            self.state.remeasure();
        }
        if self.notes == notes {
            return;
        }
        let top = self.state.logical_scroll_top();
        let index = index_after(&self.notes, notes, top.item_ix, active);
        self.state.reset(notes.len());
        let is_at_start = top.item_ix == 0 && top.offset_in_item == px(0.);
        if let Some(item_ix) = index.filter(|_| !is_at_start) {
            self.state.scroll_to(ListOffset { item_ix, ..top });
        }
        self.notes = notes.to_vec();
        let known: HashSet<_> = notes.iter().collect();
        self.texts.retain(|note, _| known.contains(note));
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

impl MainWindow {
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
        let rows = list(
            self.note_list.state.clone(),
            cx.processor(|this, index, _, cx| {
                let row = this.render_note_row(index, cx);
                row.unwrap_or_else(|| Empty.into_any_element())
            }),
        );
        div()
            .id("note-list")
            .relative()
            .flex_1()
            .min_h_0()
            .child(rows.size_full().py_1())
            .vertical_scrollbar(&self.note_list.state)
            .into_any_element()
    }

    /// `None` for a note that has gone since the list was laid out.
    fn render_note_row(&mut self, index: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let state = self.app.read(cx);
        let id = *self.note_list.notes.get(index)?;
        let note = state.note(id)?;
        let text = self.note_list.texts.entry(id).or_default();
        text.read(note, tr(cx, TextKey::Untitled));

        let is_active = state.active_note_id() == Some(id);
        let has_tile = note.tile_open || state.windows.tile_windows.contains_key(&id);
        let theme = cx.theme();
        let muted = sidebar_muted(theme);
        let palette = note_palette_for(note.color, cx);
        let shows_board = self.board.is_some();
        let this = cx.entity().downgrade();

        let headline = h_flex()
            .gap_1()
            .items_center()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .font_medium()
                    .child(text.title.clone()),
            )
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
            });
        let row = h_flex()
            .id(("note", index))
            .debug_selector(move || format!("row-{id}"))
            .px_2()
            .py_2()
            .gap_2()
            .items_start()
            .rounded(theme.radius)
            .cursor_pointer()
            .border_l_2()
            .border_color(if is_active {
                palette.dot
            } else {
                gpui_kit::transparent_black()
            })
            .when(is_active, |this| this.bg(theme.list_active))
            .hover(|this| this.bg(theme.list_hover))
            .child(
                div()
                    .pt(ui_rems(5.))
                    .child(color_dot(note.color, ui_rems(9.), cx)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(headline)
                    .when(!text.excerpt.is_empty(), |this| {
                        this.child(
                            div()
                                .truncate()
                                .text_xs()
                                .text_color(muted)
                                .child(text.excerpt.clone()),
                        )
                    })
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child(relative_time(note.updated_at, cx)),
                    ),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.app
                    .update(cx, |state, cx| state.set_active_note(Some(id), cx));
                this.show_active_note(cx);
            }))
            .when(shows_board, |this| {
                let title = text.title.clone();
                this.on_drag(DraggedNote { id, title }, |dragged, _, _, cx| {
                    cx.new(|_| dragged.clone())
                })
            })
            .context_menu(move |menu, window, cx| {
                let menu = menu.when(shows_board, |menu| {
                    let this = this.clone();
                    let item = PopupMenuItem::new(tr_app(cx, AppText::AddToBoard))
                        .icon(Icon::new(Lucide::Workflow))
                        .on_click(move |_, _, cx| {
                            this.update(cx, |this, cx| this.add_to_board(id, cx)).ok();
                        });
                    menu.item(item).separator()
                });
                note_actions::note_menu(menu, id, window, cx)
            });
        // The space below belongs to the row, so that there is no gap for the wheel.
        let row = div()
            .w_full()
            .px_1()
            .pb_0p5()
            .on_scroll(cx.listener(Self::on_note_list_scrolled))
            .child(row);
        Some(row.into_any_element())
    }

    /// The wheel scrolls by lines of text here, as everywhere else. A list by itself takes
    /// a line for 20 pixels, at any UI scale.
    fn on_note_list_scrolled(
        &mut self,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let offset = event.delta.pixel_delta(window.line_height());
        self.note_list.state.scroll_by(-offset.y);
        cx.stop_propagation();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{AnyWindowHandle, TestAppContext, VisualTestContext, point};

    use super::*;
    use crate::actions::{SelectNextNote, SelectPreviousNote};
    use crate::test_app::{TestApp, bounds, view};

    /// The app with so many notes and its main window. The last one is on top of the list.
    fn start(count: usize, cx: &mut TestAppContext) -> (TestApp, AnyWindowHandle) {
        let bodies: Vec<_> = (0..count).map(|n| format!("# Note {n}\n\ntext")).collect();
        let bodies: Vec<_> = bodies.iter().map(String::as_str).collect();
        let app = TestApp::start(&bodies, cx);
        let window = app.open_main(cx);
        (app, window)
    }

    /// The top of the row of a note, if it is drawn.
    fn row(
        app: &TestApp,
        window: AnyWindowHandle,
        note: usize,
        cx: &mut TestAppContext,
    ) -> Option<Pixels> {
        let selector: &'static str = format!("row-{}", app.notes[note]).leak();
        Some(bounds(window, selector, cx)?.top())
    }

    fn scroll(window: AnyWindowHandle, lines: f32, cx: &mut TestAppContext) {
        let list = view::<MainWindow>(window, cx)
            .read_with(cx, |main, _| main.note_list.state.viewport_bounds());
        let event = ScrollEvent {
            position: list.center(),
            delta: gpui_kit::ScrollDelta::Lines(point(0., lines)),
            ..ScrollEvent::default()
        };
        VisualTestContext::from_window(window, cx).simulate_event(event);
        cx.run_until_parked();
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
            main.note_list.state.scroll_px_offset_for_scrollbar().y
        });
        assert!(
            (offset + line * 42.).abs() < px(1.),
            "{offset:?} for {line:?}"
        );
    }

    #[gpui_kit::test]
    fn keys_bring_the_selected_row_into_sight(cx: &mut TestAppContext) {
        let (app, window) = start(40, cx);
        let list = view::<MainWindow>(window, cx)
            .read_with(cx, |main, _| main.note_list.state.viewport_bounds());
        let is_in_sight = |note: usize, cx: &mut TestAppContext| {
            let selector: &'static str = format!("row-{}", app.notes[note]).leak();
            let row = bounds(window, selector, cx);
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
        assert_eq!(places(cx), before);
        // At the start of the list, one sees it coming.
        scroll(window, 1_000., cx);
        app.edit_elsewhere(app.notes[1], "edited", cx);
        assert!(row(&app, window, 1, cx).is_some());
    }
}
