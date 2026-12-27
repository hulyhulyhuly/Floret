//! The note service behind every MCP tool and resource.
//!
//! [`McpService`] works directly on the library's files through
//! [`FsNoteStore`], with the same folder resolution, validation and
//! optimistic-concurrency rules as `floret-cli`, so the GUI, the CLI and
//! this server can share one library. It knows nothing about JSON-RPC: the
//! [`crate::tools`] and [`crate::resources`] modules adapt it to MCP.
//!
//! A running Floret app learns about changes through a [`NoteNotifier`].
//! Library callers default to [`NoopNotifier`]; `floret-cli mcp`, which owns the
//! IPC transport, injects a real notifier with [`McpService::with_notifier`].

use std::collections::HashSet;
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::nonpoison::RwLock;

use floret_core::CoreError;
use floret_core::config::AppConfig;
use floret_core::groups::{GroupLayout, Side};
use floret_core::links::LinkGraph;
use floret_core::model::{CategoryName, Note, NoteColor, NoteId, display_order};
use floret_core::search::SearchQuery;
use floret_core::storage::{
    AppDirs, DeleteMode, FsNoteStore, MAX_IMPORT_BYTES, NOTES_DIR_NAME, NoteStore as _, TileChange,
};
use jiff::Timestamp;

use crate::error::{ErrorKind, ServiceError, ServiceResult};
use crate::note_id::resolve_note_id;
use crate::output::{
    CategoryList, CategoryRow, Created, Deleted, Edited, Focused, GroupChanged, GroupList,
    GroupRow, Info, Layer, LinkChanged, LinkList, LinkRow, NoteDetail, NoteList, NoteSummary,
    ShortIds, TileChanged,
};

/// Environment variable that relocates every app folder (config, notes,
/// images) under one root, exactly as it does for the Floret app.
pub const HOME_ENV: &str = floret_core::storage::HOME_ENV;

/// Largest body, title or appended text accepted, in bytes: the limit the
/// app and `floret-cli` apply to imported Markdown.
pub const MAX_TEXT_BYTES: u64 = MAX_IMPORT_BYTES;

/// A change a running Floret app should show. Sent only after the change is
/// safely on disk, so a lost event costs freshness, never data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeEvent {
    /// Notes or categories changed on disk: re-read them.
    Reload,
    /// Re-read the notes, then open (or focus) this note's desktop tile.
    OpenTile(NoteId),
    /// Close this note's desktop tile, then re-read the notes.
    CloseTile(NoteId),
    /// Re-read the notes and show the main window, selecting the note if
    /// one is given.
    OpenMain(Option<NoteId>),
}

/// Delivers [`ChangeEvent`]s to a running Floret app.
///
/// Implementations must not block for long or panic: they run after the
/// write succeeded, while the agent waits for its answer.
pub trait NoteNotifier: Send + Sync {
    /// Returns whether a running app received the event. `false` (no app
    /// running, or delivery failed) is never an error for the caller.
    fn notify(&self, event: &ChangeEvent) -> bool;
}

/// The notifier for a library no app is watching (or that cannot be
/// reached): every event is dropped. The app then picks the changes up the
/// next time it reads the folder.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoopNotifier;

impl NoteNotifier for NoopNotifier {
    fn notify(&self, _event: &ChangeEvent) -> bool {
        false
    }
}

/// Any `Fn(&ChangeEvent) -> bool` is a notifier, so an IPC bridge is a
/// closure and tests can record events.
impl<F> NoteNotifier for F
where
    F: Fn(&ChangeEvent) -> bool + Send + Sync,
{
    fn notify(&self, event: &ChangeEvent) -> bool {
        self(event)
    }
}

/// Where [`McpService::open`] finds the library.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServiceOptions {
    /// Folder holding Floret's `config/` and `data/`, as `FLORET_HOME` does.
    /// `None`: as [`AppDirs::resolve`] finds them.
    pub home: Option<PathBuf>,
    /// Notes folder to use, ignoring the one in the settings.
    pub data_dir: Option<PathBuf>,
    /// Refuse every change; only reading tools are offered.
    pub read_only: bool,
}

/// Which notes [`McpService::list_notes`] returns. Every set field must
/// match; the result is in sidebar order (pinned first, then most recently
/// edited).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NoteFilter {
    /// Only notes in this category; `Some("")` only uncategorized notes.
    pub category: Option<String>,
    pub color: Option<NoteColor>,
    /// `Some(true)` only pinned notes, `Some(false)` only unpinned ones.
    pub pinned: Option<bool>,
    /// `Some(true)` only notes shown as desktop tiles, `Some(false)` the rest.
    pub tile_open: Option<bool>,
    /// A structured query; see [`floret_core::search`].
    pub search: Option<String>,
    /// At most this many notes; `total` still counts every match.
    pub limit: Option<usize>,
}

/// A note to create.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewNote {
    pub body: String,
    /// Explicit title; blank or `None` uses the body's first heading or line.
    pub title: Option<String>,
    /// Category, created if new; blank or `None` for uncategorized.
    pub category: Option<String>,
    /// `None`: the app's default note color.
    pub color: Option<NoteColor>,
    pub pinned: bool,
    /// Also show the note as a desktop tile.
    pub open_tile: bool,
}

/// Changes to a note; `None` leaves a field as it is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NotePatch {
    pub body: Option<String>,
    /// New explicit title; a blank one removes it, so the body's first
    /// heading or line is used again.
    pub title: Option<String>,
    /// New category, created if new; a blank one makes the note
    /// uncategorized.
    pub category: Option<String>,
    pub color: Option<NoteColor>,
    pub pinned: Option<bool>,
    /// Refuse with [`ErrorKind::Conflict`], changing nothing, if the note's
    /// content was edited after this time (its `updated_at` from a read).
    pub if_unmodified_since: Option<Timestamp>,
}

impl NotePatch {
    fn changes_nothing(&self) -> bool {
        self.body.is_none()
            && self.title.is_none()
            && self.category.is_none()
            && self.color.is_none()
            && self.pinned.is_none()
    }
}

/// Text to append to a note's body.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppendText {
    pub text: String,
    /// Put between the body and the text unless the body is empty or
    /// already ends with it. `None`: a newline.
    pub separator: Option<String>,
    /// As [`NotePatch::if_unmodified_since`].
    pub if_unmodified_since: Option<Timestamp>,
}

/// The open library. Replaced as a whole when it moves.
struct Library {
    store: FsNoteStore,
    config_path: PathBuf,
    default_note_color: NoteColor,
}

/// Finds the folders with settings and notes.
type FindDirs = Box<dyn Fn() -> Result<AppDirs, CoreError> + Send + Sync>;

/// Reads and changes one Floret library; see the [module docs](self).
pub struct McpService {
    library: RwLock<Arc<Library>>,
    /// Asked again if the library moves, on its own or with the settings. `None`
    /// when the caller pinned a location.
    find_dirs: Option<FindDirs>,
    read_only: bool,
    delete_mode: DeleteMode,
    notifier: Box<dyn NoteNotifier>,
}

impl fmt::Debug for McpService {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("McpService")
            .field("data_dir", &self.data_dir())
            .field("config_path", &self.config_path())
            .field("read_only", &self.read_only)
            .field("delete_mode", &self.delete_mode)
            .finish_non_exhaustive()
    }
}

impl McpService {
    /// Opens the library the Floret app uses: folders from `options.home`,
    /// else those of [`AppDirs::resolve`]; then the notes folder from the
    /// settings, unless `options.data_dir` overrides it.
    ///
    /// With an explicit `data_dir`, an unreadable settings file only costs
    /// the default note color; without one it is an error, because the
    /// settings decide which folder is the library.
    pub fn open(options: &ServiceOptions) -> ServiceResult<Self> {
        match &options.home {
            Some(root) => Self::open_in(&AppDirs::rooted_at(root), options),
            None if options.data_dir.is_some() => Self::open_in(&AppDirs::resolve()?, options),
            None => Self::open_following(Box::new(AppDirs::resolve), options),
        }
    }

    fn open_following(find_dirs: FindDirs, options: &ServiceOptions) -> ServiceResult<Self> {
        let mut service = Self::open_in(&find_dirs()?, options)?;
        service.find_dirs = Some(find_dirs);
        Ok(service)
    }

    fn open_in(dirs: &AppDirs, options: &ServiceOptions) -> ServiceResult<Self> {
        let config_path = dirs.config_file();
        let (config, data_dir) = match &options.data_dir {
            Some(dir) => {
                let config = AppConfig::load(&config_path).unwrap_or_else(|error| {
                    tracing::warn!(%error, "ignoring unreadable settings; --data-dir decides the folder");
                    AppConfig::default()
                });
                (config, dir.clone())
            }
            None => {
                let config = AppConfig::load(&config_path)?;
                let data_dir = config.effective_data_dir(dirs);
                (config, data_dir)
            }
        };
        let store = FsNoteStore::open(&data_dir)?;
        Ok(Self::new(store, config_path, &config).with_read_only(options.read_only))
    }

    /// A service over an open store. `config_path` is only reported by
    /// [`Self::info`]; `config` supplies the default note color.
    pub fn new(store: FsNoteStore, config_path: PathBuf, config: &AppConfig) -> Self {
        Self {
            library: RwLock::new(Arc::new(Library {
                store,
                config_path,
                default_note_color: config.default_note_color,
            })),
            find_dirs: None,
            read_only: false,
            delete_mode: DeleteMode::Trash,
            notifier: Box::new(NoopNotifier),
        }
    }

    /// Tells `notifier` about every change from now on.
    #[must_use]
    pub fn with_notifier(mut self, notifier: impl NoteNotifier + 'static) -> Self {
        self.notifier = Box::new(notifier);
        self
    }

    /// How `delete_note` removes a note's file: to the OS trash (the
    /// default, so a user can restore it) or for good.
    #[must_use]
    pub fn with_delete_mode(mut self, mode: DeleteMode) -> Self {
        self.delete_mode = mode;
        self
    }

    #[must_use]
    pub fn with_read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// The notes folder in use, which changes if the library moves.
    pub fn data_dir(&self) -> PathBuf {
        self.library().store.data_dir().to_path_buf()
    }

    /// The settings file in use, which changes if the settings move.
    pub fn config_path(&self) -> PathBuf {
        self.library().config_path.clone()
    }

    // ----- Reading -----------------------------------------------------

    /// Version, folders and library counts.
    pub fn info(&self) -> ServiceResult<Info> {
        let (data_dir, notes, categories) = self.on_library(|library| {
            let store = &library.store;
            Ok((
                store.data_dir().display().to_string(),
                store.list()?,
                store.list_categories()?,
            ))
        })?;
        Ok(Info {
            version: floret_core::VERSION,
            config_path: self.config_path().display().to_string(),
            data_dir,
            note_count: notes.len(),
            category_count: categories.len(),
            open_tile_count: notes.iter().filter(|note| note.tile_open).count(),
            read_only: self.read_only,
        })
    }

    /// Notes matching `filter`, in sidebar order.
    pub fn list_notes(&self, filter: &NoteFilter) -> ServiceResult<NoteList> {
        let mut notes = self.notes()?;
        let short_ids = ShortIds::for_notes(&notes);
        let category = filter.category.as_deref().map(str::trim);
        let search = SearchQuery::parse(filter.search.as_deref().unwrap_or(""));
        let links = search.links_among(&notes);
        notes.retain(|note| {
            note.in_category(category)
                && filter.color.is_none_or(|color| note.color == color)
                && filter.pinned.is_none_or(|pinned| note.pinned == pinned)
                && filter.tile_open.is_none_or(|open| note.tile_open == open)
                && search.matches(note, &links)
        });
        notes.sort_by(display_order);
        let total = notes.len();
        if let Some(limit) = filter.limit {
            notes.truncate(limit);
        }
        Ok(NoteList {
            notes: notes
                .iter()
                .map(|note| NoteSummary::new(note, short_ids))
                .collect(),
            total,
        })
    }

    /// One note with its body; `query` is a full id or a unique prefix.
    pub fn get_note(&self, query: &str) -> ServiceResult<NoteDetail> {
        let (id, notes) = self.find(query)?;
        let note = resolved(&notes, id)?;
        Ok(NoteDetail::new(note, ShortIds::for_notes(&notes)))
    }

    /// The notes linked with this one, in either direction. Links to notes that
    /// are gone are left out, as in the app.
    pub fn list_links(&self, query: &str) -> ServiceResult<LinkList> {
        let (id, notes) = self.find(query)?;
        let short_ids = ShortIds::for_notes(&notes);
        let links = LinkGraph::of(&notes)
            .linked_with(id)
            .iter()
            .map(|linked| {
                Ok(LinkRow::new(
                    linked,
                    resolved(&notes, linked.id)?,
                    short_ids,
                ))
            })
            .collect::<ServiceResult<Vec<_>>>()?;
        Ok(LinkList {
            note: NoteSummary::new(resolved(&notes, id)?, short_ids),
            total: links.len(),
            links,
        })
    }

    /// The tiles that share a window.
    pub fn list_tile_groups(&self) -> ServiceResult<GroupList> {
        let (notes, groups) = self.on_library(|library| {
            let store = &library.store;
            Ok((store.list()?, store.tile_groups()?))
        })?;
        let short_ids = ShortIds::for_notes(&notes);
        let groups: Vec<_> = groups
            .iter()
            .map(|group| GroupRow::new(group, &notes, short_ids))
            .collect();
        Ok(GroupList {
            total: groups.len(),
            groups,
        })
    }

    /// Every category with its note count, plus the uncategorized count.
    pub fn list_categories(&self) -> ServiceResult<CategoryList> {
        let (categories, notes) = self
            .on_library(|library| Ok((library.store.list_categories()?, library.store.list()?)))?;
        let count = |category: &str| {
            notes
                .iter()
                .filter(|note| note.in_category(Some(category)))
                .count()
        };
        Ok(CategoryList {
            categories: categories
                .into_iter()
                .map(|name| CategoryRow {
                    note_count: count(name.as_str()),
                    name: name.into_string(),
                })
                .collect(),
            uncategorized_count: count(""),
        })
    }

    // ----- Changing ----------------------------------------------------

    pub fn create_note(&self, new: NewNote) -> ServiceResult<Created> {
        self.ensure_writable()?;
        check_text_size("body", &new.body)?;
        if let Some(title) = &new.title {
            check_text_size("title", title)?;
        }
        let category = match new.category.as_deref() {
            Some(raw) => normalize_optional_category(raw)?,
            None => String::new(),
        };

        let mut note = Note::new(new.body);
        note.title_override = normalize_title(new.title.as_deref());
        note.category = category;
        note.pinned = new.pinned;
        note.tile_open = new.open_tile;
        let id = note.id;
        self.on_library(|library| {
            note.color = new.color.unwrap_or(library.default_note_color);
            Ok(library.store.save(&note)?)
        })?;

        let notes = self.notes()?;
        let stored = notes
            .iter()
            .find(|note| note.id == id)
            .ok_or_else(|| ServiceError::new(ErrorKind::Io, format!("note {id} vanished")))?;
        let event = if new.open_tile {
            ChangeEvent::OpenTile(id)
        } else {
            ChangeEvent::Reload
        };
        let gui_notified = self.notify(&event);
        Ok(Created {
            note: NoteDetail::new(stored, ShortIds::for_notes(&notes)),
            gui_notified,
        })
    }

    /// Applies `patch`. Only title and body edits move `updated_at`;
    /// filing, coloring and pinning do not, as in the app.
    pub fn update_note(&self, query: &str, patch: NotePatch) -> ServiceResult<Edited> {
        self.ensure_writable()?;
        if patch.changes_nothing() {
            return Err(ServiceError::invalid(
                "nothing to update: pass at least one of body, title, category, color or pinned",
            ));
        }
        if let Some(body) = &patch.body {
            check_text_size("body", body)?;
        }
        if let Some(title) = &patch.title {
            check_text_size("title", title)?;
        }
        let new_category = patch
            .category
            .as_deref()
            .map(normalize_optional_category)
            .transpose()?;
        let new_title = patch.title.as_deref().map(|raw| normalize_title(Some(raw)));
        let NotePatch {
            body: new_body,
            color: new_color,
            pinned: new_pinned,
            if_unmodified_since,
            ..
        } = patch;

        let (id, short_ids) = self.resolve(query)?;
        let (stored, changed) = self.update_stored(id, |note| {
            check_unmodified(note, if_unmodified_since)?;
            let mut changed = false;
            let mut content_edited = false;
            if let Some(title) = &new_title
                && note.title_override != *title
            {
                note.title_override.clone_from(title);
                changed = true;
                content_edited = true;
            }
            if let Some(body) = &new_body
                && note.body != *body
            {
                note.body.clone_from(body);
                changed = true;
                content_edited = true;
            }
            if let Some(category) = &new_category
                && note.category != *category
            {
                note.category.clone_from(category);
                changed = true;
            }
            if let Some(color) = new_color
                && note.color != color
            {
                note.color = color;
                changed = true;
            }
            if let Some(pinned) = new_pinned
                && note.pinned != pinned
            {
                note.pinned = pinned;
                changed = true;
            }
            if content_edited {
                note.touch();
            }
            Ok(changed)
        })?;

        let gui_notified = changed && self.notify(&ChangeEvent::Reload);
        Ok(Edited {
            note: NoteDetail::new(&stored, short_ids),
            changed,
            gui_notified,
        })
    }

    /// Appends text to the body; see [`append_body`] for the separator rule.
    pub fn append_note(&self, query: &str, append: &AppendText) -> ServiceResult<Edited> {
        self.ensure_writable()?;
        check_text_size("text", &append.text)?;
        let separator = append.separator.as_deref().unwrap_or("\n");
        let (id, short_ids) = self.resolve(query)?;
        let (stored, changed) = self.update_stored(id, |note| {
            check_unmodified(note, append.if_unmodified_since)?;
            if append.text.is_empty() {
                return Ok(false);
            }
            let body = append_body(&note.body, &append.text, separator);
            check_text_size("body after appending", &body)?;
            note.body = body;
            note.touch();
            Ok(true)
        })?;

        let gui_notified = changed && self.notify(&ChangeEvent::Reload);
        Ok(Edited {
            note: NoteDetail::new(&stored, short_ids),
            changed,
            gui_notified,
        })
    }

    /// Deletes a note: to the OS trash unless the service was built with
    /// [`DeleteMode::Permanent`] (which requires a full note UUID rather than
    /// a short prefix).
    ///
    /// When `if_unmodified_since` is given, refuses with
    /// [`ErrorKind::Conflict`], deleting nothing, if the note's content was
    /// edited after that time.
    pub fn delete_note(
        &self,
        query: &str,
        if_unmodified_since: Option<Timestamp>,
    ) -> ServiceResult<Deleted> {
        self.ensure_writable()?;
        let permanent = self.delete_mode == DeleteMode::Permanent;
        if permanent && query.trim().parse::<NoteId>().is_err() {
            return Err(ServiceError::invalid(
                "permanent deletion requires a full note UUID rather than a short prefix",
            ));
        }
        let (id, short_ids) = self.resolve(query)?;
        self.on_library(|library| {
            library
                .store
                .delete_if::<ServiceError>(id, self.delete_mode, |note| {
                    check_unmodified(note, if_unmodified_since)
                })
        })?;
        let gui_notified = self.notify(&ChangeEvent::Reload);
        Ok(Deleted {
            id: id.to_string(),
            short_id: short_ids.of(id),
            permanent,
            gui_notified,
        })
    }

    /// Marks the note as shown on the desktop (moving it to `layer` if
    /// given) and asks a running app to open its tile. A stopped app opens
    /// it at its next start. Those that its window was closed with come back, too.
    pub fn open_tile(&self, query: &str, layer: Option<Layer>) -> ServiceResult<TileChanged> {
        self.ensure_writable()?;
        let (id, notes) = self.find(query)?;
        let layer = layer.map(Layer::note_fields);
        let change = self.on_library(|library| Ok(library.store.open_tile(id, layer)?))?;
        // Always sent, so a tile that is already marked open but was closed
        // or hidden in the app comes back.
        let gui_notified = self.notify(&ChangeEvent::OpenTile(id));
        Ok(TileChanged {
            note: NoteSummary::new(
                after(&change, resolved(&notes, id)?),
                ShortIds::for_notes(&notes),
            ),
            changed: change.changed,
            gui_notified,
        })
    }

    /// Marks the note's tile as closed and asks a running app to close it. Others
    /// in the same window stay.
    pub fn close_tile(&self, query: &str) -> ServiceResult<TileChanged> {
        self.ensure_writable()?;
        let (id, notes) = self.find(query)?;
        let change = self.on_library(|library| Ok(library.store.close_tiles(&[id])?))?;
        let gui_notified = self.notify(&ChangeEvent::CloseTile(id));
        Ok(TileChanged {
            note: NoteSummary::new(
                after(&change, resolved(&notes, id)?),
                ShortIds::for_notes(&notes),
            ),
            changed: change.changed,
            gui_notified,
        })
    }

    /// Shows the notes in one window, that of the first one, with the others after it.
    /// Without a `layout`, a new window is a stack, and one that is shared already
    /// stays as it is.
    pub fn group_tiles(
        &self,
        queries: &[String],
        layout: Option<GroupLayout>,
    ) -> ServiceResult<GroupChanged> {
        self.ensure_writable()?;
        let listing = self.on_library(|library| Ok(library.store.list_all()?))?;
        let ids = queries
            .iter()
            .map(|query| resolve_note_id(query, listing.ids()))
            .collect::<Result<Vec<_>, _>>()?;
        let notes = listing.into_notes_with(&ids)?;
        let Some((host, guests)) = ids.split_first() else {
            return Err(ServiceError::invalid("a group needs at least two notes"));
        };
        let change = self.on_library(|library| {
            Ok(library
                .store
                .join_tiles(*host, guests, layout, Side::After)?)
        })?;
        let gui_notified = self.notify(&ChangeEvent::OpenTile(*host));
        let short_ids = ShortIds::for_notes(&notes);
        let notes: Vec<_> = notes
            .iter()
            .map(|note| after(&change, note).clone())
            .collect();
        let group = change
            .groups
            .of(*host)
            .ok_or(CoreError::NoteNotFound(*host))?;
        Ok(GroupChanged {
            group: GroupRow::new(group, &notes, short_ids),
            changed: change.changed,
            gui_notified,
        })
    }

    /// Gives the note a window of its own again.
    pub fn ungroup_tile(&self, query: &str) -> ServiceResult<TileChanged> {
        self.ensure_writable()?;
        let (id, notes) = self.find(query)?;
        let change = self.on_library(|library| Ok(library.store.detach_tile(id, None)?))?;
        let gui_notified = change.changed && self.notify(&ChangeEvent::Reload);
        Ok(TileChanged {
            note: NoteSummary::new(
                after(&change, resolved(&notes, id)?),
                ShortIds::for_notes(&notes),
            ),
            changed: change.changed,
            gui_notified,
        })
    }

    /// Links the note to the target, or changes the label of that link; see
    /// [`Note::link_to`].
    pub fn link_notes(
        &self,
        query: &str,
        target_query: &str,
        label: Option<&str>,
    ) -> ServiceResult<LinkChanged> {
        self.change_link(query, target_query, |note, target| {
            Ok(note.link_to(target, label)?)
        })
    }

    /// Takes the link from the note to the target back, but not one that leads
    /// the other way.
    pub fn unlink_notes(&self, query: &str, target_query: &str) -> ServiceResult<LinkChanged> {
        self.change_link(query, target_query, |note, target| {
            Ok(note.unlink_from(target))
        })
    }

    /// Selects the note in the running app and brings its main window up.
    /// Fails with [`ErrorKind::AppNotRunning`] when no app received it.
    pub fn focus_note(&self, query: &str) -> ServiceResult<Focused> {
        self.ensure_writable()?;
        let (id, short_ids) = self.resolve(query)?;
        if !self.notify(&ChangeEvent::OpenMain(Some(id))) {
            return Err(ServiceError::new(
                ErrorKind::AppNotRunning,
                "Floret is not running, or this server cannot reach it; start the app to open a note",
            ));
        }
        Ok(Focused {
            id: id.to_string(),
            short_id: short_ids.of(id),
            gui_notified: true,
        })
    }

    // ----- Helpers -----------------------------------------------------

    fn library(&self) -> Arc<Library> {
        // The lock only guards swapping one `Arc` for another, so a poisoned
        // one still holds a whole library.
        Arc::clone(&self.library.read())
    }

    /// Runs `op` on the open library. If the library moved and can be found
    /// again, reopens it there and runs `op` once more.
    ///
    /// `op` must be a single store change, or only reads: the store refuses a
    /// moved folder before touching it, so running that again is safe.
    fn on_library<T>(&self, mut op: impl FnMut(&Library) -> ServiceResult<T>) -> ServiceResult<T> {
        match op(&self.library()) {
            Err(error) if error.is_library_moved() => match self.reopen() {
                Some(library) => op(&library),
                None => Err(error),
            },
            result => result,
        }
    }

    /// The library where it is now; `None` if this service does not follow it
    /// or it cannot be opened.
    fn reopen(&self) -> Option<Arc<Library>> {
        let find_dirs = self.find_dirs.as_ref()?;
        let reopened = find_dirs().and_then(|dirs| {
            let config_path = dirs.config_file();
            let config = AppConfig::load(&config_path)?;
            let data_dir = config.effective_data_dir(&dirs);
            // Another copy of Floret has taken it. Opening would begin an empty one, and
            // the agent would believe that all notes are gone.
            if !data_dir.join(NOTES_DIR_NAME).is_dir() {
                return Ok(None);
            }
            Ok(Some(Library {
                store: FsNoteStore::open(data_dir)?,
                config_path,
                default_note_color: config.default_note_color,
            }))
        });
        let library = match reopened {
            Ok(library) => Arc::new(library?),
            Err(error) => {
                tracing::warn!(%error, "cannot reopen the moved library");
                return None;
            }
        };
        tracing::info!(data_dir = %library.store.data_dir().display(), "reopened the library");
        *self.library.write() = Arc::clone(&library);
        Some(library)
    }

    fn notes(&self) -> ServiceResult<Vec<Note>> {
        self.on_library(|library| Ok(library.store.list()?))
    }

    /// Lets `change` edit the note a link starts at, given the id of its target.
    fn change_link(
        &self,
        query: &str,
        target_query: &str,
        change: impl Fn(&mut Note, NoteId) -> ServiceResult<bool>,
    ) -> ServiceResult<LinkChanged> {
        self.ensure_writable()?;
        let listing = self.on_library(|library| Ok(library.store.list_all()?))?;
        let id = resolve_note_id(query, listing.ids())?;
        let target_id = resolve_note_id(target_query, listing.ids())?;
        let existing: HashSet<NoteId> = listing.ids().collect();
        let notes = listing.into_notes_with(&[id, target_id])?;
        let short_ids = ShortIds::for_notes(&notes);
        let target = NoteSummary::new(resolved(&notes, target_id)?, short_ids);
        let (stored, changed) = self.update_stored(id, |note| {
            note.forget_links(|id| !existing.contains(&id));
            change(note, target_id)
        })?;
        let gui_notified = changed && self.notify(&ChangeEvent::Reload);
        Ok(LinkChanged {
            note: NoteSummary::new(&stored, short_ids),
            target,
            changed,
            linked_in_text: LinkGraph::of(&notes).is_in_text(id, target_id, &notes),
            gui_notified,
        })
    }

    fn update_stored(
        &self,
        id: NoteId,
        mut apply: impl FnMut(&mut Note) -> ServiceResult<bool>,
    ) -> ServiceResult<(Note, bool)> {
        self.on_library(|library| {
            library
                .store
                .update_note::<ServiceError>(id, |note| apply(note))
        })
    }

    fn ensure_writable(&self) -> ServiceResult<()> {
        if self.read_only {
            return Err(ServiceError::new(
                ErrorKind::ReadOnly,
                "this floret-mcp server was started with --read-only and changes nothing",
            ));
        }
        Ok(())
    }

    /// Resolves `query` against every note, and the short ids that tell
    /// them apart.
    fn resolve(&self, query: &str) -> ServiceResult<(NoteId, ShortIds)> {
        let (id, notes) = self.find(query)?;
        Ok((id, ShortIds::for_notes(&notes)))
    }

    /// Resolves `query` and lists the readable notes. A note that exists but
    /// cannot be read fails with the reason, never as "not found": an agent
    /// would take that for deleted and recreate it.
    fn find(&self, query: &str) -> ServiceResult<(NoteId, Vec<Note>)> {
        let listing = self.on_library(|library| Ok(library.store.list_all()?))?;
        let id = resolve_note_id(query, listing.ids())?;
        Ok((id, listing.into_notes_with(&[id])?))
    }

    fn notify(&self, event: &ChangeEvent) -> bool {
        let delivered = self.notifier.notify(event);
        tracing::debug!(?event, delivered, "notified the app");
        delivered
    }
}

/// The note among `notes` that a query was resolved to.
fn resolved(notes: &[Note], id: NoteId) -> ServiceResult<&Note> {
    notes
        .iter()
        .find(|note| note.id == id)
        .ok_or_else(|| CoreError::NoteNotFound(id).into())
}

/// `note` as it is after `change`, which only has those that are different now.
fn after<'a>(change: &'a TileChange, note: &'a Note) -> &'a Note {
    let changed = change.notes.iter().find(|changed| changed.id == note.id);
    changed.unwrap_or(note)
}

fn check_unmodified(note: &Note, expected: Option<Timestamp>) -> ServiceResult<()> {
    match expected {
        Some(expected) if note.updated_at > expected => {
            Err(ServiceError::conflict(note.id, note.updated_at, expected))
        }
        _ => Ok(()),
    }
}

fn check_text_size(what: &str, text: &str) -> ServiceResult<()> {
    if text.len() as u64 > MAX_TEXT_BYTES {
        return Err(ServiceError::invalid(format!(
            "{what} is too large ({} bytes; the limit is {MAX_TEXT_BYTES} bytes)",
            text.len()
        )));
    }
    Ok(())
}

/// A trimmed title, or `None` for a blank one.
fn normalize_title(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|title| !title.is_empty())
        .map(str::to_owned)
}

/// A valid category name, or `""` (uncategorized) for a blank one.
fn normalize_optional_category(raw: &str) -> ServiceResult<String> {
    if raw.trim().is_empty() {
        Ok(String::new())
    } else {
        Ok(CategoryName::new(raw)?.into_string())
    }
}

/// Joins `addition` onto `body` with `separator`, skipping the separator when
/// `body` is empty or already ends with it.
pub fn append_body(body: &str, addition: &str, separator: &str) -> String {
    if body.is_empty() {
        return addition.to_owned();
    }
    if separator.is_empty() || body.ends_with(separator) {
        return format!("{body}{addition}");
    }
    format!("{body}{separator}{addition}")
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::nonpoison::Mutex;

    use floret_core::links::{LinkDirection, LinkOrigin, MAX_LABEL_CHARS};
    use floret_core::model::NoteKind;
    use floret_core::storage::{MOVED_MARKER_FILE_NAME, migrate_data_dir, move_app_dirs};
    use jiff::SignedDuration;
    use tempfile::TempDir;

    use super::*;

    /// Events a notifier received, shared with the test.
    type Events = Arc<Mutex<Vec<ChangeEvent>>>;

    fn service_with(delivered: bool) -> (TempDir, McpService, Events) {
        let home = tempfile::tempdir().expect("home");
        let events = Events::default();
        let sink = Arc::clone(&events);
        let service = McpService::open(&ServiceOptions {
            home: Some(home.path().to_path_buf()),
            ..ServiceOptions::default()
        })
        .expect("open")
        .with_delete_mode(DeleteMode::Permanent)
        .with_notifier(move |event: &ChangeEvent| {
            sink.lock().push(event.clone());
            delivered
        });
        (home, service, events)
    }

    fn service() -> (TempDir, McpService, Events) {
        service_with(true)
    }

    fn taken(events: &Events) -> Vec<ChangeEvent> {
        std::mem::take(&mut *events.lock())
    }

    fn create(service: &McpService, body: &str) -> NoteDetail {
        service
            .create_note(NewNote {
                body: body.into(),
                ..NewNote::default()
            })
            .expect("create")
            .note
    }

    fn time(text: &str) -> Timestamp {
        text.parse().expect("time")
    }

    #[test]
    fn open_follows_home_settings_like_the_app() {
        let home = tempfile::tempdir().expect("home");
        let custom = tempfile::tempdir().expect("custom");
        let dirs = AppDirs::rooted_at(home.path());
        AppConfig {
            default_note_color: NoteColor::Blue,
            data_dir_override: Some(custom.path().to_path_buf()),
            ..AppConfig::default()
        }
        .save(&dirs.config_file())
        .expect("save config");

        let service = McpService::open(&ServiceOptions {
            home: Some(home.path().to_path_buf()),
            ..ServiceOptions::default()
        })
        .expect("open");
        assert_eq!(service.data_dir(), custom.path());
        assert_eq!(service.config_path(), dirs.config_file());
        let note = create(&service, "colored by the settings");
        assert_eq!(note.summary.color, NoteColor::Blue);
    }

    #[test]
    fn a_damaged_settings_file_only_matters_without_data_dir() {
        let home = tempfile::tempdir().expect("home");
        let data = tempfile::tempdir().expect("data");
        let config_dir = home.path().join("config");
        std::fs::create_dir_all(&config_dir).expect("mkdir");
        std::fs::write(config_dir.join("config.json"), "{ broken").expect("write");

        let error = McpService::open(&ServiceOptions {
            home: Some(home.path().to_path_buf()),
            ..ServiceOptions::default()
        })
        .expect_err("the settings decide the folder");
        assert_eq!(error.kind, ErrorKind::Io);

        let service = McpService::open(&ServiceOptions {
            home: Some(home.path().to_path_buf()),
            data_dir: Some(data.path().to_path_buf()),
            read_only: true,
        })
        .expect("an explicit data dir still works");
        assert_eq!(service.data_dir(), data.path());
        assert!(service.is_read_only());
    }

    #[test]
    fn floret_home_roots_every_folder() {
        let root = std::env::temp_dir().join("floret-mcp-home");
        assert_eq!(
            AppDirs::resolve_with_home(Some(root.as_os_str())).expect("rooted"),
            AppDirs::rooted_at(&root)
        );
        if let Ok(dirs) = AppDirs::resolve_with_home(Some(std::ffi::OsStr::new(""))) {
            assert!(dirs.data_dir.ends_with(floret_core::APP_ID));
        }
    }

    #[test]
    fn created_notes_read_back_by_prefix() {
        let (_home, service, events) = service();
        let created = service
            .create_note(NewNote {
                body: "- [ ] milk\n".into(),
                title: Some("  Groceries ".into()),
                category: Some(" Home ".into()),
                color: Some(NoteColor::Green),
                pinned: true,
                open_tile: false,
            })
            .expect("create");
        assert!(created.gui_notified);
        assert_eq!(taken(&events), vec![ChangeEvent::Reload]);

        let note = service
            .get_note(&created.note.summary.short_id)
            .expect("get");
        assert_eq!(note, created.note);
        assert_eq!(note.summary.title.as_deref(), Some("Groceries"));
        assert_eq!(note.summary.title_override.as_deref(), Some("Groceries"));
        assert_eq!(note.summary.category.as_deref(), Some("Home"));
        assert_eq!(note.summary.color, NoteColor::Green);
        assert!(note.summary.pinned);
        assert_eq!(note.body, "- [ ] milk\n");

        let categories = service.list_categories().expect("categories");
        assert_eq!(
            categories.categories,
            vec![CategoryRow {
                name: "Home".into(),
                note_count: 1
            }]
        );
        assert_eq!(categories.uncategorized_count, 0);
    }

    #[test]
    fn creating_with_a_tile_opens_it() {
        let (_home, service, events) = service();
        let created = service
            .create_note(NewNote {
                body: "on the desktop".into(),
                open_tile: true,
                ..NewNote::default()
            })
            .expect("create");
        assert!(created.note.summary.tile_open);
        let id: NoteId = created.note.summary.id.parse().expect("id");
        assert_eq!(taken(&events), vec![ChangeEvent::OpenTile(id)]);
    }

    #[test]
    fn invalid_input_is_refused_before_writing() {
        let (_home, service, events) = service();
        let error = service
            .create_note(NewNote {
                body: "x".into(),
                category: Some("a/b".into()),
                ..NewNote::default()
            })
            .expect_err("bad category");
        assert_eq!(error.kind, ErrorKind::InvalidInput);

        let huge = "x".repeat(MAX_TEXT_BYTES as usize + 1);
        let error = service
            .create_note(NewNote {
                body: huge,
                ..NewNote::default()
            })
            .expect_err("too large");
        assert_eq!(error.kind, ErrorKind::InvalidInput);
        assert!(error.message.contains("too large"));

        let note = create(&service, "kept");
        taken(&events);
        let error = service
            .update_note(&note.summary.id, NotePatch::default())
            .expect_err("nothing to update");
        assert_eq!(error.kind, ErrorKind::InvalidInput);
        assert_eq!(service.info().expect("info").note_count, 1);
        assert!(taken(&events).is_empty());
    }

    #[test]
    fn stale_updates_conflict_and_change_nothing() {
        let (_home, service, events) = service();
        let note = create(&service, "first");
        taken(&events);
        let read_at = time(&note.summary.updated_at);

        let stale = service
            .update_note(
                &note.summary.id,
                NotePatch {
                    body: Some("lost update".into()),
                    if_unmodified_since: Some(read_at - SignedDuration::from_secs(1)),
                    ..NotePatch::default()
                },
            )
            .expect_err("conflict");
        assert_eq!(stale.kind, ErrorKind::Conflict);
        assert_eq!(
            stale.details()["updated_at"],
            note.summary.updated_at.as_str()
        );
        assert_eq!(
            service.get_note(&note.summary.id).expect("get").body,
            "first"
        );
        assert!(taken(&events).is_empty());

        let edited = service
            .update_note(
                &note.summary.id,
                NotePatch {
                    body: Some("second".into()),
                    if_unmodified_since: Some(read_at),
                    ..NotePatch::default()
                },
            )
            .expect("an exact read time is fresh");
        assert!(edited.changed && edited.gui_notified);
        assert_eq!(edited.note.body, "second");
        assert!(time(&edited.note.summary.updated_at) >= read_at);
        assert_eq!(taken(&events), vec![ChangeEvent::Reload]);
    }

    #[test]
    fn an_edit_made_by_another_program_conflicts_too() {
        let (_home, service, _events) = service();
        let note = create(&service, "first");
        let read_at = time(&note.summary.updated_at);
        let id: NoteId = note.summary.id.parse().expect("id");
        std::fs::write(service.library().store.note_path(id), "typed in an editor").expect("edit");

        let error = service
            .update_note(
                &note.summary.id,
                NotePatch {
                    body: Some("from a stale read".into()),
                    if_unmodified_since: Some(read_at),
                    ..NotePatch::default()
                },
            )
            .expect_err("conflict");
        assert_eq!(error.kind, ErrorKind::Conflict);
        assert_eq!(
            service.get_note(&note.summary.id).expect("get").body,
            "typed in an editor"
        );
    }

    #[test]
    fn an_unreadable_note_is_not_reported_as_missing() {
        let (_home, service, _events) = service();
        let note = create(&service, "text");
        let id: NoteId = note.summary.id.parse().expect("id");
        std::fs::write(service.library().store.note_path(id), b"\xff\xfet\0")
            .expect("write UTF-16");

        let read = service.get_note(&note.summary.id).expect_err("unreadable");
        assert_eq!(read.kind, ErrorKind::Io);
        let write = service
            .update_note(
                &note.summary.id,
                NotePatch {
                    pinned: Some(true),
                    ..NotePatch::default()
                },
            )
            .expect_err("unreadable");
        assert_eq!(write.kind, ErrorKind::Io);
    }

    #[test]
    fn metadata_edits_keep_updated_at_and_no_ops_write_nothing() {
        let (_home, service, events) = service();
        let note = create(&service, "# Title\n\nbody");
        taken(&events);

        let filed = service
            .update_note(
                &note.summary.id,
                NotePatch {
                    category: Some("Work".into()),
                    color: Some(NoteColor::Pink),
                    pinned: Some(true),
                    ..NotePatch::default()
                },
            )
            .expect("file");
        assert!(filed.changed);
        assert_eq!(filed.note.summary.category.as_deref(), Some("Work"));
        assert_eq!(filed.note.summary.updated_at, note.summary.updated_at);

        let same = service
            .update_note(
                &note.summary.id,
                NotePatch {
                    pinned: Some(true),
                    ..NotePatch::default()
                },
            )
            .expect("no-op");
        assert!(!same.changed && !same.gui_notified);
        assert_eq!(taken(&events), vec![ChangeEvent::Reload]);

        let retitled = service
            .update_note(
                &note.summary.id,
                NotePatch {
                    title: Some("Custom".into()),
                    category: Some(String::new()),
                    ..NotePatch::default()
                },
            )
            .expect("retitle");
        assert_eq!(retitled.note.summary.title.as_deref(), Some("Custom"));
        assert_eq!(retitled.note.summary.category, None);

        let cleared = service
            .update_note(
                &note.summary.id,
                NotePatch {
                    title: Some("  ".into()),
                    ..NotePatch::default()
                },
            )
            .expect("clear title");
        assert_eq!(cleared.note.summary.title_override, None);
        assert_eq!(cleared.note.summary.title.as_deref(), Some("Title"));
    }

    #[test]
    fn appends_join_with_the_separator_once() {
        let (_home, service, events) = service();
        let note = create(&service, "- [ ] one");
        taken(&events);
        let append = |text: &str, separator: Option<&str>| {
            service
                .append_note(
                    &note.summary.id,
                    &AppendText {
                        text: text.into(),
                        separator: separator.map(str::to_owned),
                        if_unmodified_since: None,
                    },
                )
                .expect("append")
        };
        assert_eq!(append("- [ ] two", None).note.body, "- [ ] one\n- [ ] two");
        assert_eq!(
            append("three", Some("\n\n---\n\n")).note.body,
            "- [ ] one\n- [ ] two\n\n---\n\nthree"
        );
        let unchanged = append("", None);
        assert!(!unchanged.changed && !unchanged.gui_notified);
        assert_eq!(taken(&events).len(), 2);

        let error = service
            .append_note(
                &note.summary.id,
                &AppendText {
                    text: "late".into(),
                    separator: None,
                    if_unmodified_since: Some(time("2000-01-01T00:00:00Z")),
                },
            )
            .expect_err("conflict");
        assert_eq!(error.kind, ErrorKind::Conflict);
    }

    #[test]
    fn append_body_avoids_leading_or_duplicate_separators() {
        assert_eq!(append_body("", "first", "\n"), "first");
        assert_eq!(append_body("one", "two", "\n"), "one\ntwo");
        assert_eq!(append_body("one\n", "two", "\n"), "one\ntwo");
        assert_eq!(append_body("one", "two", ""), "onetwo");
        assert_eq!(append_body("one\n\n", "two", "\n\n"), "one\n\ntwo");
    }

    #[test]
    fn filters_combine_and_keep_sidebar_order() {
        let (_home, service, _events) = service();
        let make = |body: &str, category: &str, color: NoteColor, pinned: bool| {
            service
                .create_note(NewNote {
                    body: body.into(),
                    category: Some(category.into()),
                    color: Some(color),
                    pinned,
                    ..NewNote::default()
                })
                .expect("create")
                .note
                .summary
        };
        let work = make("quarterly report", "Work", NoteColor::Blue, false);
        let pinned = make("pinned plan", "Work", NoteColor::Yellow, true);
        let loose = make("quarterly taxes", "", NoteColor::Blue, false);
        service.open_tile(&loose.id, None).expect("tile");

        let ids = |filter: NoteFilter| -> Vec<String> {
            service
                .list_notes(&filter)
                .expect("list")
                .notes
                .into_iter()
                .map(|note| note.id)
                .collect()
        };
        assert_eq!(
            ids(NoteFilter::default()),
            vec![pinned.id.clone(), loose.id.clone(), work.id.clone()],
            "pinned first, then newest"
        );
        assert_eq!(
            ids(NoteFilter {
                category: Some(" Work ".into()),
                ..NoteFilter::default()
            }),
            vec![pinned.id, work.id.clone()]
        );
        assert_eq!(
            ids(NoteFilter {
                category: Some(String::new()),
                ..NoteFilter::default()
            }),
            vec![loose.id.clone()]
        );
        assert_eq!(
            ids(NoteFilter {
                color: Some(NoteColor::Blue),
                pinned: Some(false),
                tile_open: Some(false),
                ..NoteFilter::default()
            }),
            vec![work.id]
        );
        assert_eq!(
            ids(NoteFilter {
                search: Some("QUARTERLY taxes".into()),
                ..NoteFilter::default()
            }),
            vec![loose.id]
        );

        let limited = service
            .list_notes(&NoteFilter {
                limit: Some(1),
                ..NoteFilter::default()
            })
            .expect("list");
        assert_eq!(limited.notes.len(), 1);
        assert_eq!(limited.total, 3);
    }

    #[test]
    fn deleting_removes_the_note_and_tells_the_app() {
        let (_home, service, events) = service();
        let note = create(&service, "short-lived");
        taken(&events);
        let read_at = time(&note.summary.updated_at);

        // Permanent deletion refuses short prefixes (matching PR #3 S3).
        let short_refused = service
            .delete_note(&note.summary.short_id, None)
            .expect_err("permanent delete requires full UUID");
        assert_eq!(short_refused.kind, ErrorKind::InvalidInput);
        service.get_note(&note.summary.id).unwrap();
        assert!(taken(&events).is_empty());

        let stale = service
            .delete_note(
                &note.summary.id,
                Some(read_at - SignedDuration::from_secs(1)),
            )
            .expect_err("conflict");
        assert_eq!(stale.kind, ErrorKind::Conflict);
        assert_eq!(
            stale.details()["updated_at"],
            note.summary.updated_at.as_str()
        );
        service.get_note(&note.summary.id).unwrap();
        assert!(taken(&events).is_empty());

        let deleted = service
            .delete_note(&note.summary.id, Some(read_at))
            .expect("delete");
        assert!(deleted.permanent && deleted.gui_notified);
        assert_eq!(deleted.id, note.summary.id);
        assert_eq!(taken(&events), vec![ChangeEvent::Reload]);
        assert_eq!(
            service.get_note(&note.summary.id).expect_err("gone").kind,
            ErrorKind::NotFound
        );
        assert_eq!(
            service
                .delete_note(&note.summary.id, None)
                .expect_err("twice")
                .kind,
            ErrorKind::NotFound
        );
    }

    /// A service that finds its library through the settings in `dirs`.
    fn following(dirs: &AppDirs) -> McpService {
        let dirs = dirs.clone();
        let find = Box::new(move || Ok(dirs.clone()));
        McpService::open_following(find, &ServiceOptions::default()).expect("open")
    }

    /// Moves a library as the app does: copy, point the settings at the
    /// copy, leave the marker behind.
    fn move_library(dirs: &AppDirs, from: &Path, to: &Path) {
        let source = FsNoteStore::open(from).expect("source");
        let hold = source.hold_off_writers().expect("hold");
        migrate_data_dir(from, to).expect("copy");
        AppConfig {
            data_dir_override: Some(to.to_path_buf()),
            default_note_color: NoteColor::Pink,
            ..AppConfig::default()
        }
        .save(&dirs.config_file())
        .expect("save config");
        hold.mark_moved(to).expect("marker");
    }

    #[test]
    fn a_library_from_the_settings_is_followed_when_it_moves() {
        let home = tempfile::tempdir().expect("home");
        let target = tempfile::tempdir().expect("target");
        let dirs = AppDirs::rooted_at(home.path());
        let service = following(&dirs);
        let note = create(&service, "before move");
        let new_dir = target.path().join("library");
        move_library(&dirs, &service.data_dir(), &new_dir);

        let edited = service
            .append_note(
                &note.summary.id,
                &AppendText {
                    text: "after move".into(),
                    ..AppendText::default()
                },
            )
            .expect("retried in the new folder");
        assert_eq!(edited.note.body, "before move\nafter move");
        assert_eq!(service.data_dir(), new_dir);
        assert_eq!(
            create(&service, "new default").summary.color,
            NoteColor::Pink
        );
        assert_eq!(service.info().expect("info").note_count, 2);
    }

    #[test]
    fn settings_that_move_with_the_library_are_followed() {
        let root = tempfile::tempdir().expect("root");
        let old = AppDirs::together_in(root.path().join("old"));
        let new = AppDirs::together_in(root.path().join("new"));
        AppConfig {
            default_note_color: NoteColor::Pink,
            ..AppConfig::default()
        }
        .save(&old.config_file())
        .expect("save config");
        let places = [new.clone(), old.clone()];
        let find = move || {
            let found = places.iter().find(|dirs| dirs.config_file().exists());
            Ok(found.expect("one of them").clone())
        };
        let service =
            McpService::open_following(Box::new(find), &ServiceOptions::default()).expect("open");
        let note = create(&service, "before move");
        assert_eq!(service.config_path(), old.config_file());

        move_app_dirs(&old, &new, DeleteMode::Permanent).expect("move");
        let found = service.get_note(&note.summary.id).expect("found again");
        assert_eq!(found.body, "before move");
        assert_eq!(service.config_path(), new.config_file());
        assert_eq!(service.data_dir(), new.data_dir);
        let created = create(&service, "after move");
        assert_eq!(created.summary.color, NoteColor::Pink);
    }

    #[test]
    fn no_new_library_takes_the_place_of_one_that_moved() {
        // This copy would begin one, either in its own folder or in the old place.
        for new_place in ["own", "old"] {
            let root = tempfile::tempdir().expect("root");
            let place = |name: &str| AppDirs::together_in(root.path().join(name));
            let (old, taken) = (place("old"), place("another copy"));
            AppConfig::default()
                .save(&old.config_file())
                .expect("save config");
            let places = [old.clone(), place(new_place)];
            let find = move || {
                let [old, new] = &places;
                let is_there = old.config_file().exists();
                Ok(if is_there { old } else { new }.clone())
            };
            let service = McpService::open_following(Box::new(find), &ServiceOptions::default())
                .expect("open");
            create(&service, "before move");
            move_app_dirs(&old, &taken, DeleteMode::Permanent).expect("move");

            let error = service
                .list_notes(&NoteFilter::default())
                .expect_err("it is somewhere else");
            assert!(error.is_library_moved(), "{error}");
            assert!(!place(new_place).notes_dir().exists());
        }
    }

    #[test]
    fn a_pinned_library_that_moved_is_a_final_error() {
        let home = tempfile::tempdir().expect("home");
        let data = tempfile::tempdir().expect("data");
        let by_home = ServiceOptions {
            home: Some(home.path().to_path_buf()),
            ..ServiceOptions::default()
        };
        let by_data_dir = ServiceOptions {
            data_dir: Some(data.path().join("pinned")),
            ..by_home.clone()
        };
        for options in [by_home, by_data_dir] {
            let service = McpService::open(&options).expect("open");
            let note = create(&service, "before move");
            std::fs::write(
                service.data_dir().join(MOVED_MARKER_FILE_NAME),
                "/new/library\n",
            )
            .expect("write moved marker");

            let read = service
                .list_notes(&NoteFilter::default())
                .expect_err("moved dir refuses reads");
            let write = service
                .update_note(
                    &note.summary.id,
                    NotePatch {
                        pinned: Some(true),
                        ..NotePatch::default()
                    },
                )
                .expect_err("moved dir refuses writes");
            for error in [read, write] {
                let json = error.to_json();
                assert_eq!(json["error"]["code"], "io");
                assert_eq!(json["error"]["retryable"], false);
                assert_eq!(json["error"]["moved_to"], "/new/library");
                assert!(error.message.contains("moved to /new/library"));
                assert!(error.message.contains("restart"));
                assert!(error.message.contains("--data-dir"));
            }
        }
    }

    #[test]
    fn following_settings_that_still_name_the_old_folder_is_a_final_error() {
        let home = tempfile::tempdir().expect("home");
        let dirs = AppDirs::rooted_at(home.path());
        let service = following(&dirs);
        std::fs::write(
            service.data_dir().join(MOVED_MARKER_FILE_NAME),
            "/new/library\n",
        )
        .expect("write moved marker");

        let error = service.info().expect_err("nowhere to follow");
        assert_eq!(error.kind, ErrorKind::Io);
        assert!(!error.kind.is_retryable());
    }

    #[test]
    fn appending_past_the_size_limit_changes_nothing() {
        let (_home, service, events) = service();
        let body = "x".repeat(MAX_TEXT_BYTES as usize - 2);
        let note = create(&service, &body);
        taken(&events);
        let append = |text: &str| {
            service.append_note(
                &note.summary.id,
                &AppendText {
                    text: text.into(),
                    ..AppendText::default()
                },
            )
        };

        let error = append("yy").expect_err("separator plus text is one byte over");
        assert_eq!(error.kind, ErrorKind::InvalidInput);
        assert!(error.message.contains("too large"));
        let stored = service.get_note(&note.summary.id).expect("get");
        assert_eq!(stored.body.len(), body.len());
        assert_eq!(stored.summary.updated_at, note.summary.updated_at);
        assert!(taken(&events).is_empty());

        let full = append("y").expect("exactly the limit");
        assert_eq!(full.note.body.len() as u64, MAX_TEXT_BYTES);
    }

    #[test]
    fn tiles_open_on_a_layer_and_close() {
        let (_home, service, events) = service();
        let note = create(&service, "tile me");
        taken(&events);
        let id: NoteId = note.summary.id.parse().expect("id");

        let opened = service
            .open_tile(&note.summary.id, Some(Layer::Desktop))
            .expect("open");
        assert!(opened.changed && opened.note.tile_open);
        assert_eq!(opened.note.layer, Layer::Desktop);
        let again = service.open_tile(&note.summary.id, None).expect("again");
        assert!(!again.changed, "already open");
        assert_eq!(again.note.layer, Layer::Desktop, "the layer is kept");

        let closed = service.close_tile(&note.summary.id).expect("close");
        assert!(closed.changed && !closed.note.tile_open);
        assert!(!service.close_tile(&note.summary.id).expect("twice").changed);
        assert_eq!(
            taken(&events),
            vec![
                ChangeEvent::OpenTile(id),
                ChangeEvent::OpenTile(id),
                ChangeEvent::CloseTile(id),
                ChangeEvent::CloseTile(id),
            ]
        );
        assert_eq!(
            service
                .get_note(&note.summary.id)
                .expect("get")
                .summary
                .updated_at,
            note.summary.updated_at,
            "showing a tile is not an edit"
        );
    }

    #[test]
    fn tiles_can_share_a_window() {
        let (_home, service, events) = service();
        let notes = ["one", "two", "three"].map(|body| create(&service, body));
        taken(&events);
        let ids = notes.map(|note| note.summary.id);
        let id = |index: usize| -> NoteId { ids[index].parse().expect("id") };
        let shown = |group: &GroupRow| -> Vec<String> {
            group.notes.iter().map(|note| note.id.clone()).collect()
        };

        let grouped = service.group_tiles(&ids, None).expect("group");
        assert_eq!(shown(&grouped.group), ids);
        assert_eq!(grouped.group.layout, GroupLayout::Stack);
        assert_eq!(grouped.group.front, ids[0]);
        assert!(grouped.changed && grouped.group.notes[2].tile_open);
        let again = [ids[1].clone(), ids[2].clone()];
        let as_tabs = service
            .group_tiles(&again, Some(GroupLayout::Tabs))
            .expect("group");
        assert_eq!(as_tabs.group.front, ids[1]);
        let listed = service.list_tile_groups().expect("list");
        assert_eq!(listed.total, 1);
        assert_eq!(listed.groups, [as_tabs.group]);

        // The layer is that of the window.
        service
            .open_tile(&ids[2], Some(Layer::AlwaysOnTop))
            .expect("open");
        let listed = service.list_tile_groups().expect("list");
        assert_eq!(listed.groups[0].layer, Layer::AlwaysOnTop);
        assert_eq!(listed.groups[0].notes[0].layer, Layer::Normal);

        let ungrouped = service.ungroup_tile(&ids[0]).expect("ungroup");
        assert!(ungrouped.changed && ungrouped.note.tile_open);
        assert!(!service.ungroup_tile(&ids[0]).expect("twice").changed);
        assert!(service.close_tile(&ids[1]).expect("close").changed);
        assert!(service.list_tile_groups().expect("list").groups.is_empty());
        assert_eq!(service.info().expect("info").open_tile_count, 2);
        assert_eq!(
            taken(&events),
            [
                ChangeEvent::OpenTile(id(0)),
                ChangeEvent::OpenTile(id(1)),
                ChangeEvent::OpenTile(id(2)),
                ChangeEvent::Reload,
                ChangeEvent::CloseTile(id(1)),
            ]
        );

        for refused in [&ids[..1], &[]] {
            let error = service.group_tiles(refused, None).expect_err("too few");
            assert_eq!(error.kind, ErrorKind::InvalidInput);
        }
    }

    #[test]
    fn links_are_listed_from_both_ends() {
        use LinkDirection::{Both, Incoming, Outgoing};

        let (_home, service, _events) = service();
        let [idea, plan, log] =
            ["idea", "plan", "log"].map(|body| create(&service, body).summary.id);
        let linked = |id: &str| -> Vec<(String, LinkDirection, Option<String>)> {
            let list = service.list_links(id).expect("list");
            assert_eq!(list.note.id, id);
            assert_eq!(list.total, list.links.len());
            list.links
                .into_iter()
                .map(|link| (link.note.id, link.direction, link.label))
                .collect()
        };
        assert_eq!(linked(&idea), []);

        service
            .link_notes(&idea, &plan, Some("next"))
            .expect("link");
        service.link_notes(&log, &idea, None).expect("link");
        let next = Some("next".to_owned());
        assert_eq!(
            linked(&idea),
            [
                (plan.clone(), Outgoing, next.clone()),
                (log.clone(), Incoming, None),
            ]
        );
        assert_eq!(linked(&plan), [(idea.clone(), Incoming, next.clone())]);

        service.link_notes(&plan, &idea, None).expect("link back");
        assert_eq!(linked(&plan), [(idea.clone(), Both, next)]);
        service.unlink_notes(&idea, &plan).expect("unlink");
        assert_eq!(
            linked(&plan),
            [(idea.clone(), Outgoing, None)],
            "the link that leads the other way stays"
        );

        service.delete_note(&log, None).expect("delete");
        service.delete_note(&plan, None).expect("delete");
        assert_eq!(linked(&idea), []);
    }

    #[test]
    fn links_in_the_text_are_listed_and_searched_but_not_removed() {
        let (_home, service, _events) = service();
        let [idea, plan, _log] =
            ["see [[Plan]]", "Plan", "Log"].map(|body| create(&service, body).summary.id);
        let origin = || service.list_links(&idea).expect("list").links[0].origin;
        assert_eq!(origin(), LinkOrigin::Text);

        let linked = service.link_notes(&idea, &plan, None).expect("link");
        assert!(linked.changed && linked.linked_in_text);
        assert_eq!(origin(), LinkOrigin::Stored);
        let back = service.link_notes(&plan, &idea, None).expect("link");
        assert!(back.changed && !back.linked_in_text);
        service.unlink_notes(&plan, &idea).expect("unlink");
        let unlinked = service.unlink_notes(&idea, &plan).expect("unlink");
        assert!(unlinked.changed && unlinked.linked_in_text);
        assert_eq!(origin(), LinkOrigin::Text);

        let found = |search: String| -> Vec<String> {
            let filter = NoteFilter {
                search: Some(search),
                ..NoteFilter::default()
            };
            let list = service.list_notes(&filter).expect("list");
            let mut ids: Vec<String> = list.notes.into_iter().map(|note| note.id).collect();
            ids.sort();
            ids
        };
        assert_eq!(found("has:links".into()), [idea.clone(), plan.clone()]);
        assert_eq!(found(format!("links:{plan}")), [idea]);
    }

    #[test]
    fn linking_twice_only_changes_the_label() {
        let (_home, service, events) = service();
        // Read back once both exist, which may make the short ids longer.
        let [note, target] = ["idea", "plan"]
            .map(|body| create(&service, body).summary.id)
            .map(|id| service.get_note(&id).expect("get").summary);
        taken(&events);
        let label = || {
            service.list_links(&note.id).expect("list").links[0]
                .label
                .clone()
        };

        for (new_label, changed, stored) in [
            (None, true, None),
            (None, false, None),
            (Some(" next "), true, Some("next")),
            (None, false, Some("next")),
            (Some("next"), false, Some("next")),
            (Some("later"), true, Some("later")),
            (Some(" "), true, None),
        ] {
            let linked = service
                .link_notes(&note.id, &target.short_id, new_label)
                .expect("link");
            assert_eq!(linked.changed, changed, "{new_label:?}");
            assert_eq!(linked.gui_notified, changed, "{new_label:?}");
            assert_eq!((&linked.note, &linked.target), (&note, &target));
            assert_eq!(label().as_deref(), stored, "{new_label:?}");
        }
        let unlinked = service.unlink_notes(&note.id, &target.id).expect("unlink");
        assert!(unlinked.changed && unlinked.gui_notified);
        let again = service.unlink_notes(&note.id, &target.id).expect("twice");
        assert!(!again.changed && !again.gui_notified);

        assert_eq!(taken(&events), vec![ChangeEvent::Reload; 5]);
        let stored = service.get_note(&note.id).expect("get").summary;
        assert_eq!(stored, note, "a link is not an edit");
    }

    #[test]
    fn senseless_links_are_refused() {
        let (_home, service, events) = service();
        let [note, target] = ["idea", "plan"].map(|body| create(&service, body).summary.id);
        taken(&events);
        let long = "x".repeat(MAX_LABEL_CHARS + 1);
        let unknown = NoteId::new().to_string();
        let shared_prefix = &note[..4];

        for (target, label, kind) in [
            (note.as_str(), None, ErrorKind::InvalidInput),
            (&target, Some(long.as_str()), ErrorKind::InvalidInput),
            (&target, Some("a\nb"), ErrorKind::InvalidInput),
            (&unknown, None, ErrorKind::NotFound),
            (shared_prefix, None, ErrorKind::Ambiguous),
        ] {
            let error = service
                .link_notes(&note, target, label)
                .expect_err("refused");
            assert_eq!(error.kind, kind, "{target} {label:?}");
        }
        for (note, target) in [(&unknown, &target), (&note, &unknown)] {
            let error = service.unlink_notes(note, target).expect_err("unknown");
            assert_eq!(error.kind, ErrorKind::NotFound);
        }
        assert_eq!(service.list_links(&note).expect("list").total, 0);
        assert!(taken(&events).is_empty());
    }

    #[test]
    fn focusing_needs_a_running_app() {
        let (_home, service, events) = service();
        let note = create(&service, "focus me");
        taken(&events);
        let id: NoteId = note.summary.id.parse().expect("id");
        let focused = service.focus_note(&note.summary.id).expect("focus");
        assert!(focused.gui_notified);
        assert_eq!(taken(&events), vec![ChangeEvent::OpenMain(Some(id))]);

        let (_home, unreachable, _events) = service_with(false);
        let note = create(&unreachable, "nobody listens");
        assert_eq!(
            unreachable
                .focus_note(&note.summary.id)
                .expect_err("no app")
                .kind,
            ErrorKind::AppNotRunning
        );
    }

    #[test]
    fn read_only_services_refuse_every_change() {
        let (home, service, _events) = service();
        let note = create(&service, "existing");
        let read_only = McpService::open(&ServiceOptions {
            home: Some(home.path().to_path_buf()),
            read_only: true,
            ..ServiceOptions::default()
        })
        .expect("open");
        let id = note.summary.id.as_str();
        let refusals = [
            read_only.create_note(NewNote::default()).map(drop),
            read_only
                .update_note(
                    id,
                    NotePatch {
                        pinned: Some(true),
                        ..NotePatch::default()
                    },
                )
                .map(drop),
            read_only.append_note(id, &AppendText::default()).map(drop),
            read_only.delete_note(id, None).map(drop),
            read_only.open_tile(id, None).map(drop),
            read_only.close_tile(id).map(drop),
            read_only.group_tiles(&[], None).map(drop),
            read_only.ungroup_tile(id).map(drop),
            read_only.link_notes(id, id, None).map(drop),
            read_only.unlink_notes(id, id).map(drop),
            read_only.focus_note(id).map(drop),
        ];
        for refusal in refusals {
            assert_eq!(refusal.expect_err("read-only").kind, ErrorKind::ReadOnly);
        }
        assert_eq!(read_only.get_note(id).expect("reads work").body, "existing");
        assert_eq!(read_only.list_links(id).expect("reads work").total, 0);
        assert_eq!(read_only.list_tile_groups().expect("reads work").total, 0);
        assert!(read_only.info().expect("info").read_only);
    }

    #[test]
    fn ambiguous_prefixes_list_their_candidates() {
        let dir = tempfile::tempdir().expect("dir");
        let store = FsNoteStore::open(dir.path()).expect("store");
        let ids: Vec<NoteId> = [
            "0193a4b2-0000-7000-8000-000000000001",
            "0193a4b2-0000-7000-8000-000000000002",
        ]
        .iter()
        .map(|text| text.parse().expect("id"))
        .collect();
        for id in &ids {
            let mut note = Note::new("twin");
            note.id = *id;
            store.save(&note).expect("save");
        }
        let service = McpService::new(store, dir.path().join("config.json"), &AppConfig::default());
        let error = service.get_note("0193a4b2").expect_err("ambiguous");
        assert_eq!(error.kind, ErrorKind::Ambiguous);
        assert_eq!(
            error.details()["candidates"],
            serde_json::json!([ids[0].to_string(), ids[1].to_string()])
        );
        let listed = service.list_notes(&NoteFilter::default()).expect("list");
        assert_eq!(
            listed.notes[0].short_id.len(),
            32,
            "short ids grow until unique"
        );
        assert_eq!(
            service
                .get_note(&listed.notes[0].short_id)
                .expect("unique")
                .summary
                .id,
            listed.notes[0].id
        );
    }

    #[test]
    fn info_counts_the_library() {
        let (_home, service, _events) = service();
        let note = service
            .create_note(NewNote {
                body: "a".into(),
                category: Some("Work".into()),
                open_tile: true,
                ..NewNote::default()
            })
            .expect("create");
        create(&service, "b");
        let info = service.info().expect("info");
        assert_eq!(info.version, floret_core::VERSION);
        assert_eq!(
            (info.note_count, info.category_count, info.open_tile_count),
            (2, 1, 1)
        );
        assert!(!info.read_only);
        assert_eq!(info.data_dir, service.data_dir().display().to_string());
        assert!(note.note.summary.tile_open);
        assert_eq!(
            service
                .get_note(&note.note.summary.id)
                .expect("get")
                .summary
                .layer,
            Layer::of(NoteKind::Sticky, false)
        );
    }
}
