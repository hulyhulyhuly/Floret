//! What the user does to the tasks of a note where it is shown, without writing in it.
//!
//! An editor with unsaved text would overwrite all of this with its next save. So every
//! editor saves first, and the change is made to the text that the note has then.

use floret_core::markdown::{add_task, clear_done_tasks, task_progress, untick_tasks};
use floret_core::model::NoteId;
use gpui_kit::Context;

use super::{AppState, ToastAction};
use crate::text::AppText;

/// A note before and after all of its tasks were changed at once.
pub(super) struct ChangedTasks {
    note: NoteId,
    before: String,
    after: String,
}

impl AppState {
    /// Toggles the `task_index`-th task checkbox (document order) of
    /// `shown_body`, the note text the clicked view rendered.
    ///
    /// If saving changed the text, the index may now name another task, so the
    /// click is dropped; the views re-render with the saved text.
    pub fn toggle_task_checkbox(
        &mut self,
        id: NoteId,
        task_index: usize,
        shown_body: String,
        cx: &mut Context<Self>,
    ) {
        self.after_editors(cx, move |state, cx| {
            if state.note(id).is_some_and(|note| note.body == shown_body) {
                let result = state.library.toggle_task(id, task_index, &shown_body);
                state.apply(result, cx);
            } else {
                tracing::debug!(%id, task_index, "note changed before the task toggle; click dropped");
            }
        });
    }

    /// Adds a task to the list with the task `list_of`, or to the last one; see [`add_task`].
    /// If saving has changed the text, it can be another list, but what the user has typed is
    /// not lost.
    pub fn add_task(
        &mut self,
        id: NoteId,
        list_of: Option<usize>,
        text: String,
        cx: &mut Context<Self>,
    ) {
        self.after_editors(cx, move |state, cx| {
            let result = state
                .library
                .rewrite(id, |body| add_task(body, list_of, &text));
            state.apply(result, cx);
        });
    }

    /// Takes the tasks out of a note that are done. A message offers to bring them back.
    pub fn clear_done_tasks(&mut self, id: NoteId, cx: &mut Context<Self>) {
        self.change_tasks(id, clear_done_tasks, AppText::DoneTasksCleared, cx);
    }

    /// Unticks all tasks of a note. A message offers to take that back.
    pub fn untick_tasks(&mut self, id: NoteId, cx: &mut Context<Self>) {
        self.change_tasks(id, untick_tasks, AppText::TasksUnticked, cx);
    }

    /// Lets `change` write a note anew that has fewer done tasks then, and says how many.
    fn change_tasks(
        &mut self,
        id: NoteId,
        change: fn(&str) -> Option<String>,
        message: AppText,
        cx: &mut Context<Self>,
    ) {
        self.after_editors(cx, move |state, cx| {
            let text_of = |state: &Self| state.note(id).map(|note| note.body.clone());
            let Some(before) = text_of(state) else {
                return;
            };
            let result = state.library.cut(id, change);
            if state.report(result, cx) != Some(true) {
                return;
            }
            state.notes_changed(cx);
            let Some(after) = text_of(state) else {
                return;
            };
            let done = |text: &str| task_progress(text).done;
            let count = done(&before).saturating_sub(done(&after));
            state.changed_tasks = Some(ChangedTasks {
                note: id,
                before,
                after,
            });
            let message = state.text_fmt(message, &[("count", &count)]);
            Self::toast_with_action(message, ToastAction::UndoTasks, cx);
        });
    }

    /// Takes back what was done last to all tasks of a note.
    pub(super) fn undo_tasks(&mut self, cx: &mut Context<Self>) {
        let Some(changed) = self.changed_tasks.take() else {
            return;
        };
        self.after_editors(cx, move |state, cx| {
            let result = state.library.rewrite(changed.note, |body| {
                (body == changed.after).then(|| changed.before.clone())
            });
            match state.report(result, cx) {
                Some(true) => state.notes_changed(cx),
                // What the user has written since is worth more.
                Some(false) => state.toast(state.text(AppText::TasksChangedSince), false, cx),
                None => {}
            }
        });
    }

    /// Has every editor save its text, and goes on with `then`.
    fn after_editors(
        &mut self,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
    ) {
        self.request_flush(cx);
        let this = cx.weak_entity();
        // Deferred work runs after the `FlushEditors` subscribers.
        cx.defer(move |cx| {
            this.update(cx, then).ok();
        });
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;

    use super::*;
    use crate::actions::EditInPlace;
    use crate::test_app::{TestApp, act_and_type};

    const LIST: &str = "- [x] one\n- [ ] two\n- [x] three\n";

    #[gpui_kit::test]
    fn what_is_done_can_be_cleared_and_brought_back(cx: &mut TestAppContext) {
        let app = TestApp::start(&[LIST], cx);
        let note = app.notes[0];
        let act = |act: fn(&mut AppState, NoteId, &mut Context<AppState>),
                   cx: &mut TestAppContext| {
            app.state.update(cx, |state, cx| act(state, note, cx));
            cx.run_until_parked();
            app.body_on_disk(note)
        };
        let undo = |state: &mut AppState, _, cx: &mut Context<AppState>| {
            state.act(ToastAction::UndoTasks, cx);
        };
        assert_eq!(act(AppState::clear_done_tasks, cx), "- [ ] two\n");
        assert_eq!(act(undo, cx), LIST);
        assert_eq!(act(undo, cx), LIST, "there is nothing more to take back");

        let unticked = LIST.replace("[x]", "[ ]");
        assert_eq!(act(AppState::untick_tasks, cx), unticked);
        assert_eq!(act(AppState::untick_tasks, cx), unticked);
        assert_eq!(act(undo, cx), LIST);
    }

    #[gpui_kit::test]
    fn what_was_written_since_is_worth_more(cx: &mut TestAppContext) {
        let app = TestApp::start(&[LIST], cx);
        let note = app.notes[0];
        app.state
            .update(cx, |state, cx| state.clear_done_tasks(note, cx));
        cx.run_until_parked();
        let versions = app.other_process().versions(note).expect("versions");
        assert_eq!(versions[0].body, LIST, "it can still be found there");

        app.edit_elsewhere(note, "- [ ] two\n- [ ] four\n", cx);
        app.state
            .update(cx, |state, cx| state.act(ToastAction::UndoTasks, cx));
        cx.run_until_parked();
        assert_eq!(app.body_on_disk(note), "- [ ] two\n- [ ] four\n");
    }

    #[gpui_kit::test]
    fn a_new_task_goes_to_the_text_that_was_not_saved_yet(cx: &mut TestAppContext) {
        let app = TestApp::start(&["- [ ] one"], cx);
        let window = app.open_tile(app.notes[0], cx);
        act_and_type(window, EditInPlace, "zero ", cx);
        app.state.update(cx, |state, cx| {
            state.add_task(app.notes[0], Some(0), "two".to_owned(), cx);
        });
        cx.run_until_parked();
        let body = app.body_on_disk(app.notes[0]);
        assert!(body.contains("zero"), "{body}");
        assert!(body.ends_with("\n- [ ] two"), "{body}");
    }
}
