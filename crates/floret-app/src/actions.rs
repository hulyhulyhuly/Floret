//! Application actions, their key contexts and the in-app shortcut table.
//!
//! [`SHORTCUTS`] lists the commands that a key can run in Floret's windows, and
//! the keys that they have by default. The user can choose others in the settings;
//! [`crate::keymap`] binds what comes out, and whatever Floret shows about keys
//! is read from there, so it can never drift from what is bound.
//!
//! The keys use GPUI's `secondary-` modifier (⌘ on macOS, Ctrl elsewhere) so
//! one table serves every platform. Each row is scoped by a [`Scope`], i.e. a
//! key context:
//!
//! - no context: app-wide commands that make sense from any Floret window
//!   (handled by the global fallbacks in [`crate::commands`]);
//! - [`MAIN_CONTEXT`]: the main window's root, commands about its active note;
//! - [`TILE_CONTEXT`]: a desktop tile's root. [`TILE_VIEW_CONTEXT`] is added
//!   on the same element while the tile is *not* edited in place, so plain
//!   keys such as `e` only act when no text field has focus;
//! - [`QUICK_NOTE_CONTEXT`]: a quick-note window's root;
//! - [`BOARD_CONTEXT`]: the board in the main window. No text field is in there, so plain
//!   keys act on what is selected;
//! - [`EDITOR_CONTEXT`]: a [`crate::views::editor::NoteEditorPane`] wherever
//!   it is hosted (main window, tiles, quick notes).
//!
//! GPUI tries the deepest matching context first. gpui-component's `Input`
//! sits below the editor, so text editing, find-in-note (`secondary-f`),
//! undo/redo and selection keys always win while a text field has focus;
//! only keys `Input` passes on (`escape` with nothing to dismiss,
//! `secondary-enter`) reach the host contexts. Bindings *without* a context
//! count as the deepest of all, so app-wide keys must not be reused anywhere.
//! [`Scope::overlaps`] has these rules for the keys that users choose, and the tests
//! at the bottom hold the default keys to them on every desktop OS.

use floret_core::boards::CardSide;
use floret_core::i18n::{Locale, TextKey};
use floret_core::markdown::FormatAction;
use floret_core::model::NoteColor;
use gpui_kit::{Action, App};

use crate::text::{AppText, active_locale, tr, tr_app};

gpui_kit::actions!(
    floret,
    [
        /// Create a note in the main window and select it.
        NewNote,
        /// Open a small quick-note window for a new note.
        QuickNote,
        /// Save the note being edited now, skipping the auto-save delay.
        SaveNote,
        SetEditMode,
        SetSplitMode,
        SetPreviewMode,
        TogglePinNote,
        /// Open (or close) the window's note as a desktop tile.
        OpenAsTile,
        /// Move the window's note to the OS trash, after confirming.
        DeleteActiveNote,
        ImportMarkdown,
        ExportMarkdown,
        /// Insert the image on the clipboard into the note being edited.
        PasteImage,
        /// Pick an image file and insert it into the note being edited.
        InsertImage,
        OpenSettings,
        /// Open the settings window on the keyboard shortcuts page.
        OpenShortcutsReference,
        OpenAbout,
        /// Focus the sidebar search field.
        FocusSearch,
        /// Make the whole interface larger by one step (10 %).
        ZoomIn,
        /// Make the whole interface smaller by one step (10 %).
        ZoomOut,
        /// Return the interface to 100 %.
        ZoomReset,
        Quit,
        /// Close the focused window the way its close button does.
        CloseWindow,
        /// Copy the window's note to the clipboard as Markdown.
        CopyMarkdown,
        /// Show the window's note in the main window.
        OpenInMainWindow,
        /// Start editing a tile in place.
        EditInPlace,
        /// Start or finish editing a tile in place.
        ToggleEditInPlace,
        /// Finish editing a tile in place; passes the key on otherwise.
        StopEditing,
        /// Roll a desktop tile up to its header bar, or expand it again.
        ToggleTileShade,
        /// Take back what was done to a tile last: it was moved, resized, linked or put
        /// together with others.
        UndoTileChange,
        RedoTileChange,
        ToggleAlwaysOnTop,
        ToggleAlwaysAtBottom,
        IncreaseTileOpacity,
        DecreaseTileOpacity,
        /// Switch tiles between rendered Markdown and source text.
        ToggleTileMarkdown,
        ToggleSidebar,
        /// Select the note above the active one in the sidebar.
        SelectPreviousNote,
        /// Select the note below the active one in the sidebar.
        SelectNextNote,
        /// Focus the main window's title field.
        FocusTitle,
        /// Open (or close) the command palette / quick switcher.
        OpenCommandPalette,
        /// Choose a note to link the window's note to, or to take the link back.
        LinkToNote,
        /// Put the tiles of the linked notes next to this one.
        GatherLinkedTiles,
        /// Put the tiles of the linked notes into this window, below each other.
        StackLinkedTiles,
        /// Choose a note whose tile is to share the window.
        JoinTile,
        /// Give the tile in front a window of its own again.
        DetachTile,
        /// Show the tiles in the window below each other, or behind tabs.
        ToggleTileLayout,
        /// Turn to the next tile in the window.
        ShowNextTile,
        /// Turn to the previous tile in the window.
        ShowPreviousTile,
        /// Let the tile in front change places with the one before it.
        MoveTileBackward,
        /// Let the tile in front change places with the one after it.
        MoveTileForward,
        /// Close the window and all tiles in it.
        CloseAllTiles,
        /// Show the notes on a board in the main window.
        ShowBoard,
        /// Close the note that is edited next to the board.
        CloseNoteBesideBoard,
        /// Choose notes to put on the board.
        AddNotesToBoard,
        /// Make a note of what is on the clipboard, and put it on the board.
        PasteOnBoard,
        /// Edit the note of the card that is selected, or name the frame or the link.
        OpenSelection,
        /// Take what is selected off the board, or remove the link.
        RemoveSelection,
        SelectAll,
        ClearSelection,
        SelectNextCard,
        SelectPreviousCard,
        /// Put a frame around what is selected.
        FrameSelection,
        UndoBoardChange,
        RedoBoardChange,
        MagnifyBoard,
        ShrinkBoard,
        /// Show the board in its natural size.
        NaturalBoardSize,
        /// Bring the whole board into sight.
        FitBoard,
    ]
);

/// Move what is selected on the board.
#[derive(Clone, Copy, Debug, PartialEq, gpui_kit::Action)]
#[action(namespace = floret, no_json)]
pub struct MoveSelection {
    pub towards: CardSide,
    pub is_far: bool,
}

/// Apply a Markdown formatting command to the editor's selection.
#[derive(Clone, Copy, Debug, PartialEq, gpui_kit::Action)]
#[action(namespace = floret, no_json)]
pub struct ApplyFormat(pub FormatAction);

/// Give the window's note a color.
#[derive(Clone, Copy, Debug, PartialEq, gpui_kit::Action)]
#[action(namespace = floret, no_json)]
pub struct SetNoteColor(pub NoteColor);

/// Key context of the main window's root element.
pub const MAIN_CONTEXT: &str = "FloretMain";
/// Key context of every note editor pane.
pub const EDITOR_CONTEXT: &str = "FloretEditor";
/// Key context of a desktop tile's root element.
pub const TILE_CONTEXT: &str = "FloretTile";
/// Added to [`TILE_CONTEXT`] while the tile shows its note instead of an editor.
pub const TILE_VIEW_CONTEXT: &str = "FloretTileView";
/// Key context of a quick-note window's root element.
pub const QUICK_NOTE_CONTEXT: &str = "FloretQuickNote";
/// Key context of the board in the main window.
pub const BOARD_CONTEXT: &str = "FloretBoard";
/// Key context of the settings window's root element.
pub const SETTINGS_CONTEXT: &str = "FloretSettings";

/// Where a shortcut applies: a key context, or the whole app.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scope {
    App,
    Main,
    Tile,
    TileView,
    QuickNote,
    Editor,
    Board,
    Settings,
}

impl Scope {
    pub const fn context(self) -> Option<&'static str> {
        match self {
            Self::App => None,
            Self::Main => Some(MAIN_CONTEXT),
            Self::Tile => Some(TILE_CONTEXT),
            Self::TileView => Some(TILE_VIEW_CONTEXT),
            Self::QuickNote => Some(QUICK_NOTE_CONTEXT),
            Self::Editor => Some(EDITOR_CONTEXT),
            Self::Board => Some(BOARD_CONTEXT),
            Self::Settings => Some(SETTINGS_CONTEXT),
        }
    }

    /// Whether a key can be pressed in both at once, so that it can only do one thing in them.
    pub const fn overlaps(self, other: Self) -> bool {
        matches!(
            (self, other),
            (Self::App, _)
                | (_, Self::App)
                | (Self::Main, Self::Main | Self::Editor | Self::Board)
                // A tile shows its note in one of two ways, and an editor is only in the other.
                | (Self::Tile, Self::Tile | Self::TileView | Self::Editor)
                | (Self::TileView, Self::TileView | Self::Tile)
                | (Self::QuickNote, Self::QuickNote | Self::Editor)
                | (
                    Self::Editor,
                    Self::Editor | Self::Main | Self::Tile | Self::QuickNote
                )
                // The note that is edited is beside the board, not on it.
                | (Self::Board, Self::Board | Self::Main)
                | (Self::Settings, Self::Settings)
        )
    }

    /// Whether there are text fields, which need the keys that type.
    pub const fn has_text_fields(self) -> bool {
        !matches!(self, Self::TileView | Self::Board)
    }

    pub const fn group(self) -> ShortcutGroup {
        match self {
            Self::App | Self::Settings => ShortcutGroup::Application,
            Self::Main => ShortcutGroup::MainWindow,
            Self::Tile | Self::TileView => ShortcutGroup::Tile,
            Self::QuickNote => ShortcutGroup::QuickNote,
            Self::Editor => ShortcutGroup::Editor,
            Self::Board => ShortcutGroup::Board,
        }
    }
}

/// A heading in the list of shortcuts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShortcutGroup {
    Application,
    MainWindow,
    Tile,
    QuickNote,
    Editor,
    Board,
}

impl ShortcutGroup {
    /// In the order of the list.
    pub const ALL: [Self; 6] = [
        Self::Application,
        Self::MainWindow,
        Self::Tile,
        Self::QuickNote,
        Self::Editor,
        Self::Board,
    ];

    pub fn title(self, cx: &App) -> &'static str {
        match self {
            Self::Application => tr_app(cx, AppText::ShortcutGroupApp),
            Self::MainWindow => tr_app(cx, AppText::ShortcutGroupMain),
            Self::Tile => tr_app(cx, AppText::ShortcutGroupTile),
            Self::QuickNote => tr(cx, TextKey::QuickNote),
            Self::Editor => tr_app(cx, AppText::ShortcutGroupEditor),
            Self::Board => tr_app(cx, AppText::ShortcutGroupBoard),
        }
    }
}

/// What the list of shortcuts calls a command.
#[derive(Clone, Copy, Debug)]
pub enum ShortcutLabel {
    /// A string of the core catalog.
    Core(TextKey),
    /// A string of the app-local catalog.
    Local(AppText),
}

impl ShortcutLabel {
    pub fn get(self, locale: Locale) -> &'static str {
        match self {
            Self::Core(key) => locale.tr(key),
            Self::Local(key) => key.get(locale),
        }
    }

    pub fn text(self, cx: &App) -> &'static str {
        self.get(active_locale(cx))
    }
}

/// One row of [`SHORTCUTS`].
pub struct Shortcut {
    /// Where the command is listed, and where its keys work.
    pub scope: Scope,
    /// Another place where they do.
    also_in: Option<Scope>,
    pub label: ShortcutLabel,
    /// GPUI keystrokes (single strokes). Alternatives for one action, or
    /// with [`Shortcut::series`] one per action of a numbered series. The
    /// first one is what tooltips show.
    pub default_keys: &'static [&'static str],
    /// Builds the action of the key at `index`.
    action: fn(usize) -> Box<dyn Action>,
    /// Key `n` triggers item `n` of a series, and all of them have the same modifiers.
    pub series: bool,
    /// Does nothing unless there are boards; see
    /// [`AppConfig::board_view`](floret_core::config::AppConfig::board_view).
    needs_boards: bool,
}

impl Shortcut {
    const fn new(
        scope: Scope,
        label: ShortcutLabel,
        default_keys: &'static [&'static str],
        action: fn(usize) -> Box<dyn Action>,
    ) -> Self {
        Self {
            scope,
            also_in: None,
            label,
            default_keys,
            action,
            series: false,
            needs_boards: matches!(scope, Scope::Board),
        }
    }

    const fn also_in(mut self, scope: Scope) -> Self {
        self.also_in = Some(scope);
        self
    }

    const fn series(mut self) -> Self {
        self.series = true;
        self
    }

    const fn for_boards(mut self) -> Self {
        self.needs_boards = true;
        self
    }

    /// Whether there is any use for it.
    pub const fn is_available(&self, has_boards: bool) -> bool {
        has_boards || !self.needs_boards
    }

    /// Where its keys work.
    pub fn scopes(&self) -> impl Iterator<Item = Scope> + use<> {
        std::iter::once(self.scope).chain(self.also_in)
    }

    /// Whether a key can only be for one of the two, see [`Scope::overlaps`].
    pub fn overlaps(&self, other: &Self) -> bool {
        self.scopes()
            .any(|scope| other.scopes().any(|other| scope.overlaps(other)))
    }

    /// The action of the key at `index`.
    pub fn action(&self, index: usize) -> Box<dyn Action> {
        (self.action)(index)
    }
}

/// Builds a unit action, for [`Shortcut::action`].
fn unit<A: Action + Default>(_: usize) -> Box<dyn Action> {
    Box::new(A::default())
}

/// One key for each of the first [`NoteColor::PRESETS`], in palette order. There
/// are more of these than digits.
const COLOR_KEYS: &[&str; 10] = &[
    "secondary-alt-1",
    "secondary-alt-2",
    "secondary-alt-3",
    "secondary-alt-4",
    "secondary-alt-5",
    "secondary-alt-6",
    "secondary-alt-7",
    "secondary-alt-8",
    "secondary-alt-9",
    "secondary-alt-0",
];

fn set_color(index: usize) -> Box<dyn Action> {
    Box::new(SetNoteColor(NoteColor::PRESETS[index]))
}

/// The first one is usual on macOS and Linux, and the second one on Windows.
const REDO_KEYS: &[&str; 2] = &["secondary-shift-z", "secondary-y"];

/// The arrow keys, and where they lead.
const ARROW_KEYS: &[&str; 4] = &["up", "right", "down", "left"];
const FAR_ARROW_KEYS: &[&str; 4] = &["shift-up", "shift-right", "shift-down", "shift-left"];
const ARROWS: [CardSide; 4] = [
    CardSide::Top,
    CardSide::Right,
    CardSide::Bottom,
    CardSide::Left,
];

/// Declares [`ShortcutId`] and [`SHORTCUTS`] from one list, so every id
/// indexes its own row.
macro_rules! shortcut_table {
    ($($id:ident => $row:expr,)+) => {
        /// A command that a key can run in Floret's windows; names a row of [`SHORTCUTS`].
        ///
        /// The settings file has the names as they are here. A command that is renamed
        /// would lose the keys that users have chosen for it.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum ShortcutId {
            $($id,)+
        }

        impl ShortcutId {
            pub const ALL: &'static [Self] = &[$(Self::$id,)+];

            /// What the settings file calls it.
            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$id => stringify!($id),)+
                }
            }
        }

        /// Every command that a key can run in Floret's windows, in the order of the list
        /// in the settings.
        pub const SHORTCUTS: &[Shortcut] = &[$($row,)+];
    };
}

use ShortcutLabel::{Core, Local};

// Key choices that are not obvious:
// - Symbols reached with Shift (`*`, `&`, `>`) are bound by the symbol: macOS
//   and Linux report Ctrl+Shift+8 as `ctrl-*` without Shift, so
//   `secondary-shift-8` would never match there.
// - Inline code uses Ctrl+` on every OS: ⌘` cycles windows on macOS.
// - Opacity uses `=`/`-`: `[`/`]` need AltGr on many layouts and
//   `alt-up`/`alt-down` move lines or switch workspaces elsewhere.
shortcut_table! {
    // Application.
    NewNote => Shortcut::new(Scope::App, Core(TextKey::NewNote), &["secondary-n"], unit::<NewNote>),
    QuickNote => Shortcut::new(Scope::App, Core(TextKey::QuickNote), &["secondary-shift-n"], unit::<QuickNote>),
    Settings => Shortcut::new(Scope::App, Core(TextKey::Settings), &["secondary-,"], unit::<OpenSettings>),
    ShortcutsReference => Shortcut::new(Scope::App, Local(AppText::KeyboardShortcuts), &["secondary-/"], unit::<OpenShortcutsReference>),
    About => Shortcut::new(Scope::App, Core(TextKey::SettingsAbout), &["f1"], unit::<OpenAbout>),
    // `=` shares its key with `+`, so both zoom in, with or without
    // Shift (as in browsers and Zed).
    ZoomIn => Shortcut::new(Scope::App, Local(AppText::ZoomIn), &["secondary-=", "secondary-+"], unit::<ZoomIn>),
    ZoomOut => Shortcut::new(Scope::App, Local(AppText::ZoomOut), &["secondary--"], unit::<ZoomOut>),
    ZoomReset => Shortcut::new(Scope::App, Local(AppText::ZoomReset), &["secondary-0"], unit::<ZoomReset>),
    Quit => Shortcut::new(Scope::App, Core(TextKey::TrayQuit), &["secondary-q"], unit::<Quit>),

    // Main window.
    MainCommandPalette => Shortcut::new(Scope::Main, Local(AppText::CommandPalette), &["secondary-j"], unit::<OpenCommandPalette>),
    MainEditMode => Shortcut::new(Scope::Main, Core(TextKey::ModeEdit), &["secondary-1"], unit::<SetEditMode>),
    MainSplitMode => Shortcut::new(Scope::Main, Core(TextKey::ModeSplit), &["secondary-2"], unit::<SetSplitMode>),
    MainPreviewMode => Shortcut::new(Scope::Main, Core(TextKey::ModePreview), &["secondary-3"], unit::<SetPreviewMode>),
    MainBoard => Shortcut::new(Scope::Main, Local(AppText::ShowBoard), &["secondary-4"], unit::<ShowBoard>).for_boards(),
    // The settings have a search, too.
    MainSearch => Shortcut::new(Scope::Main, Local(AppText::SearchNotes), &["secondary-f"], unit::<FocusSearch>).also_in(Scope::Settings),
    MainPreviousNote => Shortcut::new(Scope::Main, Local(AppText::PreviousNote), &["alt-up"], unit::<SelectPreviousNote>),
    MainNextNote => Shortcut::new(Scope::Main, Local(AppText::NextNote), &["alt-down"], unit::<SelectNextNote>),
    MainEditTitle => Shortcut::new(Scope::Main, Local(AppText::EditTitle), &["f2"], unit::<FocusTitle>),
    MainSidebar => Shortcut::new(Scope::Main, Local(AppText::ToggleSidebar), &["secondary-\\"], unit::<ToggleSidebar>),
    MainPin => Shortcut::new(Scope::Main, Local(AppText::TogglePinNote), &["secondary-p"], unit::<TogglePinNote>),
    MainTile => Shortcut::new(Scope::Main, Core(TextKey::PinAsTile), &["secondary-shift-t"], unit::<OpenAsTile>),
    MainCopy => Shortcut::new(Scope::Main, Core(TextKey::CopyMarkdown), &["secondary-shift-c"], unit::<CopyMarkdown>),
    MainLink => Shortcut::new(Scope::Main, Local(AppText::LinkToNote), &["secondary-l"], unit::<LinkToNote>),
    MainColor => Shortcut::new(Scope::Main, Local(AppText::NoteColorSeries), COLOR_KEYS, set_color).series(),
    MainImport => Shortcut::new(Scope::Main, Core(TextKey::ImportMarkdown), &["secondary-o"], unit::<ImportMarkdown>),
    MainExport => Shortcut::new(Scope::Main, Core(TextKey::ExportMarkdown), &["secondary-e"], unit::<ExportMarkdown>),
    MainDelete => Shortcut::new(Scope::Main, Core(TextKey::DeleteNote), &["secondary-shift-backspace"], unit::<DeleteActiveNote>),
    MainClose => Shortcut::new(Scope::Main, Local(AppText::CloseWindow), &["secondary-w"], unit::<CloseWindow>),
    MainCloseBeside => Shortcut::new(Scope::Main, Local(AppText::CloseBesideBoard), &["escape"], unit::<CloseNoteBesideBoard>).for_boards(),

    // Desktop tiles.
    TileEdit => Shortcut::new(Scope::TileView, Local(AppText::EditInPlace), &["enter", "e"], unit::<EditInPlace>),
    TileToggleEdit => Shortcut::new(Scope::Tile, Local(AppText::ToggleEditing), &["secondary-e"], unit::<ToggleEditInPlace>),
    TileStopEditing => Shortcut::new(Scope::Tile, Local(AppText::DoneEditing), &["escape"], unit::<StopEditing>),
    TileOpenMain => Shortcut::new(Scope::Tile, Local(AppText::OpenInMainWindow), &["secondary-enter"], unit::<OpenInMainWindow>),
    TileShade => Shortcut::new(Scope::Tile, Local(AppText::ToggleTileShade), &["secondary-shift-s"], unit::<ToggleTileShade>),
    TileUndo => Shortcut::new(Scope::TileView, Local(AppText::UndoTileChange), &["secondary-z"], unit::<UndoTileChange>),
    TileRedo => Shortcut::new(Scope::TileView, Local(AppText::RedoTileChange), REDO_KEYS, unit::<RedoTileChange>),
    TileOnTop => Shortcut::new(Scope::Tile, Core(TextKey::AlwaysOnTop), &["secondary-shift-p"], unit::<ToggleAlwaysOnTop>),
    TileDesktop => Shortcut::new(Scope::Tile, Local(AppText::AlwaysAtBottom), &["secondary-shift-d"], unit::<ToggleAlwaysAtBottom>),
    TileMoreOpaque => Shortcut::new(Scope::Tile, Local(AppText::IncreaseOpacity), &["secondary-alt-="], unit::<IncreaseTileOpacity>),
    TileLessOpaque => Shortcut::new(Scope::Tile, Local(AppText::DecreaseOpacity), &["secondary-alt--"], unit::<DecreaseTileOpacity>),
    TileMarkdown => Shortcut::new(Scope::Tile, Core(TextKey::TileRenderMarkdown), &["secondary-shift-m"], unit::<ToggleTileMarkdown>),
    TileCopy => Shortcut::new(Scope::Tile, Core(TextKey::CopyMarkdown), &["secondary-shift-c"], unit::<CopyMarkdown>),
    TileLink => Shortcut::new(Scope::Tile, Local(AppText::LinkToNote), &["secondary-l"], unit::<LinkToNote>),
    // In an editor, these two write a list of tasks and a block of code.
    TileGather => Shortcut::new(Scope::TileView, Local(AppText::GatherTiles), &["secondary-shift-l"], unit::<GatherLinkedTiles>),
    TileStack => Shortcut::new(Scope::TileView, Local(AppText::StackLinkedTiles), &["secondary-shift-k"], unit::<StackLinkedTiles>),
    TileColor => Shortcut::new(Scope::Tile, Local(AppText::NoteColorSeries), COLOR_KEYS, set_color).series(),
    TileDelete => Shortcut::new(Scope::Tile, Core(TextKey::DeleteNote), &["secondary-shift-backspace"], unit::<DeleteActiveNote>),
    TileClose => Shortcut::new(Scope::Tile, Core(TextKey::CloseTile), &["secondary-w"], unit::<CloseWindow>),
    TileJoin => Shortcut::new(Scope::Tile, Local(AppText::JoinTile), &["secondary-shift-a"], unit::<JoinTile>),
    TileDetach => Shortcut::new(Scope::Tile, Local(AppText::DetachTile), &["secondary-shift-u"], unit::<DetachTile>),
    TileLayout => Shortcut::new(Scope::Tile, Local(AppText::ToggleTileLayout), &["secondary-shift-g"], unit::<ToggleTileLayout>),
    TileNext => Shortcut::new(Scope::Tile, Local(AppText::NextTile), &["ctrl-tab"], unit::<ShowNextTile>),
    TilePrevious => Shortcut::new(Scope::Tile, Local(AppText::PreviousTile), &["ctrl-shift-tab"], unit::<ShowPreviousTile>),
    TileMoveBackward => Shortcut::new(Scope::Tile, Local(AppText::MoveTileBackward), &["ctrl-shift-pageup"], unit::<MoveTileBackward>),
    TileMoveForward => Shortcut::new(Scope::Tile, Local(AppText::MoveTileForward), &["ctrl-shift-pagedown"], unit::<MoveTileForward>),
    TileCloseAll => Shortcut::new(Scope::Tile, Local(AppText::CloseAllTiles), &["secondary-shift-w"], unit::<CloseAllTiles>),

    // Quick notes.
    QuickNoteClose => Shortcut::new(Scope::QuickNote, Local(AppText::SaveAndClose), &["secondary-enter", "secondary-w", "escape"], unit::<CloseWindow>),
    QuickNoteTile => Shortcut::new(Scope::QuickNote, Core(TextKey::PinAsTile), &["secondary-shift-t"], unit::<OpenAsTile>),
    QuickNoteOpenMain => Shortcut::new(Scope::QuickNote, Local(AppText::OpenInMainWindow), &["secondary-shift-o"], unit::<OpenInMainWindow>),
    QuickNoteCopy => Shortcut::new(Scope::QuickNote, Core(TextKey::CopyMarkdown), &["secondary-shift-c"], unit::<CopyMarkdown>),
    QuickNoteColor => Shortcut::new(Scope::QuickNote, Local(AppText::NoteColorSeries), COLOR_KEYS, set_color).series(),
    QuickNoteDiscard => Shortcut::new(Scope::QuickNote, Local(AppText::DiscardNote), &["secondary-shift-backspace"], unit::<DeleteActiveNote>),

    // Markdown editor, wherever it is hosted.
    // Also while the focus is on the list of notes.
    EditorSave => Shortcut::new(Scope::Editor, Local(AppText::Save), &["secondary-s"], unit::<SaveNote>).also_in(Scope::Main),
    Bold => Shortcut::new(Scope::Editor, Core(TextKey::FormatBold), &["secondary-b"], |_| Box::new(ApplyFormat(FormatAction::Bold))),
    Italic => Shortcut::new(Scope::Editor, Core(TextKey::FormatItalic), &["secondary-i"], |_| Box::new(ApplyFormat(FormatAction::Italic))),
    Strikethrough => Shortcut::new(Scope::Editor, Core(TextKey::FormatStrikethrough), &["secondary-shift-x"], |_| Box::new(ApplyFormat(FormatAction::Strikethrough))),
    InlineCode => Shortcut::new(Scope::Editor, Core(TextKey::FormatInlineCode), &["ctrl-`"], |_| Box::new(ApplyFormat(FormatAction::InlineCode))),
    Link => Shortcut::new(Scope::Editor, Core(TextKey::FormatLink), &["secondary-k"], |_| Box::new(ApplyFormat(FormatAction::Link))),
    Heading => Shortcut::new(Scope::Editor, Core(TextKey::FormatHeading), &["secondary-shift-h"], |_| Box::new(ApplyFormat(FormatAction::Heading(2)))),
    BulletList => Shortcut::new(Scope::Editor, Core(TextKey::FormatBulletList), &["secondary-*"], |_| Box::new(ApplyFormat(FormatAction::BulletList))),
    OrderedList => Shortcut::new(Scope::Editor, Core(TextKey::FormatOrderedList), &["secondary-&"], |_| Box::new(ApplyFormat(FormatAction::OrderedList))),
    TaskList => Shortcut::new(Scope::Editor, Core(TextKey::FormatTaskList), &["secondary-shift-l"], |_| Box::new(ApplyFormat(FormatAction::TaskList))),
    Blockquote => Shortcut::new(Scope::Editor, Core(TextKey::FormatBlockquote), &["secondary->"], |_| Box::new(ApplyFormat(FormatAction::Blockquote))),
    CodeBlock => Shortcut::new(Scope::Editor, Core(TextKey::FormatCodeBlock), &["secondary-shift-k"], |_| Box::new(ApplyFormat(FormatAction::CodeBlock))),
    InsertImage => Shortcut::new(Scope::Editor, Local(AppText::InsertImage), &["secondary-shift-i"], unit::<InsertImage>),
    PasteImage => Shortcut::new(Scope::Editor, Local(AppText::PasteImage), &["secondary-shift-v"], unit::<PasteImage>),

    // The board.
    BoardOpen => Shortcut::new(Scope::Board, Local(AppText::EditCard), &["enter"], unit::<OpenSelection>),
    BoardAdd => Shortcut::new(Scope::Board, Local(AppText::AddNotesToBoard), &["a"], unit::<AddNotesToBoard>),
    BoardPaste => Shortcut::new(Scope::Board, Local(AppText::PasteOnBoard), &["secondary-v"], unit::<PasteOnBoard>),
    BoardNext => Shortcut::new(Scope::Board, Local(AppText::NextCard), &["tab"], unit::<SelectNextCard>),
    BoardPrevious => Shortcut::new(Scope::Board, Local(AppText::PreviousCard), &["shift-tab"], unit::<SelectPreviousCard>),
    BoardMove => Shortcut::new(Scope::Board, Local(AppText::MoveCards), ARROW_KEYS, |index| Box::new(MoveSelection { towards: ARROWS[index], is_far: false })).series(),
    BoardMoveFar => Shortcut::new(Scope::Board, Local(AppText::MoveCardsFar), FAR_ARROW_KEYS, |index| Box::new(MoveSelection { towards: ARROWS[index], is_far: true })).series(),
    BoardFrame => Shortcut::new(Scope::Board, Local(AppText::FrameSelection), &["f"], unit::<FrameSelection>),
    BoardRemove => Shortcut::new(Scope::Board, Local(AppText::RemoveFromBoard), &["delete", "backspace"], unit::<RemoveSelection>),
    BoardSelectAll => Shortcut::new(Scope::Board, Local(AppText::SelectAllCards), &["secondary-a"], unit::<SelectAll>),
    BoardClear => Shortcut::new(Scope::Board, Local(AppText::ClearSelection), &["escape"], unit::<ClearSelection>),
    BoardUndo => Shortcut::new(Scope::Board, Local(AppText::Undo), &["secondary-z"], unit::<UndoBoardChange>),
    BoardRedo => Shortcut::new(Scope::Board, Local(AppText::RedoBoard), REDO_KEYS, unit::<RedoBoardChange>),
    BoardMagnify => Shortcut::new(Scope::Board, Local(AppText::BoardZoomIn), &["+", "="], unit::<MagnifyBoard>),
    BoardShrink => Shortcut::new(Scope::Board, Local(AppText::BoardZoomOut), &["-"], unit::<ShrinkBoard>),
    BoardNaturalSize => Shortcut::new(Scope::Board, Local(AppText::BoardNaturalSize), &["0"], unit::<NaturalBoardSize>),
    BoardFit => Shortcut::new(Scope::Board, Local(AppText::ZoomToFit), &["1"], unit::<FitBoard>),
}

impl ShortcutId {
    pub fn shortcut(self) -> &'static Shortcut {
        &SHORTCUTS[self as usize]
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Keystroke, Modifiers, OperatingSystem};

    use super::*;

    const DESKTOP_OSES: [OperatingSystem; 3] = [
        OperatingSystem::Windows,
        OperatingSystem::Mac,
        OperatingSystem::Linux,
    ];

    /// What a keystroke matches: GPUI compares modifiers and key exactly.
    type Chord = (Modifiers, String);

    fn chord(keys: &str, os: OperatingSystem) -> Chord {
        let keystroke =
            Keystroke::parse_with_os(keys, os).unwrap_or_else(|_| panic!("{keys} on {os:?}"));
        (keystroke.modifiers, keystroke.key)
    }

    #[test]
    fn every_key_is_one_keystroke_that_parses_on_every_desktop_os() {
        for shortcut in SHORTCUTS {
            assert!(!shortcut.default_keys.is_empty());
            for keys in shortcut.default_keys {
                assert_eq!(keys.split_whitespace().count(), 1, "{keys}");
                for os in DESKTOP_OSES {
                    chord(keys, os);
                }
            }
        }
    }

    #[test]
    fn a_default_key_does_one_thing_wherever_it_works() {
        // Of two equal keys one would never be heard of: without a context they come before
        // all others, the editor before the window around it, and those of a tile are on
        // the same element, where only the order of registration decides.
        let is_shared = |keys: &str, a: ShortcutId, b: ShortcutId| {
            // The board lets go of its selection first.
            keys == "escape" && (a, b) == (ShortcutId::MainCloseBeside, ShortcutId::BoardClear)
        };
        for os in DESKTOP_OSES {
            for (index, a) in ShortcutId::ALL.iter().enumerate() {
                let keys = a.shortcut().default_keys;
                let chords: Vec<Chord> = keys.iter().map(|keys| chord(keys, os)).collect();
                for (n, chord) in chords.iter().enumerate() {
                    assert!(!chords[..n].contains(chord), "{a:?} twice on {os:?}");
                }
                for b in &ShortcutId::ALL[index + 1..] {
                    if !a.shortcut().overlaps(b.shortcut()) {
                        continue;
                    }
                    for keys in b.shortcut().default_keys {
                        assert!(
                            !chords.contains(&chord(keys, os)) || is_shared(keys, *a, *b),
                            "{keys} is for {a:?} and {b:?} on {os:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn scopes_that_overlap_do_so_both_ways() {
        const SCOPES: [Scope; 8] = [
            Scope::App,
            Scope::Main,
            Scope::Tile,
            Scope::TileView,
            Scope::QuickNote,
            Scope::Editor,
            Scope::Board,
            Scope::Settings,
        ];
        for a in SCOPES {
            assert!(a.overlaps(a) && a.overlaps(Scope::App), "{a:?}");
            for b in SCOPES {
                assert_eq!(a.overlaps(b), b.overlaps(a), "{a:?} and {b:?}");
            }
        }
        assert!(!Scope::Main.overlaps(Scope::Tile) && !Scope::Editor.overlaps(Scope::Board));
    }

    #[test]
    fn commands_keep_their_names_in_the_settings_file() {
        // Add new ones; whatever is here stays, or the keys that users chose for that
        // command are lost.
        const NAMES: &str = "
            NewNote QuickNote Settings ShortcutsReference About ZoomIn ZoomOut ZoomReset Quit
            MainCommandPalette MainEditMode MainSplitMode MainPreviewMode MainBoard MainSearch
            MainPreviousNote MainNextNote MainEditTitle MainSidebar MainPin MainTile MainCopy
            MainLink MainColor MainImport MainExport MainDelete MainClose MainCloseBeside
            TileEdit TileToggleEdit TileStopEditing TileOpenMain TileShade TileUndo TileRedo
            TileOnTop TileDesktop
            TileMoreOpaque TileLessOpaque TileMarkdown TileCopy TileLink TileGather TileStack
            TileColor TileDelete
            TileClose TileJoin TileDetach TileLayout TileNext TilePrevious TileMoveBackward
            TileMoveForward TileCloseAll
            QuickNoteClose QuickNoteTile QuickNoteOpenMain QuickNoteCopy QuickNoteColor
            QuickNoteDiscard
            EditorSave Bold Italic Strikethrough InlineCode Link Heading BulletList OrderedList
            TaskList Blockquote CodeBlock InsertImage PasteImage
            BoardOpen BoardAdd BoardPaste BoardNext BoardPrevious BoardMove BoardMoveFar BoardFrame
            BoardRemove BoardSelectAll BoardClear BoardUndo BoardRedo BoardMagnify BoardShrink
            BoardNaturalSize BoardFit";
        let mut expected: Vec<&str> = NAMES.split_whitespace().collect();
        let mut names: Vec<&str> = ShortcutId::ALL.iter().map(|id| id.name()).collect();
        expected.sort_unstable();
        names.sort_unstable();
        assert_eq!(names, expected);
    }

    #[test]
    fn only_the_keys_of_a_series_have_an_action_each() {
        for shortcut in SHORTCUTS {
            let actions: Vec<_> = (0..shortcut.default_keys.len())
                .map(|i| shortcut.action(i))
                .collect();
            for (i, a) in actions.iter().enumerate() {
                for b in &actions[i + 1..] {
                    assert_eq!(a.partial_eq(b.as_ref()), !shortcut.series, "{a:?}");
                }
            }
            let keys = shortcut.default_keys.iter();
            let mut modifiers = keys.map(|key| chord(key, OperatingSystem::Mac).0);
            let first = modifiers.next();
            assert!(!shortcut.series || modifiers.all(|other| Some(other) == first));
        }
        assert!(
            set_color(0).partial_eq(&SetNoteColor(NoteColor::PRESETS[0])),
            "colors follow the palette order"
        );
    }

    #[test]
    fn ids_index_their_rows_and_groups_are_populated() {
        assert_eq!(ShortcutId::ALL.len(), SHORTCUTS.len());
        assert_eq!(ShortcutId::TileClose.shortcut().scope, Scope::Tile);
        assert_eq!(ShortcutId::Bold.shortcut().scope, Scope::Editor);
        for group in ShortcutGroup::ALL {
            let mut rows = SHORTCUTS.iter().filter(|s| s.scope.group() == group);
            assert!(rows.next().is_some(), "{group:?}");
        }
    }

    #[test]
    fn commands_for_boards_need_boards() {
        let is_available = |id: ShortcutId| id.shortcut().is_available(false);
        assert!(!is_available(ShortcutId::BoardUndo) && !is_available(ShortcutId::MainBoard));
        assert!(is_available(ShortcutId::MainSearch));
        assert!(ShortcutId::BoardUndo.shortcut().is_available(true));
    }

    #[test]
    fn zoom_works_from_every_window() {
        let app_wide = |name: &str| {
            SHORTCUTS
                .iter()
                .filter(|shortcut| shortcut.scope == Scope::App)
                .flat_map(|shortcut| {
                    shortcut
                        .default_keys
                        .iter()
                        .enumerate()
                        .filter(|(index, _)| shortcut.action(*index).name() == name)
                        .map(|(_, keys)| *keys)
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(app_wide("floret::ZoomIn"), ["secondary-=", "secondary-+"]);
        assert_eq!(app_wide("floret::ZoomOut"), ["secondary--"]);
        assert_eq!(app_wide("floret::ZoomReset"), ["secondary-0"]);
    }

    #[test]
    fn bound_actions_live_in_the_floret_namespace() {
        for shortcut in SHORTCUTS {
            for index in 0..shortcut.default_keys.len() {
                let name = shortcut.action(index).name();
                assert!(name.starts_with("floret::"), "{name}");
            }
        }
    }
}
