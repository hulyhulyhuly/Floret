//! The Markdown note editor pane, shared by the main window, tiles and quick notes.
//!
//! The pane owns the text while the user types and writes it back to
//! [`AppState`] after the configured auto-save delay, on blur, on
//! `Ctrl/Cmd+S`, before switching notes, when its window closes and when the
//! app quits. Edits made elsewhere (a task ticked in a preview, another
//! window) are loaded when the pane has no unsaved text of its own. Text that
//! cannot be saved is retried; if the pane lets go of the note first, the app
//! state keeps it ([`AppState::keep_unsaved_body`]).
//!
//! Every note has an editor of its own ([`kept`]), so whoever comes back to one
//! finds the cursor where it was and can undo what they did there.
//!
//! Formatting shortcuts ([`ApplyFormat`], [`InsertImage`], …) are bound in
//! [`EDITOR_CONTEXT`] by [`crate::actions`]; the toolbar tooltips show them.
//! What `Enter`, `Tab` and `[[` do on top of editing text is in [`typing`].

mod images;
mod kept;
mod marks;
#[cfg(test)]
mod testing;
mod toolbar;
mod typing;

use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use floret_core::i18n::Locale;
use floret_core::markdown::FormatAction;
use floret_core::model::NoteId;
use gpui_kit::component::input::{Editor, EditorState, InputEvent, TabSize, highlight_characters};
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Entity, EntityInputHandler as _, EventEmitter, FocusHandle,
    Focusable, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, Render,
    SharedString, Styled as _, Subscription, Task, Window, div,
};

use self::kept::{KeptEditors, NoteEditor};
use self::typing::LinkOffer;
use crate::actions::{ApplyFormat, EDITOR_CONTEXT, SaveNote};
use crate::state::{AppEvent, AppState, FloretAppGlobal, SAVE_RETRY_DELAY};
use crate::text::{AppText, tr_app, tr_app_fmt};
use crate::theme::note_text_size;
use crate::views::LONG_TEXT;
use crate::views::roving::RovingFocus;

/// Whether the pane's text is on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveStatus {
    Saved,
    Unsaved,
    Failed(SharedString),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoteEditorEvent {
    /// The user changed the text (word counts may be stale).
    TextChanged,
    SaveStatusChanged,
}

pub struct NoteEditorPane {
    app: Entity<AppState>,
    /// The editor of the note that is shown.
    editor: NoteEditor,
    /// Those of the notes that were shown before.
    kept: KeptEditors,
    note_id: Option<NoteId>,
    /// The body as last loaded from or written to the store.
    synced_body: String,
    dirty: bool,
    status: SaveStatus,
    /// The pending debounced save or retry; replacing it cancels the previous
    /// one.
    pending_save: Option<Task<()>>,
    show_toolbar: bool,
    toolbar_keys: RovingFocus,
    tab_size: u8,
    /// The locale the placeholder was written in.
    locale: Locale,
    /// The notes that a link can lead to, while one is typed.
    link_offers: Option<Vec<LinkOffer>>,
    /// In lower case; see [`Self::mark_words`].
    marked_words: Vec<String>,
    /// Around the text, the bar that searches it, and the toolbar.
    frame: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<NoteEditorEvent> for NoteEditorPane {}

impl Focusable for NoteEditorPane {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.editor.state.read(cx).focus_handle(cx)
    }
}

impl NoteEditorPane {
    pub fn new(note_id: Option<NoteId>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let app = FloretAppGlobal::state(cx);
        let (tab_size, locale) = {
            let state = app.read(cx);
            (state.config().tab_indent_size, state.locale())
        };
        let subscriptions = vec![
            cx.subscribe_in(&app, window, Self::on_app_event),
            // Unsaved text must survive quitting from the tray or a shortcut.
            cx.on_app_quit(|this, cx| {
                this.flush(cx);
                async {}
            }),
            // ...and closing the hosting window.
            cx.on_release(|this, cx| {
                if let Err(error) = this.write_back(cx) {
                    tracing::error!(%error, "failed to save a note while closing its editor");
                }
                this.hand_over_unsaved(cx);
            }),
        ];
        let mut pane = Self {
            app,
            editor: Self::new_editor(tab_size, window, cx),
            kept: KeptEditors::default(),
            note_id: None,
            synced_body: String::new(),
            dirty: false,
            status: SaveStatus::Saved,
            pending_save: None,
            show_toolbar: true,
            toolbar_keys: RovingFocus::default(),
            tab_size,
            locale,
            link_offers: None,
            marked_words: Vec::new(),
            frame: cx.focus_handle(),
            _subscriptions: subscriptions,
        };
        pane.set_note(note_id, window, cx);
        pane
    }

    /// The text field itself, for whoever has to know what is where in it.
    pub(super) const fn state(&self) -> &Entity<EditorState> {
        &self.editor.state
    }

    fn new_editor(tab_size: u8, window: &mut Window, cx: &mut Context<Self>) -> NoteEditor {
        let placeholder = tr_app(cx, AppText::EditorPlaceholder);
        let state = cx.new(|cx| {
            let mut editor = EditorState::new(window, cx)
                .language("markdown")
                .line_number(false)
                .folding(false)
                .indent_guides(false)
                .soft_wrap(true)
                .tab_size(tab_size_of(tab_size))
                .placeholder(placeholder);
            // Notes to link to are found by any of their letters.
            let lsp = editor.lsp_mut();
            lsp.set_completion_highlighter(Rc::new(highlight_characters));
            editor
        });
        let marks = state.update(cx, |editor, cx| {
            editor.create_range_decorations_collection(Vec::new(), cx)
        });
        NoteEditor {
            _events: cx.subscribe_in(&state, window, Self::on_editor_event),
            marks,
            state,
        }
    }

    pub fn note_id(&self) -> Option<NoteId> {
        self.note_id
    }

    pub fn status(&self) -> &SaveStatus {
        &self.status
    }

    /// The text currently in the editor (may be ahead of the store).
    pub fn text(&self, cx: &App) -> SharedString {
        self.editor.state.read(cx).value()
    }

    pub fn set_show_toolbar(&mut self, show: bool, cx: &mut Context<Self>) {
        self.show_toolbar = show;
        cx.notify();
    }

    /// What has the focus in it while anything of this has it, whichever note is shown.
    pub const fn frame(&self) -> &FocusHandle {
        &self.frame
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.editor
            .state
            .update(cx, |editor, cx| editor.focus(window, cx));
    }

    /// Shows another note, saving this one first.
    pub fn set_note(&mut self, id: Option<NoteId>, window: &mut Window, cx: &mut Context<Self>) {
        self.flush(cx);
        self.hand_over_unsaved(cx);
        let body = id
            .and_then(|id| self.app.read(cx).note(id))
            .map(|note| note.body.clone());
        let id = id.filter(|_| body.is_some());
        self.synced_body = body.unwrap_or_default();
        self.pending_save = None;
        // Text an earlier editor of this note could not save continues here.
        let unsaved = id.and_then(|id| {
            self.app
                .update(cx, |state, _| state.take_unsaved_body(id))
                .filter(|body| *body != self.synced_body)
        });
        self.dirty = unsaved.is_some();
        let (body, status) = match unsaved {
            Some(body) => (body, SaveStatus::Unsaved),
            None => (self.synced_body.clone(), SaveStatus::Saved),
        };
        self.set_status(status, cx);
        self.show_editor_of(id, body, window, cx);
        if self.dirty {
            self.retry_later(cx);
        }
        cx.notify();
    }

    /// Puts the editor of note `id`, which has the text `body` by now, in the place of the
    /// one that is shown. It also gets the focus from that one.
    fn show_editor_of(
        &mut self,
        id: Option<NoteId>,
        body: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if id == self.note_id {
            self.show_edit_made_elsewhere(&body, window, cx);
            return;
        }
        // An editor that is about to be drawn has it by itself only.
        let has_focus =
            self.frame.contains_focused(window, cx) || self.focus_handle(cx).is_focused(window);
        let (editor, is_new) = match id.and_then(|id| self.kept.take(id)) {
            Some(editor) => (editor, false),
            None => (Self::new_editor(self.tab_size, window, cx), true),
        };
        let left = std::mem::replace(&mut self.editor, editor);
        if let Some(note) = std::mem::replace(&mut self.note_id, id) {
            self.kept.keep(note, left);
        }
        self.link_offers = None;
        if is_new {
            // Not to be undone: the note never was empty.
            self.editor
                .state
                .update(cx, |editor, cx| editor.set_value(body, window, cx));
        } else {
            self.show_edit_made_elsewhere(&body, window, cx);
        }
        self.refresh_marks(cx);
        if has_focus {
            self.focus(window, cx);
        }
    }

    /// Gives text that could not be saved to the app state, which keeps
    /// trying, because this pane is about to let go of it.
    pub fn hand_over_unsaved(&mut self, cx: &mut App) {
        let Some(id) = self.note_id.filter(|_| self.dirty) else {
            return;
        };
        let body = self.text(cx).to_string();
        self.app
            .update(cx, |state, cx| state.keep_unsaved_body(id, body, cx));
        self.dirty = false;
    }

    /// Writes unsaved text now. Failures show in [`Self::status`].
    pub fn flush(&mut self, cx: &mut Context<Self>) {
        self.pending_save = None;
        match self.write_back(cx) {
            Ok(()) if !self.dirty => self.set_status(SaveStatus::Saved, cx),
            Ok(()) => {}
            Err(error) => {
                let message = tr_app_fmt(cx, AppText::ActionFailed, &[("error", &error)]);
                self.set_status(SaveStatus::Failed(message.into()), cx);
                self.retry_later(cx);
            }
        }
    }

    /// Persists the editor text if it differs from the store.
    fn write_back(&mut self, cx: &mut App) -> floret_core::Result<()> {
        let Some(id) = self.note_id.filter(|_| self.dirty) else {
            return Ok(());
        };
        let body = self.text(cx).to_string();
        self.app
            .update(cx, |state, cx| state.update_note_body(id, &body, cx))?;
        self.synced_body = body;
        self.dirty = false;
        Ok(())
    }

    fn set_status(&mut self, status: SaveStatus, cx: &mut Context<Self>) {
        if self.status != status {
            self.status = status;
            cx.emit(NoteEditorEvent::SaveStatusChanged);
            cx.notify();
        }
    }

    fn on_editor_event(
        &mut self,
        editor: &Entity<EditorState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The editor of another note has nothing to say any more. Its text is saved.
        if *editor != self.editor.state {
            return;
        }
        match event {
            InputEvent::Change => {
                if self.note_id.is_none() {
                    return;
                }
                self.dirty = *self.text(cx) != *self.synced_body;
                let status = if self.dirty {
                    SaveStatus::Unsaved
                } else {
                    SaveStatus::Saved
                };
                self.set_status(status, cx);
                cx.emit(NoteEditorEvent::TextChanged);
                self.schedule_save(cx);
                self.offer_links(window, cx);
                // In a long text, those that are there just move along.
                if !self.marked_words.is_empty() && self.text(cx).len() <= LONG_TEXT {
                    self.refresh_marks(cx);
                }
            }
            InputEvent::Blur => self.flush(cx),
            _ => {}
        }
    }

    fn schedule_save(&mut self, cx: &mut Context<Self>) {
        let config = self.app.read(cx).config();
        if !self.dirty || !config.auto_save {
            self.pending_save = None;
            return;
        }
        let delay = Duration::from_millis(config.auto_save_delay_ms);
        self.pending_save = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            this.update(cx, |this, cx| this.flush(cx)).ok();
        }));
    }

    /// Saves again in a while, once the store takes writes.
    fn retry_later(&mut self, cx: &mut Context<Self>) {
        self.pending_save = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_RETRY_DELAY).await;
            this.update(cx, |this, cx| {
                if this.app.read(cx).accepts_saves() {
                    this.flush(cx);
                } else {
                    this.retry_later(cx);
                }
            })
            .ok();
        }));
    }

    fn on_app_event(
        &mut self,
        _: &Entity<AppState>,
        event: &AppEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            // Before the data folder is copied or a task toggle edits the
            // stored text: unsaved text must be in the store first.
            AppEvent::FlushEditors => self.flush(cx),
            AppEvent::NotesChanged => {
                self.sync_body(window, cx);
                let state = self.app.read(cx);
                self.kept.forget(|note| state.note(note).is_none());
            }
            AppEvent::ConfigChanged => {
                self.sync_settings(window, cx);
                self.refresh_marks(cx);
            }
            _ => {}
        }
    }

    /// Follows the store: deleted notes and edits made elsewhere (a task
    /// ticked in a preview or tile, another window). Without unsaved text of
    /// its own the pane shows the stored text.
    fn sync_body(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.note_id else {
            return;
        };
        let body = self.app.read(cx).note(id).map(|note| note.body.clone());
        match body {
            // The note was deleted.
            None => {
                self.dirty = false;
                self.set_note(None, window, cx);
            }
            Some(body) if body != self.synced_body => {
                if self.dirty {
                    // Last writer wins: this pane's next save replaces the
                    // other edit, which the user can see on screen here.
                    tracing::warn!("note changed elsewhere while it has unsaved edits here");
                    self.synced_body = body;
                } else {
                    self.synced_body.clone_from(&body);
                    self.show_edit_made_elsewhere(&body, window, cx);
                }
                cx.notify();
            }
            Some(_) => {}
        }
    }

    /// Applies an edit made elsewhere as one undoable change, keeping the
    /// undo history, the selection and the scroll position. Focus stays where
    /// it is: the user may be typing in another window.
    fn show_edit_made_elsewhere(&self, body: &str, window: &mut Window, cx: &mut Context<Self>) {
        let old = self.text(cx);
        if *old == *body {
            return;
        }
        self.editor.state.update(cx, |editor, cx| {
            // An input method composition owns the text it marked; replacing
            // around it would corrupt it, so it is dropped with the history.
            if editor.marked_text_range(window, cx).is_some() {
                let cursor = body.floor_char_boundary(editor.cursor().min(body.len()));
                editor.set_value(body.to_owned(), window, cx);
                editor.set_selected_range(cursor..cursor, cx);
                return;
            }
            let selection = editor.selected_range();
            let reversed = editor.is_selection_reversed();
            let (range, replacement) = minimal_edit(&old, body);
            let selection = shift_selection(selection, &range, replacement.len());
            editor.set_selected_range(range, cx);
            editor.replace(replacement, window, cx);
            editor.set_selected_range_with_direction(selection, reversed, cx);
        });
    }

    /// Follows the editor settings: tab width and the placeholder's locale.
    fn sync_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (tab_size, locale) = {
            let state = self.app.read(cx);
            (state.config().tab_indent_size, state.locale())
        };
        let placeholder = tr_app(cx, AppText::EditorPlaceholder);
        for editor in self.kept.iter().chain([&self.editor]) {
            editor.state.update(cx, |editor, cx| {
                if locale != self.locale {
                    editor.set_placeholder(placeholder, window, cx);
                }
                if tab_size != self.tab_size {
                    editor.set_tab_size(tab_size_of(tab_size), cx);
                }
            });
        }
        (self.tab_size, self.locale) = (tab_size, locale);
        cx.notify();
    }

    fn on_save(&mut self, _: &SaveNote, _: &mut Window, cx: &mut Context<Self>) {
        self.flush(cx);
    }

    fn on_apply_format(
        &mut self,
        action: &ApplyFormat,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.apply_format(action.0, window, cx);
    }

    fn apply_format(&mut self, action: FormatAction, window: &mut Window, cx: &mut Context<Self>) {
        if self.note_id.is_none() {
            return;
        }
        let text = self.text(cx);
        let selection = self.editor.state.read(cx).selected_range();
        let (formatted, selection) = floret_core::markdown::apply_format(&text, selection, action);
        self.replace_text(&text, &formatted, selection, window, cx);
    }

    /// Turns `old` into `new` with one minimal edit, so undo and the scroll
    /// position behave as if the user typed it, then selects `selection`.
    fn replace_text(
        &self,
        old: &str,
        new: &str,
        selection: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.editor.state.update(cx, |editor, cx| {
            if old != new {
                let (range, replacement) = minimal_edit(old, new);
                editor.set_selected_range(range, cx);
                editor.replace(replacement, window, cx);
            }
            editor.set_selected_range(selection, cx);
            editor.focus(window, cx);
        });
    }

    /// Replaces the selection with `text`.
    fn insert_text(&self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.to_owned();
        self.editor.state.update(cx, |editor, cx| {
            editor.replace(text, window, cx);
            editor.focus(window, cx);
        });
    }
}

impl Render for NoteEditorPane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let font_size = note_text_size(self.app.read(cx).config());
        let has_note = self.note_id.is_some();
        let pane = cx.entity().downgrade();
        v_flex()
            .key_context(EDITOR_CONTEXT)
            .track_focus(&self.frame)
            // The frame is only there to be asked about the focus, not to take it.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .size_full()
            .min_h_0()
            .capture_action(cx.listener(Self::on_enter))
            .capture_action(cx.listener(Self::on_tab))
            .capture_action(cx.listener(Self::on_shift_tab))
            .on_action(cx.listener(Self::on_save))
            .on_action(cx.listener(Self::on_paste_image))
            .on_action(cx.listener(Self::on_apply_format))
            .on_action(cx.listener(Self::on_insert_image))
            .when(self.show_toolbar && has_note, |this| {
                this.child(self.render_toolbar(cx))
            })
            .child(
                div()
                    .debug_selector(|| "note-text".into())
                    .flex_1()
                    .min_h_0()
                    .on_drop(cx.listener(Self::on_files_dropped))
                    .child(
                        Editor::new(&self.editor.state)
                            .appearance(false)
                            .bordered(false)
                            .h_full()
                            .text_size(font_size)
                            .disabled(!has_note)
                            .on_paste(move |item, window, cx| {
                                pane.update(cx, |pane, cx| pane.handle_paste(item, window, cx))
                                    .unwrap_or(false)
                            }),
                    ),
            )
    }
}

fn tab_size_of(size: u8) -> TabSize {
    TabSize {
        tab_size: usize::from(size),
        hard_tabs: false,
    }
}

/// The smallest single edit turning `old` into `new`: the byte range of
/// `old` to replace and its replacement. Both ends stay on char boundaries.
fn minimal_edit(old: &str, new: &str) -> (Range<usize>, String) {
    // Up to where bytes are the same, characters are as well. So a boundary found in one of
    // the texts is one in the other, too.
    let same = |(a, b): &(u8, u8)| a == b;
    let prefix = old.bytes().zip(new.bytes()).take_while(same).count();
    let (kept, old) = old.split_at(old.floor_char_boundary(prefix));
    let new = &new[kept.len()..];

    let suffix = old.bytes().rev().zip(new.bytes().rev());
    let suffix = suffix.take_while(same).count();
    let end = old.ceil_char_boundary(old.len() - suffix);
    let new_end = new.len() - (old.len() - end);
    (kept.len()..kept.len() + end, new[..new_end].to_owned())
}

/// Where `selection` ends up after `replaced` became `new_len` bytes long:
/// offsets behind the edit move with the text, and offsets inside it go to
/// its end.
fn shift_selection(
    selection: Range<usize>,
    replaced: &Range<usize>,
    new_len: usize,
) -> Range<usize> {
    let shift = |offset: usize| {
        if offset <= replaced.start {
            offset
        } else if offset >= replaced.end {
            offset - replaced.len() + new_len
        } else {
            replaced.start + new_len
        }
    };
    shift(selection.start)..shift(selection.end)
}

#[cfg(test)]
mod tests {
    use floret_core::storage::{DeleteMode, NoteStore as _};
    use gpui_kit::TestAppContext;

    use super::testing::{open_editor, show, text};
    use super::*;
    use crate::test_app::{TestApp, close};

    fn apply(old: &str, new: &str) -> String {
        let (range, replacement) = minimal_edit(old, new);
        let mut out = old.to_owned();
        out.replace_range(range, &replacement);
        out
    }

    #[test]
    fn minimal_edit_reproduces_the_new_text() {
        for (old, new) in [
            ("hello world", "hello **world**"),
            ("abc", "abc"),
            ("", "# Title"),
            ("- [ ] a", ""),
            ("aaaa", "aaaaaa"),
            ("日本語", "日本の語"),
            ("é", "è"),
        ] {
            assert_eq!(apply(old, new), new, "{old:?} -> {new:?}");
        }
        assert_eq!(
            minimal_edit("hello world", "hello **world**"),
            (6..11, "**world**".to_owned())
        );
        assert_eq!(minimal_edit("abc", "abc"), (3..3, String::new()));
    }

    #[test]
    fn the_selection_follows_the_text_around_an_edit() {
        // "one two three" -> "one 2 three": bytes 4..7 become one byte.
        let shifted = |selection| shift_selection(selection, &(4..7), 1);
        assert_eq!(shifted(0..3), 0..3, "before the edit");
        assert_eq!(shifted(8..13), 6..11, "behind it");
        assert_eq!(shifted(0..13), 0..11, "around it");
        assert_eq!(shifted(5..5), 5..5, "inside it: to its end");
        assert_eq!(shifted(7..7), 5..5);
        // A pure insertion leaves a cursor at the insertion point in place.
        assert_eq!(shift_selection(4..4, &(4..4), 3), 4..4);
        assert_eq!(shift_selection(5..6, &(4..4), 3), 8..9);
    }

    #[gpui_kit::test]
    fn unsaved_text_survives_switching_notes_while_saving_fails(cx: &mut TestAppContext) {
        let app = TestApp::start(&["other", "note"], cx);
        let (other, note) = (app.notes[0], app.notes[1]);
        let (window, pane) = open_editor(note, cx);
        app.refuse_saves(true, cx);
        cx.simulate_input(window, "typed ");
        show(window, &pane, other, cx);
        assert_eq!(text(&pane, cx), "other");
        assert_eq!(app.body_on_disk(note), "note");

        // Coming back continues where the user left off...
        show(window, &pane, note, cx);
        assert_eq!(text(&pane, cx), "typed note");
        // ...and the text is written by itself once the store takes it.
        app.refuse_saves(false, cx);
        app.wait(SAVE_RETRY_DELAY, cx);
        assert_eq!(app.body_on_disk(note), "typed note");
        pane.read_with(cx, |pane, _| assert_eq!(*pane.status(), SaveStatus::Saved));
    }

    #[gpui_kit::test]
    fn unsaved_text_survives_closing_the_window_while_saving_fails(cx: &mut TestAppContext) {
        let app = TestApp::start(&["note"], cx);
        let (window, pane) = open_editor(app.notes[0], cx);
        app.refuse_saves(true, cx);
        cx.simulate_input(window, "typed ");
        drop(pane);
        close(window, cx);
        app.wait(SAVE_RETRY_DELAY, cx);
        assert_eq!(app.body_on_disk(app.notes[0]), "note", "still refused");

        app.refuse_saves(false, cx);
        app.wait(SAVE_RETRY_DELAY, cx);
        assert_eq!(app.body_on_disk(app.notes[0]), "typed note");
    }

    #[gpui_kit::test]
    fn kept_text_is_written_when_the_app_quits(cx: &mut TestAppContext) {
        let app = TestApp::start(&["note"], cx);
        let (window, pane) = open_editor(app.notes[0], cx);
        app.refuse_saves(true, cx);
        cx.simulate_input(window, "typed ");
        drop(pane);
        close(window, cx);
        app.refuse_saves(false, cx);
        cx.quit();
        assert_eq!(app.body_on_disk(app.notes[0]), "typed note");
    }

    #[gpui_kit::test]
    fn an_edit_made_elsewhere_keeps_the_undo_history(cx: &mut TestAppContext) {
        let app = TestApp::start(&["one two"], cx);
        let note = app.notes[0];
        let (window, pane) = open_editor(note, cx);
        cx.simulate_input(window, "zero ");
        pane.update(cx, |pane, cx| pane.flush(cx));
        app.edit_elsewhere(note, "zero one 2", cx);
        assert_eq!(text(&pane, cx), "zero one 2");
        pane.read_with(cx, |pane, cx| {
            assert_eq!(pane.editor.state.read(cx).cursor(), "zero ".len());
            assert_eq!(*pane.status(), SaveStatus::Saved, "nothing to save here");
        });

        cx.simulate_keystrokes(window, "secondary-z");
        assert_eq!(text(&pane, cx), "zero one two", "undoes the other edit");
        cx.simulate_keystrokes(window, "secondary-z");
        assert_eq!(text(&pane, cx), "one two", "and the typing before it");
        // Undoing is an edit like any other.
        pane.update(cx, |pane, cx| pane.flush(cx));
        assert_eq!(app.body_on_disk(note), "one two");
    }

    #[gpui_kit::test]
    fn typing_wins_over_an_edit_made_elsewhere(cx: &mut TestAppContext) {
        let app = TestApp::start(&["note"], cx);
        let (window, pane) = open_editor(app.notes[0], cx);
        cx.simulate_input(window, "typed ");
        app.edit_elsewhere(app.notes[0], "from the CLI", cx);
        assert_eq!(text(&pane, cx), "typed note");
        pane.update(cx, |pane, cx| pane.flush(cx));
        assert_eq!(app.body_on_disk(app.notes[0]), "typed note");
    }

    #[gpui_kit::test]
    fn a_note_deleted_elsewhere_leaves_the_editor(cx: &mut TestAppContext) {
        let app = TestApp::start(&["note"], cx);
        let (window, pane) = open_editor(app.notes[0], cx);
        cx.simulate_input(window, "typed ");
        // Not reloaded: the failing save is what notices the deletion.
        app.other_process()
            .delete(app.notes[0], DeleteMode::Permanent)
            .expect("delete");
        pane.update(cx, |pane, cx| pane.flush(cx));
        cx.run_until_parked();
        pane.read_with(cx, |pane, _| assert_eq!(pane.note_id(), None));
        app.wait(SAVE_RETRY_DELAY, cx);
        assert!(app.other_process().list().expect("list").is_empty());
    }

    #[gpui_kit::test]
    fn a_note_comes_back_as_it_was_left(cx: &mut TestAppContext) {
        let app = TestApp::start(&["other", "one two"], cx);
        let (other, note) = (app.notes[0], app.notes[1]);
        let (window, pane) = open_editor(note, cx);
        cx.simulate_input(window, "zero ");
        show(window, &pane, other, cx);
        cx.simulate_input(window, "an ");
        assert_eq!(text(&pane, cx), "an other");

        show(window, &pane, note, cx);
        pane.read_with(cx, |pane, cx| {
            assert_eq!(pane.editor.state.read(cx).cursor(), "zero ".len());
            assert_eq!(*pane.status(), SaveStatus::Saved);
        });
        cx.simulate_keystrokes(window, "secondary-z");
        assert_eq!(text(&pane, cx), "one two", "undoes what was typed here");
        cx.simulate_keystrokes(window, "secondary-z");
        assert_eq!(text(&pane, cx), "one two", "and nothing of the other note");
        assert_eq!(app.body_on_disk(other), "an other");
    }

    #[gpui_kit::test]
    fn a_note_that_changed_meanwhile_comes_back_with_its_new_text(cx: &mut TestAppContext) {
        let app = TestApp::start(&["other", "one two"], cx);
        let (other, note) = (app.notes[0], app.notes[1]);
        let (window, pane) = open_editor(note, cx);
        cx.simulate_keystrokes(window, "end");
        show(window, &pane, other, cx);
        app.edit_elsewhere(note, "zero one two", cx);
        show(window, &pane, note, cx);
        assert_eq!(text(&pane, cx), "zero one two");
        cx.simulate_input(window, "!");
        assert_eq!(
            text(&pane, cx),
            "zero one two!",
            "the cursor moves with the text"
        );
    }

    #[gpui_kit::test]
    fn the_focus_goes_along_to_the_next_note(cx: &mut TestAppContext) {
        let app = TestApp::start(&["other", "note"], cx);
        let (window, pane) = open_editor(app.notes[1], cx);
        // The bar that searches the text goes away with its note.
        cx.simulate_keystrokes(window, "secondary-f");
        cx.run_until_parked();
        show(window, &pane, app.notes[0], cx);
        cx.simulate_input(window, "typed ");
        assert_eq!(text(&pane, cx), "typed other");
    }

    #[gpui_kit::test]
    fn settings_reach_the_editors_that_are_kept(cx: &mut TestAppContext) {
        let app = TestApp::start(&["other", ""], cx);
        let (window, pane) = open_editor(app.notes[1], cx);
        show(window, &pane, app.notes[0], cx);
        app.state.update(cx, |state, cx| {
            state.change_config(|config| config.tab_indent_size = 2, cx);
        });
        cx.run_until_parked();
        show(window, &pane, app.notes[1], cx);
        cx.simulate_keystrokes(window, "tab");
        assert_eq!(text(&pane, cx), "  ");
    }
}
