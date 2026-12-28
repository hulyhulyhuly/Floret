//! The title of a note, in the field above its text.
//!
//! It is saved when its text would be: some time after the last key, on `Ctrl/Cmd+S`, when
//! the field loses the focus, before another note is shown and before the window closes.

use std::time::Duration;

use floret_core::model::NoteId;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{App, Context, Entity, Task, Window};

use super::MainWindow;
use crate::actions::FocusTitle;

/// The title override last loaded into the title field, to tell what the
/// user typed from a value that merely went stale: only the former is saved,
/// and only the latter is replaced.
#[derive(Debug, Default)]
struct LoadedTitle {
    note: Option<NoteId>,
    title: String,
}

impl LoadedTitle {
    /// The note whose title the user changed to `typed`, if they did.
    fn edited_note(&self, typed: &str) -> Option<NoteId> {
        self.note.filter(|_| typed.trim() != self.title.trim())
    }

    /// Whether the field showing `typed` must be reloaded with `stored`, the
    /// override of the active note.
    fn needs_reload(&self, active: Option<NoteId>, stored: &str, typed: &str) -> bool {
        self.note != active || (self.title != stored && self.edited_note(typed).is_none())
    }
}

/// The field for the title, and what is known about it.
pub(super) struct TitleField {
    pub input: Entity<InputState>,
    loaded: LoadedTitle,
    /// Waits for a pause in typing; replacing it cancels the previous one.
    pending_save: Option<Task<()>>,
}

impl TitleField {
    pub fn new(input: Entity<InputState>) -> Self {
        Self {
            input,
            loaded: LoadedTitle::default(),
            pending_save: None,
        }
    }

    /// Whether what the user typed still has to be saved.
    pub fn is_edited(&self, cx: &App) -> bool {
        let typed = self.input.read(cx).value();
        self.loaded.edited_note(&typed).is_some()
    }
}

impl MainWindow {
    pub(super) fn on_title_event(
        &mut self,
        _: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {
                self.schedule_title_save(cx);
                cx.notify();
            }
            // The text is what comes next.
            InputEvent::PressEnter { .. } => {
                self.commit_title(cx);
                self.focus_text(window, cx);
            }
            InputEvent::Blur => self.commit_title(cx),
            // Somebody goes on with the open note.
            InputEvent::Focus => self.forget_selection(cx),
        }
    }

    fn schedule_title_save(&mut self, cx: &mut Context<Self>) {
        let config = self.app.read(cx).config();
        let delay = Duration::from_millis(config.auto_save_delay_ms);
        let is_wanted = config.auto_save && self.title.is_edited(cx);
        self.title.pending_save = is_wanted.then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(delay).await;
                this.update(cx, |this, cx| this.commit_title(cx)).ok();
            })
        });
    }

    /// Shows the active note's title override, unless the user is changing
    /// it right now.
    pub(super) fn sync_title(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.app.read(cx);
        let active = state.active_note_id();
        let stored = active
            .and_then(|id| state.note(id))
            .and_then(|note| note.title_override.clone())
            .unwrap_or_default();
        let typed = self.title.input.read(cx).value();
        if !self.title.loaded.needs_reload(active, &stored, &typed) {
            return;
        }
        self.title.loaded = LoadedTitle {
            note: active,
            title: stored.clone(),
        };
        self.title
            .input
            .update(cx, |input, cx| input.set_value(stored, window, cx));
    }

    /// Saves the title if the user changed it. After a failure (toasted) the
    /// field keeps the typed title, and the next commit tries again.
    pub(super) fn commit_title(&mut self, cx: &mut App) {
        self.title.pending_save = None;
        let typed = self.title.input.read(cx).value();
        let Some(id) = self.title.loaded.edited_note(&typed) else {
            return;
        };
        let stored = self.app.update(cx, |state, cx| {
            state.note(id)?;
            state.update_note_title(id, Some(&typed), cx);
            state
                .note(id)
                .map(|note| note.title_override.clone().unwrap_or_default())
        });
        if let Some(stored) = stored
            && stored == typed.trim()
        {
            self.title.loaded.title = stored;
        }
    }

    pub(super) fn on_focus_title(
        &mut self,
        _: &FocusTitle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_id(cx).is_some() {
            self.title
                .input
                .update(cx, |input, cx| input.focus(window, cx));
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{AnyWindowHandle, TestAppContext};

    use super::*;
    use crate::actions::{SaveNote, SelectNextNote, SetPreviewMode};
    use crate::test_app::{TestApp, act_and_type, close, view};

    #[test]
    fn only_a_title_the_user_changed_counts_as_edited() {
        let note = NoteId::new();
        let loaded = LoadedTitle {
            note: Some(note),
            title: "Plan".to_owned(),
        };
        assert_eq!(loaded.edited_note("Plan"), None);
        assert_eq!(loaded.edited_note(" Plan "), None, "saving trims anyway");
        assert_eq!(loaded.edited_note("Plan B"), Some(note));
        assert_eq!(loaded.edited_note(""), Some(note), "cleared");
        assert_eq!(LoadedTitle::default().edited_note("x"), None, "no note");

        // Renamed elsewhere: follow, unless the user is typing.
        assert!(loaded.needs_reload(Some(note), "Renamed", "Plan"));
        assert!(!loaded.needs_reload(Some(note), "Renamed", "Plan B"));
        assert!(!loaded.needs_reload(Some(note), "Plan", "Plan B"));
        // Another note: always.
        assert!(loaded.needs_reload(Some(NoteId::new()), "Plan", "Plan B"));
        assert!(loaded.needs_reload(None, "", "Plan"));
    }

    #[gpui_kit::test]
    fn a_title_being_typed_is_saved_when_another_note_is_selected(cx: &mut TestAppContext) {
        let app = TestApp::start(&["older", "newer"], cx);
        let (older, newer) = (app.notes[0], app.notes[1]);
        let window = app.open_main(cx);
        act_and_type(window, FocusTitle, "Title", cx);
        cx.dispatch_action(window, SelectNextNote);
        cx.run_until_parked();
        assert_eq!(app.title_on_disk(newer).as_deref(), Some("Title"));
        assert_eq!(app.title_on_disk(older), None);
        let main = view::<MainWindow>(window, cx);
        main.read_with(cx, |main, cx| {
            assert_eq!(main.app.read(cx).active_note_id(), Some(older));
            assert_eq!(main.title.input.read(cx).value(), "");
        });
    }

    #[gpui_kit::test]
    fn a_title_being_typed_is_saved_when_the_window_closes(cx: &mut TestAppContext) {
        let app = TestApp::start(&["note"], cx);
        let window = app.open_main(cx);
        act_and_type(window, FocusTitle, "Title", cx);
        close(window, cx);
        assert_eq!(app.title_on_disk(app.notes[0]).as_deref(), Some("Title"));
    }

    #[gpui_kit::test]
    fn a_title_being_typed_is_saved_when_the_app_quits(cx: &mut TestAppContext) {
        let app = TestApp::start(&["note"], cx);
        let window = app.open_main(cx);
        act_and_type(window, FocusTitle, "Title", cx);
        cx.quit();
        assert_eq!(app.title_on_disk(app.notes[0]).as_deref(), Some("Title"));
    }

    fn is_edited(window: AnyWindowHandle, cx: &mut TestAppContext) -> bool {
        view::<MainWindow>(window, cx).read_with(cx, |main, cx| main.title.is_edited(cx))
    }

    #[gpui_kit::test]
    fn a_title_saves_itself_like_the_text(cx: &mut TestAppContext) {
        const PAUSE: Duration = Duration::from_secs(1);
        let app = TestApp::start(&["text"], cx);
        app.state.update(cx, |state, cx| {
            state.change_config(|config| config.auto_save = true, cx);
        });
        let window = app.open_main(cx);
        act_and_type(window, FocusTitle, "Plan ", cx);
        assert!(is_edited(window, cx));
        assert_eq!(app.title_on_disk(app.notes[0]), None);
        app.wait(PAUSE, cx);
        assert_eq!(app.title_on_disk(app.notes[0]).as_deref(), Some("Plan"));
        assert!(!is_edited(window, cx));
        // The space that was typed last is still there.
        cx.simulate_input(window, "B");
        app.wait(PAUSE, cx);
        assert_eq!(app.title_on_disk(app.notes[0]).as_deref(), Some("Plan B"));
    }

    #[gpui_kit::test]
    fn the_key_for_saving_saves_a_title_too(cx: &mut TestAppContext) {
        let app = TestApp::start(&["text"], cx);
        let window = app.open_main(cx);
        act_and_type(window, FocusTitle, "Plan", cx);
        cx.dispatch_action(window, SaveNote);
        cx.run_until_parked();
        assert_eq!(app.title_on_disk(app.notes[0]).as_deref(), Some("Plan"));
    }

    #[gpui_kit::test]
    fn enter_goes_on_from_the_title_to_the_text(cx: &mut TestAppContext) {
        let app = TestApp::start(&["text"], cx);
        let window = app.open_main(cx);
        act_and_type(window, FocusTitle, "Plan", cx);
        cx.simulate_keystrokes(window, "enter");
        cx.simulate_input(window, "some ");
        close(window, cx);
        assert_eq!(app.title_on_disk(app.notes[0]).as_deref(), Some("Plan"));
        assert_eq!(app.body_on_disk(app.notes[0]), "some text");
    }

    #[gpui_kit::test]
    fn a_note_without_text_is_shown_in_the_editor(cx: &mut TestAppContext) {
        let app = TestApp::start(&["other", ""], cx);
        let window = app.open_main(cx);
        cx.dispatch_action(window, SetPreviewMode);
        act_and_type(window, FocusTitle, "Plan", cx);
        cx.simulate_keystrokes(window, "enter");
        cx.simulate_input(window, "text");
        close(window, cx);
        assert_eq!(app.body_on_disk(app.notes[1]), "text");
    }
}
