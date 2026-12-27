//! Floating command palette and quick switcher (`Ctrl/Cmd+J`).
//!
//! Typing searches both notes, by their names and by what they say, and built-in commands;
//! see [`matching`]. A leading `>` narrows the list to commands only ([`commands`]).
//!
//! With [`PaletteContent::LinksOf`], it is the way to link a note with any other one
//! instead: it offers nothing but notes, and checks those that are linked already. With
//! [`PaletteContent::JoinTile`], it is the way to put a note into the window of another,
//! and with [`PaletteContent::BoardNotes`] onto the board.
//!
//! The palette is rendered as a modal overlay inside the main window or a tile
//! ([`PaletteOverlay`]) and reports choices back via [`CommandPaletteEvent`] so it
//! never depends on other windows or pane internals.

mod commands;
mod matching;

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use floret_core::i18n::TextKey;
use floret_core::model::NoteId;
use floret_core::search::SearchQuery;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Empty, Entity, EventEmitter, FocusHandle, Focusable,
    Hsla, InteractiveElement as _, IntoElement, KeyDownEvent, ListSizingBehavior, MouseButton,
    ParentElement as _, Pixels, Render, ScrollStrategy, SharedString, Size,
    StatefulInteractiveElement as _, Styled as _, Subscription, UniformListScrollHandle, Window,
    div, hsla, size, transparent_black, uniform_list,
};

pub use self::commands::PaletteCommand;
use self::commands::{CommandEntry, all_commands};
use self::matching::{MatchRef, NoteEntry, filter_entries, item_id, note_query, reselect};
use crate::assets::Lucide;
use crate::keymap::keys_of;
use crate::state::{AppEvent, AppState, FloretAppGlobal};
use crate::text::{AppText, tr, tr_app};
use crate::theme::{note_palette_for, ui_rems};
use crate::views::row_text::RowText;
use crate::views::step_around;
use crate::views::widgets::{color_dot, key_cap, keystroke_caps};

/// A window smaller than this at 100 % UI scale, such as most tiles, gets the palette
/// without its margins and hints.
const ROOMY: Size<f32> = Size {
    width: 440.,
    height: 420.,
};
/// How high a row is at 100 % UI scale, with the space below it, and how high all of them
/// get before they scroll.
const ROW_HEIGHT: f32 = 48.;
const MAX_LIST_HEIGHT: f32 = 336.;

/// What a palette offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteContent {
    /// Every note, to go there, and the commands.
    NotesAndCommands,
    /// The notes that this one can be linked to. Those it is linked to are checked.
    LinksOf(NoteId),
    /// The notes that can come into the window of the tile of this one. Those with a tile
    /// on the desktop come first.
    JoinTile(NoteId),
    /// All notes, to put them onto the board. Those that are there already are checked, and
    /// come last. They are offered all the same, to find them there.
    BoardNotes,
}

impl PaletteContent {
    fn placeholder(self) -> AppText {
        match self {
            Self::NotesAndCommands => AppText::CommandPalettePlaceholder,
            Self::LinksOf(_) => AppText::LinkPickerPlaceholder,
            Self::JoinTile(_) => AppText::JoinPickerPlaceholder,
            Self::BoardNotes => AppText::BoardPickerPlaceholder,
        }
    }

    /// What Enter does.
    fn choose_hint(self) -> AppText {
        match self {
            Self::NotesAndCommands => AppText::PaletteHintSelect,
            Self::LinksOf(_) => AppText::PaletteHintLink,
            Self::JoinTile(_) => AppText::PaletteHintJoin,
            Self::BoardNotes => AppText::PaletteHintAddToBoard,
        }
    }

    fn has_commands(self) -> bool {
        self == Self::NotesAndCommands
    }

    fn commands(self, state: &AppState) -> Vec<CommandEntry> {
        if self.has_commands() {
            all_commands(state)
        } else {
            Vec::new()
        }
    }

    /// The notes that are offered, in the order of the sidebar but for those that come first.
    fn notes(self, state: &AppState) -> Vec<NoteEntry> {
        let untitled = state.locale().tr(TextKey::Untitled);
        let is_offered = |id: NoteId| match self {
            Self::NotesAndCommands | Self::BoardNotes => true,
            Self::LinksOf(source) => id != source,
            Self::JoinTile(host) => !state.tile_members(host).contains(&id),
        };
        let on_board: HashSet<NoteId> = state
            .board()
            .filter(|_| self == Self::BoardNotes)
            .map_or_default(|board| board.cards().iter().map(|card| card.note).collect());
        let is_checked = |id: NoteId| match self {
            Self::LinksOf(source) => state.links_to(source, id),
            Self::BoardNotes => on_board.contains(&id),
            Self::NotesAndCommands | Self::JoinTile(_) => false,
        };
        let comes_first = |entry: &NoteEntry| match self {
            Self::JoinTile(_) => state.windows.tile_windows.contains_key(&entry.id),
            Self::NotesAndCommands | Self::LinksOf(_) => entry.is_checked,
            Self::BoardNotes => !entry.is_checked,
        };
        let notes = state.notes().iter().filter(|note| is_offered(note.id));
        let mut entries: Vec<_> = notes
            .map(|note| {
                // Reading it out of thousands of notes would take a while.
                let title = state.digest(note.id).map(|digest| digest.title.clone());
                NoteEntry {
                    id: note.id,
                    is_checked: is_checked(note.id),
                    title: title
                        .filter(|title| !title.is_empty())
                        .map_or_else(|| untitled.into(), SharedString::from),
                    category: note.category.clone().into(),
                }
            })
            .collect();
        entries.sort_by_key(|entry| !comes_first(entry));
        entries
    }
}

/// Events emitted by [`CommandPalette`] for its host window to handle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandPaletteEvent {
    /// Do with this note what the [`PaletteContent`] is for, and close the palette.
    SelectNote(NoteId),
    /// Execute a built-in command and close the palette.
    RunCommand(PaletteCommand),
    /// Dismiss the palette without running an action.
    Dismiss,
}

/// A palette over a window. The view of the window keeps it as long as it is open.
pub struct PaletteOverlay {
    palette: Entity<CommandPalette>,
    /// What had the focus before.
    return_focus: Option<FocusHandle>,
    _events: Subscription,
}

impl PaletteOverlay {
    /// Opens a palette that tells `on_event` what the user chose.
    pub fn open<V: 'static>(
        content: PaletteContent,
        window: &mut Window,
        cx: &mut Context<V>,
        on_event: fn(&mut V, &CommandPaletteEvent, &mut Window, &mut Context<V>),
    ) -> Self {
        let return_focus = window.focused(cx);
        let palette = cx.new(|cx| CommandPalette::new(content, window, cx));
        let events = cx.subscribe_in(&palette, window, move |view, _, event, window, cx| {
            on_event(view, event, window, cx);
        });
        Self {
            palette,
            return_focus,
            _events: events,
        }
    }

    pub fn content(&self, cx: &App) -> PaletteContent {
        self.palette.read(cx).content
    }

    /// Gives the focus back to what had it, or else to `fallback`. To be called when the
    /// palette closes, unless the focus goes somewhere else.
    pub fn return_focus(self, fallback: &FocusHandle, window: &mut Window, cx: &mut App) {
        let target = self.return_focus.unwrap_or_else(|| fallback.clone());
        window.focus(&target, cx);
    }

    /// Covers the window.
    pub fn element(&self) -> impl IntoElement + use<> {
        div().absolute().inset_0().child(self.palette.clone())
    }
}

/// Modal command palette / quick switcher overlay.
pub struct CommandPalette {
    app: Entity<AppState>,
    content: PaletteContent,
    input: Entity<InputState>,
    scroll: UniformListScrollHandle,
    notes: Vec<NoteEntry>,
    commands: Vec<CommandEntry>,
    matches: Vec<MatchRef>,
    selected: usize,
    /// What the notes are searched for.
    words: Vec<String>,
    /// What the rows of notes say, of those that have been in sight.
    texts: HashMap<NoteId, RowText>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<CommandPaletteEvent> for CommandPalette {}

impl Focusable for CommandPalette {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }
}

impl CommandPalette {
    pub fn new(content: PaletteContent, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let app = FloretAppGlobal::state(cx);
        let placeholder = tr_app(cx, content.placeholder());
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        input.update(cx, |input, cx| input.focus(window, cx));

        let subscriptions = vec![
            cx.subscribe_in(&input, window, |this, _, event, _, cx| {
                if matches!(event, InputEvent::Change) {
                    // It starts at the best match.
                    this.selected = 0;
                    this.find(cx);
                    this.scroll_to_selected();
                    cx.notify();
                }
            }),
            cx.subscribe_in(
                &app,
                window,
                move |this, _, event, window, cx| match event {
                    // The active note decides which commands exist and how they read.
                    AppEvent::NotesChanged
                    | AppEvent::LibraryReplaced
                    | AppEvent::ActiveNoteChanged(_) => this.refresh_catalog(cx),
                    AppEvent::ConfigChanged => {
                        let placeholder = tr_app(cx, content.placeholder());
                        this.input.update(cx, |input, cx| {
                            input.set_placeholder(placeholder, window, cx);
                        });
                        this.refresh_catalog(cx);
                    }
                    _ => {}
                },
            ),
        ];

        let state = app.read(cx);
        let mut palette = Self {
            notes: content.notes(state),
            commands: content.commands(state),
            app,
            content,
            input,
            scroll: UniformListScrollHandle::new(),
            matches: Vec::new(),
            selected: 0,
            words: Vec::new(),
            texts: HashMap::new(),
            _subscriptions: subscriptions,
        };
        palette.find(cx);
        palette
    }

    /// Works out what matches the text in the field.
    fn find(&mut self, cx: &App) {
        let state = self.app.read(cx);
        let query = self.input.read(cx).value();
        self.matches = filter_entries(&query, &self.notes, &self.commands, |query| {
            state.find_notes(query)
        });
        self.words = SearchQuery::parse(note_query(&query, self.content.has_commands())).terms();
        self.texts.clear();
    }

    /// Follows the notes, without letting go of what is selected.
    fn refresh_catalog(&mut self, cx: &mut Context<Self>) {
        let selected = self
            .matches
            .get(self.selected)
            .map(|&entry| item_id(entry, &self.notes, &self.commands));
        let state = self.app.read(cx);
        self.notes = self.content.notes(state);
        self.commands = self.content.commands(state);
        self.find(cx);
        let index = reselect(
            &self.matches,
            &self.notes,
            &self.commands,
            selected,
            self.selected,
        );
        if index != self.selected {
            self.selected = index;
            self.scroll_to_selected();
        }
        cx.notify();
    }

    fn scroll_to_selected(&self) {
        self.scroll
            .scroll_to_item(self.selected, ScrollStrategy::Nearest);
    }

    /// The first row follows the last.
    fn move_selection(&mut self, rows: isize, cx: &mut Context<Self>) {
        if !self.matches.is_empty() {
            self.selected = step_around(self.selected, rows, self.matches.len());
            self.scroll_to_selected();
            cx.notify();
        }
    }

    fn execute_at(&self, index: usize, cx: &mut Context<Self>) {
        cx.emit(match self.matches.get(index) {
            Some(MatchRef::Note(note)) => CommandPaletteEvent::SelectNote(self.notes[*note].id),
            Some(MatchRef::Command(command)) => {
                CommandPaletteEvent::RunCommand(self.commands[*command].command.clone())
            }
            None => return,
        });
    }

    fn dismiss(cx: &mut Context<Self>) {
        cx.emit(CommandPaletteEvent::Dismiss);
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if keystroke.modifiers.modified() {
            return;
        }
        match keystroke.key.as_str() {
            "escape" => Self::dismiss(cx),
            "up" => self.move_selection(-1, cx),
            "down" => self.move_selection(1, cx),
            "enter" => self.execute_at(self.selected, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    // ----- Rendering -----------------------------------------------------------

    fn render_row(&mut self, index: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let row = match *self.matches.get(index)? {
            MatchRef::Note(note) => self.note_row(note, cx)?,
            MatchRef::Command(command) => self.command_row(command, index == self.selected, cx),
        };
        Some(self.render_frame(index, row, cx))
    }

    /// `None` for a note that has just gone.
    fn note_row(&mut self, index: usize, cx: &App) -> Option<Row> {
        let entry = &self.notes[index];
        let note = self.app.read(cx).note(entry.id)?;
        let text = self.texts.entry(entry.id).or_default();
        text.read(note, tr(cx, TextKey::Untitled), &self.words);
        let excerpt = text.marked_excerpt(cx);
        let category = match (entry.category.is_empty(), &excerpt) {
            (false, _) => Some(entry.category.clone()),
            (true, None) => Some(tr(cx, TextKey::Uncategorized).into()),
            (true, Some(_)) => None,
        };
        let is_both = category.is_some() && excerpt.is_some();
        let details = h_flex()
            .gap_1()
            .children(category.map(|category| {
                // The text is what tells notes of one category apart.
                div()
                    .min_w_0()
                    .when(is_both, |this| this.max_w(ui_rems(160.)).flex_none())
                    .truncate()
                    .child(category)
            }))
            .when(is_both, |this| this.child("·"))
            .children(excerpt.map(|excerpt| div().flex_1().min_w_0().truncate().child(excerpt)));
        let theme = cx.theme();
        Some(Row {
            accent: note_palette_for(note.color, cx).dot,
            symbol: color_dot(note.color, ui_rems(9.), cx).into_any_element(),
            title: text.marked_title(cx).into_any_element(),
            details: details.into_any_element(),
            badges: h_flex()
                .gap_2()
                .when(note.pinned, |this| {
                    let icon = Icon::new(Lucide::Pin).xsmall();
                    this.child(icon.text_color(theme.muted_foreground))
                })
                .when(entry.is_checked, |this| {
                    this.child(Icon::new(Lucide::Check).xsmall().text_color(theme.link))
                })
                .into_any_element(),
        })
    }

    fn command_row(&self, index: usize, is_selected: bool, cx: &App) -> Row {
        let entry = &self.commands[index];
        let theme = cx.theme();
        let color = if is_selected {
            theme.foreground
        } else {
            theme.muted_foreground
        };
        let key = entry
            .shortcut
            .and_then(|shortcut| keys_of(shortcut, cx).first());
        Row {
            // Not `primary`, which is there to be written on.
            accent: theme.link,
            symbol: Icon::new(entry.icon)
                .small()
                .text_color(color)
                .into_any_element(),
            title: entry.title.clone().into_any_element(),
            details: tr_app(cx, AppText::PaletteKindCommand).into_any_element(),
            badges: h_flex()
                .gap_2()
                .when(entry.is_active, |this| {
                    this.child(Icon::new(Lucide::Check).xsmall().text_color(theme.link))
                })
                .children(key.map(|key| keystroke_caps(&key.keystroke, cx)))
                .into_any_element(),
        }
    }

    fn render_frame(&self, index: usize, row: Row, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let is_selected = index == self.selected;
        let frame = h_flex()
            .id(("palette-row", index))
            .debug_selector(move || format!("palette-row-{index}"))
            .size_full()
            .px_2()
            .gap_2()
            .items_center()
            .rounded(theme.radius)
            .cursor_pointer()
            .border_l_2()
            .border_color(if is_selected {
                row.accent
            } else {
                transparent_black()
            })
            .when(is_selected, |this| this.bg(theme.list_active))
            .hover(|this| this.bg(theme.list_hover))
            .child(
                h_flex()
                    .flex_none()
                    .w(ui_rems(18.))
                    .items_center()
                    .justify_center()
                    .child(row.symbol),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().text_sm().font_medium().child(row.title))
                    .child(
                        div()
                            .truncate()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(row.details),
                    ),
            )
            .child(div().flex_none().child(row.badges))
            .on_click(cx.listener(move |this, _, _, cx| this.execute_at(index, cx)));
        div()
            .w_full()
            .h(ui_rems(ROW_HEIGHT))
            .px_1()
            .pb_0p5()
            .child(frame)
            .into_any_element()
    }

    /// The matches. Only those in sight are built, however many there are.
    fn render_matches(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.matches.is_empty() {
            return div()
                .flex_none()
                .py_8()
                .px_4()
                .flex()
                .items_center()
                .justify_center()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(if self.content.has_commands() {
                    tr_app(cx, AppText::CommandPaletteNoResults)
                } else {
                    tr(cx, TextKey::NoSearchResults)
                })
                .into_any_element();
        }
        let rows = uniform_list(
            "command-palette-list",
            self.matches.len(),
            cx.processor(|this, rows: Range<usize>, _, cx| {
                let row = |index| {
                    let row = this.render_row(index, cx);
                    row.unwrap_or_else(|| Empty.into_any_element())
                };
                rows.map(row).collect()
            }),
        );
        v_flex()
            .relative()
            .flex_initial()
            .min_h_0()
            .w_full()
            .max_h(ui_rems(MAX_LIST_HEIGHT))
            .py_1()
            .child(
                rows.with_sizing_behavior(ListSizingBehavior::Infer)
                    .track_scroll(&self.scroll)
                    .flex_initial()
                    .min_h_0()
                    .w_full(),
            )
            .vertical_scrollbar(&self.scroll)
            .into_any_element()
    }

    fn render_footer(&self, cx: &App) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let hint = |key: &'static str, text: &'static str| {
            h_flex()
                .gap_1()
                .items_center()
                .child(key_cap(key, cx))
                .child(text)
        };
        h_flex()
            .flex_none()
            .px_3()
            .py_1p5()
            .gap_3()
            .items_center()
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.secondary)
            .text_xs()
            .text_color(theme.muted_foreground)
            .child(hint("↑↓", tr_app(cx, AppText::PaletteHintNavigate)))
            .child(hint("↵", tr_app(cx, self.content.choose_hint())))
            .child(hint("Esc", tr(cx, TextKey::Close)))
            .when(self.content.has_commands(), |this| {
                this.child(div().flex_1())
                    .child(hint(">", tr_app(cx, AppText::PaletteHintCommands)))
            })
    }
}

/// What makes one row different from the others.
struct Row {
    /// At the edge of the row while it is selected.
    accent: Hsla,
    symbol: AnyElement,
    title: AnyElement,
    details: AnyElement,
    badges: AnyElement,
}

impl Render for CommandPalette {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_roomy = has_room(window.viewport_size(), window.rem_size());
        let matches = self.render_matches(cx);
        let footer = is_roomy.then(|| self.render_footer(cx));
        let theme = cx.theme();
        let backdrop = hsla(0., 0., 0., if theme.is_dark() { 0.45 } else { 0.22 });
        v_flex()
            .id("command-palette-overlay")
            .relative()
            .size_full()
            .items_center()
            .when_else(
                is_roomy,
                |this| this.pt(ui_rems(56.)).pb_6().px_4(),
                |this| this.p_1(),
            )
            .capture_key_down(cx.listener(Self::on_key_down))
            .child(
                div()
                    .id("command-palette-backdrop")
                    .absolute()
                    .inset_0()
                    .bg(backdrop)
                    .occlude()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_, _, _, cx| Self::dismiss(cx)),
                    ),
            )
            .child(
                v_flex()
                    .id("command-palette-card")
                    .debug_selector(|| "palette".into())
                    .relative()
                    .flex_initial()
                    .w(ui_rems(520.))
                    .max_w_full()
                    .max_h(ui_rems(420.))
                    .min_h_0()
                    .overflow_hidden()
                    .rounded(theme.radius_lg)
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.popover)
                    .text_color(theme.popover_foreground)
                    .shadow_xl()
                    .occlude()
                    .child(
                        div()
                            .flex_none()
                            .px_3()
                            .py_2()
                            .border_b_1()
                            .border_color(theme.border)
                            .child(
                                Input::new(&self.input)
                                    .appearance(false)
                                    .bordered(false)
                                    .cleanable(true)
                                    .prefix(
                                        Icon::new(Lucide::Search)
                                            .small()
                                            .text_color(theme.muted_foreground),
                                    ),
                            ),
                    )
                    .child(matches)
                    .children(footer),
            )
    }
}

/// Whether a window of this size has room for more than the palette itself; see
/// [`ROOMY`].
fn has_room(window: Size<Pixels>, rem: Pixels) -> bool {
    let needed = size(ui_rems(ROOMY.width), ui_rems(ROOMY.height));
    window.width >= needed.width.to_pixels(rem) && window.height >= needed.height.to_pixels(rem)
}

#[cfg(test)]
mod tests {
    use floret_core::model::NoteColor;
    use gpui_kit::{AnyWindowHandle, TestAppContext, px};

    use crate::actions::OpenCommandPalette;
    use crate::test_app::{TestApp, act_and_type, bounds, click, press};

    fn keys(window: AnyWindowHandle, keys: &[&str], cx: &mut TestAppContext) {
        for key in keys {
            press(window, key, cx);
            cx.run_until_parked();
        }
    }

    #[gpui_kit::test]
    fn it_finds_what_a_note_says_far_below_its_title(cx: &mut TestAppContext) {
        let far = format!("# Shopping\n\n{}\n\nneedle", "hay ".repeat(400));
        let app = TestApp::start(&["# Other", &far, "# Last"], cx);
        let window = app.open_main(cx);
        act_and_type(window, OpenCommandPalette, "needle", cx);
        keys(window, &["enter"], cx);
        assert_eq!(app.active(cx), app.notes[1]);
        assert!(bounds(window, "palette", cx).is_none());
        // What is typed goes on in its text.
        act_and_type(window, OpenCommandPalette, "is:pinned", cx);
        assert!(bounds(window, "palette-row-0", cx).is_none());
    }

    #[gpui_kit::test]
    fn only_the_rows_in_sight_are_built_and_the_keys_scroll(cx: &mut TestAppContext) {
        let bodies: Vec<_> = (0..200).map(|n| format!("note {n}")).collect();
        let bodies: Vec<_> = bodies.iter().map(String::as_str).collect();
        let app = TestApp::start(&bodies, cx);
        let window = app.open_main(cx);
        cx.dispatch_action(window, OpenCommandPalette);
        cx.run_until_parked();
        assert!(bounds(window, "palette-row-0", cx).is_some());
        assert!(bounds(window, "palette-row-20", cx).is_none());
        for _ in 0..20 {
            keys(window, &["down"], cx);
        }
        let row = bounds(window, "palette-row-20", cx).expect("in sight");
        let palette = bounds(window, "palette", cx).expect("drawn");
        assert!(row.bottom() <= palette.bottom());
        assert!(bounds(window, "palette-row-0", cx).is_none());
        // Few rows take little room.
        cx.simulate_input(window, "199");
        cx.run_until_parked();
        let row = bounds(window, "palette-row-0", cx).expect("drawn");
        let palette_now = bounds(window, "palette", cx).expect("drawn");
        assert!(palette_now.size.height < palette.size.height - row.size.height * 3.);
        assert!(row.size.height > px(30.));
        click(window, row.center(), cx);
        cx.run_until_parked();
        assert_eq!(app.active(cx), app.notes[199]);
    }

    #[gpui_kit::test]
    fn a_note_can_be_colored_filed_and_deleted(cx: &mut TestAppContext) {
        let app = TestApp::start(&["one", "two"], cx);
        app.state.update(cx, |state, cx| {
            state.create_category("Work", cx).expect("a new category");
        });
        let window = app.open_main(cx);
        act_and_type(window, OpenCommandPalette, ">note color: pink", cx);
        keys(window, &["enter"], cx);
        act_and_type(window, OpenCommandPalette, ">move to work", cx);
        keys(window, &["enter"], cx);
        let note = app.on_disk(app.notes[1]);
        assert_eq!((note.color, &*note.category), (NoteColor::Pink, "Work"));

        act_and_type(window, OpenCommandPalette, ">delete note", cx);
        keys(window, &["enter", "enter"], cx);
        assert_eq!(app.active(cx), app.notes[0]);
        assert_eq!(app.state.read_with(cx, |state, _| state.notes().len()), 1);
    }
}
