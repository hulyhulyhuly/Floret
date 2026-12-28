//! Application state shared by every window.
//!
//! [`AppState`] lives in an [`Entity`] stored in the [`FloretAppGlobal`]
//! global. Views read it in `render`, call its methods to change notes, and
//! observe it (`cx.observe`) to re-render or subscribe to [`AppEvent`]s for
//! one-off reactions such as toasts. Requests to open windows are events too,
//! so views never depend on each other; [`crate::commands`] routes them.

mod deleting;
mod folding;
mod session;
mod several;
mod tasks;
mod toasts;

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use floret_core::boards::{Board, BoardId, Camera};
use floret_core::config::{AppConfig, ZoomStep, ui_scale_percent};
use floret_core::groups::{GroupLayout, Side, TileGroup};
use floret_core::i18n::{Locale, TextKey};
use floret_core::links::{FoundNote, LinkDirection, LinkTarget, LinkedNote, LinkedPair};
use floret_core::model::{CategoryName, Note, NoteColor, NoteGeometry, NoteId, NoteKind, ViewMode};
use floret_core::search::NoteDigest;
use floret_core::session::Session;
use floret_core::storage::{
    AppDirs, CopiedAppDirs, DeleteMode, DeletedNote, FsNoteStore, WriterHold, clear_left_app_dirs,
    delete_app_dirs, is_same_folder,
};
use floret_core::{CoreError, Result};
use floret_platform::watcher::Changes;
use floret_platform::window_ext::{WindowCapabilities, WindowLayer};
use gpui_kit::{
    AnyWindowHandle, App, Context, Entity, EventEmitter, Global, SharedString, Task, WindowId,
};
use jiff::Timestamp;

use self::tasks::ChangedTasks;
pub use self::toasts::{Toast, ToastAction, ToastKind};
use crate::library::{CategoryFilter, Found, NoteLibrary};
use crate::markdown_plugins::Folds;
use crate::open_board::HistoryStep;
use crate::text::{AppText, format_template};
use crate::tile_history::{GatheredTile, TilePlace, TileStand, TileStep, TileUnit};

/// While the user edits a note, how often its text is kept as a version.
/// Frequent enough to get a thought back, rare enough that the versions reach
/// back weeks rather than minutes.
const HISTORY_INTERVAL: Duration = Duration::from_mins(10);

/// What happens to a note or a board that the user deletes. Tests must not fill the trash
/// of whoever runs them.
const DELETED: DeleteMode = if cfg!(test) {
    DeleteMode::Permanent
} else {
    DeleteMode::Trash
};

/// How long to wait before writing changes the store refused once more.
pub const SAVE_RETRY_DELAY: Duration = Duration::from_secs(5);
/// Which tile is in front is stored this long after the user has turned to it.
const FRONT_SAVE_DELAY: Duration = Duration::from_millis(600);

/// Something views may want to react to beyond a re-render.
#[derive(Debug, Clone, PartialEq)]
pub enum AppEvent {
    /// A note or category was created, changed or removed.
    NotesChanged,
    ActiveNoteChanged(Option<NoteId>),
    ConfigChanged,
    /// Every editor should write its unsaved text now (e.g. before the data
    /// folder is copied). Subscribers run before work deferred after the
    /// request, so `cx.defer` after [`AppState::request_flush`] sees it done.
    FlushEditors,
    /// The main window shows it, and any other one while it is active.
    Toast(Toast),
    /// The library now reads another data folder (it moved, or the setting
    /// changed). The old folder's tiles are closing; the new one's should
    /// open, which [`crate::commands`] does.
    LibraryReplaced,
    RequestOpenTile(NoteId),
    /// The same, but the user goes on in the window that they are in.
    RequestRestoreTile(NoteId),
    /// Let the user choose what to link this note to, in the main window.
    RequestLinkPicker(NoteId),
    RequestOpenQuickNote,
    RequestOpenSettings,
    RequestOpenAbout,
    RequestOpenMain,
}

/// What has become of a link that the user wanted to make or to take back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkChange {
    Made,
    Removed,
    /// It is still there: it is in the text of the note, where only an edit removes it.
    InText,
}

/// The global holding the app state entity.
pub struct FloretAppGlobal {
    pub state: Entity<AppState>,
}

impl Global for FloretAppGlobal {}

impl FloretAppGlobal {
    /// The state, if the app finished starting (always true inside windows).
    pub fn try_state(cx: &App) -> Option<Entity<AppState>> {
        cx.try_global::<Self>().map(|global| global.state.clone())
    }

    /// The state. Panics before startup installed it; views only run after.
    pub fn state(cx: &App) -> Entity<AppState> {
        cx.global::<Self>().state.clone()
    }
}

/// Identifies a window kind in the [`WindowRegistry`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowSlot {
    Main,
    Settings,
    About,
    ColorEditor,
    Tile(NoteId),
    QuickNote,
}

/// What [`WindowRegistry`] needs from a window handle. A trait so the
/// registry's rules can be unit-tested with stand-in handles: GPUI only
/// creates real ones for real windows.
pub trait RegisteredWindow: Copy {
    fn id(&self) -> WindowId;
}

impl RegisteredWindow for AnyWindowHandle {
    fn id(&self) -> WindowId {
        self.window_id()
    }
}

/// Every open window, so commands can focus instead of duplicating them.
///
/// GPUI opens windows asynchronously, so a slot is reserved with
/// [`Self::begin_open`] before the request and filled by
/// [`Self::finish_open`] once the window exists; a second request in between
/// is ignored instead of opening a duplicate.
pub struct WindowRegistry<H = AnyWindowHandle> {
    pub main_window: Option<H>,
    /// The window that shows the tile of each note. Notes in a group have the same one.
    pub tile_windows: HashMap<NoteId, H>,
    pub quick_note_windows: Vec<H>,
    pub settings_window: Option<H>,
    pub about_window: Option<H>,
    pub color_editor_window: Option<H>,
    opening: HashSet<WindowSlot>,
}

impl<H> Default for WindowRegistry<H> {
    fn default() -> Self {
        Self {
            main_window: None,
            tile_windows: HashMap::new(),
            quick_note_windows: Vec::new(),
            settings_window: None,
            about_window: None,
            color_editor_window: None,
            opening: HashSet::new(),
        }
    }
}

impl<H: RegisteredWindow> WindowRegistry<H> {
    /// The open window in a single-instance slot ([`WindowSlot::QuickNote`]
    /// allows many and always returns `None`).
    pub fn get(&self, slot: WindowSlot) -> Option<H> {
        match slot {
            WindowSlot::Main => self.main_window,
            WindowSlot::Settings => self.settings_window,
            WindowSlot::About => self.about_window,
            WindowSlot::ColorEditor => self.color_editor_window,
            WindowSlot::Tile(id) => self.tile_windows.get(&id).copied(),
            WindowSlot::QuickNote => None,
        }
    }

    /// Whether the window for `slot` is neither open nor opening.
    pub fn is_free(&self, slot: WindowSlot) -> bool {
        self.get(slot).is_none() && !self.opening.contains(&slot)
    }

    /// Reserves `slot`; `false` if that window is already open or opening.
    pub fn begin_open(&mut self, slot: WindowSlot) -> bool {
        if !self.is_free(slot) {
            return false;
        }
        if slot != WindowSlot::QuickNote {
            self.opening.insert(slot);
        }
        true
    }

    /// Records the opened window (`None` if opening failed).
    pub fn finish_open(&mut self, slot: WindowSlot, handle: Option<H>) {
        self.opening.remove(&slot);
        let Some(handle) = handle else { return };
        match slot {
            WindowSlot::Main => self.main_window = Some(handle),
            WindowSlot::Settings => self.settings_window = Some(handle),
            WindowSlot::About => self.about_window = Some(handle),
            WindowSlot::ColorEditor => self.color_editor_window = Some(handle),
            WindowSlot::Tile(id) => {
                self.tile_windows.insert(id, handle);
            }
            WindowSlot::QuickNote => self.quick_note_windows.push(handle),
        }
    }

    /// Drops a closed window; returns the slot it occupied, or `None` for a
    /// window it no longer tracks (e.g. a tile already handed to
    /// [`Self::take_tiles`] for closing).
    pub fn forget(&mut self, id: WindowId) -> Option<WindowSlot> {
        fn take_if<H: RegisteredWindow>(slot: &mut Option<H>, id: WindowId) -> bool {
            if slot.is_some_and(|handle| handle.id() == id) {
                *slot = None;
                true
            } else {
                false
            }
        }
        if take_if(&mut self.main_window, id) {
            return Some(WindowSlot::Main);
        }
        if take_if(&mut self.settings_window, id) {
            return Some(WindowSlot::Settings);
        }
        if take_if(&mut self.about_window, id) {
            return Some(WindowSlot::About);
        }
        if take_if(&mut self.color_editor_window, id) {
            return Some(WindowSlot::ColorEditor);
        }
        if let Some(note_id) = self
            .tile_windows
            .iter()
            .find_map(|(note_id, handle)| (handle.id() == id).then_some(*note_id))
        {
            self.tile_windows.retain(|_, handle| handle.id() != id);
            return Some(WindowSlot::Tile(note_id));
        }
        let before = self.quick_note_windows.len();
        self.quick_note_windows.retain(|handle| handle.id() != id);
        (self.quick_note_windows.len() != before).then_some(WindowSlot::QuickNote)
    }

    /// Every window that shows tiles, once.
    pub fn tile_handles(&self) -> Vec<H> {
        let mut seen = HashSet::new();
        let handles = self.tile_windows.values().copied();
        handles.filter(|handle| seen.insert(handle.id())).collect()
    }

    /// A note whose tile is in the window `id`: `usual`, if possible. A window that is
    /// still opening or already closing has none; it shows what it is used to. `None` if
    /// that is in another window now, and nothing in this one.
    pub fn tile_in(&self, id: WindowId, usual: NoteId) -> Option<NoteId> {
        let window_of = |note: &NoteId| self.tile_windows.get(note).map(H::id);
        if window_of(&usual) == Some(id) {
            return Some(usual);
        }
        let mut notes = self.tile_windows.keys().copied();
        notes
            .find(|note| window_of(note) == Some(id))
            .or_else(|| window_of(&usual).is_none().then_some(usual))
    }

    /// Stops tracking the windows of all tiles and returns them for the caller to close,
    /// so the slots are free at once (new tiles for the notes may open before the old
    /// windows are gone).
    pub fn take_tiles(&mut self) -> Vec<H> {
        let handles = self.tile_handles();
        self.tile_windows.clear();
        handles
    }

    pub fn is_empty(&self) -> bool {
        self.main_window.is_none()
            && self.settings_window.is_none()
            && self.about_window.is_none()
            && self.color_editor_window.is_none()
            && self.tile_windows.is_empty()
            && self.quick_note_windows.is_empty()
            && self.opening.is_empty()
    }
}

/// Which windows show which tiles after notes have joined or left them.
#[derive(Debug, PartialEq)]
struct WindowPlan<H> {
    /// The window of every note that has one now.
    shown: HashMap<NoteId, H>,
    /// Windows with nothing left to show.
    close: Vec<H>,
    /// A note of every tile that needs a new window.
    open: Vec<NoteId>,
}

impl<H: RegisteredWindow> WindowPlan<H> {
    /// `shown` are the windows of the notes until now. `members` tells which notes belong
    /// into the window of one, itself included; none if its tile is closed. A window
    /// stays with a note that `stays` where it is, or else with most of its notes.
    fn new<'a>(
        shown: &HashMap<NoteId, H>,
        members: impl Fn(NoteId) -> &'a [NoteId],
        stays: impl Fn(NoteId) -> bool,
    ) -> Self {
        // Sorted, so the outcome does not depend on the order in the map.
        let mut notes: Vec<_> = shown.keys().copied().collect();
        notes.sort();
        let mut tiles: Vec<&[NoteId]> = Vec::new();
        for note in &notes {
            let members = members(*note);
            if !members.is_empty() && !tiles.contains(&members) {
                tiles.push(members);
            }
        }

        // What speaks for each window that a tile could keep.
        let mut claims = Vec::new();
        for (index, tile) in tiles.iter().enumerate() {
            for window in tile.iter().filter_map(|note| shown.get(note)) {
                let its_notes = tile.iter().filter(|note| {
                    let its_window = shown.get(note);
                    its_window.is_some_and(|its_window| its_window.id() == window.id())
                });
                let count = its_notes.clone().count();
                let any_stays = its_notes.into_iter().any(|note| stays(*note));
                claims.push((any_stays, count, index, *window));
            }
        }
        // Stable, so the first note decides if nothing else does.
        claims.sort_by_key(|(stays, count, ..)| std::cmp::Reverse((*stays, *count)));

        let mut kept: Vec<Option<H>> = vec![None; tiles.len()];
        for (_, _, index, window) in claims {
            let is_taken = kept.iter().flatten().any(|other| other.id() == window.id());
            if kept[index].is_none() && !is_taken {
                kept[index] = Some(window);
            }
        }

        let mut plan = Self {
            shown: HashMap::new(),
            close: Vec::new(),
            open: Vec::new(),
        };
        for (tile, window) in tiles.iter().zip(&kept) {
            match window {
                Some(window) => plan.shown.extend(tile.iter().map(|note| (*note, *window))),
                None => plan.open.push(tile[0]),
            }
        }
        for window in notes.iter().map(|note| shown[note]) {
            let mut others = plan.shown.values().chain(&plan.close);
            if others.all(|other| other.id() != window.id()) {
                plan.close.push(window);
            }
        }
        plan
    }
}

/// Where a note's tile sits in the window stack.
///
/// Persisted through two existing note fields: [`NoteKind::Tile`] means
/// "pinned to the desktop" and `always_on_top` means floating above other
/// windows. The two are mutually exclusive; turning one on turns the other
/// off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TileLayer {
    #[default]
    Normal,
    AlwaysOnTop,
    Desktop,
}

impl TileLayer {
    fn of(kind: NoteKind, always_on_top: bool) -> Self {
        if kind == NoteKind::Tile {
            Self::Desktop
        } else if always_on_top {
            Self::AlwaysOnTop
        } else {
            Self::Normal
        }
    }

    /// The note fields encoding this layer: `(kind, always_on_top)`.
    pub const fn note_fields(self) -> (NoteKind, bool) {
        match self {
            Self::Normal => (NoteKind::Sticky, false),
            Self::AlwaysOnTop => (NoteKind::Sticky, true),
            Self::Desktop => (NoteKind::Tile, false),
        }
    }

    /// The layer after clicking the "always on top" toggle.
    pub fn toggle_on_top(self) -> Self {
        if self == Self::AlwaysOnTop {
            Self::Normal
        } else {
            Self::AlwaysOnTop
        }
    }

    /// The layer after clicking the "pin to desktop" toggle.
    pub fn toggle_desktop(self) -> Self {
        if self == Self::Desktop {
            Self::Normal
        } else {
            Self::Desktop
        }
    }

    /// The native layer to request, degraded to what the platform supports
    /// (an unsupported layer falls back to a normal window rather than
    /// failing).
    pub fn window_layer(self, capabilities: &WindowCapabilities) -> WindowLayer {
        match self {
            Self::AlwaysOnTop if capabilities.always_on_top => WindowLayer::AlwaysOnTop,
            Self::Desktop if capabilities.desktop_layer => WindowLayer::Desktop,
            _ => WindowLayer::Normal,
        }
    }
}

/// The window of a tile as it is stored, with the note or the group in it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TileFrame {
    pub unit: TileUnit,
    /// While it is not rolled up.
    pub geometry: NoteGeometry,
    pub layer: TileLayer,
    /// Rolled up to its header bar.
    pub shaded: bool,
}

impl TileFrame {
    fn of_note(note: &Note) -> Self {
        Self {
            unit: TileUnit::Note(note.id),
            geometry: note.geometry,
            layer: TileLayer::of(note.kind, note.always_on_top),
            shaded: note.shaded,
        }
    }

    fn of_group(group: &TileGroup) -> Self {
        Self {
            unit: TileUnit::Group(group.id),
            geometry: group.geometry,
            layer: TileLayer::of(group.kind, group.always_on_top),
            shaded: group.shaded,
        }
    }
}

/// Notes, configuration and UI selection shared by every window.
pub struct AppState {
    dirs: AppDirs,
    /// The folder next to the program, if everything can still move there; see
    /// [`AppDirs::own_place`].
    own_place: Option<AppDirs>,
    config: AppConfig,
    locale: Locale,
    library: NoteLibrary,
    active_note_id: Option<NoteId>,
    view_mode: ViewMode,
    /// Whether the main window shows the board instead, also when it opens again.
    shows_board: bool,
    /// The main window was asked for the active note, and has not shown it yet.
    is_active_note_wanted: bool,
    search_query: String,
    category_filter: CategoryFilter,
    /// What the search and the category filter leave to be shown.
    found: Found,
    /// Where the data folder is being copied in the background; the library
    /// is read-only meanwhile (see [`Self::start_data_dir_migration`]).
    migration: Option<PathBuf>,
    /// Shared cross-process lock held on the source data folder while copying
    /// it elsewhere, keeping other processes (`floret-cli`) from writing into
    /// the folder being left behind.
    migration_hold: Option<WriterHold>,
    /// Writes the library's pending changes once the store takes them.
    pending_retry: Option<Task<()>>,
    front_save: Option<Task<()>>,
    /// Messages from the start (e.g. about a damaged settings file), and
    /// whether they are errors, for the main window to show once it exists.
    startup_notices: Vec<(SharedString, bool)>,
    session: Session,
    session_save: Option<Task<()>>,
    /// What was deleted last, as long as that can be taken back.
    deleted: Vec<DeletedNote>,
    /// What was done last to all tasks of a note, as long as that can be taken back.
    changed_tasks: Option<ChangedTasks>,
    /// The active note as it was made, if the user has not left it since.
    new_note: Option<Note>,
    /// What the user has opened or closed in notes with sections, until they quit.
    folds: HashMap<NoteId, Folds>,
    pub windows: WindowRegistry,
}

impl EventEmitter<AppEvent> for AppState {}

impl AppState {
    pub fn new(dirs: AppDirs, config: AppConfig, locale: Locale, library: NoteLibrary) -> Self {
        let session = Session::load(&dirs.session_file());
        let view_mode = session::first_view(&config, &session);
        let last_note = session.active_note.filter(|id| library.note(*id).is_some());
        let active_note_id = last_note.or_else(|| library.notes().first().map(|note| note.id));
        let shows_board = session.shows_board && config.board_view;
        let mut state = Self {
            dirs,
            own_place: None,
            config,
            locale,
            library,
            active_note_id,
            view_mode,
            shows_board,
            is_active_note_wanted: false,
            search_query: String::new(),
            category_filter: CategoryFilter::All,
            found: Found::default(),
            migration: None,
            migration_hold: None,
            pending_retry: None,
            front_save: None,
            startup_notices: Vec::new(),
            session,
            session_save: None,
            deleted: Vec::new(),
            changed_tasks: None,
            new_note: None,
            folds: HashMap::new(),
            windows: WindowRegistry::default(),
        };
        state.refresh_visible();
        state
    }

    // ----- Reads ---------------------------------------------------------

    pub fn config(&self) -> &AppConfig {
        &self.config
    }

    /// Whether the data folder is being moved (see
    /// [`Self::start_data_dir_migration`]).
    pub fn is_migrating(&self) -> bool {
        self.migration.is_some()
    }

    /// The folder the data is being moved to, while that is in progress.
    pub fn migration_target(&self) -> Option<&Path> {
        self.migration.as_deref()
    }

    /// Where the settings are, and the notes, too, unless the user has chosen a folder for
    /// them.
    pub const fn dirs(&self) -> &AppDirs {
        &self.dirs
    }

    /// Where [`Self::start_move_to_own_place`] would bring everything.
    pub const fn own_place(&self) -> Option<&AppDirs> {
        self.own_place.as_ref()
    }

    pub fn set_own_place(&mut self, place: Option<AppDirs>) {
        self.own_place = place;
    }

    /// Whether the notes are in a folder that the user has chosen, and do not move with the
    /// settings.
    pub fn has_chosen_folder(&self) -> bool {
        !is_same_folder(self.store().data_dir(), &self.dirs.data_dir)
    }

    pub fn locale(&self) -> Locale {
        self.locale
    }

    pub fn store(&self) -> &FsNoteStore {
        self.library.store()
    }

    /// The store, shareable with background work (it locks internally).
    pub fn shared_store(&self) -> Arc<FsNoteStore> {
        Arc::clone(self.library.store())
    }

    /// Every note in sidebar order.
    pub fn notes(&self) -> &[Note] {
        self.library.notes()
    }

    pub fn categories(&self) -> &[CategoryName] {
        self.library.categories()
    }

    /// Every tag, the most common ones first, and how many of [`Self::visible_notes`] have
    /// it.
    pub fn tags(&self) -> impl Iterator<Item = (&str, usize)> {
        let tags = self.library.tags().iter();
        tags.map(|tag| (tag.as_str(), self.found.count_with_tag(tag)))
    }

    pub fn note(&self, id: NoteId) -> Option<&Note> {
        self.library.note(id)
    }

    /// Every note that is linked with `id`, as seen from there.
    pub fn linked_with(&self, id: NoteId) -> &[LinkedNote] {
        self.library.linked_with(id)
    }

    /// The note that a link in the text of `source` leads to.
    pub fn find_linked(&self, target: &LinkTarget, source: NoteId) -> FoundNote {
        self.library.find_linked(target, source)
    }

    /// The window that the tile of `id` shares with others, if it does.
    pub fn tile_group(&self, id: NoteId) -> Option<&TileGroup> {
        self.library.tile_group(id)
    }

    /// All notes in the window of the tile of `id`, in their order.
    pub fn tile_members(&self, id: NoteId) -> &[NoteId] {
        self.library.tile_members(id)
    }

    /// The note that is in front in the window of the tile of `id`.
    pub fn front_of(&self, id: NoteId) -> NoteId {
        self.library.front_of(id)
    }

    /// The window of the tile of `id`, whether it is open or not.
    pub fn tile_frame(&self, id: NoteId) -> Option<TileFrame> {
        match self.tile_group(id) {
            Some(group) => Some(TileFrame::of_group(group)),
            None => self.note(id).map(TileFrame::of_note),
        }
    }

    /// Whether the user sees the tile of `id`: it is open, and in front in its window.
    pub fn is_tile_in_front(&self, id: NoteId) -> bool {
        self.windows.tile_windows.contains_key(&id) && self.front_of(id) == id
    }

    /// Changes whenever [`Self::find_linked`] may answer something else than before.
    pub fn links_version(&self) -> u64 {
        self.library.links_version()
    }

    pub fn active_note_id(&self) -> Option<NoteId> {
        self.active_note_id
    }

    pub fn active_note(&self) -> Option<&Note> {
        self.active_note_id.and_then(|id| self.note(id))
    }

    pub fn view_mode(&self) -> ViewMode {
        self.view_mode
    }

    pub fn search_query(&self) -> &str {
        &self.search_query
    }

    pub fn category_filter(&self) -> &CategoryFilter {
        &self.category_filter
    }

    /// Notes matching the search and category filter, in sidebar order.
    pub fn visible_notes(&self) -> impl Iterator<Item = &Note> {
        self.found.ids.iter().filter_map(|id| self.note(*id))
    }

    /// The ids of [`Self::visible_notes`], in the same order.
    pub fn visible_note_ids(&self) -> &[NoteId] {
        &self.found.ids
    }

    /// The notes in all categories that `query` finds, which does not have to be that of the
    /// sidebar.
    pub fn find_notes(&self, query: &str) -> Vec<NoteId> {
        self.library.search(query, &CategoryFilter::All).ids
    }

    /// What was read out of a note.
    pub fn digest(&self, id: NoteId) -> Option<&NoteDigest> {
        self.library.digest(id)
    }

    /// How many notes there would be with another category filter, and the same search.
    pub fn count_in(&self, filter: &CategoryFilter) -> usize {
        self.found.count_in(filter)
    }

    // ----- Selection -----------------------------------------------------

    pub fn set_active_note(&mut self, id: Option<NoteId>, cx: &mut Context<Self>) {
        let id = id.filter(|id| self.note(*id).is_some());
        if self.active_note_id == id {
            return;
        }
        self.active_note_id = id;
        cx.emit(AppEvent::ActiveNoteChanged(id));
        cx.notify();
        self.remember_what_is_shown(cx);
        if let Some(left) = self.new_note.take() {
            // The editor saves first what was written there.
            let this = cx.weak_entity();
            cx.defer(move |cx| {
                this.update(cx, |state, cx| state.discard_if_unused(&left, cx))
                    .ok();
            });
        }
    }

    /// Has the main window show the active note, whatever it shows now. If it is still
    /// about to open, it does so then.
    pub fn want_active_note(&mut self, cx: &mut Context<Self>) {
        self.is_active_note_wanted = true;
        cx.notify();
    }

    /// Whether the main window is to show the active note. It is asked only once.
    pub fn take_wanted_note(&mut self) -> bool {
        std::mem::take(&mut self.is_active_note_wanted)
    }

    pub fn set_view_mode(&mut self, mode: ViewMode, cx: &mut Context<Self>) {
        if self.view_mode != mode {
            self.view_mode = mode;
            cx.notify();
            self.remember_what_is_shown(cx);
        }
    }

    pub fn set_search_query(&mut self, query: &str, cx: &mut Context<Self>) {
        if self.search_query != query {
            query.clone_into(&mut self.search_query);
            self.refresh_visible();
            cx.notify();
        }
    }

    pub fn set_category_filter(&mut self, filter: CategoryFilter, cx: &mut Context<Self>) {
        if self.category_filter != filter {
            self.category_filter = filter;
            self.refresh_visible();
            cx.notify();
        }
    }

    // ----- Notes ---------------------------------------------------------

    /// Creates an empty note. `None` arguments use the current category
    /// filter and the configured default color. Failures are toasted.
    pub fn create_note(
        &mut self,
        category: Option<&str>,
        color: Option<NoteColor>,
        cx: &mut Context<Self>,
    ) -> Option<NoteId> {
        let category = category
            .unwrap_or_else(|| self.category_filter.category_for_new_note())
            .to_owned();
        let color = color.unwrap_or(self.config.default_note_color);
        let result = self.library.create_note("", &category, color);
        let note = self.report(result, cx)?;
        self.notes_changed(cx);
        Some(note.id)
    }

    /// Creates a note with a text that is there already, for example on the clipboard, like
    /// [`Self::create_note`] does.
    pub fn create_note_of(&mut self, body: &str, cx: &mut Context<Self>) -> Option<NoteId> {
        let category = self.category_filter.category_for_new_note().to_owned();
        let color = self.config.default_note_color;
        let result = self.library.create_note(body, &category, color);
        let note = self.report(result, cx)?;
        self.notes_changed(cx);
        Some(note.id)
    }

    /// Creates a note in the current category, clears the search so it is
    /// visible, and selects it: the main window's "New note". It is gone again if nothing
    /// is done with it before the user leaves it.
    pub fn create_and_select_note(&mut self, cx: &mut Context<Self>) -> Option<NoteId> {
        let id = self.create_note(None, None, cx)?;
        self.set_search_query("", cx);
        self.select_new_note(id, cx);
        Some(id)
    }

    /// Selects a note that was just made, as [`Self::create_and_select_note`] does.
    pub fn select_new_note(&mut self, id: NoteId, cx: &mut Context<Self>) {
        self.set_active_note(Some(id), cx);
        self.new_note = self.note(id).cloned();
    }

    /// Saves an edited body. Errors are returned, not toasted: the editor
    /// shows them in its save status.
    pub fn update_note_body(
        &mut self,
        id: NoteId,
        body: &str,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        match self.library.update_body(id, body) {
            Ok(changed) => {
                if changed {
                    self.notes_changed(cx);
                }
                Ok(())
            }
            Err(error) => {
                if matches!(error, CoreError::NoteNotFound(_)) {
                    // Deleted elsewhere: let its windows and lists follow.
                    self.reload_from_disk(cx);
                }
                Err(error)
            }
        }
    }

    /// Takes over text an editor could not save and is about to let go of
    /// (it switches notes or closes). It is written as soon as the store
    /// accepts it, or handed to the next editor that opens the note.
    pub fn keep_unsaved_body(&mut self, id: NoteId, body: String, cx: &mut Context<Self>) {
        if !self.library.keep_unsaved_body(id, body) {
            return;
        }
        let untitled = self.locale.tr(TextKey::Untitled);
        let title = self
            .note(id)
            .map_or_default(|note| note.display_title(untitled));
        let message = self.text_fmt(AppText::UnsavedTextKept, &[("title", &title)]);
        self.toast(message, true, cx);
        self.schedule_pending_save(cx);
    }

    /// Unsaved text kept for `id`, now owned by the calling editor.
    pub fn take_unsaved_body(&mut self, id: NoteId) -> Option<String> {
        self.library.take_unsaved_body(id)
    }

    /// Whether a save would go ahead now. Background retries ask first: a
    /// save blocks the UI for seconds while another process keeps the data
    /// folder locked, which is fine once but not every few seconds.
    pub fn accepts_saves(&self) -> bool {
        self.library.accepts_writes()
    }

    /// Whether there is text that could not be saved yet and would be lost with
    /// the app.
    pub fn has_unsaved_text(&self) -> bool {
        self.library.has_pending()
    }

    fn save_pending(&mut self, cx: &mut Context<Self>) {
        self.pending_retry = None;
        if self.accepts_saves() && self.library.save_pending() {
            self.notes_changed(cx);
        }
        self.schedule_pending_save(cx);
    }

    fn schedule_pending_save(&mut self, cx: &mut Context<Self>) {
        if !self.library.has_pending() || self.pending_retry.is_some() {
            return;
        }
        self.pending_retry = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_RETRY_DELAY).await;
            this.update(cx, |state, cx| state.save_pending(cx)).ok();
        }));
    }

    pub fn update_note_title(&mut self, id: NoteId, title: Option<&str>, cx: &mut Context<Self>) {
        let result = self.library.update_title(id, title);
        self.apply(result, cx);
    }

    /// Records that the note shows as a tile (so tiles reopen at launch).
    pub fn mark_tile_open(&mut self, id: NoteId, cx: &mut Context<Self>) {
        let result = self.library.open_tile(id);
        self.apply_or_retry(result, cx);
    }

    /// Closes the tiles of `ids` for good: they do not reopen at launch. Others stay in
    /// the windows they were in, and those with nothing left to show close. A tile
    /// closing after its note was deleted is not an error.
    pub fn close_tiles(&mut self, ids: &[NoteId], cx: &mut Context<Self>) {
        let ids: Vec<_> = ids
            .iter()
            .copied()
            .filter(|id| self.note(*id).is_some())
            .collect();
        let places = self.window_places();
        let result = self.library.close_tiles(&ids);
        self.arrange_windows(&places, &ids, None, cx);
        self.apply_or_retry(result, cx);
        // Also if that could not be saved.
        cx.notify();
    }

    /// Puts the tiles of `guests` into the window of `host`, next to that one, and
    /// `front` in front. Without a `layout`, a new group is a stack, and one that is there
    /// keeps its own. Returns whether that worked.
    pub fn join_tiles(
        &mut self,
        host: NoteId,
        guests: &[NoteId],
        layout: Option<GroupLayout>,
        side: Side,
        front: NoteId,
        cx: &mut Context<Self>,
    ) -> bool {
        let places = self.window_places();
        let result = self.library.join_tiles(host, guests, layout, side);
        if self.report(result, cx).is_none() {
            return false;
        }
        self.bring_tile_to_front(front, cx);
        self.arrange_windows(&places, &[], None, cx);
        self.notes_changed(cx);
        true
    }

    /// Gives the tile of `id` a window of its own again, at `place` or else about where it
    /// was before.
    pub fn detach_tile(&mut self, id: NoteId, place: Option<NoteGeometry>, cx: &mut Context<Self>) {
        let places = self.window_places();
        let result = self.library.detach_tile(id, place);
        if self.report(result, cx) == Some(true) {
            self.arrange_windows(&places, &[], Some(id), cx);
            self.notes_changed(cx);
        }
    }

    /// Changes the window that the tile of `id` shares with others, if it does: which of
    /// them are collapsed.
    pub fn update_tile_group(
        &mut self,
        id: NoteId,
        change: impl Fn(&mut TileGroup),
        cx: &mut Context<Self>,
    ) {
        let result = self.library.update_group(id, change);
        self.apply(result, cx);
    }

    /// The same for how they share it, and in which order. [`Self::step_tiles`] can take that
    /// back.
    pub fn rearrange_tile_group(
        &mut self,
        id: NoteId,
        change: impl Fn(&mut TileGroup),
        cx: &mut Context<Self>,
    ) {
        let result = self.library.rearrange_group(id, change);
        self.apply(result, cx);
    }

    /// Remembers that the user has brought the window of the tile of `id` from one place to
    /// another.
    pub fn remember_tile_place(&mut self, id: NoteId, from: TilePlace, to: TilePlace) {
        self.library.remember_tile_place(id, from, to);
    }

    /// Remembers that the user has put `tiles` next to the one of `source`.
    pub fn remember_gathering(&mut self, source: NoteId, tiles: Vec<GatheredTile>) {
        self.library.remember_gathering(source, tiles);
    }

    /// Takes back what the user has done last to the window of the tile of `id`, or does it
    /// again, and returns what that was.
    ///
    /// Notes are in the windows then that they had. To bring windows to other places, and to
    /// open those that are closed until they are gathered, is up to the caller.
    pub fn step_tiles(
        &mut self,
        id: NoteId,
        step: HistoryStep,
        cx: &mut Context<Self>,
    ) -> Option<TileStep> {
        let places = self.window_places();
        let result = self.library.step_tiles(id, step);
        let taken = self.report(result, cx)??;
        match &taken {
            TileStep::Place { .. } => {}
            TileStep::Windows { to, .. } => {
                self.bring_tile_to_front(id, cx);
                self.arrange_windows(&places, to.closed(), Some(id), cx);
                self.notes_changed(cx);
            }
            TileStep::Links(_) => self.notes_changed(cx),
            TileStep::Gathering { tiles, .. } => self.close_gathered(tiles, cx),
        }
        Some(taken)
    }

    /// Closes those of `tiles` that were only opened to be gathered. The next time, they open
    /// where they were before that.
    fn close_gathered(&mut self, tiles: &[GatheredTile], cx: &mut Context<Self>) {
        let mut closing = Vec::new();
        for tile in tiles {
            if let TileStand::Closed { x, y } = tile.to
                && let Some(frame) = self.tile_frame(tile.note)
            {
                let geometry = NoteGeometry {
                    x,
                    y,
                    ..frame.geometry
                };
                self.update_tile_geometry(tile.note, geometry, cx);
                closing.extend_from_slice(self.tile_members(tile.note));
            }
        }
        if !closing.is_empty() {
            self.close_tiles(&closing, cx);
        }
    }

    /// Shows the tile of `id` in front in the window it shares with others. That is
    /// stored once the user has come to rest there.
    pub fn bring_tile_to_front(&mut self, id: NoteId, cx: &mut Context<Self>) {
        if self.library.bring_to_front(id) {
            self.front_save = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(FRONT_SAVE_DELAY).await;
                this.update(cx, |state, _| state.save_tile_fronts()).ok();
            }));
            cx.notify();
        }
    }

    /// Stores which tiles are in front, unless that is not possible right now.
    pub fn save_tile_fronts(&mut self) {
        self.front_save = None;
        if let Err(error) = self.library.save_fronts() {
            tracing::debug!(%error, "did not save which tiles are in front");
        }
    }

    /// Rolls the window of the note's tile up to its header bar, or expands it again.
    pub fn set_tile_shaded(&mut self, id: NoteId, shaded: bool, cx: &mut Context<Self>) {
        if self.note(id).is_none() {
            return;
        }
        let result = self.library.set_shaded(id, shaded);
        self.apply(result, cx);
    }

    /// Moves the window of the note's tile to `layer` (floating above other windows,
    /// pinned to the desktop, or normal); see [`TileLayer`].
    pub fn set_tile_layer(&mut self, id: NoteId, layer: TileLayer, cx: &mut Context<Self>) {
        let (kind, on_top) = layer.note_fields();
        let result = self.library.set_layer(id, kind, on_top);
        self.apply(result, cx);
    }

    /// Where the window of each tile that is open stands according to the library.
    fn window_places(&self) -> HashMap<NoteId, (f32, f32)> {
        let open = self.windows.tile_windows.keys();
        open.filter_map(|id| Some((*id, self.window_place(*id)?)))
            .collect()
    }

    fn window_place(&self, id: NoteId) -> Option<(f32, f32)> {
        let geometry = self.tile_frame(id)?.geometry;
        Some((geometry.x, geometry.y))
    }

    /// Lets every window show the tiles that belong into it, after the library has
    /// changed. `places` are the [`Self::window_places`] from before that, and `closed` the
    /// tiles to show no longer. Of the windows that open, only the one with `user_at` in it
    /// gets the focus.
    fn arrange_windows(
        &mut self,
        places: &HashMap<NoteId, (f32, f32)>,
        closed: &[NoteId],
        user_at: Option<NoteId>,
        cx: &mut Context<Self>,
    ) {
        let plan = WindowPlan::new(
            &self.windows.tile_windows,
            |id| {
                if closed.contains(&id) {
                    &[]
                } else {
                    self.tile_members(id)
                }
            },
            |id| self.window_place(id).as_ref() == places.get(&id),
        );
        self.windows.tile_windows = plan.shown;
        close_windows_after_update(plan.close, cx);
        for id in plan.open {
            let has_user = user_at.is_some_and(|user_at| self.tile_members(id).contains(&user_at));
            let front = self.front_of(id);
            cx.emit(if has_user {
                AppEvent::RequestOpenTile(front)
            } else {
                AppEvent::RequestRestoreTile(front)
            });
        }
    }

    /// Records the window that has opened in `slot` (`None` if that failed). That of a
    /// tile shows the others in its group as well, unless they have another one already.
    pub fn finish_open_window(
        &mut self,
        slot: WindowSlot,
        handle: Option<AnyWindowHandle>,
        cx: &mut Context<Self>,
    ) {
        self.windows.finish_open(slot, handle);
        if matches!(slot, WindowSlot::Tile(_)) {
            self.arrange_windows(&self.window_places(), &[], None, cx);
            cx.notify();
        }
    }

    /// Links `source` to `target`, or takes that link back.
    ///
    /// Returns what has become of it, or `None` if nothing has.
    pub fn toggle_note_link(
        &mut self,
        source: NoteId,
        target: NoteId,
        cx: &mut Context<Self>,
    ) -> Option<LinkChange> {
        let change = self.next_link_change(source, target);
        let result = match change {
            LinkChange::Made => self.library.link_notes(source, target),
            LinkChange::Removed => self.library.unlink_notes(source, target),
            LinkChange::InText => return Some(change),
        };
        if !self.report(result, cx)? {
            return None;
        }
        self.notes_changed(cx);
        let is_still_there = change == LinkChange::Removed && self.links_to(source, target);
        Some(if is_still_there {
            LinkChange::InText
        } else {
            change
        })
    }

    /// [`Self::toggle_note_link`] in the tile of `source`, where [`Self::step_tiles`] can take
    /// it back.
    pub fn toggle_tile_link(
        &mut self,
        source: NoteId,
        target: NoteId,
        cx: &mut Context<Self>,
    ) -> Option<LinkChange> {
        let before = self.library.stored_links([source, target]);
        let change = self.toggle_note_link(source, target, cx);
        if let Some(before) = before {
            self.library.remember_tile_links(before);
        }
        change
    }

    /// What [`Self::toggle_note_link`] would do.
    pub fn next_link_change(&self, source: NoteId, target: NoteId) -> LinkChange {
        let is_stored = self
            .note(source)
            .is_some_and(|note| note.is_linked_to(target));
        if is_stored {
            LinkChange::Removed
        } else if self.links_to(source, target) {
            LinkChange::InText
        } else {
            LinkChange::Made
        }
    }

    /// Whether `source` links to `target`, in its text or not.
    pub fn links_to(&self, source: NoteId, target: NoteId) -> bool {
        let mut linked = self.linked_with(source).iter();
        linked.any(|linked| linked.id == target && linked.direction != LinkDirection::Incoming)
    }

    /// Stores the bounds of the window of the note's tile. Geometry is not shown
    /// anywhere, so observers are not woken for it. While the data folder moves it is
    /// skipped without a toast: the next move or close of the tile saves it.
    pub fn update_tile_geometry(
        &mut self,
        id: NoteId,
        geometry: NoteGeometry,
        cx: &mut Context<Self>,
    ) {
        if self.is_migrating() || self.note(id).is_none() {
            return;
        }
        let result = self.library.update_geometry(id, geometry);
        self.report(result, cx);
    }

    /// Gives a note the text of an earlier version and reports whether that
    /// worked. Open editors take it as an edit, so it can be undone there too.
    /// Ask them to save first ([`Self::request_flush`]).
    pub fn restore_version(
        &mut self,
        id: NoteId,
        saved_at: Timestamp,
        cx: &mut Context<Self>,
    ) -> bool {
        let result = self.library.restore_version(id, saved_at);
        let Some(changed) = self.report(result, cx) else {
            return false;
        };
        if changed {
            self.notes_changed(cx);
        }
        true
    }

    // ----- Boards ----------------------------------------------------------

    /// Whether the main window shows the board, or did so when it was closed.
    pub fn shows_board(&self) -> bool {
        self.shows_board
    }

    pub fn set_shows_board(&mut self, shows_board: bool, cx: &mut Context<Self>) {
        self.shows_board = shows_board;
        self.remember_what_is_shown(cx);
    }

    /// The board that the main window shows, if it shows one.
    pub fn board(&self) -> Option<&Board> {
        self.library.board()
    }

    /// The boards there are, the one that was open last first.
    pub fn boards(&mut self, cx: &mut Context<Self>) -> Vec<Board> {
        let result = self.library.boards();
        self.report(result, cx).unwrap_or_default()
    }

    /// Opens a board; see [`NoteLibrary::open_board`]. Returns whether one is open now.
    pub fn open_board(&mut self, id: Option<BoardId>, cx: &mut Context<Self>) -> bool {
        let first_name = self.text(AppText::Board);
        let result = self.library.open_board(id, first_name);
        self.report(result, cx);
        cx.notify();
        self.board().is_some()
    }

    pub fn close_board(&mut self, cx: &mut Context<Self>) {
        self.library.close_board();
        cx.notify();
    }

    /// Makes a board and opens it.
    pub fn create_board(&mut self, name: &str, cx: &mut Context<Self>) -> Result<()> {
        let result = self.library.create_board(name);
        cx.notify();
        result
    }

    /// Lets `change` edit the open board. Returns what `change` returned, or `None` if
    /// that could not be stored.
    pub fn change_board<T>(
        &mut self,
        change: impl FnOnce(&mut Board) -> Result<T>,
        cx: &mut Context<Self>,
    ) -> Option<T> {
        let result = self.library.change_board(change);
        // Also if it failed: what was dragged goes back then.
        cx.notify();
        let (result, _) = self.report(result, cx)?;
        Some(result)
    }

    /// [`Self::change_board`] for a dialog, which says itself what is wrong with a name.
    pub fn name_on_board(
        &mut self,
        change: impl FnOnce(&mut Board) -> Result<()>,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let result = self.library.change_board(change);
        cx.notify();
        self.answer(result.map(drop), cx)
    }

    /// Takes the last change to the open board back, or makes it again.
    pub fn step_board(&mut self, step: HistoryStep, cx: &mut Context<Self>) {
        let links = self.links_version();
        let result = self.library.step_board(step);
        self.report(result, cx);
        if self.links_version() == links {
            cx.notify();
        } else {
            self.notes_changed(cx);
        }
    }

    pub fn can_step_board(&self, step: HistoryStep) -> bool {
        self.library.can_step_board(step)
    }

    /// See [`NoteLibrary::board_steps`].
    pub fn board_steps(&self) -> usize {
        self.library.board_steps()
    }

    /// See [`NoteLibrary::join_board_steps`].
    pub fn join_board_steps(&mut self, count: usize) {
        self.library.join_board_steps(count);
    }

    /// Stores what is in sight on the open board, unless that is not possible right now.
    /// Nothing shows it but the board itself, so nobody is told.
    pub fn save_camera(&mut self, camera: Camera) {
        if let Err(error) = self.library.save_camera(camera) {
            tracing::debug!(%error, "did not save what is in sight on a board");
        }
    }

    /// Moves the open board to the trash, and opens another one. Its notes stay.
    pub fn delete_board(&mut self, cx: &mut Context<Self>) {
        let result = self.library.delete_board(DELETED);
        if self.report(result, cx).is_some() {
            self.open_board(None, cx);
        }
    }

    /// Writes the open board and its notes into a new folder in `into`.
    pub fn export_board(&mut self, into: &Path, cx: &mut Context<Self>) {
        match self.library.export_board(into) {
            Ok(path) => {
                let message = self.text_fmt(AppText::ExportedNote, &[("path", &path.display())]);
                self.toast(message, false, cx);
            }
            Err(error) => self.toast_error(AppText::ExportFailed, &error, cx),
        }
    }

    /// Makes a board of a JSON Canvas file and opens it. What becomes a note goes into the
    /// current category.
    pub fn import_canvas(&mut self, path: &Path, cx: &mut Context<Self>) {
        let category = self.category_filter.category_for_new_note().to_owned();
        let imported = match self.library.import_canvas(path, &category) {
            Ok(imported) => imported,
            Err(error) => {
                self.toast_error(AppText::ImportFailed, &error, cx);
                return;
            }
        };
        self.notes_changed(cx);
        let text = if imported.left_out == 0 {
            AppText::ImportedBoard
        } else {
            AppText::ImportedBoardInPart
        };
        let message = self.text_fmt(
            text,
            &[
                ("name", &imported.board.name()),
                ("notes", &imported.new_notes),
                ("count", &imported.left_out),
            ],
        );
        self.toast(message, false, cx);
    }

    /// The links between `notes`, every two of them once.
    pub fn links_between(&self, notes: &[NoteId]) -> Vec<LinkedPair> {
        self.library.links_between(notes)
    }

    /// Gives a link a label, or takes it away if that is blank.
    pub fn label_link(
        &mut self,
        link: &LinkedPair,
        label: &str,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let steps = self.board_steps();
        let mut result = self.library.label_link(link.from, link.to, label);
        // There can be one for each direction, but only one is shown.
        let goes_back = self
            .note(link.to)
            .is_some_and(|note| note.is_linked_to(link.from));
        if goes_back {
            result = result.and_then(|changed| {
                let back = self.library.label_link(link.to, link.from, label)?;
                Ok(changed || back)
            });
        }
        self.join_board_steps(steps);
        if matches!(result, Ok(true)) {
            self.notes_changed(cx);
        }
        self.answer(result.map(drop), cx)
    }

    // ----- Categories ----------------------------------------------------

    pub fn create_category(&mut self, name: &str, cx: &mut Context<Self>) -> Result<CategoryName> {
        let name = self.library.create_category(name)?;
        self.notes_changed(cx);
        Ok(name)
    }

    pub fn rename_category(&mut self, old: &str, new: &str, cx: &mut Context<Self>) -> Result<()> {
        self.library.rename_category(old, new)?;
        if self.category_filter == CategoryFilter::Named(old.trim().to_owned()) {
            self.category_filter = CategoryFilter::Named(new.trim().to_owned());
        }
        self.notes_changed(cx);
        Ok(())
    }

    pub fn delete_category(&mut self, name: &str, cx: &mut Context<Self>) -> bool {
        let result = self.library.delete_category(name);
        if self.report(result, cx).is_none() {
            return false;
        }
        if self.category_filter == CategoryFilter::Named(name.trim().to_owned()) {
            self.category_filter = CategoryFilter::All;
        }
        self.notes_changed(cx);
        true
    }

    // ----- Files ---------------------------------------------------------

    pub fn export_markdown_file(
        &mut self,
        id: NoteId,
        dest: &Path,
        cx: &mut Context<Self>,
    ) -> bool {
        match self.library.export_markdown_file(id, dest) {
            Ok(()) => {
                let path = dest.display();
                let message = self.text_fmt(AppText::ExportedNote, &[("path", &path)]);
                self.toast(message, false, cx);
                true
            }
            Err(error) => {
                self.toast_error(AppText::ExportFailed, &error, cx);
                false
            }
        }
    }

    /// Stores pasted or picked image bytes; returns the Markdown path
    /// (`images/<uuid>.<ext>`) to insert.
    pub fn save_pasted_image(
        &mut self,
        bytes: &[u8],
        ext: &str,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        match self.library.save_image_bytes(bytes, ext) {
            Ok(path) => Some(path),
            Err(error) => {
                self.toast_error(AppText::ImageSaveFailed, &error, cx);
                None
            }
        }
    }

    // ----- Configuration -------------------------------------------------

    /// [`Self::save_config`] for one change to the settings in use.
    pub fn change_config(
        &mut self,
        change: impl FnOnce(&mut AppConfig),
        cx: &mut Context<Self>,
    ) -> bool {
        let mut config = self.config.clone();
        change(&mut config);
        self.save_config(&config, cx)
    }

    /// Persists `config` and applies every side effect of the change: UI
    /// locale, theme, launch at login, shortcuts and the data folder.
    ///
    /// A new data folder is opened and loaded before anything is saved: if
    /// that fails, the previous settings and library stay in use untouched
    /// and `false` is returned, so a folder that cannot be read never becomes
    /// the saved choice. Then the file is written; if that fails nothing else
    /// changes. OS integrations that fail afterwards are toasted but keep the
    /// saved choice, so the next launch retries them.
    pub fn save_config(&mut self, config: &AppConfig, cx: &mut Context<Self>) -> bool {
        let mut config = config.sanitized();
        if config == self.config {
            return true;
        }
        let new_dir = config.effective_data_dir(&self.dirs);
        let new_library = if new_dir == self.config.effective_data_dir(&self.dirs) {
            None
        } else if self.is_migrating() {
            // The copy in flight would switch folders again when it ends.
            self.toast_error(AppText::OpenDataFolderFailed, &CoreError::DataDirBusy, cx);
            cx.notify();
            return false;
        } else {
            match open_store(&new_dir).and_then(NoteLibrary::load) {
                Ok(library) => Some(library),
                Err(error) => {
                    self.toast_error(AppText::OpenDataFolderFailed, &error, cx);
                    // Re-render so controls show the unchanged setting.
                    cx.notify();
                    return false;
                }
            }
        };
        // Launch at login is the one setting whose OS side is checked first:
        // a switch that shows "on" while the OS refused the entry would lie,
        // and nothing retries it later. The other settings still save.
        if config.launch_at_login != self.config.launch_at_login
            && let Err(error) = crate::platform_runtime::sync_autostart(config.launch_at_login)
        {
            self.toast_error(AppText::LaunchAtLoginFailed, &format!("{error:#}"), cx);
            config.launch_at_login = self.config.launch_at_login;
            if config == self.config {
                // Re-render so the switch snaps back.
                cx.notify();
                return false;
            }
        }
        if let Err(error) = config.save(&self.dirs.config_file()) {
            self.toast_error(AppText::SettingsSaveFailed, &error, cx);
            // The OS entry must keep matching the setting that stays in use.
            if config.launch_at_login != self.config.launch_at_login
                && let Err(error) =
                    crate::platform_runtime::sync_autostart(self.config.launch_at_login)
            {
                tracing::warn!("could not restore launch at login: {error:#}");
            }
            // Re-render so controls show the unchanged setting.
            cx.notify();
            return false;
        }
        let old = std::mem::replace(&mut self.config, config);

        let locale = resolve_locale(&self.config);
        if locale != self.locale {
            self.locale = locale;
            gpui_kit::component::set_locale(locale.tag());
            crate::platform_runtime::relocalize_tray(locale, cx);
            crate::commands::install_app_menu(locale, cx);
        }

        // Only touches what differs.
        crate::theme::sync_theme(&self.config, Some(cx.window_appearance()), cx);

        if old.hotkeys != self.config.hotkeys || old.shortcuts != self.config.shortcuts {
            crate::keymap::apply(&self.config, cx);
            // It shows the keys of its commands.
            crate::commands::install_app_menu(self.locale, cx);
        }
        if old.hotkeys != self.config.hotkeys {
            for failure in crate::platform_runtime::apply_hotkeys(&self.config.hotkeys, cx) {
                let message = self.text_fmt(
                    AppText::HotkeyUnavailable,
                    &[
                        ("shortcut", &failure.accelerator),
                        ("error", &failure.error),
                    ],
                );
                self.toast(message, true, cx);
            }
        }

        if let Some(library) = new_library {
            self.replace_library(library, cx);
        }

        cx.emit(AppEvent::ConfigChanged);
        cx.notify();
        true
    }

    /// Zooms the whole interface one step (keyboard zoom): saves the new UI
    /// scale and toasts it. The toast also shows at the limits, so a key
    /// press there never looks ignored.
    pub fn zoom(&mut self, step: ZoomStep, cx: &mut Context<Self>) {
        let mut config = self.config.clone();
        config.ui_scale = step.apply(config.ui_scale);
        if !self.save_config(&config, cx) {
            return; // Already toasted.
        }
        let percent = ui_scale_percent(self.config.ui_scale);
        let message = self.text_fmt(AppText::UiScaleChanged, &[("percent", &percent)]);
        self.toast(message, false, cx);
    }

    // ----- Data folder ---------------------------------------------------

    /// Asks every editor to save now; see [`AppEvent::FlushEditors`].
    pub fn request_flush(&mut self, cx: &mut Context<Self>) {
        cx.emit(AppEvent::FlushEditors);
    }

    /// Copies the data folder to `target` (which must be empty of Floret
    /// data) in the background, then switches to it by saving
    /// `data_dir_override`. The old folder is left in place.
    ///
    /// Editors save first. While the copy runs the library is read-only
    /// ([`Self::is_migrating`]): edits fail with a "being moved" error and
    /// stay unsaved in their editors, which write them into the new folder
    /// once it is in use (or back into the old one if the copy fails).
    pub fn start_data_dir_migration(&mut self, target: PathBuf, cx: &mut Context<Self>) {
        self.start_copy(
            target.clone(),
            cx,
            move |source, _| {
                floret_core::storage::migrate_data_dir(source, &target).map(|()| target)
            },
            |state, target, hold, cx| state.switch_to_copy(&target, hold, cx),
        );
    }

    /// Moves settings and notes into the folder next to the program, in the same way as
    /// [`Self::start_data_dir_migration`]. The old files go to the trash. Notes in a folder
    /// that the user has chosen stay there.
    pub fn start_move_to_own_place(&mut self, cx: &mut Context<Self>) {
        let Some(place) = self.own_place.clone() else {
            return;
        };
        self.start_copy(
            place.data_dir.clone(),
            cx,
            move |_, dirs| CopiedAppDirs::new(dirs, &place),
            Self::switch_to_own_place,
        );
    }

    /// Saves what the editors have, runs `copy` in the background, with the folders of the
    /// notes and of the app, and goes on with `switch`, which returns whether another library
    /// is in use now.
    fn start_copy<T: Send + 'static>(
        &mut self,
        target: PathBuf,
        cx: &mut Context<Self>,
        copy: impl FnOnce(&Path, &AppDirs) -> Result<T> + Send + 'static,
        switch: impl FnOnce(&mut Self, T, WriterHold, &mut Context<Self>) -> bool + 'static,
    ) {
        if self.is_migrating() {
            return;
        }
        self.request_flush(cx);
        let this = cx.weak_entity();
        // Deferred work runs after the `FlushEditors` subscribers, so the
        // copy includes what they saved.
        cx.defer(move |cx| {
            this.update(cx, |state, cx| state.run_copy(target, cx, copy, switch))
                .ok();
        });
    }

    fn run_copy<T: Send + 'static>(
        &mut self,
        target: PathBuf,
        cx: &mut Context<Self>,
        copy: impl FnOnce(&Path, &AppDirs) -> Result<T> + Send + 'static,
        switch: impl FnOnce(&mut Self, T, WriterHold, &mut Context<Self>) -> bool + 'static,
    ) {
        if self.is_migrating() {
            return;
        }
        // Take the shared cross-process hold on the main thread before
        // spawning the copy: concurrent writers wait (then fail with busy),
        // and `abandon_migration` can release it synchronously on quit before
        // editors flush their final saves.
        let hold = match self.store().hold_off_writers() {
            Ok(hold) => hold,
            Err(error) => {
                self.toast_error(AppText::MigrateDataFailed, &error, cx);
                return;
            }
        };
        let source = self.store().data_dir().to_path_buf();
        tracing::info!(from = %source.display(), to = %target.display(), "moving the data folder");
        self.migration = Some(target);
        self.migration_hold = Some(hold);
        self.library.set_read_only(true);
        cx.notify();
        let dirs = self.dirs.clone();
        let copy = cx
            .background_executor()
            .spawn(async move { copy(&source, &dirs) });
        cx.spawn(async move |this, cx| {
            let result = copy.await;
            this.update(cx, |state, cx| state.finish_migration(result, switch, cx))
                .ok();
        })
        .detach();
    }

    fn finish_migration<T>(
        &mut self,
        result: Result<T>,
        switch: impl FnOnce(&mut Self, T, WriterHold, &mut Context<Self>) -> bool,
        cx: &mut Context<Self>,
    ) {
        let (Some(_), Some(hold)) = (self.migration.take(), self.migration_hold.take()) else {
            return; // Abandoned while quitting.
        };
        let moved = match result {
            Ok(copy) => switch(self, copy, hold, cx),
            Err(error) => {
                drop(hold);
                self.toast_error(AppText::MigrateDataFailed, &error, cx);
                false
            }
        };
        if !moved {
            self.library.set_read_only(false);
            // Reloads were refused during the copy; catch up with whatever
            // other processes changed meanwhile.
            self.reload_from_disk(cx);
        }
        // Edits refused during the copy are still in their editors, or were
        // kept when those closed. The latter are saved right here: the new
        // folder's tiles are restored after this update and must see which
        // ones were closed meanwhile.
        self.save_pending(cx);
        self.request_flush(cx);
        cx.notify();
    }

    /// Makes the finished copy at `target` the data folder. The old library
    /// is still read-only and `hold` still keeps other processes from writing
    /// there, so nothing lands in the folder being left behind.
    fn switch_to_copy(&mut self, target: &Path, hold: WriterHold, cx: &mut Context<Self>) -> bool {
        let mut config = self.config.clone();
        config.data_dir_override = Some(target.to_path_buf());
        if !self.save_config(&config, cx) {
            return false;
        }
        if let Err(error) = hold.mark_moved(target) {
            tracing::warn!(%error, "could not mark the old data folder as moved");
        }
        let path = target.display();
        let message = self.text_fmt(AppText::MigrateDataDone, &[("path", &path)]);
        self.toast(message, false, cx);
        true
    }

    /// Goes on with the settings and notes next to the program, as
    /// [`Self::switch_to_copy`] does with notes alone.
    fn switch_to_own_place(
        &mut self,
        copied: CopiedAppDirs,
        hold: WriterHold,
        cx: &mut Context<Self>,
    ) -> bool {
        let has_notes = copied.has_notes();
        let mut config = self.config.clone();
        if has_notes {
            config.data_dir_override = None;
        }
        let opened = copied.put_in_place().and_then(|place| {
            let library = has_notes
                .then(|| open_library(&config, &place))
                .transpose()
                .inspect_err(|_| {
                    // Or the next start would find it.
                    if let Err(error) = delete_app_dirs(&place) {
                        tracing::error!(%error, "could not remove a copy that is of no use");
                    }
                })?;
            Ok((place, library))
        });
        let (place, library) = match opened {
            Ok(opened) => opened,
            Err(error) => {
                drop(hold);
                self.toast_error(AppText::MigrateDataFailed, &error, cx);
                return false;
            }
        };

        let left = std::mem::replace(&mut self.dirs, place);
        self.own_place = None;
        self.config = config;
        // They may have changed since the copy was made.
        if let Err(error) = self.config.save(&self.dirs.config_file()) {
            self.toast_error(AppText::SettingsSaveFailed, &error, cx);
        }
        if let Some(library) = library {
            if let Err(error) = hold.mark_moved(&self.dirs.data_dir) {
                tracing::warn!(%error, "could not mark the old data folder as moved");
            }
            self.replace_library(library, cx);
        }
        let path = self.dirs.config_dir.display().to_string();
        let message = self.text_fmt(AppText::MoveToOwnPlaceDone, &[("path", &path)]);
        self.toast(message, false, cx);
        cx.emit(AppEvent::ConfigChanged);
        self.clear_left_place(left, cx);
        has_notes
    }

    /// Removes the old files in the background. If the app ends before that is done,
    /// [`floret_core::storage::finish_move`] does it with the next start.
    fn clear_left_place(&self, left: AppDirs, cx: &mut Context<Self>) {
        let folder = left.config_dir.display().to_string();
        let clearing = cx
            .background_executor()
            .spawn(async move { clear_left_app_dirs(&left, DELETED) });
        cx.spawn(async move |this, cx| {
            if let Err(error) = clearing.await {
                this.update(cx, |state, cx| {
                    let args: [(&str, &dyn fmt::Display); 2] =
                        [("path", &folder), ("error", &error)];
                    let message = state.text_fmt(AppText::OldPlaceNotCleared, &args);
                    state.toast(message, true, cx);
                })
                .ok();
            }
        })
        .detach();
    }

    /// Prepares for the editors' final saves, which run after this, and
    /// makes the last attempt to write text that closed editors left behind.
    pub fn prepare_to_quit(&mut self) {
        self.abandon_migration();
        self.save_session();
        self.save_tile_fronts();
        self.library.save_pending();
        if self.library.has_pending() {
            tracing::error!("quitting with changes that could not be saved");
        }
    }

    /// Ends a migration without switching folders because the app is
    /// quitting: the old folder stays current, so final saves must be allowed
    /// to land in it. The background copy is abandoned with the process; the
    /// half-filled target is left for the user to delete.
    fn abandon_migration(&mut self) {
        if let Some(target) = self.migration.take() {
            tracing::warn!(
                target = %target.display(),
                "quitting while the data folder was being moved; the move is abandoned"
            );
            // Release the shared cross-process hold first so editors' final
            // exclusive saves are never blocked by it.
            self.migration_hold = None;
            self.library.set_read_only(false);
        }
    }

    // ----- Changes made by other processes -------------------------------

    /// Re-reads every note and category after another process (e.g.
    /// `floret-cli`) changed the data folder, and brings windows in line:
    ///
    /// - tiles of deleted notes close, and so do tiles whose note another
    ///   process marked closed (`tile_open` went from true to false); they
    ///   close without writing `tile_open` back, and save their edits and
    ///   position as any closing tile does;
    /// - tiles that share a window now, or no longer, go where they belong;
    /// - notes another process marked open (`tile_open` went from false to
    ///   true) get their tiles through [`AppEvent::RequestOpenTile`];
    /// - a deleted active note gives way to the first visible note, and a
    ///   filter on a deleted category falls back to all notes.
    ///
    /// Open editors keep unsaved text (see `NoteEditorPane::sync_body`).
    /// Returns `false`, changing nothing, while the data folder is being
    /// moved (the library is about to be replaced) or when reading failed.
    pub fn reload_from_disk(&mut self, cx: &mut Context<Self>) -> bool {
        if self.is_migrating() {
            tracing::warn!("ignoring a reload request while the data folder is being moved");
            return false;
        }
        let was_open: HashSet<NoteId> = self
            .notes()
            .iter()
            .filter(|note| note.tile_open)
            .map(|note| note.id)
            .collect();
        let places = self.window_places();
        let had_board = self.board().is_some();
        let changed = match self.library.reload() {
            Ok(changed) => changed,
            Err(error) => {
                self.toast_error(AppText::ActionFailed, &error, cx);
                return false;
            }
        };
        if !changed {
            return false;
        }
        if had_board && self.board().is_none() {
            // Another program has deleted it.
            self.open_board(None, cx);
        }
        let changes = TileChanges::between(
            &was_open,
            self.library.notes(),
            self.windows.tile_windows.keys().copied(),
        );
        self.arrange_windows(&places, &changes.close, None, cx);

        // Replaced below in one step, so views see a single selection change.
        let lost_active = self
            .active_note_id
            .take_if(|id| self.library.note(*id).is_none())
            .is_some();
        self.notes_changed(cx);
        if lost_active {
            self.active_note_id = self.found.ids.first().copied();
            cx.emit(AppEvent::ActiveNoteChanged(self.active_note_id));
        }
        let mut opening = Vec::new();
        for id in changes.open {
            // Those in one window open together, and maybe that is open already.
            let front = self.front_of(id);
            if !self.windows.tile_windows.contains_key(&id) && !opening.contains(&front) {
                opening.push(front);
                cx.emit(AppEvent::RequestOpenTile(front));
            }
        }
        true
    }

    /// [`Self::reload_from_disk`] after the watcher has seen `changes`.
    pub fn follow_changes(&mut self, changes: &Changes, cx: &mut Context<Self>) {
        let store = self.library.store();
        if changes.is_incomplete {
            store.reread_all();
        } else {
            store.reread(&changes.files);
        }
        self.reload_from_disk(cx);
    }

    /// Makes every save fail, as while the data folder is being moved.
    #[cfg(test)]
    pub fn refuse_saves(&mut self, refuse: bool) {
        self.library.set_read_only(refuse);
    }

    // ----- Startup notices -----------------------------------------------

    /// Queues a message for the main window to show when it opens.
    pub fn push_startup_notice(&mut self, message: impl Into<SharedString>, is_error: bool) {
        self.startup_notices.push((message.into(), is_error));
    }

    /// The queued messages, each returned once, and whether they are errors.
    pub fn take_startup_notices(&mut self) -> Vec<(SharedString, bool)> {
        std::mem::take(&mut self.startup_notices)
    }

    pub fn request(&mut self, event: AppEvent, cx: &mut Context<Self>) {
        cx.emit(event);
    }

    // ----- Internals -----------------------------------------------------

    /// Switches to `library` (already loaded from the new data folder).
    fn replace_library(&mut self, mut library: NoteLibrary, cx: &mut Context<Self>) {
        // Unsaved text belongs in the old folder if that still takes it. After
        // a move it does not (it is read-only), and the text comes along.
        self.library.save_pending();
        library.adopt_pending(&mut self.library);
        // Tiles show notes of the old folder. They close silently: their
        // `tile_open` flags belong to the old folder and stay as they are.
        // The new folder's open tiles are restored on `LibraryReplaced`.
        close_windows_after_update(self.windows.take_tiles(), cx);
        // A migration copies note ids, so the selection usually survives, and boards too.
        let keep = self.active_note_id.filter(|id| library.note(*id).is_some());
        let board = self.board().map(|board| board.id);
        self.library = library;
        self.deleted.clear();
        self.new_note = None;
        if board.is_some() {
            self.open_board(board, cx);
        }
        self.category_filter = CategoryFilter::All;
        self.notes_changed(cx);
        let next = keep.or_else(|| self.library.notes().first().map(|note| note.id));
        self.set_active_note(next, cx);
        cx.emit(AppEvent::LibraryReplaced);
    }

    fn refresh_visible(&mut self) {
        self.found = self
            .library
            .search(&self.search_query, &self.category_filter);
    }

    fn notes_changed(&mut self, cx: &mut Context<Self>) {
        if self
            .active_note_id
            .is_some_and(|id| self.library.note(id).is_none())
        {
            self.active_note_id = None;
            cx.emit(AppEvent::ActiveNoteChanged(None));
        }
        if let CategoryFilter::Named(name) = &self.category_filter
            && !self.library.categories().iter().any(|c| c.as_str() == name)
        {
            self.category_filter = CategoryFilter::All;
        }
        self.refresh_visible();
        cx.emit(AppEvent::NotesChanged);
        cx.notify();
    }

    /// [`Self::apply`] for the state of a tile, which the library keeps and writes later
    /// while the store is busy. There is nothing the user has to act on then.
    fn apply_or_retry(&mut self, result: Result<bool>, cx: &mut Context<Self>) {
        match result {
            Err(CoreError::DataDirBusy | CoreError::DataDirLocked(_)) => {
                self.schedule_pending_save(cx);
            }
            result => self.apply(result, cx),
        }
    }

    /// Emits a change when `result` reports one; toasts errors.
    fn apply(&mut self, result: Result<bool>, cx: &mut Context<Self>) {
        if self.report(result, cx) == Some(true) {
            self.notes_changed(cx);
        }
    }

    /// `Some(value)` on success; refreshes from disk if a note or the board
    /// disappeared elsewhere, and toasts other errors.
    fn report<T>(&mut self, result: Result<T>, cx: &mut Context<Self>) -> Option<T> {
        match result {
            Ok(value) => Some(value),
            Err(error @ (CoreError::NoteNotFound(_) | CoreError::BoardNotFound(_))) => {
                tracing::info!(%error, "gone from the disk; reloading library");
                self.reload_from_disk(cx);
                None
            }
            Err(error) => {
                self.toast(self.explain(&error), true, cx);
                None
            }
        }
    }

    /// [`Self::report`] for a dialog that is about something: hands an error back for it to
    /// show, unless that thing is gone, with which the dialog can only close.
    fn answer(&mut self, result: Result<()>, cx: &mut Context<Self>) -> Result<()> {
        if let Err(CoreError::NoteNotFound(_) | CoreError::BoardNotFound(_)) = result {
            self.report(result, cx);
            return Ok(());
        }
        result
    }

    /// Tells what has gone wrong.
    pub fn explain(&self, error: &CoreError) -> String {
        match error {
            // The user typed these names; tell what is wrong with them.
            CoreError::InvalidCategory(_) => {
                self.locale.tr(TextKey::CategoryNameInvalid).to_owned()
            }
            CoreError::CategoryExists(_) => {
                self.locale.tr(TextKey::CategoryAlreadyExists).to_owned()
            }
            // Nothing else is asked for that a group cannot do.
            CoreError::InvalidGroup(_) => self.text_fmt(
                AppText::WindowIsFull,
                &[("count", &floret_core::groups::MAX_GROUP_MEMBERS)],
            ),
            error => self.text_fmt(AppText::ActionFailed, &[("error", error)]),
        }
    }

    fn toast_error(&mut self, key: AppText, error: &dyn fmt::Display, cx: &mut Context<Self>) {
        let message = self.text_fmt(key, &[("error", error)]);
        self.toast(message, true, cx);
    }

    // `text::tr_app` reads the locale through the global, which would
    // re-borrow this entity while it is being updated; use our own copy.
    fn text(&self, key: AppText) -> &'static str {
        key.get(self.locale)
    }

    pub fn text_fmt(&self, key: AppText, args: &[(&str, &dyn fmt::Display)]) -> String {
        format_template(self.text(key), args)
    }
}

/// The UI locale: the configured one, else the OS language, else English.
pub fn resolve_locale(config: &AppConfig) -> Locale {
    config.locale.unwrap_or_else(system_locale)
}

/// The OS language (see `floret_platform::locale`), else English.
pub fn system_locale() -> Locale {
    supported_locale(&floret_platform::locale::system_locale_tags())
}

/// The first of `tags` (most preferred first) that Floret ships, so a
/// French-then-Chinese preference list picks Chinese; English otherwise.
fn supported_locale(tags: &[String]) -> Locale {
    tags.iter()
        .find_map(|tag| Locale::from_tag(tag))
        .unwrap_or_default()
}

/// The tiles to close and open after the notes were re-read from disk; see
/// [`AppState::reload_from_disk`].
#[derive(Debug, Default, PartialEq, Eq)]
struct TileChanges {
    /// Shown tiles whose note was deleted or marked closed elsewhere.
    close: Vec<NoteId>,
    /// Notes marked open elsewhere that have no tile yet, in sidebar order.
    open: Vec<NoteId>,
}

impl TileChanges {
    /// `was_open`: notes marked open before the reload; `notes`: the notes
    /// now; `shown`: notes with a tracked tile window.
    ///
    /// Only *changes* of the flag count, so tiles hidden with "hide notes"
    /// (still marked open, but closed) stay hidden, and a tile shown while
    /// its flag failed to save stays shown.
    fn between(
        was_open: &HashSet<NoteId>,
        notes: &[Note],
        shown: impl IntoIterator<Item = NoteId>,
    ) -> Self {
        let now: HashMap<NoteId, bool> =
            notes.iter().map(|note| (note.id, note.tile_open)).collect();
        let shown: HashSet<NoteId> = shown.into_iter().collect();
        let mut close: Vec<NoteId> = shown
            .iter()
            .copied()
            .filter(|id| match now.get(id) {
                None => true,
                Some(&open) => !open && was_open.contains(id),
            })
            .collect();
        close.sort_unstable();
        let open = notes
            .iter()
            .filter(|note| {
                note.tile_open && !was_open.contains(&note.id) && !shown.contains(&note.id)
            })
            .map(|note| note.id)
            .collect();
        Self { close, open }
    }
}

/// Closes `windows` once the current update is over.
///
/// Removing a window runs the app's window-closed observers synchronously,
/// and [`crate::commands`] answers those by updating [`AppState`]. Inside an
/// `AppState` update that would lease the entity a second time and panic, so
/// every close requested from state code goes through here. Callers stop
/// tracking the windows first (see [`WindowRegistry::take_tiles`]) so the
/// slots are free at once.
fn close_windows_after_update(windows: Vec<AnyWindowHandle>, cx: &mut App) {
    if windows.is_empty() {
        return;
    }
    cx.defer(move |cx| {
        for window in windows {
            // Fails only if the window is already gone.
            window
                .update(cx, |_, window, _| window.remove_window())
                .ok();
        }
    });
}

/// Opens the store and library at the configured data folder.
pub fn open_library(config: &AppConfig, dirs: &AppDirs) -> Result<NoteLibrary> {
    open_store(&config.effective_data_dir(dirs)).and_then(NoteLibrary::load)
}

fn open_store(data_dir: &Path) -> Result<FsNoteStore> {
    Ok(FsNoteStore::open(data_dir)?.with_history_interval(HISTORY_INTERVAL))
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use floret_core::config::ThemePreference;
    use floret_core::storage::NoteStore as _;
    use gpui_kit::component::ActiveTheme as _;
    use gpui_kit::{AppContext as _, TestAppContext, px};

    use super::*;
    use crate::test_app::{TestApp, close};

    /// A stand-in window handle: GPUI only creates real ones for real windows.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    struct FakeWindow(u64);

    impl RegisteredWindow for FakeWindow {
        fn id(&self) -> WindowId {
            WindowId::from(self.0)
        }
    }

    #[test]
    fn window_registry_reserves_slots_while_opening() {
        let mut registry = WindowRegistry::<FakeWindow>::default();
        assert!(registry.begin_open(WindowSlot::Settings));
        assert!(
            !registry.begin_open(WindowSlot::Settings),
            "already opening"
        );
        registry.finish_open(WindowSlot::Settings, None);
        assert!(
            registry.begin_open(WindowSlot::Settings),
            "failed open frees it"
        );
        assert!(registry.begin_open(WindowSlot::QuickNote));
        assert!(
            registry.begin_open(WindowSlot::QuickNote),
            "quick notes stack"
        );
        registry.finish_open(WindowSlot::Settings, None);
        assert!(registry.is_empty());
    }

    #[gpui_kit::test]
    fn what_the_settings_say_about_looks_shows_at_once(cx: &mut TestAppContext) {
        let app = TestApp::start(&[], cx);
        let change = |change: fn(&mut AppConfig), cx: &mut TestAppContext| {
            let state = app.state.clone();
            assert!(state.update(cx, |state, cx| state.change_config(change, cx)));
        };
        change(|config| config.theme = ThemePreference::Dark, cx);
        assert!(cx.read(|cx| cx.theme().is_dark()));
        change(|config| config.theme = ThemePreference::Light, cx);
        assert!(!cx.read(|cx| cx.theme().is_dark()));
        change(|config| config.ui_scale = 1.5, cx);
        assert_eq!(cx.read(|cx| cx.theme().font_size), px(24.));
        change(|config| config.paper_tint = 2., cx);
        let tint = cx.read(|cx| crate::theme::stationery(cx).tint);
        assert!((tint - 2.).abs() < f32::EPSILON);
    }

    #[gpui_kit::test]
    fn a_note_can_be_filed_under_a_new_or_an_existing_name(cx: &mut TestAppContext) {
        let app = TestApp::start(&["first", "second"], cx);
        app.state.update(cx, |state, cx| {
            let category = |state: &AppState, id| state.note(id).expect("note").category.clone();
            assert!(state.file_notes(&[app.notes[0]], " Work ", cx));
            assert!(state.file_notes(&[app.notes[1]], "Work", cx));
            assert!(
                state.file_notes(&[app.notes[1]], "Work", cx),
                "already filed there"
            );
            assert_eq!(category(state, app.notes[0]), "Work");
            assert_eq!(category(state, app.notes[1]), "Work");

            assert!(!state.file_notes(&[app.notes[1]], "a/b", cx));
            assert_eq!(category(state, app.notes[1]), "Work");
            assert_eq!(state.categories().len(), 1);
        });
    }

    #[gpui_kit::test]
    fn a_refused_category_name_is_explained(cx: &mut TestAppContext) {
        let app = TestApp::start(&["note"], cx);
        let toasts = Rc::new(RefCell::new(Vec::new()));
        let _subscription = cx.update(|cx| {
            let toasts = Rc::clone(&toasts);
            cx.subscribe(&app.state, move |_, event: &AppEvent, _| {
                if let AppEvent::Toast(toast) = event {
                    toasts.borrow_mut().push(toast.message.to_string());
                }
            })
        });
        let text = |key: TextKey| Locale::English.tr(key).to_owned();
        app.state.update(cx, |state, cx| {
            assert!(!state.file_notes(&[app.notes[0]], "a/b", cx));
            // A dialog shows it itself.
            let invalid = state.file_notes_under(&[app.notes[0]], "a/b", cx);
            state.create_category("Work", cx).expect("a category");
            let taken = state.create_category("Work", cx);
            let explained = [invalid.expect_err("no name"), taken.expect_err("taken")];
            assert_eq!(
                explained.map(|error| state.explain(&error)),
                [
                    text(TextKey::CategoryNameInvalid),
                    text(TextKey::CategoryAlreadyExists)
                ]
            );
        });
        cx.run_until_parked();
        assert_eq!(*toasts.borrow(), [text(TextKey::CategoryNameInvalid)]);
    }

    #[test]
    fn taken_tiles_free_their_slots_and_are_not_reported_again() {
        let (a, b) = (NoteId::new(), NoteId::new());
        let mut registry = WindowRegistry::<FakeWindow>::default();
        for (note, window) in [(a, FakeWindow(1)), (b, FakeWindow(2))] {
            assert!(registry.begin_open(WindowSlot::Tile(note)));
            registry.finish_open(WindowSlot::Tile(note), Some(window));
        }
        registry.finish_open(WindowSlot::Main, Some(FakeWindow(3)));

        registry.tile_windows.remove(&a);
        assert!(
            registry.begin_open(WindowSlot::Tile(a)),
            "the slot is free before the old window is gone"
        );
        registry.finish_open(WindowSlot::Tile(a), None);
        // The deferred close later reports the window; it is no longer ours.
        assert_eq!(registry.forget(FakeWindow(1).id()), None);

        assert_eq!(registry.take_tiles(), vec![FakeWindow(2)]);
        assert_eq!(registry.forget(FakeWindow(2).id()), None);
        assert_eq!(registry.forget(FakeWindow(3).id()), Some(WindowSlot::Main));
        assert!(registry.is_empty());
    }

    #[test]
    fn a_window_with_several_tiles_counts_once() {
        let notes: [NoteId; 3] = std::array::from_fn(|_| NoteId::new());
        let [a, b, alone] = notes;
        let (shared, other) = (FakeWindow(1), FakeWindow(2));
        let mut registry = WindowRegistry {
            tile_windows: HashMap::from([(a, shared), (b, shared), (alone, other)]),
            ..WindowRegistry::default()
        };
        let mut handles = registry.tile_handles();
        handles.sort_by_key(|handle| handle.0);
        assert_eq!(handles, [shared, other]);

        assert_eq!(registry.tile_in(shared.id(), b), Some(b));
        assert_eq!(registry.tile_in(other.id(), b), Some(alone), "it has left");
        // While a window opens, nobody knows about it.
        let (opening, new) = (FakeWindow(3), NoteId::new());
        assert_eq!(registry.tile_in(opening.id(), new), Some(new));
        assert_eq!(registry.tile_in(opening.id(), a), None, "all are elsewhere");

        let slot = registry.forget(shared.id());
        assert!([a, b].map(|id| Some(WindowSlot::Tile(id))).contains(&slot));
        assert_eq!(registry.tile_windows, HashMap::from([(alone, other)]));
    }

    #[test]
    fn windows_follow_the_tiles_that_belong_into_them() {
        type Windows<'a> = &'a [(NoteId, u64)];

        let notes: [NoteId; 4] = std::array::from_fn(|_| NoteId::new());
        let [a, b, c, d] = notes;
        // The windows until now, the notes that belong together, those that stay where
        // they are, and what is to become of the windows.
        let plan = |shown: Windows, groups: &[&[NoteId]], staying: &[NoteId]| {
            let shown: HashMap<_, _> = shown
                .iter()
                .map(|(note, window)| (*note, FakeWindow(*window)))
                .collect();
            let members = |id: NoteId| {
                let group = groups.iter().find(|group| group.contains(&id));
                group.map_or(&[][..], |group| *group)
            };
            WindowPlan::new(&shown, members, |id| staying.contains(&id))
        };
        let expected = |shown: Windows, close: &[u64], open: &[NoteId]| WindowPlan {
            shown: shown
                .iter()
                .map(|(note, window)| (*note, FakeWindow(*window)))
                .collect(),
            close: close.iter().copied().map(FakeWindow).collect(),
            open: open.to_vec(),
        };

        // One joins the other, whichever is older. The third has nothing to do with it.
        let apart = [(a, 1), (b, 2), (c, 3)];
        assert_eq!(
            plan(&apart, &[&[a, b], &[c]], &[a, c]),
            expected(&[(a, 1), (b, 1), (c, 3)], &[2], &[])
        );
        assert_eq!(
            plan(&apart, &[&[b, a], &[c]], &[b, c]),
            expected(&[(a, 2), (b, 2), (c, 3)], &[1], &[])
        );
        // One that had no tile yet comes along.
        assert_eq!(
            plan(&[(a, 1)], &[&[a, d]], &[a]),
            expected(&[(a, 1), (d, 1)], &[], &[])
        );
        // Without a reason to stay, the window with most of them does.
        assert_eq!(
            plan(&[(a, 1), (b, 2), (c, 2)], &[&[a, b, c]], &[]),
            expected(&[(a, 2), (b, 2), (c, 2)], &[1], &[])
        );

        // One leaves the others, or is closed.
        let together = [(a, 1), (b, 1), (c, 1)];
        assert_eq!(
            plan(&together, &[&[a], &[b, c]], &[b, c]),
            expected(&[(b, 1), (c, 1)], &[], &[a])
        );
        assert_eq!(
            plan(&together, &[&[b, c]], &[]),
            expected(&[(b, 1), (c, 1)], &[], &[])
        );
        // The group ends, and none of them is where it was.
        assert_eq!(
            plan(&together, &[&[a], &[b], &[c]], &[]),
            expected(&[(a, 1)], &[], &[b, c])
        );
        assert_eq!(plan(&together, &[], &[]), expected(&[], &[1], &[]));
        assert_eq!(plan(&[], &[&[a, b]], &[]), expected(&[], &[], &[]));
    }

    fn note_marked_open(open: bool) -> Note {
        let mut note = Note::new("body");
        note.tile_open = open;
        note
    }

    #[test]
    fn reloads_close_tiles_of_deleted_or_closed_notes_only() {
        let kept = note_marked_open(true);
        let closed_elsewhere = note_marked_open(false);
        let deleted = NoteId::new();
        // Marked closed before the reload too, e.g. its flag failed to save.
        let never_marked = note_marked_open(false);
        let was_open = HashSet::from([kept.id, closed_elsewhere.id, deleted]);
        let notes = [kept.clone(), closed_elsewhere.clone(), never_marked.clone()];

        let changes = TileChanges::between(
            &was_open,
            &notes,
            [kept.id, closed_elsewhere.id, deleted, never_marked.id],
        );
        let mut expected = vec![closed_elsewhere.id, deleted];
        expected.sort_unstable();
        assert_eq!(changes.close, expected);
        assert!(changes.open.is_empty());
    }

    #[test]
    fn reloads_open_tiles_only_for_notes_newly_marked_open() {
        let newly_open = note_marked_open(true);
        let already_shown = note_marked_open(true);
        // Hidden with "hide notes": still marked open, but has no window.
        let hidden = note_marked_open(true);
        let closed = note_marked_open(false);
        let was_open = HashSet::from([hidden.id]);
        let notes = [newly_open.clone(), already_shown.clone(), hidden, closed];

        let changes = TileChanges::between(&was_open, &notes, [already_shown.id]);
        assert_eq!(changes.open, vec![newly_open.id]);
        assert!(changes.close.is_empty());
        assert_eq!(
            TileChanges::between(&HashSet::new(), &[], []),
            TileChanges::default()
        );
    }

    /// Opens the tile of `note` like the "show as tile" command does.
    fn open_tile(app: &TestApp, note: NoteId, cx: &mut TestAppContext) -> AnyWindowHandle {
        cx.update(|cx| crate::views::tile::open_tile_window(note, cx));
        cx.run_until_parked();
        app.state
            .read_with(cx, |state, _| state.windows.tile_windows[&note])
    }

    fn shown_tiles(app: &TestApp, cx: &TestAppContext) -> Vec<NoteId> {
        app.state.read_with(cx, |state, _| {
            state.windows.tile_windows.keys().copied().collect()
        })
    }

    #[gpui_kit::test]
    fn moving_the_data_folder_keeps_what_happened_meanwhile(cx: &mut TestAppContext) {
        let app = TestApp::start(&["kept open", "closed"], cx);
        let (kept_open, closed) = (app.notes[0], app.notes[1]);
        open_tile(&app, kept_open, cx);
        let closing = open_tile(&app, closed, cx);
        let target = tempfile::tempdir().expect("temp dir");
        let folder = target.path().join("moved");

        app.state.update(cx, |state, cx| {
            state.start_data_dir_migration(folder.clone(), cx);
        });
        assert!(app.state.read_with(cx, |state, _| state.is_migrating()));
        // The user goes on while the copy runs: puts one tile away and closes
        // an editor with text that cannot be saved right now.
        cx.update(|cx| crate::views::tile::close_tile_window(closed, cx));
        assert!(cx.update_window(closing, |_, _, _| ()).is_err());
        app.state.update(cx, |state, cx| {
            assert!(state.update_note_body(closed, "typed", cx).is_err());
            state.keep_unsaved_body(closed, "typed".to_owned(), cx);
        });
        cx.run_until_parked();

        app.state.read_with(cx, |state, _| {
            assert!(!state.is_migrating());
            assert_eq!(state.store().data_dir(), folder);
            assert_eq!(state.config().data_dir_override.as_deref(), Some(&*folder));
            assert_eq!(state.note(closed).expect("note").body, "typed");
        });
        let moved = FsNoteStore::open(&folder).expect("open the new folder");
        let stored = moved.load(closed).expect("load");
        assert_eq!(stored.body, "typed");
        assert!(!stored.tile_open);
        assert_eq!(shown_tiles(&app, cx), [kept_open]);
    }

    /// The app with a folder next to the program that everything can move to.
    fn with_own_place(
        bodies: &[&str],
        folder: &Path,
        cx: &mut TestAppContext,
    ) -> (TestApp, AppDirs) {
        let app = TestApp::start(bodies, cx);
        let place = AppDirs::together_in(folder.join("Floret").join("data"));
        app.state.update(cx, |state, _| {
            state.set_own_place(Some(place.clone()));
        });
        (app, place)
    }

    fn set_font_size(size: u16, app: &TestApp, cx: &mut TestAppContext) {
        app.state.update(cx, |state, cx| {
            let config = AppConfig {
                font_size: size,
                ..state.config().clone()
            };
            assert!(state.save_config(&config, cx));
        });
    }

    #[gpui_kit::test]
    fn everything_moves_to_the_folder_of_the_program(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().expect("temp dir");
        let (app, place) = with_own_place(&["on the desktop"], folder.path(), cx);
        let note = app.notes[0];
        open_tile(&app, note, cx);
        let old = app.state.read_with(cx, |state, _| state.dirs().clone());

        app.state
            .update(cx, |state, cx| state.start_move_to_own_place(cx));
        assert!(app.state.read_with(cx, |state, _| state.is_migrating()));
        set_font_size(21, &app, cx);
        cx.run_until_parked();

        app.state.read_with(cx, |state, _| {
            assert_eq!(state.dirs(), &place);
            assert_eq!(state.store().data_dir(), place.data_dir);
            assert_eq!(state.own_place(), None);
            assert!(!state.is_migrating() && !state.has_chosen_folder());
        });
        assert_eq!(shown_tiles(&app, cx), [note]);
        let saved = AppConfig::load(&place.config_file()).expect("settings");
        assert_eq!(saved.font_size, 21, "changed while the copy was made");
        assert!(!old.config_file().exists() && !old.notes_dir().exists());

        // And it goes on from there.
        set_font_size(22, &app, cx);
        app.state.update(cx, |state, cx| {
            state.update_note_body(note, "moved", cx).expect("save");
        });
        let saved = AppConfig::load(&place.config_file()).expect("settings");
        assert_eq!(saved.font_size, 22);
        let store = FsNoteStore::open(&place.data_dir).expect("open");
        assert_eq!(store.load(note).expect("load").body, "moved");
        assert!(!old.config_file().exists());
    }

    #[gpui_kit::test]
    fn notes_in_a_chosen_folder_do_not_move_with_the_settings(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().expect("temp dir");
        let (app, place) = with_own_place(&["mine"], folder.path(), cx);
        let chosen = folder.path().join("chosen");
        app.state.update(cx, |state, cx| {
            state.start_data_dir_migration(chosen.clone(), cx);
        });
        cx.run_until_parked();
        assert!(
            app.state
                .read_with(cx, |state, _| state.has_chosen_folder())
        );

        app.state
            .update(cx, |state, cx| state.start_move_to_own_place(cx));
        cx.run_until_parked();
        let saved = AppConfig::load(&place.config_file()).expect("settings");
        assert_eq!(saved.effective_data_dir(&place), chosen);
        app.state.update(cx, |state, cx| {
            assert_eq!(state.dirs(), &place);
            assert_eq!(state.store().data_dir(), chosen);
            state
                .update_note_body(app.notes[0], "still mine", cx)
                .expect("save");
        });
    }

    #[gpui_kit::test]
    fn quitting_during_a_move_leaves_everything_where_it_was(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().expect("temp dir");
        let (app, place) = with_own_place(&["note"], folder.path(), cx);
        app.state
            .update(cx, |state, cx| state.start_move_to_own_place(cx));
        app.state.update(cx, |state, cx| {
            assert!(state.is_migrating());
            state.prepare_to_quit();
            // The last thing that an editor does.
            state
                .update_note_body(app.notes[0], "typed at the end", cx)
                .expect("save");
        });
        cx.run_until_parked();
        let old = app.state.read_with(cx, |state, _| state.dirs().clone());
        assert_ne!(old, place);
        assert!(!place.data_dir.exists());
        let store = FsNoteStore::open(&old.data_dir).expect("open");
        let stored = store.load(app.notes[0]).expect("load");
        assert_eq!(stored.body, "typed at the end");
    }

    #[gpui_kit::test]
    fn a_failed_move_picks_up_what_changed_meanwhile(cx: &mut TestAppContext) {
        let app = TestApp::start(&["before"], cx);
        let note = app.notes[0];
        // Not an empty folder: the move is refused.
        let target = tempfile::tempdir().expect("temp dir");
        std::fs::create_dir(target.path().join("notes")).expect("dir");
        std::fs::write(target.path().join("notes/other.md"), "other").expect("write");

        app.state.update(cx, |state, cx| {
            state.start_data_dir_migration(target.path().to_path_buf(), cx);
            // Would be reported by the file watcher and refused as a reload.
        });
        let file = app
            .state
            .read_with(cx, |state, _| state.store().note_path(note));
        std::fs::write(file, "edited elsewhere").expect("write");
        app.state.update(cx, |state, cx| {
            assert!(!state.reload_from_disk(cx), "refused while moving");
        });
        cx.run_until_parked();

        app.state.read_with(cx, |state, _| {
            assert!(!state.is_migrating());
            assert_eq!(state.config().data_dir_override, None);
            assert_eq!(state.note(note).expect("note").body, "edited elsewhere");
        });
    }

    #[gpui_kit::test]
    fn a_write_that_finds_its_note_deleted_closes_the_tile(cx: &mut TestAppContext) {
        let app = TestApp::start(&["note", "existing"], cx);
        let main = app.open_main(cx);
        open_tile(&app, app.notes[0], cx);
        app.other_process()
            .delete(app.notes[0], DeleteMode::Permanent)
            .expect("delete elsewhere");
        app.state.update(cx, |state, cx| {
            state.set_note_color(app.notes[0], NoteColor::Blue, cx);
        });
        cx.run_until_parked();
        assert_eq!(shown_tiles(&app, cx), []);
        close(main, cx);
    }

    /// P0 regression guard. Removing a window runs the window-closed
    /// observers synchronously, and those update `AppState`; doing it inside
    /// an `AppState` update panics with a double lease. A test only catches
    /// that on the path it takes, so this pins the rule at the source level:
    /// state code closes windows only through `close_windows_after_update`.
    #[test]
    fn state_code_closes_windows_only_after_the_update() {
        let source = include_str!("state.rs").replace("\r\n", "\n");
        let needle = concat!(".remove", "_window()");
        let helper_start = source
            .find("fn close_windows_after_update(")
            .expect("helper exists");
        let helper_end = helper_start + source[helper_start..].find("\n}\n").expect("helper ends");
        let hits: Vec<usize> = source.match_indices(needle).map(|(at, _)| at).collect();
        assert_eq!(hits.len(), 1, "one window removal in state code: {hits:?}");
        assert!(
            (helper_start..helper_end).contains(&hits[0]),
            "the removal must be the deferred one in close_windows_after_update"
        );
        let defer = source[helper_start..helper_end]
            .find("cx.defer(")
            .expect("the helper defers");
        assert!(
            helper_start + defer < hits[0],
            "removal happens inside the deferred closure"
        );
    }

    #[test]
    fn system_locale_defaults_to_a_supported_language() {
        // The environment is not under test control; the result must simply
        // be one of the supported locales.
        assert!(Locale::ALL.contains(&system_locale()));
    }

    #[test]
    fn supported_locale_takes_the_first_shipped_language() {
        let tags = |tags: &[&str]| tags.iter().map(|t| (*t).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            supported_locale(&tags(&["zh-TW", "en-US"])),
            Locale::TraditionalChinese
        );
        assert_eq!(
            supported_locale(&tags(&["fr-FR", "zh-Hans-CN"])),
            Locale::SimplifiedChinese
        );
        assert_eq!(
            supported_locale(&tags(&["zh-Hant-HK"])),
            Locale::TraditionalChinese
        );
        assert_eq!(supported_locale(&tags(&["en-GB"])), Locale::English);
        assert_eq!(supported_locale(&tags(&["de-DE"])), Locale::English);
        assert_eq!(supported_locale(&[]), Locale::English);
    }

    #[test]
    fn tile_layer_round_trips_through_note_fields() {
        for layer in [
            TileLayer::Normal,
            TileLayer::AlwaysOnTop,
            TileLayer::Desktop,
        ] {
            let (kind, on_top) = layer.note_fields();
            assert_eq!(TileLayer::of(kind, on_top), layer);
        }
        // A desktop tile that somehow also has the on-top flag stays pinned.
        assert_eq!(TileLayer::of(NoteKind::Tile, true), TileLayer::Desktop);
    }

    #[test]
    fn tile_layer_toggles_are_mutually_exclusive() {
        use TileLayer::*;
        assert_eq!(Normal.toggle_on_top(), AlwaysOnTop);
        assert_eq!(AlwaysOnTop.toggle_on_top(), Normal);
        assert_eq!(Desktop.toggle_on_top(), AlwaysOnTop);
        assert_eq!(Normal.toggle_desktop(), Desktop);
        assert_eq!(Desktop.toggle_desktop(), Normal);
        assert_eq!(AlwaysOnTop.toggle_desktop(), Desktop);
    }

    #[test]
    fn unsupported_layers_degrade_to_normal() {
        let none = WindowCapabilities {
            always_on_top: false,
            desktop_layer: false,
            skip_taskbar: false,
            click_through: false,
            window_at: false,
            placement: false,
        };
        let all = WindowCapabilities {
            always_on_top: true,
            desktop_layer: true,
            skip_taskbar: true,
            click_through: true,
            window_at: true,
            placement: true,
        };
        for layer in [
            TileLayer::Normal,
            TileLayer::AlwaysOnTop,
            TileLayer::Desktop,
        ] {
            assert_eq!(layer.window_layer(&none), WindowLayer::Normal);
        }
        assert_eq!(
            TileLayer::AlwaysOnTop.window_layer(&all),
            WindowLayer::AlwaysOnTop
        );
        assert_eq!(TileLayer::Desktop.window_layer(&all), WindowLayer::Desktop);
        assert_eq!(TileLayer::Normal.window_layer(&all), WindowLayer::Normal);
    }
}
