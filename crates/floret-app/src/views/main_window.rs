//! The main window: note list sidebar, editor/preview workspace and status
//! bar under a custom title bar.
//!
//! Keyboard: the root carries [`MAIN_CONTEXT`]; see [`crate::actions`] for
//! the bindings and the tooltips that show them.

mod board_pane;
mod note_header;
mod note_list;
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
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{ActiveTheme as _, ResizableState, h_resizable, resizable_panel, v_flex};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render, SharedString, Size,
    Styled as _, Subscription, Task, Window, div, px,
};

use self::board_pane::BoardPane;
use self::note_list::NoteList;
use self::split::{Pane, SplitScroll};
use self::status_bar::Toast;
use self::title::TitleField;
use crate::actions::{
    CloseWindow, CopyMarkdown, DeleteActiveNote, ExportMarkdown, FocusSearch, ImportMarkdown,
    LinkToNote, MAIN_CONTEXT, NewNote, OpenAsTile, OpenCommandPalette, OpenShortcutsReference,
    SaveNote, SelectNextNote, SelectPreviousNote, SetEditMode, SetNoteColor, SetPreviewMode,
    SetSplitMode, TogglePinNote, ToggleSidebar,
};
use crate::assets::Lucide;
use crate::state::{AppEvent, AppState, FloretAppGlobal, WindowSlot};
use crate::text::{AppText, tr, tr_app};
use crate::theme::ui_rems;
use crate::views::command_palette::{
    CommandPaletteEvent, PaletteCommand, PaletteContent, PaletteOverlay,
};
use crate::views::editor::{NoteEditorEvent, NoteEditorPane};
use crate::views::history::open_version_history;
use crate::views::note_links::toggle_link;
use crate::views::preview::{MarkdownPreviewPane, PreviewEvent};
use crate::views::{LONG_TEXT, TYPING_PAUSE, centered_window_options, note_actions, open_in_slot};

/// The smallest window at 100 % UI scale.
const MIN_SIZE: Size<f32> = Size {
    width: 640.,
    height: 420.,
};
/// Sidebar width and its drag range at 100 % UI scale.
const SIDEBAR_WIDTH: f32 = 280.;
const SIDEBAR_MIN_WIDTH: f32 = 200.;
const SIDEBAR_MAX_WIDTH: f32 = 440.;

/// `length`, laid out for a rem of `from_rem`, at a rem of `to_rem`: a
/// width the user dragged keeps its proportion to the text when the UI
/// scale changes.
fn rescale_length(length: Pixels, from_rem: Pixels, to_rem: Pixels) -> Pixels {
    if from_rem <= px(0.) {
        return length;
    }
    length * (to_rem / from_rem)
}

/// Opens the main window, or focuses it if it is already open.
pub fn open_or_focus_main_window(cx: &mut App) {
    let options = centered_window_options(1080., 720., MIN_SIZE, cx);
    open_in_slot(WindowSlot::Main, options, cx, |window, cx| {
        cx.new(|cx| MainWindow::new(window, cx))
    });
}

/// A move through the sidebar's note list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Previous,
    Next,
}

/// The index one `step` away from `current` in `items`, stopping at either
/// end. Without a current item, or with one the list does not show (e.g.
/// filtered out by a search), the move enters the list from the near end.
/// `None` for an empty list.
fn adjacent_index<T: PartialEq>(items: &[T], current: Option<&T>, step: Step) -> Option<usize> {
    let last = items.len().checked_sub(1)?;
    let position = current.and_then(|current| items.iter().position(|item| item == current));
    Some(match (position, step) {
        (None, Step::Next) => 0,
        (None, Step::Previous) => last,
        (Some(ix), Step::Next) => (ix + 1).min(last),
        (Some(ix), Step::Previous) => ix.saturating_sub(1),
    })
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
    note_list: NoteList,
    toast: Option<Toast>,
    toast_task: Option<Task<()>>,
    /// Panel sizes of the sidebar/workspace split.
    layout: Entity<ResizableState>,
    /// The rem size the sidebar width was last laid out at; when the UI
    /// scale changes the rem, the width is rescaled with it.
    layout_rem: Pixels,
    sidebar_visible: bool,
    /// Scrolls the note list to a row selected from the keyboard.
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
        let (active, search_query) = {
            let state = app.read(cx);
            (state.active_note_id(), state.search_query().to_owned())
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
            cx.subscribe_in(&search, window, |this, input, event, _, cx| {
                if matches!(event, InputEvent::Change) {
                    let query = input.read(cx).value();
                    this.search_synced = query.to_string();
                    this.app
                        .update(cx, |state, cx| state.set_search_query(&query, cx));
                }
            }),
            cx.subscribe_in(&title_input, window, Self::on_title_event),
            // A title still being typed must survive closing the window and
            // quitting, neither of which blurs the field first.
            cx.on_release(|this, cx| this.commit_title(cx)),
            cx.on_app_quit(|this, cx| {
                this.commit_title(cx);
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

        // Unsaved text is also flushed when the pane is released; doing it
        // here keeps the save inside the window's lifetime.
        let editor_for_close = editor.downgrade();
        window.on_window_should_close(cx, move |_, cx| {
            editor_for_close
                .update(cx, |editor, cx| editor.flush(cx))
                .ok();
            true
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
            note_list: NoteList::new(),
            toast: None,
            toast_task: None,
            layout: cx.new(|_| ResizableState::default()),
            layout_rem: cx.theme().font_size,
            sidebar_visible: true,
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
            let has_errors = notices.iter().any(|(_, is_error)| *is_error);
            let messages: Vec<SharedString> =
                notices.into_iter().map(|(message, _)| message).collect();
            this.show_toast(messages.join("\n").into(), has_errors, cx);
        }
        this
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
                if self
                    .editor
                    .update(cx, |editor, cx| editor.go_to_first_mark(cx))
                {
                    self.split.follow_cursor();
                }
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
            AppEvent::Toast { message, is_error } => {
                self.show_toast(message.clone(), *is_error, cx);
            }
            AppEvent::RequestLinkPicker(id) => {
                self.open_palette(PaletteContent::LinksOf(*id), window, cx);
            }
            AppEvent::FlushEditors
            | AppEvent::LibraryReplaced
            | AppEvent::RequestOpenTile(_)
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

    /// Marks in the editor what the notes are searched for. The preview does it by itself.
    fn sync_marks(&self, cx: &mut Context<Self>) {
        let words = SearchQuery::parse(self.app.read(cx).search_query()).terms();
        self.editor
            .update(cx, |editor, cx| editor.mark_words(words, cx));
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

    fn on_toggle_pin(&mut self, _: &TogglePinNote, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.active_id(cx) {
            self.app
                .update(cx, |state, cx| state.toggle_note_pinned(id, cx));
        }
    }

    fn on_open_as_tile(&mut self, _: &OpenAsTile, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.active_id(cx) {
            self.editor.update(cx, |editor, cx| editor.flush(cx));
            note_actions::toggle_tile(id, cx);
        }
    }

    fn on_delete(&mut self, _: &DeleteActiveNote, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.active_id(cx) {
            note_actions::confirm_delete_note(id, window, cx);
        }
    }

    fn on_import(&mut self, _: &ImportMarkdown, window: &mut Window, cx: &mut Context<Self>) {
        note_actions::import_markdown(window, cx);
    }

    fn on_export(&mut self, _: &ExportMarkdown, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.active_id(cx) {
            // `export_note` saves every editor first.
            note_actions::export_note(id, window, cx);
        }
    }

    /// Finds something in the note that somebody is reading, and if they are doing that
    /// already, in all notes. The editor has the same key for the same.
    fn on_focus_search(&mut self, _: &FocusSearch, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_reading(window, cx) && !self.preview.read(cx).is_finding(window, cx) {
            self.preview
                .update(cx, |preview, cx| preview.open_find(window, cx));
            return;
        }
        self.sidebar_visible = true;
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

    fn on_close(&mut self, _: &CloseWindow, window: &mut Window, cx: &mut Context<Self>) {
        // What the close button does; the window-closed hook in
        // `crate::commands` then quits or stays in the tray (`close_to_tray`).
        self.editor.update(cx, |editor, cx| editor.flush(cx));
        window.remove_window();
    }

    fn on_copy(&mut self, _: &CopyMarkdown, _: &mut Window, cx: &mut Context<Self>) {
        if self.active_id(cx).is_some() {
            self.copy_active_markdown(cx);
        }
    }

    fn on_toggle_sidebar(
        &mut self,
        _: &ToggleSidebar,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sidebar_visible.toggle();
        // Focus must not vanish with the search field, or the window would
        // stop receiving its shortcuts.
        if !self.sidebar_visible && self.search.read(cx).focus_handle(cx).is_focused(window) {
            window.focus(&self.focus_handle, cx);
        }
        cx.notify();
    }

    fn on_select_previous(
        &mut self,
        _: &SelectPreviousNote,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_adjacent(Step::Previous, cx);
    }

    fn on_select_next(&mut self, _: &SelectNextNote, _: &mut Window, cx: &mut Context<Self>) {
        self.select_adjacent(Step::Next, cx);
    }

    fn select_adjacent(&mut self, step: Step, cx: &mut Context<Self>) {
        let state = self.app.read(cx);
        let ids = state.visible_note_ids().to_vec();
        let current = state.active_note_id();
        let Some(ix) = adjacent_index(&ids, current.as_ref(), step) else {
            return;
        };
        self.note_list.scroll_to(ix);
        if current != Some(ids[ix]) {
            let id = ids[ix];
            self.app
                .update(cx, |state, cx| state.set_active_note(Some(id), cx));
            self.show_active_note(cx);
        }
        cx.notify();
    }

    fn on_set_color(&mut self, action: &SetNoteColor, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.active_id(cx) {
            self.app
                .update(cx, |state, cx| state.set_note_color(id, action.0, cx));
        }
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
        match *event {
            CommandPaletteEvent::Dismiss => {
                self.close_palette(true, window, cx);
            }
            CommandPaletteEvent::SelectNote(id) => {
                if let Some(PaletteContent::LinksOf(source)) = content {
                    self.close_palette(true, window, cx);
                    toggle_link(source, id, true, cx);
                    return;
                }
                if content == Some(PaletteContent::BoardNotes) {
                    self.close_palette(true, window, cx);
                    self.add_to_board(id, cx);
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
        command: PaletteCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match command {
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
            .child(self.render_note_header(&note, window, cx))
            .child(div().flex_1().min_h_0().child(content))
            .into_any_element()
    }
}

impl MainWindow {
    /// Keeps the sidebar width in proportion when the UI scale changes the
    /// rem. The panel group only clamps a dragged width into its (scaled)
    /// range, so it is resized here, after this frame has laid out and
    /// recorded the new range.
    fn rescale_layout(&mut self, rem: Pixels, window: &mut Window, cx: &mut Context<Self>) {
        // Defer the rescale until the sidebar is visible again; hidden panels
        // report size 0 and ignore `resize_panel`.
        if rem == self.layout_rem || !self.sidebar_visible {
            return;
        }
        let from_rem = std::mem::replace(&mut self.layout_rem, rem);
        let layout = self.layout.clone();
        window.defer(cx, move |window, cx| {
            layout.update(cx, |layout, cx| {
                // Read after `sync_panel_visibility` has run for this frame.
                let Some(&width) = layout.sizes().first().filter(|w| **w > px(0.)) else {
                    return;
                };
                layout.resize_panel(0, rescale_length(width, from_rem, rem), window, cx);
            });
        });
    }
}

impl Render for MainWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let rem = theme.font_size;
        self.rescale_layout(rem, window, cx);
        let sidebar_px = |px_at_100: f32| ui_rems(px_at_100).to_pixels(rem);
        let title_bar = self.render_title_bar(cx);
        let sidebar = self.render_sidebar(cx);
        let workspace = self.render_workspace(window, cx);
        let status_bar = self.render_status_bar(cx);
        v_flex()
            .relative()
            .key_context(MAIN_CONTEXT)
            .track_focus(&self.focus_handle)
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
                                .visible(self.sidebar_visible)
                                .size(sidebar_px(SIDEBAR_WIDTH))
                                .size_range(
                                    sidebar_px(SIDEBAR_MIN_WIDTH)..sidebar_px(SIDEBAR_MAX_WIDTH),
                                )
                                .child(
                                    div()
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
            .children(self.palette.as_ref().map(PaletteOverlay::element))
    }
}

#[cfg(test)]
mod tests {

    use gpui_kit::component::WindowExt as _;
    use gpui_kit::{AnyWindowHandle, TestAppContext};

    use super::*;
    use crate::test_app::{TestApp, act_and_type, bounds, click, close, view};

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

    #[test]
    fn sidebar_width_keeps_its_proportion_across_ui_scales() {
        // 280 px at 100 % (rem 16) is 420 px at 150 % (rem 24) and back.
        assert_eq!(rescale_length(px(280.), px(16.), px(24.)), px(420.));
        assert_eq!(rescale_length(px(420.), px(24.), px(16.)), px(280.));
        assert_eq!(rescale_length(px(300.), px(16.), px(16.)), px(300.));
        // A rem that was never laid out leaves the width alone.
        assert_eq!(rescale_length(px(300.), px(0.), px(16.)), px(300.));
    }

    #[test]
    fn adjacent_index_moves_one_row_and_stops_at_the_ends() {
        let rows = [10, 20, 30];
        assert_eq!(adjacent_index(&rows, Some(&20), Step::Next), Some(2));
        assert_eq!(adjacent_index(&rows, Some(&20), Step::Previous), Some(0));
        // No wrap-around.
        assert_eq!(adjacent_index(&rows, Some(&30), Step::Next), Some(2));
        assert_eq!(adjacent_index(&rows, Some(&10), Step::Previous), Some(0));
    }

    #[test]
    fn adjacent_index_enters_the_list_from_the_near_end() {
        let rows = [10, 20, 30];
        assert_eq!(adjacent_index(&rows, None, Step::Next), Some(0));
        assert_eq!(adjacent_index(&rows, None, Step::Previous), Some(2));
        // The active note is hidden by a search or category filter.
        assert_eq!(adjacent_index(&rows, Some(&99), Step::Next), Some(0));
        assert_eq!(adjacent_index(&rows, Some(&99), Step::Previous), Some(2));
        assert_eq!(adjacent_index(&[7], Some(&7), Step::Next), Some(0));
        assert_eq!(adjacent_index::<i32>(&[], None, Step::Next), None);
        assert_eq!(adjacent_index(&[], Some(&1), Step::Previous), None);
    }
}
