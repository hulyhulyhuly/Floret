//! What the tests of windows with several tiles have in common.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use floret_core::groups::{GroupLayout, Side};
use floret_core::model::NoteId;
use gpui_kit::{Action, AnyWindowHandle, TestAppContext, px, size};

use super::TileView;
use crate::state::{AppEvent, TileFrame};
use crate::test_app::{TestApp, bounds, click, resize, view};

/// The app with a note for each body, the tiles of all of them in one window, and
/// the first one in front.
pub(super) fn start(
    bodies: &[&str],
    layout: GroupLayout,
    cx: &mut TestAppContext,
) -> (TestApp, AnyWindowHandle) {
    let app = TestApp::start(bodies, cx);
    let window = app.open_tile(app.notes[0], cx);
    join(&app, 0, &app.notes[1..], layout, cx);
    assert_eq!(app.open_tile(app.notes[0], cx), window);
    resize(window, size(px(400.), px(600.)), cx);
    app.wait(Duration::from_secs(1), cx);
    (app, window)
}

pub(super) fn join(
    app: &TestApp,
    host: usize,
    guests: &[NoteId],
    layout: GroupLayout,
    cx: &mut TestAppContext,
) {
    let host = app.notes[host];
    app.state.update(cx, |state, cx| {
        assert!(state.join_tiles(host, guests, Some(layout), Side::After, host, cx));
    });
    cx.run_until_parked();
}

/// Which notes have a tile in each window that is open, in their order.
pub(crate) fn windows(app: &TestApp, cx: &TestAppContext) -> Vec<Vec<usize>> {
    app.state.read_with(cx, |state, _| {
        let index_of = |id: &NoteId| app.notes.iter().position(|note| note == id);
        let handles = state.windows.tile_handles();
        let mut windows: Vec<Vec<_>> = handles
            .iter()
            .map(|handle| {
                let shown = state.windows.tile_windows.iter();
                let shown = shown.filter(|(_, other)| *other == handle);
                let first = shown.map(|(id, _)| *id).next().expect("a tile");
                let members = state.tile_members(first).iter();
                members.filter_map(index_of).collect()
            })
            .collect();
        windows.sort();
        windows
    })
}

/// The note that the window shows in front, as its index.
pub(super) fn front(app: &TestApp, window: AnyWindowHandle, cx: &mut TestAppContext) -> usize {
    let id = view::<TileView>(window, cx).read_with(cx, |tile, _| tile.note_id);
    let index = app.notes.iter().position(|note| *note == id);
    index.expect("one of the notes")
}

pub(super) fn title(window: AnyWindowHandle, cx: &mut TestAppContext) -> String {
    view::<TileView>(window, cx).read_with(cx, |tile, _| tile.window_title.clone())
}

pub(super) fn frame(app: &TestApp, index: usize, cx: &TestAppContext) -> TileFrame {
    let id = app.notes[index];
    let frame = app.state.read_with(cx, |state, _| state.tile_frame(id));
    frame.expect("the note")
}

pub(super) fn click_on(window: AnyWindowHandle, selector: &'static str, cx: &mut TestAppContext) {
    let place = bounds(window, selector, cx).expect("drawn").center();
    click(window, place, cx);
    cx.run_until_parked();
}

pub(crate) fn act(window: AnyWindowHandle, action: impl Action, cx: &mut TestAppContext) {
    cx.dispatch_action(window, action);
    cx.run_until_parked();
}

/// All that the app tells the user from now on.
pub(crate) fn messages(app: &TestApp, cx: &mut TestAppContext) -> Rc<RefCell<Vec<String>>> {
    let messages = Rc::new(RefCell::new(Vec::new()));
    let heard = Rc::clone(&messages);
    cx.update(|cx| {
        cx.subscribe(&app.state, move |_, event: &AppEvent, _| {
            if let AppEvent::Toast(toast) = event {
                heard.borrow_mut().push(toast.message.to_string());
            }
        })
        .detach();
    });
    messages
}
