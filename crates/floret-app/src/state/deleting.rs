//! Notes that go: to the trash and back, or because nobody has written anything in them.

use std::collections::HashMap;

use floret_core::model::{Note, NoteId};
use floret_core::storage::DeletedNote;
use gpui_kit::Context;

use super::{AppEvent, AppState, DELETED, ToastAction};
use crate::text::{AppText, trash_name};

impl AppState {
    /// Moves notes to the trash and closes their tiles. The message about that offers to
    /// take it back.
    pub fn delete_notes(&mut self, ids: &[NoteId], cx: &mut Context<Self>) -> bool {
        let title_of = |id: &NoteId| (*id, self.shown_title(Some(*id)));
        let mut titles: HashMap<_, _> = ids.iter().map(title_of).collect();
        let next = self.active_after_losing(ids);
        let places = self.window_places();
        let deleted = match self.library.delete_notes(ids, DELETED) {
            Ok(deleted) => deleted,
            Err(error) => {
                self.toast_error(AppText::DeleteFailed, &error, cx);
                // Some of them may be gone.
                self.reload_from_disk(cx);
                return false;
            }
        };
        self.arrange_windows(&places, &[], None, cx);
        self.set_active_note(next, cx);
        self.notes_changed(cx);
        if deleted.is_empty() {
            // They were gone already. What was deleted before can still come back.
            return true;
        }
        let trash = trash_name(self.locale);
        let message = if let [only] = &deleted[..] {
            let title = titles.remove(&only.id()).unwrap_or_default();
            let args: [(&str, &dyn std::fmt::Display); 2] = [("title", &title), ("trash", &trash)];
            self.text_fmt(AppText::NoteMovedToTrash, &args)
        } else {
            let count = deleted.len();
            let args: [(&str, &dyn std::fmt::Display); 2] = [("count", &count), ("trash", &trash)];
            self.text_fmt(AppText::NotesMovedToTrash, &args)
        };
        self.deleted = deleted;
        Self::toast_with_action(message, ToastAction::UndoDelete, cx);
        true
    }

    /// Brings back what was deleted last.
    pub(super) fn undo_delete(&mut self, cx: &mut Context<Self>) {
        let deleted = std::mem::take(&mut self.deleted);
        if deleted.is_empty() {
            return;
        }
        if let Err(error) = self.library.undelete_notes(&deleted) {
            self.toast_error(AppText::ActionFailed, &error, cx);
            self.deleted = deleted;
            return;
        }
        self.notes_changed(cx);
        let first = deleted.first().map(DeletedNote::id);
        self.set_active_note(first, cx);
        for id in deleted.iter().map(DeletedNote::id) {
            if self.note(id).is_some_and(|note| note.tile_open) {
                cx.emit(AppEvent::RequestOpenTile(id));
            }
        }
        let message = if deleted.len() == 1 {
            let title = self.shown_title(first);
            self.text_fmt(AppText::NoteIsBack, &[("title", &title)])
        } else {
            self.text_fmt(AppText::NotesAreBack, &[("count", &deleted.len())])
        };
        self.toast(message, false, cx);
    }

    /// The note to be active after `ids` are gone: the one that is, or else the next one in
    /// the list, or the one before it.
    fn active_after_losing(&self, ids: &[NoteId]) -> Option<NoteId> {
        let active = self.active_note_id?;
        if !ids.contains(&active) {
            return Some(active);
        }
        let visible = &self.found.ids;
        let index = visible.iter().position(|id| *id == active)?;
        let (before, after) = visible.split_at(index);
        let mut candidates = after.iter().chain(before.iter().rev());
        candidates.find(|id| !ids.contains(id)).copied()
    }

    /// Removes a note nobody wrote anything in (e.g. a quick note closed
    /// right away) without a trip through the trash or a message.
    pub fn discard_note_if_blank(&mut self, id: NoteId, cx: &mut Context<Self>) {
        if self.note(id).is_none() {
            return;
        }
        let next = self.active_after_losing(&[id]);
        let places = self.window_places();
        let result = self.library.delete_note_if_blank(id);
        if matches!(result, Ok(true)) {
            self.arrange_windows(&places, &[], None, cx);
            self.set_active_note(next, cx);
        }
        self.apply(result, cx);
    }

    /// Discards the note that was made last for the main window, unless something was done
    /// with it. For when the user goes away from it, after the editor has saved its text.
    pub fn discard_new_note(&mut self, cx: &mut Context<Self>) {
        if let Some(note) = self.new_note.take() {
            self.discard_if_unused(&note, cx);
        }
    }

    /// Discards a note that is still as it was `made`.
    pub(super) fn discard_if_unused(&mut self, made: &Note, cx: &mut Context<Self>) {
        let is_unused = self.note(made.id).is_some_and(|note| {
            // Of a text that was written and is gone again, nothing is left.
            let made = Note {
                body: note.body.clone(),
                updated_at: note.updated_at,
                ..made.clone()
            };
            made == *note
        });
        if is_unused
            && self.linked_with(made.id).is_empty()
            && self
                .board()
                .is_none_or(|board| board.card(made.id).is_none())
        {
            self.discard_note_if_blank(made.id, cx);
        }
    }

    /// What `id` is called in a message.
    pub(super) fn shown_title(&self, id: Option<NoteId>) -> String {
        let untitled = self.locale.tr(floret_core::i18n::TextKey::Untitled);
        let note = id.and_then(|id| self.note(id));
        note.map_or_default(|note| note.display_title(untitled))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use floret_core::model::NoteColor;
    use floret_core::storage::{DeleteMode, NoteStore as _};
    use gpui_kit::TestAppContext;

    use super::*;
    use crate::test_app::TestApp;

    #[gpui_kit::test]
    fn notes_come_back_as_they_were(cx: &mut TestAppContext) {
        let app = TestApp::start(&["one", "two", "three"], cx);
        let [one, two, three] = app.notes[..] else {
            unreachable!()
        };
        app.state.update(cx, |state, cx| {
            state.file_notes(&[two], "Work", cx);
            state.set_note_color(two, NoteColor::Pink, cx);
            state.toggle_notes_pinned(&[two], cx);
        });
        let notes =
            |cx: &TestAppContext| app.state.read_with(cx, |state, _| state.notes().to_vec());
        let before = notes(cx);
        app.state.update(cx, |state, cx| {
            state.set_active_note(Some(three), cx);
            assert!(state.delete_notes(&[two, three], cx));
            assert_eq!(state.active_note_id(), Some(one));
        });
        cx.run_until_parked();
        assert_eq!(notes(cx).len(), 1);

        app.state.update(cx, |state, cx| {
            state.act(ToastAction::UndoDelete, cx);
            assert_eq!(state.active_note_id(), Some(two));
            // There is nothing left to undo.
            state.act(ToastAction::UndoDelete, cx);
        });
        assert_eq!(notes(cx), before);
        assert_eq!(app.body_on_disk(three), "three");
    }

    #[gpui_kit::test]
    fn the_message_is_about_the_notes_that_were_still_there(cx: &mut TestAppContext) {
        let app = TestApp::start(&["one", "two", "three"], cx);
        let [one, two, three] = app.notes[..] else {
            unreachable!()
        };
        let messages = Rc::new(RefCell::new(Vec::new()));
        let _subscription = cx.update(|cx| {
            let messages = Rc::clone(&messages);
            cx.subscribe(&app.state, move |_, event: &AppEvent, _| {
                if let AppEvent::Toast(toast) = event {
                    messages.borrow_mut().push(toast.message.to_string());
                }
            })
        });
        for (gone, deleted) in [(one, vec![one, two]), (three, vec![three])] {
            // While the user is asked, so the app does not know yet.
            let elsewhere = app.other_process().delete(gone, DeleteMode::Permanent);
            elsewhere.expect("delete elsewhere");
            app.state
                .update(cx, |state, cx| assert!(state.delete_notes(&deleted, cx)));
        }
        cx.run_until_parked();
        let messages = messages.take();
        assert_eq!(messages.len(), 1, "{messages:?}");
        assert!(messages[0].contains("two"), "{messages:?}");

        app.state.update(cx, |state, cx| {
            state.act(ToastAction::UndoDelete, cx);
            let is_there = [one, two, three].map(|id| state.note(id).is_some());
            assert_eq!(is_there, [false, true, false]);
        });
    }

    #[gpui_kit::test]
    fn the_tile_of_a_note_comes_back_with_it(cx: &mut TestAppContext) {
        let app = TestApp::start(&["one", "two"], cx);
        app.open_tile(app.notes[0], cx);
        let is_shown = |cx: &TestAppContext| {
            app.state.read_with(cx, |state, _| {
                state.windows.tile_windows.contains_key(&app.notes[0])
            })
        };
        for is_there in [false, true] {
            app.state.update(cx, |state, cx| {
                if is_there {
                    state.act(ToastAction::UndoDelete, cx);
                } else {
                    state.delete_notes(&app.notes[..1], cx);
                }
            });
            cx.run_until_parked();
            assert_eq!(is_shown(cx), is_there);
        }
    }

    #[gpui_kit::test]
    fn the_next_note_in_the_list_is_active_after_one_is_deleted(cx: &mut TestAppContext) {
        let app = TestApp::start(&["one", "two", "three", "four"], cx);
        let [one, two, three, four] = app.notes[..] else {
            unreachable!()
        };
        app.state.update(cx, |state, cx| {
            // The list begins with the last one.
            let mut after = |active: NoteId, gone: &[NoteId]| {
                state.set_active_note(Some(active), cx);
                state.active_after_losing(gone)
            };
            assert_eq!(after(three, &[three]), Some(two));
            assert_eq!(after(three, &[three, two]), Some(one));
            assert_eq!(after(two, &[two, one]), Some(three));
            assert_eq!(after(two, &[four]), Some(two));
            assert_eq!(after(two, &[one, two, three, four]), None);
        });
    }

    #[gpui_kit::test]
    fn a_new_note_is_gone_if_nothing_was_done_with_it(cx: &mut TestAppContext) {
        let app = TestApp::start(&["one"], cx);
        let new_note = |cx: &mut TestAppContext| {
            let id = app
                .state
                .update(cx, |state, cx| state.create_and_select_note(cx));
            cx.run_until_parked();
            id.expect("a note")
        };
        let leave = |cx: &mut TestAppContext| {
            app.state.update(cx, |state, cx| {
                state.set_active_note(Some(app.notes[0]), cx);
            });
            cx.run_until_parked();
        };
        let exists = |id: NoteId, cx: &TestAppContext| {
            app.state.read_with(cx, |state, _| state.note(id).is_some())
        };
        let first = new_note(cx);
        let second = new_note(cx);
        assert!(!exists(first, cx), "another one takes its place");
        assert!(exists(second, cx));
        leave(cx);
        assert!(!exists(second, cx));
        assert_eq!(app.active(cx), app.notes[0]);

        let written = new_note(cx);
        app.state.update(cx, |state, cx| {
            state.update_note_body(written, "text", cx).expect("save");
        });
        leave(cx);
        assert!(exists(written, cx));

        let pinned = new_note(cx);
        app.state
            .update(cx, |state, cx| state.toggle_notes_pinned(&[pinned], cx));
        leave(cx);
        assert!(exists(pinned, cx));

        // One that was empty before is somebody's.
        let old = app.state.update(cx, |state, cx| {
            state.create_note(Some(""), None, cx).expect("a note")
        });
        app.state
            .update(cx, |state, cx| state.set_active_note(Some(old), cx));
        leave(cx);
        assert!(exists(old, cx));
    }
}
