//! An editor for tests, in a window that shows nothing else.

use floret_core::model::NoteId;
use gpui_kit::base::Root;
use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, TestAppContext};

use super::NoteEditorPane;
use crate::test_app::view;

pub fn open_editor(
    note: NoteId,
    cx: &mut TestAppContext,
) -> (AnyWindowHandle, Entity<NoteEditorPane>) {
    let window = cx.add_window(|window, cx| {
        let pane = cx.new(|cx| NoteEditorPane::new(Some(note), window, cx));
        pane.update(cx, |pane, cx| pane.focus(window, cx));
        Root::new(pane, window, cx)
    });
    cx.run_until_parked();
    (window.into(), view(window.into(), cx))
}

pub fn show(
    window: AnyWindowHandle,
    pane: &Entity<NoteEditorPane>,
    note: NoteId,
    cx: &mut TestAppContext,
) {
    cx.update_window(window, |_, window, cx| {
        pane.update(cx, |pane, cx| pane.set_note(Some(note), window, cx));
    })
    .expect("window");
    cx.run_until_parked();
}

pub fn text(pane: &Entity<NoteEditorPane>, cx: &TestAppContext) -> String {
    pane.read_with(cx, |pane, cx| pane.text(cx).to_string())
}
