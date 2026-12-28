//! The main window: note list sidebar, editor/preview workspace and status
//! bar under a custom title bar.
//!
//! Keyboard: the root carries [`MAIN_CONTEXT`]; see [`crate::actions`] for
//! the bindings and the tooltips that show them.

mod board_pane;
mod layout;
mod note_header;
mod note_list;
mod selection;
mod sidebar;
mod split;
mod status_bar;
mod title;
mod title_bar;

use floret_core::config::ThemePreference;
use floret_core::i18n::TextKey;
use floret_core::markdown::word_count;
use floret_core::model::{NoteId, ViewMode};
use floret_core::search::SearchQuery;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{
    ActiveTheme as _, Icon, ResizablePanelEvent, ResizableState, WindowExt as _, h_resizable,
    resizable_panel, v_flex,
};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, ExternalPaths, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render, SharedString,
    Styled as _, Subscription, Task, Window, div,
};

use self::board_pane::BoardPane;
use self::layout::{sidebar_range, window_options};
use self::note_list::{NoteList, Step};
use self::split::{Pane, SplitScroll};
use self::title::TitleField;
use crate::actions::{
    CloseWindow, CopyMarkdown, DeleteActiveNote, ExportMarkdown, FocusSearch, ImportMarkdown,
    LinkToNote, MAIN_CONTEXT, NewNote, OpenAsTile, OpenCommandPalette, OpenShortcutsReference,
    SaveNote, SelectNextNote, SelectPreviousNote, SetEditMode, SetNoteColor, SetPreviewMode,
    SetSplitMode, TogglePinNote, ToggleSidebar,
};
use crate::assets::Lucide;
use crate::state::{AppEvent, AppState, FloretAppGlobal, Toast, ToastKind, WindowSlot};
use crate::text::{AppText, tr, tr_app, tr_app_fmt};
use crate::theme::ui_rems;
use crate::views::color_editor::open_color_editor;
use crate::views::color_palette::ColorTarget;
use crate::views::command_palette::{
    CommandPaletteEvent, PaletteCommand, PaletteContent, PaletteOverlay,
};
use crate::views::editor::{NoteEditorEvent, NoteEditorPane};
use crate::views::history::open_version_history;
use crate::views::note_links::toggle_link;
use crate::views::preview::{MarkdownPreviewPane, PreviewEvent};
use crate::views::question::Question;
use crate::views::roving::RovingFocus;
use crate::views::{LONG_TEXT, TYPING_PAUSE, note_actions, open_in_slot};

/// Opens the main window, or focuses it if it is already open.
pub fn open_or_focus_main_window(cx: &mut App) {
    open_in_slot(WindowSlot::Main, window_options(cx), cx, |window, cx| {
        cx.new(|cx| MainWindow::new(window, cx))
    });
}

/// Asks whether Floret goes on without its window. Only once: what the user answers holds
/// from then on, and is a setting.
fn ask_to_keep_running(window: &mut Window, cx: &mut App) {
    let page = tr(cx, TextKey::SettingsGeneral);
    let question = Question {
        title: tr_app(cx, AppText::KeepRunningQuestion).into(),
        description: tr_app_fmt(cx, AppText::KeepRunningDetails, &[("page", &page)]).into(),
        yes: tr_app(cx, AppText::KeepRunning),
        yes_variant: ButtonVariant::Primary,
    };
    let answer = |keep_running: bool| {
        move |window: &mut Window, cx: &mut App| {
            FloretAppGlobal::state(cx).update(cx, |state, cx| {
                state.change_config(|config| config.close_to_tray = keep_running, cx);
                state.remember(|session| session.knows_tray = true, cx);
            });
            window.remove_window();
        }
    };
    let quit = tr_app(cx, AppText::QuitFloret);
    question.ask_which(quit, window, cx, answer(true), answer(false));
}

/// How many words the text in the editor has.
#[derive(Default)]
struct WordCount {
    note: Option<NoteId>,
    count: usize,
    pending: Option<Task<()>>,
}

pub struct MainWindow {
    app: Entity<AppState>,
    editor: Entity<NoteEditorPane>,
    preview: Entity<MarkdownPreviewPane>,
    split: SplitScroll,
    search: Entity<InputState>,
    /// The state's search query when `search` last matched it.
    search_synced: String,
    title: TitleField,
    /// Nobody sees the preview, which does not have the text of the editor for that.
    is_preview_behind: bool,
    words: WordCount,
    category_keys: RovingFocus,
    tag_keys: RovingFocus,
    note_list: NoteList,
    toast: Option<Toast>,
    toast_task: Option<Task<()>>,
    /// Panel sizes of the sidebar/workspace split.
    layout: Entity<ResizableState>,
    /// The text size that the sidebar has its width for, if it was ever shown.
    sidebar_rem: Option<Pixels>,
    /// The command palette, or the list of notes to link to, while it is open.
    palette: Option<PaletteOverlay>,
    /// Instead of the editor and the preview, while it is shown.
    board: Option<BoardPane>,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for MainWindow {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl MainWindow {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        window.set_window_title(floret_core::APP_NAME);
        let app = FloretAppGlobal::state(cx);
        let (active, search_query, is_sidebar_shown) = {
            let state = app.read(cx);
            (
                state.active_note_id(),
                state.search_query().to_owned(),
                !state.session().is_sidebar_hidden,
            )
        };
        let editor = cx.new(|cx| NoteEditorPane::new(active, window, cx));
        let preview = cx.new(MarkdownPreviewPane::new);
        let search_placeholder = tr(cx, TextKey::SearchPlaceholder);
        let search = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(search_placeholder)
                .clean_on_escape()
                // The query outlives the window (closed to the tray).
                .default_value(search_query.clone())
        });
        let title_placeholder = tr_app(cx, AppText::TitlePlaceholderHint);
        let title_input = cx.new(|cx| InputState::new(window, cx).placeholder(title_placeholder));
        let layout = cx.new(|_| ResizableState::default());

        let focus_handle = cx.focus_handle();
        let subscriptions = vec![
            cx.observe_in(&app, window, |this, _, window, cx| {
                this.sync_search_input(window, cx);
                this.sync_marks(cx);
                this.check_board(window, cx);
                this.show_wanted_note(window, cx);
                if this.is_preview_behind {
                    this.sync_preview(cx);
                }
                cx.notify();
            }),
            // Keep MAIN_CONTEXT bindings reachable: when the focused element
            // (e.g. the editor on switching to Preview or deleting the note)
            // leaves the tree, GPUI would otherwise dispatch from the window
            // root, above MAIN_CONTEXT.
            cx.on_focus_lost(window, |this, window, cx| {
                window.focus(&this.focus_handle, cx);
            }),
            cx.observe(&crate::updates::Updates::global(cx), |_, _, cx| cx.notify()),
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() && window.focused(cx).is_none() {
                    window.focus(&this.focus_handle, cx);
                }
            }),
            // "System" theme follows the OS while the main window is open.
            cx.observe_window_appearance(window, |this, window, cx| {
                let config = this.app.read(cx).config().clone();
                crate::theme::sync_theme(&config, Some(window.appearance()), cx);
            }),
            cx.subscribe_in(&app, window, Self::on_app_event),
            cx.subscribe_in(
                &search,
                window,
                |this, input, event, window, cx| match event {
                    InputEvent::Change => {
                        let query = input.read(cx).value();
                        this.search_synced = query.to_string();
                        this.app
                            .update(cx, |state, cx| state.set_search_query(&query, cx));
                    }
                    InputEvent::PressEnter { .. } => this.on_search_entered(window, cx),
                    InputEvent::Focus | InputEvent::Blur => {}
                },
            ),
            // Somebody goes on with the open note.
            cx.on_focus_in(&editor.read(cx).frame().clone(), window, |this, _, cx| {
                this.forget_selection(cx);
            }),
            cx.subscribe_in(&title_input, window, Self::on_title_event),
            cx.observe_window_bounds(window, Self::remember_place),
            cx.subscribe(&layout, |this, _, _: &ResizablePanelEvent, cx| {
                this.remember_sidebar_width(cx);
            }),
            cx.on_release(Self::finish),
            cx.on_app_quit(|this, cx| {
                this.finish(cx);
                async {}
            }),
            cx.subscribe(&editor, |this, _, event, cx| {
                if *event == NoteEditorEvent::TextChanged {
                    this.sync_text(cx);
                    this.split.follow_cursor();
                }
                cx.notify();
            }),
            cx.subscribe(&preview, |this, _, event, cx| match *event {
                PreviewEvent::ToggleTask {
                    note_id,
                    task_index,
                } => {
                    // Save typed text first so the toggle applies to it: the
                    // preview shows the editor text, which is then stored.
                    this.editor.update(cx, |editor, cx| editor.flush(cx));
                    let shown = this.preview.read(cx).source().to_owned();
                    this.app.update(cx, |state, cx| {
                        state.toggle_task_checkbox(note_id, task_index, shown, cx);
                    });
                }
            }),
        ];

        let this = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            this.update(cx, |this, cx| this.may_close(window, cx))
                .unwrap_or(true)
        });

        let initial_focus = focus_handle.clone();
        window.defer(cx, move |window, cx| {
            if window.focused(cx).is_none() {
                window.focus(&initial_focus, cx);
            }
        });

        let mut this = Self {
            app,
            editor,
            preview,
            split: SplitScroll::new(),
            search,
            search_synced: search_query,
            title: TitleField::new(title_input),
            is_preview_behind: false,
            words: WordCount::default(),
            category_keys: RovingFocus::default(),
            tag_keys: RovingFocus::default(),
            note_list: NoteList::new(cx),
            toast: None,
            toast_task: None,
            layout,
            sidebar_rem: is_sidebar_shown.then_some(cx.theme().font_size),
            palette: None,
            board: None,
            focus_handle,
            _subscriptions: subscriptions,
        };
        this.sync_title(window, cx);
        this.sync_text(cx);
        this.sync_marks(cx);
        if this.app.read(cx).shows_board() {
            this.show_board(window, cx);
        }
        this.show_wanted_note(window, cx);
        // What happened while starting (e.g. damaged settings) is shown in the
        // first main window; there is nowhere to show it before.
        let notices = this.app.update(cx, |state, _| state.take_startup_notices());
        if !notices.is_empty() {
            let kind = if notices.iter().any(|(_, is_error)| *is_error) {
                ToastKind::Error
            } else {
                ToastKind::Done
            };
            let messages: Vec<SharedString> =
                notices.into_iter().map(|(message, _)| message).collect();
            let notice = Toast {
                message: messages.join("\n").into(),
                kind,
                action: None,
            };
            this.show_toast(notice, cx);
        }
        this
    }

    /// Leaves nothing undone when the window closes or the app quits, neither of which
    /// takes the focus from what is being typed first.
    fn finish(&mut self, cx: &mut App) {
        self.editor.update(cx, |editor, cx| {
            editor.flush(cx);
            editor.hand_over_unsaved(cx);
        });
        self.commit_title(cx);
        self.app.update(cx, |state, cx| state.discard_new_note(cx));
    }

    fn on_app_event(
        &mut self,
        _: &Entity<AppState>,
        event: &AppEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            AppEvent::ActiveNoteChanged(id) => {
                let id = *id;
                self.editor
                    .update(cx, |editor, cx| editor.set_note(id, window, cx));
                // The field still holds the title of the previous note.
                self.commit_title(cx);
                self.sync_title(window, cx);
                self.sync_text(cx);
                self.split.start_over();
                // Whoever is searching wants to see why the note was found.
                self.show_first_mark(cx);
            }
            AppEvent::NotesChanged => {
                self.sync_title(window, cx);
                self.sync_text(cx);
            }
            AppEvent::ConfigChanged => {
                // Strings and the "Untitled" fallback follow the locale.
                self.note_list.forget_texts();
                let search = tr(cx, TextKey::SearchPlaceholder);
                let title = tr_app(cx, AppText::TitlePlaceholderHint);
                self.search
                    .update(cx, |input, cx| input.set_placeholder(search, window, cx));
                self.title
                    .input
                    .update(cx, |input, cx| input.set_placeholder(title, window, cx));
            }
            AppEvent::Toast(toast) => self.show_toast(toast.clone(), cx),
            AppEvent::RequestLinkPicker(id) => {
                self.open_palette(PaletteContent::LinksOf(*id), window, cx);
            }
            AppEvent::FlushEditors
            | AppEvent::LibraryReplaced
            | AppEvent::RequestOpenTile(_)
            | AppEvent::RequestRestoreTile(_)
            | AppEvent::RequestOpenQuickNote
            | AppEvent::RequestOpenSettings
            | AppEvent::RequestOpenAbout
            | AppEvent::RequestOpenMain => {}
        }
        cx.notify();
    }

    /// Pushes the editor text to the preview and refreshes the word count.
    fn sync_text(&mut self, cx: &mut Context<Self>) {
        self.sync_preview(cx);
        let editor = self.editor.read(cx);
        let (note, text) = (editor.note_id(), editor.text(cx));
        if self.words.note != note || text.len() <= LONG_TEXT {
            self.words = WordCount {
                note,
                count: word_count(&text),
                pending: None,
            };
            return;
        }
        self.words.pending = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TYPING_PAUSE).await;
            let count = cx.background_spawn(async move { word_count(&text) }).await;
            this.update(cx, |this, cx| {
                this.words.count = count;
                cx.notify();
            })
            .ok();
        }));
    }

    fn sync_preview(&mut self, cx: &mut Context<Self>) {
        self.is_preview_behind = self.app.read(cx).view_mode() == ViewMode::Edit;
        if self.is_preview_behind {
            return;
        }
        let editor = self.editor.read(cx);
        let (note_id, text) = (editor.note_id(), editor.text(cx));
        self.preview
            .update(cx, |preview, cx| preview.set_source(note_id, &text, cx));
    }

    /// Marks in the list and in the editor what the notes are searched for. The preview does
    /// it by itself.
    fn sync_marks(&mut self, cx: &mut Context<Self>) {
        let words = SearchQuery::parse(self.app.read(cx).search_query()).terms();
        self.note_list.look_for(words.clone());
        self.editor
            .update(cx, |editor, cx| editor.mark_words(words, cx));
    }

    /// Goes to the first of the words that the notes are searched for, if there is any.
    fn show_first_mark(&mut self, cx: &mut Context<Self>) {
        let is_there = self
            .editor
            .update(cx, |editor, cx| editor.go_to_first_mark(cx));
        if is_there {
            self.split.follow_cursor();
        }
    }

    #[cfg(test)]
    pub fn preview(&self) -> &Entity<MarkdownPreviewPane> {
        &self.preview
    }

    fn active_id(&self, cx: &App) -> Option<NoteId> {
        self.app.read(cx).active_note_id()
    }

    // ----- Actions -------------------------------------------------------

    fn set_mode(&mut self, mode: ViewMode, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_board(window, cx);
        self.app
            .update(cx, |state, cx| state.set_view_mode(mode, cx));
    }

    /// A new note, to be written at once. On a board it gets a card.
    fn on_new_note(&mut self, _: &NewNote, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(board) = &self.board {
            board.add_new_note(cx);
            return;
        }
        let note = self
            .app
            .update(cx, |state, cx| state.create_and_select_note(cx));
        if note.is_some() {
            self.focus_text(window, cx);
        }
    }

    /// Puts the focus where the text of the active note is. There is nothing to read of an
    /// empty note, so the editor is shown for that.
    fn focus_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.app.read(cx);
        if self.board.is_none() && state.view_mode() == ViewMode::Preview {
            if !state.active_note().is_some_and(|note| note.body.is_empty()) {
                window.focus(&self.focus_handle, cx);
                return;
            }
            let mode = match state.config().default_view_mode {
                ViewMode::Preview => ViewMode::Edit,
                mode => mode,
            };
            self.app
                .update(cx, |state, cx| state.set_view_mode(mode, cx));
        }
        self.editor
            .update(cx, |editor, cx| editor.focus(window, cx));
    }

    fn on_save(&mut self, _: &SaveNote, _: &mut Window, cx: &mut Context<Self>) {
        self.commit_title(cx);
        self.editor.update(cx, |editor, cx| editor.flush(cx));
    }

    fn on_toggle_pin(&mut self, _: &TogglePinNote, window: &mut Window, cx: &mut Context<Self>) {
        let notes = self.commanded(window, cx);
        self.app
            .update(cx, |state, cx| state.toggle_notes_pinned(&notes, cx));
    }

    fn on_open_as_tile(&mut self, _: &OpenAsTile, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.active_id(cx) {
            self.editor.update(cx, |editor, cx| editor.flush(cx));
            note_actions::toggle_tile(id, cx);
        }
    }

    fn on_delete(&mut self, _: &DeleteActiveNote, window: &mut Window, cx: &mut Context<Self>) {
        let notes = self.commanded(window, cx);
        if !notes.is_empty() {
            note_actions::confirm_delete_notes(notes, window, cx);
        }
    }

    fn on_import(&mut self, _: &ImportMarkdown, window: &mut Window, cx: &mut Context<Self>) {
        note_actions::import_markdown(window, cx);
    }

    fn on_export(&mut self, _: &ExportMarkdown, window: &mut Window, cx: &mut Context<Self>) {
        note_actions::export_notes(self.commanded(window, cx), window, cx);
    }

    /// Files are dropped anywhere but on the text. Images go into the note that is shown.
    fn on_files_dropped(
        &mut self,
        files: &ExternalPaths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.board.as_ref().is_none_or(BoardPane::shows_note) {
            crate::commands::open_files(files.paths().to_vec(), cx);
            return;
        }
        let is_cursor_shown =
            self.board.is_some() || self.app.read(cx).view_mode() != ViewMode::Preview;
        self.editor.update(cx, |editor, cx| {
            if !is_cursor_shown {
                editor.go_to_end(cx);
            }
            editor.take_files(files.paths(), window, cx);
        });
    }

    /// Finds something in the note that somebody is reading, and if they are doing that
    /// already, in all notes. The editor has the same key for the same.
    fn on_focus_search(&mut self, _: &FocusSearch, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_reading(window, cx) && !self.preview.read(cx).is_finding(window, cx) {
            self.preview
                .update(cx, |preview, cx| preview.open_find(window, cx));
            return;
        }
        self.app
            .update(cx, |state, cx| state.show_sidebar(true, cx));
        self.search.update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    /// Whether it is the preview that the user is looking at.
    fn is_reading(&self, window: &Window, cx: &App) -> bool {
        let state = self.app.read(cx);
        if self.board.is_some() || state.active_note_id().is_none() {
            return false;
        }
        match state.view_mode() {
            ViewMode::Edit => false,
            ViewMode::Split => self.preview.read(cx).contains_focus(window, cx),
            ViewMode::Preview => !self.search.focus_handle(cx).is_focused(window),
        }
    }

    /// What the close button does; the window-closed hook in [`crate::commands`] then quits
    /// or stays in the tray (`close_to_tray`).
    fn on_close(&mut self, _: &CloseWindow, window: &mut Window, cx: &mut Context<Self>) {
        if self.may_close(window, cx) {
            window.remove_window();
        }
    }

    /// Saves, and returns whether to close now. Otherwise the user is asked first.
    fn may_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // Also done when the pane is released; here it is inside the window's lifetime.
        self.editor.update(cx, |editor, cx| editor.flush(cx));
        let is_known = !crate::commands::asks_to_keep_running(cx);
        if !is_known && !window.has_active_dialog(cx) {
            ask_to_keep_running(window, cx);
        }
        is_known
    }

    fn on_copy(&mut self, _: &CopyMarkdown, _: &mut Window, cx: &mut Context<Self>) {
        if self.active_id(cx).is_some() {
            self.copy_active_markdown(cx);
        }
    }

    fn on_select_previous(
        &mut self,
        _: &SelectPreviousNote,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.go(Step::By(-1), cx);
    }

    fn on_select_next(&mut self, _: &SelectNextNote, _: &mut Window, cx: &mut Context<Self>) {
        self.go(Step::By(1), cx);
    }

    fn on_set_color(&mut self, action: &SetNoteColor, window: &mut Window, cx: &mut Context<Self>) {
        let notes = self.commanded(window, cx);
        self.app
            .update(cx, |state, cx| state.color_notes(&notes, action.0, cx));
    }

    fn on_open_palette(
        &mut self,
        _: &OpenCommandPalette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_palette(PaletteContent::NotesAndCommands, window, cx);
    }

    fn on_link_to_note(&mut self, _: &LinkToNote, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.active_id(cx) {
            self.open_palette(PaletteContent::LinksOf(id), window, cx);
        }
    }

    /// Opens a palette, or closes it if it is the one that is open.
    fn open_palette(
        &mut self,
        content: PaletteContent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let was_open = self.palette.as_ref().map(|palette| palette.content(cx));
        self.close_palette(true, window, cx);
        if was_open == Some(content) {
            return;
        }
        // Flush pending edits so the palette searches the latest note text.
        self.commit_title(cx);
        self.editor.update(cx, |editor, cx| editor.flush(cx));
        self.palette = Some(PaletteOverlay::open(
            content,
            window,
            cx,
            Self::on_palette_event,
        ));
        cx.notify();
    }

    fn close_palette(&mut self, restore_focus: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(palette) = self.palette.take() {
            if restore_focus {
                palette.return_focus(&self.focus_handle, window, cx);
            }
            cx.notify();
        }
    }

    fn on_palette_event(
        &mut self,
        event: &CommandPaletteEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let content = self.palette.as_ref().map(|palette| palette.content(cx));
        match event {
            CommandPaletteEvent::Dismiss => {
                self.close_palette(true, window, cx);
            }
            &CommandPaletteEvent::SelectNote(id) => {
                if let Some(PaletteContent::LinksOf(source)) = content {
                    self.close_palette(true, window, cx);
                    toggle_link(source, id, true, cx);
                    return;
                }
                if content == Some(PaletteContent::BoardNotes) {
                    self.close_palette(true, window, cx);
                    self.add_to_board(&[id], cx);
                    return;
                }
                self.close_palette(false, window, cx);
                self.app
                    .update(cx, |state, cx| state.set_active_note(Some(id), cx));
                let ids = self.app.read(cx).visible_note_ids();
                if let Some(ix) = ids.iter().position(|other| *other == id) {
                    self.note_list.scroll_to(ix);
                }
                if self.board.is_some() {
                    self.show_active_note(cx);
                    window.focus(&self.focus_handle, cx);
                } else {
                    self.focus_text(window, cx);
                }
            }
            CommandPaletteEvent::RunCommand(command) => {
                self.close_palette(true, window, cx);
                self.run_palette_command(command, window, cx);
            }
        }
    }

    fn run_palette_command(
        &mut self,
        command: &PaletteCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match *command {
            PaletteCommand::NewNote => self.on_new_note(&NewNote, window, cx),
            PaletteCommand::QuickNote => {
                self.request(AppEvent::RequestOpenQuickNote, cx);
            }
            PaletteCommand::ToggleTile => {
                self.on_open_as_tile(&OpenAsTile, window, cx);
            }
            PaletteCommand::TogglePin => {
                self.on_toggle_pin(&TogglePinNote, window, cx);
            }
            PaletteCommand::CopyMarkdown => {
                self.on_copy(&CopyMarkdown, window, cx);
            }
            PaletteCommand::DuplicateNote => {
                if let Some(id) = self.active_id(cx) {
                    note_actions::duplicate_note(id, cx);
                }
            }
            PaletteCommand::DeleteNote => {
                self.on_delete(&DeleteActiveNote, window, cx);
            }
            PaletteCommand::SetNoteColor(color) => {
                self.on_set_color(&SetNoteColor(color), window, cx);
            }
            PaletteCommand::MakeNoteColor => {
                if let Some(id) = self.active_id(cx) {
                    open_color_editor(ColorTarget::Note(id), window, cx);
                }
            }
            PaletteCommand::MoveTo(ref category) => {
                let notes = self.commanded(window, cx);
                self.app
                    .update(cx, |state, cx| state.file_notes(&notes, category, cx));
            }
            PaletteCommand::NewCategory => {
                let notes = self.commanded(window, cx);
                note_actions::prompt_category_for_notes(notes.into(), window, cx);
            }
            PaletteCommand::LinkToNote => {
                self.on_link_to_note(&LinkToNote, window, cx);
            }
            PaletteCommand::CopyLink => {
                if let Some(id) = self.active_id(cx) {
                    note_actions::copy_link(id, cx);
                }
            }
            PaletteCommand::ImportMarkdown => {
                self.on_import(&ImportMarkdown, window, cx);
            }
            PaletteCommand::ExportMarkdown => {
                self.on_export(&ExportMarkdown, window, cx);
            }
            PaletteCommand::ExportAllNotes => {
                note_actions::export_all_notes(window, cx);
            }
            PaletteCommand::VersionHistory => {
                if let Some(id) = self.active_id(cx) {
                    open_version_history(id, window, cx);
                }
            }
            PaletteCommand::ShowBoard => self.show_board(window, cx),
            PaletteCommand::SetViewMode(mode) => {
                self.set_mode(mode, window, cx);
                if mode == ViewMode::Preview {
                    window.focus(&self.focus_handle, cx);
                }
            }
            PaletteCommand::ToggleSidebar => {
                self.on_toggle_sidebar(&ToggleSidebar, window, cx);
            }
            PaletteCommand::OpenSettings => {
                self.request(AppEvent::RequestOpenSettings, cx);
            }
            PaletteCommand::OpenShortcuts => {
                window.dispatch_action(Box::new(OpenShortcutsReference), cx);
            }
            PaletteCommand::CheckForUpdates => {
                crate::views::updates::check_for_updates(cx);
            }
            PaletteCommand::OpenAbout => {
                self.request(AppEvent::RequestOpenAbout, cx);
            }
            PaletteCommand::Zoom(step) => {
                self.app.update(cx, |state, cx| state.zoom(step, cx));
            }
            PaletteCommand::SetColorTheme(color_theme) => {
                self.app.update(cx, |state, cx| {
                    state.change_config(|config| config.color_theme = color_theme, cx)
                });
            }
            PaletteCommand::SetTheme(preference) => {
                let mut config = self.app.read(cx).config().clone();
                config.theme = preference;
                if self
                    .app
                    .update(cx, |state, cx| state.save_config(&config, cx))
                    && preference == ThemePreference::System
                {
                    crate::theme::sync_theme(&config, Some(window.appearance()), cx);
                }
            }
        }
    }

    /// Asks for another window; [`crate::commands`] opens it.
    fn request(&self, event: AppEvent, cx: &mut Context<Self>) {
        self.app.update(cx, |state, cx| state.request(event, cx));
    }

    fn copy_active_markdown(&mut self, cx: &mut Context<Self>) {
        let text = self.editor.read(cx).text(cx);
        note_actions::copy_text(&text, cx);
    }

    // ----- Rendering -----------------------------------------------------

    fn render_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some(board) = self.render_board(window, cx) {
            return board;
        }
        let state = self.app.read(cx);
        let Some(note) = state.active_note().cloned() else {
            return v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap_3()
                .child(
                    div()
                        .text_color(cx.theme().muted_foreground)
                        .child(tr_app(cx, AppText::SelectOrCreateNote)),
                )
                .child(
                    Button::new("empty-new")
                        .icon(Lucide::SquarePen)
                        .label(tr(cx, TextKey::NewNote))
                        .primary()
                        .on_click(|_, window, cx| window.dispatch_action(Box::new(NewNote), cx)),
                )
                .into_any_element();
        };
        let mode = state.view_mode();
        if mode == ViewMode::Split {
            self.sync_panes(window, cx);
        }
        let editor = self.editor.clone().into_any_element();
        let editor = self.render_pane(Pane::Editor, editor, cx);
        let preview = self.preview.clone().into_any_element();
        let preview = self.render_pane(Pane::Preview, preview, cx);
        let width = self.workspace_width(window, cx);
        let content = match mode {
            ViewMode::Edit => editor,
            ViewMode::Preview => preview,
            ViewMode::Split => h_resizable("editor-split")
                .child(resizable_panel().child(editor))
                .child(
                    resizable_panel().child(
                        div()
                            .size_full()
                            .border_l_1()
                            .border_color(cx.theme().border)
                            .child(preview),
                    ),
                )
                .into_any_element(),
        };
        v_flex()
            .size_full()
            .min_w_0()
            .child(self.render_note_header(&note, width, window, cx))
            .child(div().flex_1().min_h_0().child(content))
            .into_any_element()
    }
}

impl Render for MainWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let rem = theme.font_size;
        self.fit_sidebar(rem, window, cx);
        let title_bar = self.render_title_bar(cx);
        let sidebar = self.render_sidebar(cx);
        let workspace = self.render_workspace(window, cx);
        let status_bar = self.render_status_bar(cx);
        let is_sidebar_shown = self.is_sidebar_shown(cx);
        let sidebar_width = self.sidebar_width(rem, cx);
        v_flex()
            .relative()
            .key_context(MAIN_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_drop(cx.listener(Self::on_files_dropped))
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .on_action(cx.listener(|this, _: &SetEditMode, window, cx| {
                this.set_mode(ViewMode::Edit, window, cx);
            }))
            .on_action(cx.listener(|this, _: &SetSplitMode, window, cx| {
                this.set_mode(ViewMode::Split, window, cx);
            }))
            .on_action(cx.listener(|this, _: &SetPreviewMode, window, cx| {
                this.set_mode(ViewMode::Preview, window, cx);
            }))
            .on_action(cx.listener(Self::on_show_board))
            .on_action(cx.listener(Self::on_close_beside))
            .on_action(cx.listener(Self::on_new_note))
            .on_action(cx.listener(Self::on_save))
            .on_action(cx.listener(Self::on_toggle_pin))
            .on_action(cx.listener(Self::on_open_as_tile))
            .on_action(cx.listener(Self::on_delete))
            .on_action(cx.listener(Self::on_import))
            .on_action(cx.listener(Self::on_export))
            .on_action(cx.listener(Self::on_focus_search))
            .on_action(cx.listener(Self::on_close))
            .on_action(cx.listener(Self::on_copy))
            .on_action(cx.listener(Self::on_toggle_sidebar))
            .on_action(cx.listener(Self::on_select_previous))
            .on_action(cx.listener(Self::on_select_next))
            .on_action(cx.listener(Self::on_focus_title))
            .on_action(cx.listener(Self::on_set_color))
            .on_action(cx.listener(Self::on_open_palette))
            .on_action(cx.listener(Self::on_link_to_note))
            .child(title_bar)
            .child(
                div().flex_1().min_h_0().child(
                    h_resizable("main-layout")
                        .with_state(&self.layout)
                        .child(
                            resizable_panel()
                                .visible(is_sidebar_shown)
                                .size(sidebar_width)
                                .fixed()
                                .size_range(sidebar_range(window, rem))
                                .child(
                                    div()
                                        .debug_selector(|| "sidebar".into())
                                        .size_full()
                                        .border_r_1()
                                        .border_color(theme.sidebar_border)
                                        .child(sidebar),
                                ),
                        )
                        .child(resizable_panel().child(workspace)),
                ),
            )
            .child(status_bar)
            .child(render_drop_hint(self.board.is_some(), cx))
            .children(self.palette.as_ref().map(PaletteOverlay::element))
    }
}

/// Says what becomes of files, over the whole window while some are dragged across it.
fn render_drop_hint(is_board_shown: bool, cx: &App) -> impl IntoElement + use<> {
    let theme = cx.theme();
    let hint = if is_board_shown {
        AppText::DropFilesOnBoard
    } else {
        AppText::DropFiles
    };
    div()
        .absolute()
        .inset_0()
        .p_4()
        .invisible()
        .drag_over::<ExternalPaths>(|style, _, _, _| style.visible())
        .child(
            v_flex()
                .debug_selector(|| "drop-hint".into())
                .size_full()
                .items_center()
                .justify_center()
                .gap_3()
                .rounded(theme.radius_lg)
                .border_2()
                .border_dashed()
                .border_color(theme.primary)
                .bg(theme.background.opacity(0.85))
                .child(Icon::new(Lucide::Download).size(ui_rems(32.)))
                .child(tr_app(cx, hint)),
        )
}

#[cfg(test)]
mod tests {
    use gpui_kit::{AnyWindowHandle, TestAppContext};

    use super::*;
    use crate::test_app::{
        TestApp, act_and_type, bounds, click, close, drag_files, drop_files, view,
    };

    fn focus_editor(window: AnyWindowHandle, cx: &mut TestAppContext) -> Entity<NoteEditorPane> {
        let editor = view::<MainWindow>(window, cx).read_with(cx, |main, _| main.editor.clone());
        cx.update_window(window, |_, window, cx| {
            editor.update(cx, |editor, cx| editor.focus(window, cx));
        })
        .expect("the window is open");
        editor
    }

    fn has_dialog(window: AnyWindowHandle, cx: &mut TestAppContext) -> bool {
        cx.update_window(window, |_, window, cx| window.has_active_dialog(cx))
            .expect("the window is open")
    }

    /// Picks "New Category…", the last entry of the active note's category menu.
    fn open_category_dialog(window: AnyWindowHandle, cx: &mut TestAppContext) {
        let button = bounds(window, "note-category", cx).expect("drawn");
        click(window, button.center(), cx);
        cx.simulate_keystrokes(window, "up enter");
        assert!(has_dialog(window, cx));
    }

    #[gpui_kit::test]
    fn a_long_title_leaves_the_title_bar_controls_in_the_window(cx: &mut TestAppContext) {
        let app = TestApp::start(&["A title that goes on and on. ".repeat(20).trim()], cx);
        let window = app.open_main(cx);
        let controls = bounds(window, "title-bar-controls", cx).expect("drawn");
        let width = cx
            .update_window(window, |_, window, _| window.viewport_size().width)
            .expect("window");
        assert!(controls.right() <= width, "{controls:?} in {width:?}");
    }

    #[gpui_kit::test]
    fn typing_goes_on_after_naming_a_category(cx: &mut TestAppContext) {
        let app = TestApp::start(&["milk"], cx);
        let window = app.open_main(cx);
        focus_editor(window, cx);
        cx.simulate_input(window, "warm ");
        open_category_dialog(window, cx);
        cx.simulate_input(window, "Recipes");
        cx.simulate_keystrokes(window, "enter");
        cx.simulate_input(window, "oat ");
        close(window, cx);
        assert_eq!(app.body_on_disk(app.notes[0]), "warm oat milk");
    }

    #[gpui_kit::test]
    fn the_category_dialog_closes_if_its_note_is_gone(cx: &mut TestAppContext) {
        let app = TestApp::start(&["older", "newer"], cx);
        let window = app.open_main(cx);
        open_category_dialog(window, cx);
        app.delete_elsewhere(app.notes[1], cx);
        cx.simulate_input(window, "Recipes");
        cx.simulate_keystrokes(window, "enter");
        assert!(!has_dialog(window, cx));
    }

    #[gpui_kit::test]
    fn a_new_note_can_be_written_at_once(cx: &mut TestAppContext) {
        let app = TestApp::start(&["old"], cx);
        let window = app.open_main(cx);
        act_and_type(window, NewNote, "typed", cx);
        let id = app.active(cx);
        assert_ne!(id, app.notes[0]);
        // Also where the note before it was only read.
        cx.dispatch_action(window, SetPreviewMode);
        act_and_type(window, NewNote, "more", cx);
        close(window, cx);
        assert_eq!(app.body_on_disk(id), "typed");
        assert_eq!(app.body_on_disk(app.active(cx)), "more");
    }

    #[gpui_kit::test]
    fn restoring_a_version_keeps_what_was_being_typed(cx: &mut TestAppContext) {
        let app = TestApp::start(&["first"], cx);
        let note = app.notes[0];
        let window = app.open_main(cx);
        app.edit_elsewhere(note, "second", cx);
        app.edit_elsewhere(note, "third", cx);
        let editor = focus_editor(window, cx);
        cx.simulate_input(window, "typed ");
        assert_eq!(app.body_on_disk(note), "third", "not saved yet");

        let open_history = |cx: &mut TestAppContext| {
            let history = cx
                .update_window(window, |_, window, cx| {
                    open_version_history(note, window, cx)
                })
                .expect("the window is open");
            cx.run_until_parked();
            history.read_with(cx, |history, _| history.texts().to_vec())
        };
        // The dialog takes the focus, upon which the editor saves.
        assert_eq!(open_history(cx), ["third", "second", "first"]);
        cx.simulate_keystrokes(window, "down down enter");
        cx.run_until_parked();
        assert_eq!(app.body_on_disk(note), "first");
        editor.read_with(cx, |editor, cx| assert_eq!(editor.text(cx), "first"));

        let versions = open_history(cx);
        assert!(versions[0].contains("typed"), "{versions:?}");
        assert_eq!(versions[1..], ["third", "second", "first"]);
    }

    #[gpui_kit::test]
    fn a_note_that_was_searched_for_opens_at_the_match(cx: &mut TestAppContext) {
        let app = TestApp::start(&["hay\n\nhay needle", "a needle"], cx);
        let window = app.open_main(cx);
        let editor = focus_editor(window, cx);
        app.state
            .update(cx, |state, cx| state.set_search_query("needle", cx));
        cx.run_until_parked();
        let cursor = |cx: &TestAppContext| {
            editor.read_with(cx, |editor, cx| editor.state().read(cx).selected_range())
        };
        assert_eq!(cursor(cx), 0..0, "it stays while one is typing");
        cx.dispatch_action(window, SelectNextNote);
        cx.run_until_parked();
        assert_eq!(app.active(cx), app.notes[0]);
        assert_eq!(cursor(cx), 9..9);
    }

    #[gpui_kit::test]
    fn a_hidden_preview_and_the_count_of_a_long_text_catch_up(cx: &mut TestAppContext) {
        let app = TestApp::start(&["short", &"word ".repeat(LONG_TEXT / 4)], cx);
        let window = app.open_main(cx);
        let main = view::<MainWindow>(window, cx);
        let count = |cx: &TestAppContext| main.read_with(cx, |main, _| main.words.count);
        let shown = |cx: &TestAppContext| {
            main.read_with(cx, |main, cx| main.preview.read(cx).source().to_owned())
        };
        assert_eq!(count(cx), LONG_TEXT / 4);
        cx.dispatch_action(window, SetEditMode);
        focus_editor(window, cx);
        cx.simulate_input(window, "more ");
        cx.run_until_parked();
        assert_eq!(count(cx), LONG_TEXT / 4, "somebody is typing");
        app.wait(TYPING_PAUSE, cx);
        assert_eq!(count(cx), LONG_TEXT / 4 + 1);
        assert!(!shown(cx).starts_with("more"));

        cx.dispatch_action(window, SelectNextNote);
        cx.run_until_parked();
        assert_eq!(count(cx), 1);
        focus_editor(window, cx);
        cx.simulate_input(window, "not so ");
        cx.dispatch_action(window, SetPreviewMode);
        cx.run_until_parked();
        assert_eq!(shown(cx), "not so short");
        assert_eq!(count(cx), 3);
    }

    #[gpui_kit::test]
    fn a_note_that_is_deleted_by_mistake_comes_back(cx: &mut TestAppContext) {
        let app = TestApp::start(&["milk", "bread"], cx);
        let window = app.open_main(cx);
        focus_editor(window, cx);
        // Not saved yet when the question is asked.
        act_and_type(window, DeleteActiveNote, "", cx);
        assert!(has_dialog(window, cx));
        crate::test_app::press(window, "enter", cx);
        cx.run_until_parked();
        assert_eq!(app.active(cx), app.notes[0]);

        let undo = bounds(window, "toast-action", cx).expect("the message has a button");
        click(window, undo.center(), cx);
        cx.run_until_parked();
        assert_eq!(app.active(cx), app.notes[1]);
        assert_eq!(app.body_on_disk(app.notes[1]), "bread");
        assert!(bounds(window, "toast-action", cx).is_none());
    }

    #[gpui_kit::test]
    fn what_becomes_of_floret_without_its_window_is_asked_once(cx: &mut TestAppContext) {
        for (answer, keeps_running) in [("answer-yes", true), ("answer-no", false)] {
            let app = TestApp::start(&["note"], cx);
            let window = app.open_main(cx);
            // There is no tray in a test that would have it asked by itself.
            cx.update_window(window, |_, window, cx| ask_to_keep_running(window, cx))
                .expect("the window is open");
            cx.run_until_parked();
            app.state.read_with(cx, |state, _| {
                assert!(!state.session().knows_tray);
            });
            let button = bounds(window, answer, cx).expect("drawn");
            click(window, button.center(), cx);
            cx.run_until_parked();
            app.state.read_with(cx, |state, _| {
                assert!(state.session().knows_tray);
                assert_eq!(state.config().close_to_tray, keeps_running);
                assert_eq!(state.windows.main_window, None);
            });
        }
    }

    /// A text and an image to be dropped.
    fn files(folder: &tempfile::TempDir) -> [std::path::PathBuf; 2] {
        let files = [folder.path().join("milk.md"), folder.path().join("cat.png")];
        for file in &files {
            std::fs::write(file, "# Milk").expect("write");
        }
        files
    }

    #[gpui_kit::test]
    fn images_go_to_where_they_are_dropped_in_the_text(cx: &mut TestAppContext) {
        let app = TestApp::start(&["one\n\ntwo"], cx);
        let folder = tempfile::tempdir().expect("temp dir");
        let files = files(&folder);
        let window = app.open_main(cx);
        cx.dispatch_action(window, SetEditMode);
        let place = bounds(window, "note-text", cx).expect("drawn");
        drag_files(window, &files, place.origin, cx);
        assert!(bounds(window, "drop-hint", cx).is_some());
        // Below the last line, it is the end of the text.
        drop_files(window, &files, place.center(), cx);
        assert!(bounds(window, "drop-hint", cx).is_none());

        let imported = app.active(cx);
        assert_ne!(imported, app.notes[0]);
        assert_eq!(app.body_on_disk(imported), "# Milk");
        // The note was left for that one, which saves it.
        let body = app.body_on_disk(app.notes[0]);
        let reference = body.strip_prefix("one\n\ntwo![](images/");
        assert!(
            reference.is_some_and(|image| image.ends_with(".png)")),
            "{body:?}"
        );
    }

    #[gpui_kit::test]
    fn images_can_be_dropped_next_to_the_text(cx: &mut TestAppContext) {
        let app = TestApp::start(&["one"], cx);
        let folder = tempfile::tempdir().expect("temp dir");
        let image = &files(&folder)[1..];
        let window = app.open_main(cx);
        cx.dispatch_action(window, SetPreviewMode);
        let sidebar = bounds(window, "sidebar", cx).expect("drawn").center();
        drop_files(window, image, sidebar, cx);
        cx.dispatch_action(window, SaveNote);
        cx.run_until_parked();
        let body = app.body_on_disk(app.notes[0]);
        assert!(body.starts_with("one![](images/"), "{body:?}");

        // Without a note that is shown, they become one.
        app.delete_elsewhere(app.notes[0], cx);
        drop_files(window, image, sidebar, cx);
        let note = app.on_disk(app.active(cx));
        assert_eq!(note.display_title(""), "cat");
        assert!(note.body.starts_with("![](images/"));
    }

    #[gpui_kit::test]
    fn a_new_note_with_nothing_in_it_goes_with_the_window(cx: &mut TestAppContext) {
        let app = TestApp::start(&["old"], cx);
        let left = |cx: &TestAppContext| app.state.read_with(cx, |state, _| state.notes().len());
        let window = app.open_main(cx);
        cx.dispatch_action(window, NewNote);
        cx.run_until_parked();
        assert_eq!(left(cx), 2);
        close(window, cx);
        assert_eq!(left(cx), 1);

        // What is being typed counts, saved or not.
        let window = app.open_main(cx);
        act_and_type(window, NewNote, "typed", cx);
        close(window, cx);
        assert_eq!(left(cx), 2);
        assert_eq!(app.body_on_disk(app.active(cx)), "typed");
    }
}
