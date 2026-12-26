//! The board in the main window, and the note that is edited next to it.
//!
//! The board takes the place of the editor and the preview. A note that the user wants to
//! see while it is there is shown by its card, or next to the board if it has none.

use floret_core::model::{NoteId, ViewMode};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{
    ActiveTheme as _, ResizableState, Sizable as _, h_resizable, resizable_panel, v_flex,
};
use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, Focusable as _, IntoElement as _,
    ParentElement as _, Pixels, Styled as _, Subscription, Window, div, px,
};

use super::MainWindow;
use crate::actions::{CloseNoteBesideBoard, NewNote, ShortcutId, ShowBoard};
use crate::assets::Lucide;
use crate::text::{AppText, tr_app, tr_app_fmt};
use crate::theme::ui_rems;
use crate::views::board::{BoardEvent, BoardView};
use crate::views::command_palette::PaletteContent;

/// The width of the note next to the board, and what the two need at least. At 100 % UI
/// scale.
const NOTE_WIDTH: f32 = 420.;
const MIN_NOTE_WIDTH: f32 = 380.;
const MIN_BOARD_WIDTH: f32 = 260.;

/// The board while it is shown.
pub(super) struct BoardPane {
    pub view: Entity<BoardView>,
    /// Whether the active note is shown next to it.
    shows_note: bool,
    split: Entity<ResizableState>,
    _events: Subscription,
}

impl MainWindow {
    pub(super) fn on_show_board(
        &mut self,
        _: &ShowBoard,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_board(window, cx);
    }

    /// Shows the board that was open last. Does nothing without the experiment.
    pub(super) fn show_board(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.app.read(cx).config().board_view {
            return;
        }
        if self.board.is_none() {
            // Cards show what is stored.
            self.commit_title(cx);
            self.editor.update(cx, |editor, cx| editor.flush(cx));
            let is_open = self.app.update(cx, |state, cx| {
                let is_open = state.open_board(None, cx);
                state.set_shows_board(is_open);
                is_open
            });
            if !is_open {
                return;
            }
            let view = cx.new(BoardView::new);
            let events = cx.subscribe_in(&view, window, Self::on_board_event);
            self.board = Some(BoardPane {
                view,
                shows_note: false,
                split: cx.new(|_| ResizableState::default()),
                _events: events,
            });
            cx.notify();
        }
        self.focus_board(window, cx);
    }

    fn focus_board(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(pane) = &self.board {
            window.focus(&pane.view.focus_handle(cx), cx);
        }
    }

    /// Goes back to the editor and the preview.
    pub(super) fn leave_board(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(pane) = self.board.take() {
            pane.view.update(cx, |board, cx| board.close(cx));
            self.app.update(cx, |state, _| state.set_shows_board(false));
            // What had the focus may be gone with it.
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    /// Leaves the board if the experiment has been switched off, or if none could be
    /// opened after the last one was deleted.
    pub(super) fn check_board(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.app.read(cx);
        if !state.config().board_view || state.board().is_none() {
            self.leave_board(window, cx);
        }
    }

    fn on_board_event(
        &mut self,
        _: &Entity<BoardView>,
        event: &BoardEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match *event {
            BoardEvent::EditNote(note) => self.edit_beside_board(note, window, cx),
            BoardEvent::OpenNote(note) => {
                self.leave_board(window, cx);
                self.app
                    .update(cx, |state, cx| state.set_active_note(Some(note), cx));
                self.focus_text(window, cx);
            }
            BoardEvent::ChooseNotes => {
                self.open_palette(PaletteContent::BoardNotes, window, cx);
            }
        }
    }

    fn edit_beside_board(&mut self, note: NoteId, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(pane) = &mut self.board {
            pane.shows_note = true;
            self.app
                .update(cx, |state, cx| state.set_active_note(Some(note), cx));
            self.editor
                .update(cx, |editor, cx| editor.focus(window, cx));
            cx.notify();
        }
    }

    /// Puts the focus where the text of the active note is.
    pub(super) fn focus_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.app.read(cx).view_mode() == ViewMode::Preview {
            window.focus(&self.focus_handle, cx);
        } else {
            self.editor
                .update(cx, |editor, cx| editor.focus(window, cx));
        }
    }

    /// The user has asked for the active note, for example in the list. If the board is
    /// there, it is shown by its card, or next to the board.
    pub(super) fn show_active_note(&mut self, cx: &mut Context<Self>) {
        let active = self.active_id(cx);
        if let (Some(pane), Some(note)) = (&mut self.board, active) {
            let has_card = pane.view.update(cx, |board, cx| board.show_note(note, cx));
            pane.shows_note |= !has_card;
            cx.notify();
        }
    }

    /// Shows the active note if that was asked for from outside of this window.
    pub(super) fn show_wanted_note(&mut self, cx: &mut Context<Self>) {
        if self.app.update(cx, |state, _| state.take_wanted_note()) {
            self.show_active_note(cx);
        }
    }

    pub(super) fn add_to_board(&mut self, note: NoteId, cx: &mut Context<Self>) {
        if let Some(pane) = &self.board {
            pane.view.update(cx, |board, cx| {
                board.add_notes(&[note], cx);
                board.show_note(note, cx);
            });
        }
    }

    /// The key for a new note. On a board it gets a card.
    pub(super) fn on_new_note(&mut self, _: &NewNote, _: &mut Window, cx: &mut Context<Self>) {
        match &self.board {
            Some(pane) => pane
                .view
                .update(cx, |board, cx| board.new_note_in_sight(cx)),
            None => cx.propagate(),
        }
    }

    pub(super) fn on_close_beside(
        &mut self,
        _: &CloseNoteBesideBoard,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_beside(window, cx);
    }

    fn close_beside(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_shown = self.board.as_ref().is_some_and(|pane| pane.shows_note);
        if !is_shown {
            cx.propagate();
            return;
        }
        self.commit_title(cx);
        self.editor.update(cx, |editor, cx| editor.flush(cx));
        if let Some(pane) = &mut self.board {
            pane.shows_note = false;
        }
        self.focus_board(window, cx);
        cx.notify();
    }

    // ----- Rendering -----------------------------------------------------------

    /// The board, with the active note next to it if that is wanted. If there is not
    /// enough room for both, the note is all there is until it is closed.
    pub(super) fn render_board(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let pane = self.board.as_ref()?;
        let (view, split) = (pane.view.clone(), pane.split.clone());
        let note = self.app.read(cx).active_note().cloned();
        let Some(note) = note.filter(|_| pane.shows_note) else {
            return Some(view.into_any_element());
        };
        let note = v_flex()
            .size_full()
            .min_w_0()
            .child(self.render_note_header(&note, window, cx))
            .child(div().flex_1().min_h_0().child(self.editor.clone()));
        let rem = cx.theme().font_size;
        let width = |at_100: f32| ui_rems(at_100).to_pixels(rem);
        if self.workspace_width(window, cx) < width(MIN_BOARD_WIDTH + MIN_NOTE_WIDTH) {
            return Some(note.into_any_element());
        }
        let line = cx.theme().border;
        let panes = h_resizable("board-split")
            .with_state(&split)
            .child(
                resizable_panel()
                    .size_range(width(MIN_BOARD_WIDTH)..Pixels::MAX)
                    .child(view),
            )
            .child(
                resizable_panel()
                    .size(width(NOTE_WIDTH))
                    .size_range(width(MIN_NOTE_WIDTH)..Pixels::MAX)
                    .child(
                        div()
                            .size_full()
                            .border_l_1()
                            .border_color(line)
                            .child(note),
                    ),
            );
        Some(panes.into_any_element())
    }

    /// How wide everything next to the list of notes is.
    fn workspace_width(&self, window: &Window, cx: &Context<Self>) -> Pixels {
        let sizes = self.layout.read(cx).sizes();
        let list = sizes.first().filter(|_| self.sidebar_visible);
        window.viewport_size().width - list.copied().unwrap_or(px(0.))
    }

    /// Takes the note next to the board away again. For the header of that note.
    pub(super) fn close_beside_button(&self, cx: &mut Context<Self>) -> Option<Button> {
        self.board.as_ref()?;
        let button = Button::new("note-close")
            .icon(Lucide::Close)
            .ghost()
            .small()
            .tooltip(ShortcutId::MainCloseBeside.hint(tr_app(cx, AppText::CloseBesideBoard), cx))
            .on_click(cx.listener(|this, _, window, cx| this.close_beside(window, cx)));
        Some(button)
    }

    #[cfg(test)]
    pub(crate) fn board_view(&self) -> Option<&Entity<BoardView>> {
        self.board.as_ref().map(|pane| &pane.view)
    }

    /// What the status bar says about the board.
    pub(super) fn board_counts(&self, cx: &Context<Self>) -> Option<String> {
        let (notes, links) = self.board.as_ref()?.view.read(cx).counts();
        Some(tr_app_fmt(
            cx,
            AppText::BoardCounts,
            &[("notes", &notes), ("count", &links)],
        ))
    }
}

#[cfg(test)]
mod tests {
    use floret_core::config::AppConfig;
    use floret_core::storage::DeleteMode;
    use gpui_kit::{Modifiers, TestAppContext, size};

    use super::*;
    use crate::actions::{SetEditMode, ShowBoard};
    use crate::test_app::{bounds, click, close, resize, view};
    use crate::views::board::testing::Shown;

    /// Whether the board is drawn, and whether a note is.
    fn drawn(shown: &Shown, cx: &mut TestAppContext) -> (bool, bool) {
        let mut is_drawn = |selector| bounds(shown.window, selector, cx).is_some();
        (is_drawn("board"), is_drawn("note-delete"))
    }

    fn click_row(shown: &Shown, index: usize, cx: &mut TestAppContext) {
        let row: &'static str = format!("row-{}", shown.app.notes[index]).leak();
        let row = bounds(shown.window, row, cx).expect("drawn");
        click(shown.window, row.center(), cx);
        cx.run_until_parked();
    }

    fn has_board(shown: &Shown, cx: &mut TestAppContext) -> bool {
        let main = view::<MainWindow>(shown.window, cx);
        main.read_with(cx, |main, _| main.board.is_some())
    }

    #[gpui_kit::test]
    fn the_list_leads_to_the_card_of_a_note(cx: &mut TestAppContext) {
        let shown = Shown::start(&["one", "two", "three"], &[(0., 0.), (3_000., 0.)], cx);
        assert_eq!(drawn(&shown, cx), (true, false));
        assert!(!shown.sight(cx).overlaps(shown.area(1, cx)));
        click_row(&shown, 1, cx);
        assert!(shown.sight(cx).overlaps(shown.area(1, cx)));
        assert_eq!(drawn(&shown, cx), (true, false));
        // One without a card is shown next to the board.
        click_row(&shown, 2, cx);
        assert_eq!(drawn(&shown, cx), (true, true));
    }

    #[gpui_kit::test]
    fn in_a_narrow_window_the_note_takes_the_place_of_the_board(cx: &mut TestAppContext) {
        let shown = Shown::start(&["one"], &[(0., 0.)], cx);
        shown.click((100., 14.), Modifiers::none(), cx);
        shown.keys("enter", cx);
        assert_eq!(drawn(&shown, cx), (true, true));
        for (width, has_room) in [(880., true), (760., false), (640., false)] {
            resize(shown.window, size(px(width), px(600.)), cx);
            assert_eq!(drawn(&shown, cx), (has_room, true), "{width}");
            let last = bounds(shown.window, "note-delete", cx).expect("drawn");
            assert!(last.right() <= px(width), "{last:?} in {width}");
        }
        cx.simulate_input(shown.window, "Type ");
        // Escape leads back, and what was typed is on the card.
        shown.keys("escape", cx);
        assert_eq!(drawn(&shown, cx), (true, false));
        assert_eq!(shown.app.body_on_disk(shown.app.notes[0]), "Type one");
        // The keys are for the board again.
        shown.keys("delete", cx);
        assert!(shown.board(cx).cards().is_empty());
    }

    #[gpui_kit::test]
    fn a_new_note_gets_a_card(cx: &mut TestAppContext) {
        let shown = Shown::start(&["one"], &[(0., 0.)], cx);
        shown.act(NewNote, cx);
        let board = shown.board(cx);
        assert_eq!(board.cards().len(), 2);
        assert!(!board.cards()[1].area.overlaps(shown.area(0, cx)));
        cx.simulate_input(shown.window, "Fresh");
        close(shown.window, cx);
        assert_eq!(shown.app.body_on_disk(board.cards()[1].note), "Fresh");
    }

    #[gpui_kit::test]
    fn another_view_leads_away_from_the_board(cx: &mut TestAppContext) {
        let shown = Shown::start(&["one"], &[(0., 0.)], cx);
        shown.act(SetEditMode, cx);
        assert_eq!(drawn(&shown, cx), (false, true));
        assert!(!has_board(&shown, cx));
        shown.act(ShowBoard, cx);
        assert_eq!(drawn(&shown, cx), (true, false));
        assert_eq!(shown.board(cx).cards().len(), 1, "it is the same one");
    }

    #[gpui_kit::test]
    fn a_window_that_opens_again_shows_what_it_did_before(cx: &mut TestAppContext) {
        let shown = Shown::start(&["one", "two"], &[(0., 0.)], cx);
        close(shown.window, cx);
        let shown = shown.in_window_again(cx);
        assert_eq!(drawn(&shown, cx), (true, false));
        shown.act(SetEditMode, cx);
        close(shown.window, cx);
        let shown = shown.in_window_again(cx);
        assert_eq!(drawn(&shown, cx), (false, true));
    }

    #[gpui_kit::test]
    fn a_window_that_opens_for_a_note_shows_that(cx: &mut TestAppContext) {
        let shown = Shown::start(&["one", "two"], &[(0., 0.)], cx);
        close(shown.window, cx);
        let without_card = shown.app.notes[1];
        cx.update(|cx| crate::commands::show_in_main_window(without_card, cx));
        cx.run_until_parked();
        let shown = shown.in_window_again(cx);
        assert_eq!(drawn(&shown, cx), (true, true), "next to the board");
    }

    #[gpui_kit::test]
    fn the_board_goes_with_its_switch(cx: &mut TestAppContext) {
        let shown = Shown::start(&["one"], &[(0., 0.)], cx);
        shown.app.state.update(cx, |state, cx| {
            let config = AppConfig {
                board_view: false,
                ..state.config().clone()
            };
            assert!(state.save_config(&config, cx));
        });
        cx.run_until_parked();
        assert_eq!(drawn(&shown, cx), (false, true));
        shown.act(ShowBoard, cx);
        assert!(!has_board(&shown, cx));
        // The keys are where they were before.
        shown.keys("secondary-n", cx);
        let notes = shown
            .app
            .state
            .read_with(cx, |state, _| state.visible_notes().count());
        assert_eq!(notes, 2);
    }

    #[gpui_kit::test]
    fn a_board_that_is_deleted_elsewhere_is_left(cx: &mut TestAppContext) {
        let shown = Shown::start(&["one"], &[(0., 0.)], cx);
        let id = shown.board(cx).id;
        let store = shown.app.other_process();
        store
            .delete_board(id, DeleteMode::Permanent)
            .expect("deleted");
        shown.app.reload(cx);
        let is_open = shown.app.state.read_with(cx, |state, _| {
            state.board().is_some_and(|board| board.id == id)
        });
        assert!(!is_open);
    }
}
