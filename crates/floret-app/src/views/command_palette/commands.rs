//! The commands that the palette offers.

use floret_core::config::{ColorTheme, ThemePreference, ZoomStep};
use floret_core::i18n::{Locale, TextKey};
use floret_core::model::{Note, NoteColor, ViewMode};
use gpui_kit::SharedString;

use crate::actions::ShortcutId;
use crate::actions::ShortcutLabel::{self, Core, Local};
use crate::assets::Lucide;
use crate::state::AppState;
use crate::text::{AppText, format_template};

/// What can be done from the palette. Those about a note are for the ones that the main
/// window would do it to by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaletteCommand {
    NewNote,
    QuickNote,
    ToggleTile,
    TogglePin,
    CopyMarkdown,
    DuplicateNote,
    LinkToNote,
    CopyLink,
    ImportMarkdown,
    ExportMarkdown,
    ExportAllNotes,
    VersionHistory,
    DeleteNote,
    SetViewMode(ViewMode),
    ShowBoard,
    ToggleSidebar,
    OpenSettings,
    OpenShortcuts,
    CheckForUpdates,
    OpenAbout,
    Zoom(ZoomStep),
    SetColorTheme(ColorTheme),
    SetTheme(ThemePreference),
    SetNoteColor(NoteColor),
    MakeNoteColor,
    /// Files notes under this category, or under none if it is empty.
    MoveTo(SharedString),
    NewCategory,
}

/// A command as the palette shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CommandEntry {
    pub command: PaletteCommand,
    pub icon: Lucide,
    pub title: SharedString,
    /// What is typed in English finds it in every language.
    pub english_title: SharedString,
    pub shortcut: Option<ShortcutId>,
    /// It is what holds already.
    pub is_active: bool,
}

impl CommandEntry {
    /// `title` is asked for in the language of the app and in English.
    pub fn new(
        command: PaletteCommand,
        icon: Lucide,
        locale: Locale,
        title: impl Fn(Locale) -> SharedString,
    ) -> Self {
        Self {
            command,
            icon,
            title: title(locale),
            english_title: title(Locale::English),
            shortcut: None,
            is_active: false,
        }
    }

    const fn key(mut self, shortcut: ShortcutId) -> Self {
        self.shortcut = Some(shortcut);
        self
    }

    const fn active(mut self, is_active: bool) -> Self {
        self.is_active = is_active;
        self
    }
}

/// Every command, those that are for a note only while one is open.
pub(super) fn all_commands(state: &AppState) -> Vec<CommandEntry> {
    let note = state.active_note();
    let mut commands = note_commands(note, state);
    commands.extend(app_commands(state));
    if let Some(note) = note {
        // There are a lot of them, so they come last.
        commands.extend(look_commands(note, state));
    }
    commands
}

fn named(locale: Locale) -> impl Fn(PaletteCommand, Lucide, ShortcutLabel) -> CommandEntry {
    move |command, icon, label| {
        CommandEntry::new(command, icon, locale, |locale| label.get(locale).into())
    }
}

fn note_commands(note: Option<&Note>, state: &AppState) -> Vec<CommandEntry> {
    use PaletteCommand as Do;

    let command = named(state.locale());
    let import = command(
        Do::ImportMarkdown,
        Lucide::Download,
        Core(TextKey::ImportMarkdown),
    );
    let mut commands = vec![
        command(Do::NewNote, Lucide::SquarePen, Core(TextKey::NewNote)).key(ShortcutId::NewNote),
        command(
            Do::QuickNote,
            Lucide::Zap,
            Local(AppText::PaletteNewQuickNote),
        )
        .key(ShortcutId::QuickNote),
    ];
    let Some(note) = note else {
        commands.push(import.key(ShortcutId::MainImport));
        return commands;
    };
    let has_tile = state.windows.tile_windows.contains_key(&note.id);
    let tile_label = if has_tile {
        TextKey::CloseTile
    } else {
        TextKey::PinAsTile
    };
    let (pin_label, pin_icon) = if note.pinned {
        (TextKey::Unpin, Lucide::PinOff)
    } else {
        (TextKey::Pin, Lucide::Pin)
    };
    commands.extend([
        command(Do::ToggleTile, Lucide::StickyNote, Core(tile_label))
            .key(ShortcutId::MainTile)
            .active(has_tile),
        command(Do::TogglePin, pin_icon, Core(pin_label))
            .key(ShortcutId::MainPin)
            .active(note.pinned),
        command(Do::CopyMarkdown, Lucide::Copy, Core(TextKey::CopyMarkdown))
            .key(ShortcutId::MainCopy),
        command(
            Do::DuplicateNote,
            Lucide::CopyPlus,
            Local(AppText::Duplicate),
        ),
        command(Do::LinkToNote, Lucide::Link, Local(AppText::LinkToNote)).key(ShortcutId::MainLink),
        command(Do::CopyLink, Lucide::Link, Local(AppText::CopyLink)),
        import.key(ShortcutId::MainImport),
        command(
            Do::ExportMarkdown,
            Lucide::Upload,
            Core(TextKey::ExportMarkdown),
        )
        .key(ShortcutId::MainExport),
        command(
            Do::ExportAllNotes,
            Lucide::FolderDown,
            Local(AppText::ExportAllNotes),
        ),
        command(
            Do::VersionHistory,
            Lucide::RotateCcwClock,
            Local(AppText::VersionHistory),
        ),
        command(Do::DeleteNote, Lucide::Trash, Core(TextKey::DeleteNote))
            .key(ShortcutId::MainDelete),
    ]);
    commands
}

fn app_commands(state: &AppState) -> Vec<CommandEntry> {
    use PaletteCommand as Do;

    let command = named(state.locale());
    let config = state.config();
    let views = [
        (
            ViewMode::Edit,
            Lucide::PencilLine,
            AppText::PaletteModeEdit,
            ShortcutId::MainEditMode,
        ),
        (
            ViewMode::Split,
            Lucide::Columns2,
            AppText::PaletteModeSplit,
            ShortcutId::MainSplitMode,
        ),
        (
            ViewMode::Preview,
            Lucide::BookOpenText,
            AppText::PaletteModePreview,
            ShortcutId::MainPreviewMode,
        ),
    ];
    let views = views.map(|(mode, icon, label, key)| {
        command(Do::SetViewMode(mode), icon, Local(label))
            .key(key)
            .active(state.view_mode() == mode)
    });
    let board = config.board_view.then(|| {
        command(
            Do::ShowBoard,
            Lucide::Workflow,
            Local(AppText::PaletteModeBoard),
        )
        .key(ShortcutId::MainBoard)
        .active(state.board().is_some())
    });
    let rest = [
        command(
            Do::ToggleSidebar,
            Lucide::PanelLeft,
            Local(AppText::ToggleSidebar),
        )
        .key(ShortcutId::MainSidebar),
        command(Do::OpenSettings, Lucide::Settings, Core(TextKey::Settings))
            .key(ShortcutId::Settings),
        command(
            Do::OpenShortcuts,
            Lucide::Keyboard,
            Local(AppText::KeyboardShortcuts),
        )
        .key(ShortcutId::ShortcutsReference),
        command(
            Do::CheckForUpdates,
            Lucide::Download,
            Local(AppText::CheckForUpdates),
        ),
        command(Do::OpenAbout, Lucide::Info, Core(TextKey::SettingsAbout)).key(ShortcutId::About),
        command(
            Do::Zoom(ZoomStep::In),
            Lucide::ZoomIn,
            Local(AppText::ZoomIn),
        )
        .key(ShortcutId::ZoomIn),
        command(
            Do::Zoom(ZoomStep::Out),
            Lucide::ZoomOut,
            Local(AppText::ZoomOut),
        )
        .key(ShortcutId::ZoomOut),
        command(
            Do::Zoom(ZoomStep::Reset),
            Lucide::RotateCcw,
            Local(AppText::ZoomReset),
        )
        .key(ShortcutId::ZoomReset),
    ];
    let themes = ColorTheme::ALL.into_iter().map(|theme| {
        let label = match theme {
            ColorTheme::Floret => AppText::PaletteThemeFloret,
            ColorTheme::KohakuGems => AppText::PaletteThemeKohakuGems,
        };
        command(Do::SetColorTheme(theme), Lucide::Palette, Local(label))
            .active(theme == config.color_theme)
    });
    let modes = [
        (
            ThemePreference::System,
            Lucide::Monitor,
            AppText::PaletteColorModeSystem,
        ),
        (
            ThemePreference::Light,
            Lucide::Sun,
            AppText::PaletteColorModeLight,
        ),
        (
            ThemePreference::Dark,
            Lucide::Moon,
            AppText::PaletteColorModeDark,
        ),
    ];
    let modes = modes.map(|(mode, icon, label)| {
        command(Do::SetTheme(mode), icon, Local(label)).active(config.theme == mode)
    });
    views
        .into_iter()
        .chain(board)
        .chain(rest)
        .chain(themes)
        .chain(modes)
        .collect()
}

/// The colors and the categories that a note can have.
fn look_commands(note: &Note, state: &AppState) -> Vec<CommandEntry> {
    use PaletteCommand as Do;

    let locale = state.locale();
    let command = named(locale);
    let colors = NoteColor::PRESETS.into_iter().map(|color| {
        let title = |locale: Locale| {
            let name = locale.tr(color.into());
            format_template(AppText::PaletteNoteColor.get(locale), &[("color", &name)]).into()
        };
        CommandEntry::new(Do::SetNoteColor(color), Lucide::Palette, locale, title)
            .active(color == note.color)
    });
    let own_color = command(
        Do::MakeNoteColor,
        Lucide::Palette,
        Local(AppText::CustomColorMenu),
    );
    let categories = state.categories().iter().map(|name| name.as_str());
    let categories = [""].into_iter().chain(categories).map(|name| {
        let title = |locale: Locale| {
            let name = match name {
                "" => locale.tr(TextKey::Uncategorized),
                name => name,
            };
            format_template(AppText::PaletteMoveTo.get(locale), &[("category", &name)]).into()
        };
        CommandEntry::new(
            Do::MoveTo(name.to_owned().into()),
            Lucide::Folder,
            locale,
            title,
        )
        .active(name == note.category)
    });
    let new_category = command(
        Do::NewCategory,
        Lucide::FolderPlus,
        Local(AppText::NewCategoryMenu),
    );
    colors
        .chain([own_color])
        .chain(categories)
        .chain([new_category])
        .collect()
}
