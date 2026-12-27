//! What the tests of the board and of the window it is in have in common.

use std::time::Duration;

use floret_core::boards::{Area, Board, CARD_SIZE, Card};
use floret_core::config::AppConfig;
use gpui_kit::{
    Action, AnyWindowHandle, AppContext as _, Context, Entity, InputEvent, Modifiers, MouseButton,
    MouseDownEvent, Pixels, Point, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext,
    Window, px, size,
};

use super::BoardView;
use crate::actions::ShowBoard;
use crate::test_app::{TestApp, resize, view};
use crate::views::main_window::MainWindow;

type Place = (f32, f32);

/// The main window with a board. Places are points of the board.
pub(crate) struct Shown {
    pub app: TestApp,
    pub window: AnyWindowHandle,
}

impl Shown {
    /// The app with a note for each body. The first ones have a card, whose upper left
    /// corner is at the place with the same index.
    pub fn start(bodies: &[&str], places: &[Place], cx: &mut TestAppContext) -> Self {
        let app = TestApp::start(bodies, cx);
        app.state.update(cx, |state, cx| {
            let config = AppConfig {
                board_view: true,
                ..state.config().clone()
            };
            assert!(state.save_config(&config, cx));
        });
        let window = app.open_main(cx);
        resize(window, size(px(1200.), px(800.)), cx);
        let shown = Self { app, window };
        shown.act(ShowBoard, cx);
        let cards: Vec<_> = shown
            .app
            .notes
            .iter()
            .zip(places)
            .map(|(note, place)| Card {
                note: *note,
                area: card_at(*place),
            })
            .collect();
        shown.change(|board| board.add_cards(cards).expect("room"), cx);
        shown
    }

    pub fn view(&self, cx: &mut TestAppContext) -> Entity<BoardView> {
        let main = view::<MainWindow>(self.window, cx);
        let board = main.read_with(cx, |main, _| main.board_view().cloned());
        board.expect("the board is shown")
    }

    /// The same in the main window that is open now, or that opens again after the last
    /// one was closed.
    pub fn in_window_again(self, cx: &mut TestAppContext) -> Self {
        let window = self.app.open_main(cx);
        Self { window, ..self }
    }

    /// Calls a function of the view, as a menu does.
    pub fn call<T>(
        &self,
        does: impl FnOnce(&mut BoardView, &mut Window, &mut Context<BoardView>) -> T,
        cx: &mut TestAppContext,
    ) -> T {
        let view = self.view(cx);
        let result = cx.update_window(self.window, |_, window, cx| {
            view.update(cx, |view, cx| does(view, window, cx))
        });
        cx.run_until_parked();
        result.expect("the window is open")
    }

    /// The board as it is stored, as far as the app knows.
    pub fn board(&self, cx: &TestAppContext) -> Board {
        let board = self
            .app
            .state
            .read_with(cx, |state, _| state.board().cloned());
        board.expect("a board is open")
    }

    pub fn change<T>(&self, change: impl FnOnce(&mut Board) -> T, cx: &mut TestAppContext) -> T {
        let result = self.app.state.update(cx, |state, cx| {
            state.change_board(|board| Ok(change(board)), cx)
        });
        cx.run_until_parked();
        result.expect("stored")
    }

    /// Where the card of a note is stored to be.
    pub fn area(&self, index: usize, cx: &TestAppContext) -> Area {
        let card = self.board(cx).card(self.app.notes[index]).copied();
        card.expect("it has a card").area
    }

    /// Whether the first note has a link to the second one.
    pub fn links(&self, from: usize, to: usize, cx: &TestAppContext) -> bool {
        let (from, to) = (self.app.notes[from], self.app.notes[to]);
        self.app
            .state
            .read_with(cx, |state, _| state.links_to(from, to))
    }

    /// The part of the board that is in sight.
    pub fn sight(&self, cx: &mut TestAppContext) -> Area {
        let view = self.view(cx);
        view.read_with(cx, |view, cx| view.viewport(cx).in_sight())
    }

    /// Where a point of the board is in the window.
    pub fn spot(&self, place: Place, cx: &mut TestAppContext) -> Point<Pixels> {
        let view = self.view(cx);
        view.read_with(cx, |view, cx| {
            view.bounds.origin + view.viewport(cx).place(place)
        })
    }

    // ----- What the user does --------------------------------------------------

    pub fn act(&self, action: impl Action, cx: &mut TestAppContext) {
        cx.dispatch_action(self.window, action);
        cx.run_until_parked();
    }

    pub fn keys(&self, keys: &str, cx: &mut TestAppContext) {
        cx.simulate_keystrokes(self.window, keys);
        cx.run_until_parked();
    }

    pub fn send(&self, event: impl InputEvent, cx: &mut TestAppContext) {
        VisualTestContext::from_window(self.window, cx).simulate_event(event);
        cx.run_until_parked();
    }

    pub fn press(&self, place: Place, modifiers: Modifiers, cx: &mut TestAppContext) {
        let at = self.spot(place, cx);
        let mut window = VisualTestContext::from_window(self.window, cx);
        window.simulate_mouse_move(at, None, modifiers);
        window.simulate_mouse_down(at, MouseButton::Left, modifiers);
    }

    /// Moves the pointer while the button is held.
    pub fn pull(&self, place: Place, modifiers: Modifiers, cx: &mut TestAppContext) {
        let at = self.spot(place, cx);
        let mut window = VisualTestContext::from_window(self.window, cx);
        window.simulate_mouse_move(at, MouseButton::Left, modifiers);
    }

    pub fn release(&self, place: Place, cx: &mut TestAppContext) {
        let at = self.spot(place, cx);
        let mut window = VisualTestContext::from_window(self.window, cx);
        window.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    }

    pub fn click(&self, place: Place, modifiers: Modifiers, cx: &mut TestAppContext) {
        self.press(place, modifiers, cx);
        self.release(place, cx);
    }

    pub fn double_click(&self, place: Place, cx: &mut TestAppContext) {
        self.click(place, Modifiers::none(), cx);
        let event = MouseDownEvent {
            position: self.spot(place, cx),
            button: MouseButton::Left,
            click_count: 2,
            ..MouseDownEvent::default()
        };
        self.send(event, cx);
        self.release(place, cx);
    }

    pub fn drag(&self, from: Place, to: Place, modifiers: Modifiers, cx: &mut TestAppContext) {
        // Worked out first: what is dragged may be the board itself.
        let (start, end) = (self.spot(from, cx), self.spot(to, cx));
        let mut window = VisualTestContext::from_window(self.window, cx);
        window.simulate_mouse_move(start, None, modifiers);
        window.simulate_mouse_down(start, MouseButton::Left, modifiers);
        for part in [0.5, 1.] {
            let at = start + (end - start) * part;
            window.simulate_mouse_move(at, MouseButton::Left, modifiers);
        }
        window.simulate_mouse_up(end, MouseButton::Left, modifiers);
    }

    /// Turns the wheel by some lines, those below coming into sight with less than zero.
    pub fn scroll(
        &self,
        place: Place,
        lines: Point<f32>,
        modifiers: Modifiers,
        cx: &mut TestAppContext,
    ) {
        let event = ScrollEvent {
            position: self.spot(place, cx),
            delta: ScrollDelta::Lines(lines),
            modifiers,
            ..ScrollEvent::default()
        };
        self.send(event, cx);
    }

    /// Lets enough time pass for everything that waits for the board to be at rest.
    pub fn rest(&self, cx: &mut TestAppContext) {
        self.app.wait(Duration::from_secs(2), cx);
    }
}

/// The area of a card with its upper left corner at a place.
pub(crate) fn card_at((x, y): Place) -> Area {
    let (width, height) = CARD_SIZE;
    Area::new(x, y, width, height)
}
