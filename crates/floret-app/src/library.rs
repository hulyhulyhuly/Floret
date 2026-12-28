//! The in-memory note library: a write-through cache over [`FsNoteStore`].
//!
//! Every mutation is written to disk first and only then applied to the
//! cache, so the cache never shows a state the store failed to persist. The
//! type is GPUI-free so its rules are unit-tested without a window system;
//! [`crate::state::AppState`] wraps it and turns changes into events.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use floret_core::boards::{Board, BoardId, Camera};
use floret_core::groups::{GroupLayout, Side, TileGroup, TileGroups, TileWindows};
use floret_core::links::{FoundNote, LinkGraph, LinkTarget, LinkedNote, LinkedPair};
use floret_core::markdown::toggle_task_checkbox;
use floret_core::model::{
    CategoryName, Note, NoteColor, NoteGeometry, NoteId, NoteKind, display_order,
};
use floret_core::search::{NoteDigest, SearchQuery, count_tags};
use floret_core::storage::{
    DeleteMode, DeletedNote, FsNoteStore, ImportedBoard, NoteStore as _, TileChange,
};
use floret_core::{CoreError, Result};
use jiff::Timestamp;

use crate::open_board::{HistoryStep, LinkStep, OpenBoard, Step, StoredLinks};
use crate::pending::PendingChanges;
use crate::tile_history::{GatheredTile, TileHistory, TilePlace, TileStand, TileStep, TileUnit};

/// Sidebar category selection.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub enum CategoryFilter {
    #[default]
    All,
    Uncategorized,
    Named(String),
}

impl CategoryFilter {
    /// The `category` argument of [`floret_core::model::search_notes`].
    pub fn as_query(&self) -> Option<&str> {
        match self {
            Self::All => None,
            Self::Uncategorized => Some(""),
            Self::Named(name) => Some(name),
        }
    }

    pub fn matches(&self, note: &Note) -> bool {
        note.in_category(self.as_query())
    }

    /// The category new notes get while this filter is selected, so a note
    /// created inside a category view stays visible there.
    pub fn category_for_new_note(&self) -> &str {
        match self {
            Self::Named(name) => name,
            Self::All | Self::Uncategorized => "",
        }
    }
}

/// What a search finds, and how much of it there is where.
#[derive(Debug, Default)]
pub struct Found {
    /// The notes in the selected category, in sidebar order.
    pub ids: Vec<NoteId>,
    /// Of all that fit the search, how many are in each category, which is `""` for those
    /// that are in none.
    by_category: HashMap<String, usize>,
    /// How many of `ids` have a tag, by its name in lower case.
    by_tag: HashMap<String, usize>,
}

impl Found {
    /// How many notes there would be if `filter` was the selected category.
    pub fn count_in(&self, filter: &CategoryFilter) -> usize {
        match filter.as_query() {
            None => self.by_category.values().sum(),
            Some(name) => self.by_category.get(name).copied().unwrap_or_default(),
        }
    }

    /// How many of the notes have the tag `name`.
    pub fn count_with_tag(&self, name: &str) -> usize {
        let key = name.to_lowercase();
        self.by_tag.get(&key).copied().unwrap_or_default()
    }
}

/// Write-through cache of every note and category.
pub struct NoteLibrary {
    store: Arc<FsNoteStore>,
    /// Always sorted by [`display_order`].
    notes: Vec<Note>,
    categories: Vec<CategoryName>,
    /// What was read out of each of `notes`.
    digests: HashMap<NoteId, NoteDigest>,
    /// Every tag, the most common ones first.
    tags: Vec<String>,
    /// The links between `notes`, also those in their texts.
    links: LinkGraph,
    /// Which tiles share a window. What is in front there may be newer than on disk; see
    /// [`Self::bring_to_front`].
    groups: TileGroups,
    tile_history: TileHistory,
    /// The board that the main window shows, if it shows one. The others are only read
    /// when somebody asks for them.
    open_board: Option<OpenBoard>,
    /// Set while the data folder is copied elsewhere: a write now would land
    /// in the folder being left behind, so every mutation fails with
    /// [`CoreError::DataDirBusy`] instead (editors keep such text unsaved and
    /// retry later).
    read_only: bool,
    /// Changes that could not be written and that no window holds any more.
    pending: PendingChanges,
}

impl NoteLibrary {
    /// Loads every note and category from `store`.
    pub fn load(store: FsNoteStore) -> Result<Self> {
        let mut library = Self {
            store: Arc::new(store),
            notes: Vec::new(),
            categories: Vec::new(),
            digests: HashMap::new(),
            tags: Vec::new(),
            links: LinkGraph::default(),
            groups: TileGroups::default(),
            tile_history: TileHistory::default(),
            open_board: None,
            read_only: false,
            pending: PendingChanges::default(),
        };
        library.reload()?;
        Ok(library)
    }

    /// Refuses (or allows again) every mutation; see `read_only`.
    pub fn set_read_only(&mut self, read_only: bool) {
        self.read_only = read_only;
    }

    /// Re-reads everything from disk, e.g. after an external change, and
    /// reports whether anything in the library changed.
    ///
    /// A note that exists but cannot be read right now (saved by another
    /// program in a different encoding, or locked by it) stays as last seen.
    /// Dropping it would look like a deletion: its tile would close and its
    /// editor would discard unsaved text.
    pub fn reload(&mut self) -> Result<bool> {
        let listing = self.store.list_all()?;
        let mut notes = listing.notes;
        notes.extend(
            listing
                .unreadable
                .iter()
                .filter_map(|unreadable| self.note(unreadable.id).cloned()),
        );
        notes.sort_by(display_order);
        let categories = self.store.list_categories()?;
        let groups = match self.store.tile_groups() {
            Ok(groups) => self.with_fronts(groups),
            Err(error) => {
                tracing::warn!(%error, "cannot read which tiles share a window; leaving them as they are");
                self.groups.clone()
            }
        };
        let changed = notes != self.notes || categories != self.categories || groups != self.groups;
        self.notes = notes;
        self.categories = categories;
        self.groups = groups;
        if changed {
            self.refresh_digests();
            self.refresh_links();
        }
        Ok(self.reload_board() || changed)
    }

    /// Shared handle to the store, e.g. for background work.
    pub fn store(&self) -> &Arc<FsNoteStore> {
        &self.store
    }

    /// Every note in sidebar order.
    pub fn notes(&self) -> &[Note] {
        &self.notes
    }

    pub fn categories(&self) -> &[CategoryName] {
        &self.categories
    }

    /// Every tag there is, the most common ones first.
    pub fn tags(&self) -> &[String] {
        &self.tags
    }

    pub fn note(&self, id: NoteId) -> Option<&Note> {
        self.notes.iter().find(|note| note.id == id)
    }

    /// What was read out of a note.
    pub fn digest(&self, id: NoteId) -> Option<&NoteDigest> {
        self.digests.get(&id)
    }

    /// Finds the notes that match `query`, and among them those in `filter`.
    pub fn search(&self, query: &str, filter: &CategoryFilter) -> Found {
        let query = SearchQuery::parse(query);
        let mut found = Found::default();
        let notes = self.notes.iter().filter_map(|note| {
            let digest = self.digest(note.id)?;
            let is_found = query.matches_digest(note, digest, &self.links);
            is_found.then_some((note, digest))
        });
        for (note, digest) in notes {
            match found.by_category.get_mut(&note.category) {
                Some(count) => *count += 1,
                None => {
                    found.by_category.insert(note.category.clone(), 1);
                }
            }
            if filter.matches(note) {
                found.ids.push(note.id);
                for key in digest.tag_keys() {
                    match found.by_tag.get_mut(key) {
                        Some(count) => *count += 1,
                        None => {
                            found.by_tag.insert(key.clone(), 1);
                        }
                    }
                }
            }
        }
        found
    }

    /// Every note that is linked with `id`, as seen from there.
    pub fn linked_with(&self, id: NoteId) -> &[LinkedNote] {
        self.links.linked_with(id)
    }

    /// The note that a link in the text of `source` leads to.
    pub fn find_linked(&self, target: &LinkTarget, source: NoteId) -> FoundNote {
        self.links.find(target, source, &self.notes)
    }

    /// Changes whenever [`Self::find_linked`] may answer something else than before.
    pub fn links_version(&self) -> u64 {
        self.links.version()
    }

    // ----- Notes ---------------------------------------------------------

    /// Creates and persists a note.
    pub fn create_note(&mut self, body: &str, category: &str, color: NoteColor) -> Result<Note> {
        let mut note = Note::new(body);
        note.category = normalized_category(category)?;
        note.color = color;
        self.add_note(note)
    }

    /// Makes a note with the text, the category and the color of another one, and with
    /// another title. The tile and the links are only those of the first one.
    pub fn duplicate_note(&mut self, id: NoteId, title: &str) -> Result<Note> {
        let original = self.require(id)?;
        let mut note = Note::new(original.body.clone());
        note.title_override = Some(title.to_owned());
        note.category.clone_from(&original.category);
        note.color = original.color;
        self.add_note(note)
    }

    fn add_note(&mut self, note: Note) -> Result<Note> {
        self.ensure_writable()?;
        self.store.save(&note)?;
        if !note.category.is_empty() {
            self.refresh_categories()?;
        }
        self.insert_sorted(note.clone());
        self.refresh_digests();
        self.refresh_links();
        Ok(note)
    }

    /// Replaces the body, bumping `updated_at`. `Ok(false)` if unchanged.
    pub fn update_body(&mut self, id: NoteId, body: &str) -> Result<bool> {
        self.modify(id, |note| {
            if note.body == body {
                return false;
            }
            note.set_body(body);
            true
        })
    }

    /// Gives a note the text of its version from `saved_at`. `Ok(false)` if
    /// it has that text already.
    ///
    /// Text still waiting to be saved goes first: it becomes a version too,
    /// instead of replacing the restored text once the store takes it.
    pub fn restore_version(&mut self, id: NoteId, saved_at: Timestamp) -> Result<bool> {
        self.ensure_writable()?;
        let saved = self.save_pending();
        let (stored, restored) = self
            .store
            .restore_version::<CoreError>(id, saved_at, |_| Ok(()))?;
        Ok(self.cache_stored(stored) || restored || saved)
    }

    /// Sets or (with `None` / a blank string) clears the title override.
    pub fn update_title(&mut self, id: NoteId, title_override: Option<&str>) -> Result<bool> {
        let title = title_override
            .map(str::trim)
            .filter(|title| !title.is_empty())
            .map(str::to_owned);
        self.modify(id, |note| {
            if note.title_override == title {
                return false;
            }
            note.title_override.clone_from(&title);
            note.touch();
            true
        })
    }

    pub fn color_notes(&mut self, ids: &[NoteId], color: NoteColor) -> Result<bool> {
        self.modify_each(ids, |note| replace(&mut note.color, color))
    }

    /// Files notes under `category` (`""` for uncategorized). Filing is not an edit, so
    /// `updated_at` is kept.
    pub fn file_notes(&mut self, ids: &[NoteId], category: &str) -> Result<bool> {
        let category = normalized_category(category)?;
        let changed =
            self.modify_each(ids, |note| replace(&mut note.category, category.clone()))?;
        if changed {
            self.refresh_categories()?;
        }
        Ok(changed)
    }

    pub fn pin_notes(&mut self, ids: &[NoteId], pinned: bool) -> Result<bool> {
        self.modify_each(ids, |note| replace(&mut note.pinned, pinned))
    }

    /// Links `source` to `target`. Links are not part of the text, so
    /// `updated_at` is kept.
    pub fn link_notes(&mut self, source: NoteId, target: NoteId) -> Result<bool> {
        self.require(target)?;
        let gone = self.deleted_targets(source)?;
        // Says what is wrong before the store is asked: `modify` cannot.
        let mut preview = self.require(source)?.clone();
        preview.forget_links(|id| gone.contains(&id));
        preview.link_to(target, None)?;
        self.change_link(source, target, |note| {
            note.forget_links(|id| gone.contains(&id));
            note.link_to(target, None).unwrap_or(false)
        })
    }

    pub fn unlink_notes(&mut self, source: NoteId, target: NoteId) -> Result<bool> {
        let gone = self.deleted_targets(source)?;
        self.change_link(source, target, |note| {
            note.forget_links(|id| gone.contains(&id));
            note.unlink_from(target)
        })
    }

    /// Has `change` do something to the link from `source` to `target`, which can be taken
    /// back on the open board.
    fn change_link(
        &mut self,
        source: NoteId,
        target: NoteId,
        change: impl Fn(&mut Note) -> bool,
    ) -> Result<bool> {
        let before = self.stored_links([source, target]);
        let result = self.modify(source, change);
        let step = before.and_then(|before| self.links_since(before));
        if let (Some(open), Some(step)) = (&mut self.open_board, step) {
            open.accept_links(step);
        }
        result
    }

    /// What has become of links that were like `before`, if anything.
    fn links_since(&self, before: StoredLinks) -> Option<LinkStep> {
        let after = self.stored_links(before.notes)?;
        (before != after).then_some(LinkStep { before, after })
    }

    /// The links between two notes, as they are stored with these. `None` if one of the notes
    /// does not exist.
    pub fn stored_links(&self, notes: [NoteId; 2]) -> Option<StoredLinks> {
        let [first, second] = notes;
        let link = |from, to| Some(self.note(from)?.link_with(to).cloned());
        Some(StoredLinks {
            notes,
            links: [link(first, second)?, link(second, first)?],
        })
    }

    /// Does what a step says to the links between two notes. `Ok(false)` if somebody else has
    /// changed them in the meantime, who knows better.
    fn relink(&mut self, LinkStep { before, after }: &LinkStep) -> Result<bool> {
        if self.stored_links(before.notes).as_ref() != Some(before) {
            return Ok(false);
        }
        let [first, second] = after.notes;
        let [there, back] = &after.links;
        self.modify(first, |note| note.restore_link(second, there.as_ref()))?;
        self.modify(second, |note| note.restore_link(first, back.as_ref()))?;
        Ok(true)
    }

    /// The notes that `source` links to and that no longer exist. One that merely
    /// cannot be read, or has not been seen here yet, does exist.
    fn deleted_targets(&self, source: NoteId) -> Result<Vec<NoteId>> {
        let links = &self.require(source)?.links;
        let is_deleted = |id: &NoteId| {
            self.note(*id).is_none()
                && matches!(self.store.load(*id), Err(CoreError::NoteNotFound(_)))
        };
        let targets = links.iter().map(|link| link.target);
        Ok(targets.filter(is_deleted).collect())
    }

    // ----- Tiles -----------------------------------------------------------

    /// Marks the note as shown as a tile, and with it the others in the window that it was
    /// closed with. While the store is busy that is kept and written by
    /// [`Self::save_pending`]; the error is still returned.
    pub fn open_tile(&mut self, id: NoteId) -> Result<bool> {
        self.pending.drop_tile_open(id);
        let result = if self.groups.closed_of(id).is_some() {
            self.reopen_window(id)
        } else {
            self.modify(id, |note| replace(&mut note.tile_open, true))
        };
        if result.as_ref().is_err_and(is_busy) {
            self.pending.keep_tile_open(id, true);
        }
        result
    }

    fn reopen_window(&mut self, id: NoteId) -> Result<bool> {
        self.ensure_writable()?;
        let change = self.store.open_tile(id, None)?;
        let changed = self.adopt(change);
        for member in self.tile_members(id).to_vec() {
            self.pending.drop_tile_open(member);
        }
        Ok(changed)
    }

    /// Marks the tiles of `ids` as closed. They leave the windows they share with
    /// others, and a window without others is remembered for [`Self::open_tile`]. While the
    /// store is busy that is kept like there.
    pub fn close_tiles(&mut self, ids: &[NoteId]) -> Result<bool> {
        for id in ids {
            self.pending.drop_tile_open(*id);
        }
        let is_open = |id: &NoteId| {
            self.groups.of(*id).is_some() || self.note(*id).is_some_and(|note| note.tile_open)
        };
        let open: Vec<_> = ids.iter().copied().filter(is_open).collect();
        if open.is_empty() {
            return Ok(false);
        }
        let result = self
            .ensure_writable()
            .and_then(|()| self.store.close_tiles(&open));
        match result {
            Ok(change) => Ok(self.adopt(change)),
            Err(error) => {
                // Nothing shows them any more all the same.
                self.groups.close(&open);
                if is_busy(&error) {
                    for id in open {
                        self.pending.keep_tile_open(id, false);
                    }
                }
                Err(error)
            }
        }
    }

    /// The window that the tile of `id` shares with others, if it does.
    pub fn tile_group(&self, id: NoteId) -> Option<&TileGroup> {
        self.groups.of(id)
    }

    /// All notes in the window of the tile of `id`, in their order; just that one if it
    /// has a window to itself, and none if it does not exist.
    pub fn tile_members(&self, id: NoteId) -> &[NoteId] {
        match self.groups.of(id) {
            Some(group) => group.members(),
            None => self
                .note(id)
                .map_or(&[], |note| std::slice::from_ref(&note.id)),
        }
    }

    /// The note that is in front in the window of the tile of `id`.
    pub fn front_of(&self, id: NoteId) -> NoteId {
        self.groups.of(id).map_or(id, TileGroup::front)
    }

    /// Shows the note in front in the window it shares with others.
    ///
    /// The user does that all the time, so it does not wait for the disk. It is stored by
    /// [`Self::save_fronts`].
    pub fn bring_to_front(&mut self, id: NoteId) -> bool {
        match self.groups.of_mut(id) {
            Some(group) if group.front() != id => {
                group.active_member = Some(id);
                true
            }
            _ => false,
        }
    }

    /// Stores which notes are in front, for when their windows open the next time.
    pub fn save_fronts(&mut self) -> Result<()> {
        if self.groups.is_empty() {
            return Ok(());
        }
        self.ensure_writable()?;
        self.store.update_tile_groups(|stored| {
            *stored = self.with_fronts(std::mem::take(stored));
            Ok::<_, CoreError>(())
        })?;
        Ok(())
    }

    /// `groups` as just read from disk, with the notes in front that are there now.
    fn with_fronts(&self, mut groups: TileGroups) -> TileGroups {
        for shown in self.groups.iter() {
            if shown.active_member.is_some()
                && let Some(group) = groups.get_mut(shown.id)
            {
                group.keep_front_of(shown);
            }
        }
        groups
    }

    /// Puts the tiles of `guests` into the window of `host`; see
    /// [`FsNoteStore::join_tiles`].
    pub fn join_tiles(
        &mut self,
        host: NoteId,
        guests: &[NoteId],
        layout: Option<GroupLayout>,
        side: Side,
    ) -> Result<bool> {
        let notes: Vec<_> = guests.iter().copied().chain([host]).collect();
        self.rearrange(host, &notes, |library| {
            library.ensure_writable()?;
            let change = library.store.join_tiles(host, guests, layout, side)?;
            Ok(library.adopt(change))
        })
    }

    /// Gives the tile of `id` a window of its own again; see
    /// [`FsNoteStore::detach_tile`].
    pub fn detach_tile(&mut self, id: NoteId, place: Option<NoteGeometry>) -> Result<bool> {
        let place = place.map(NoteGeometry::sanitized);
        let mut others = self.tile_members(id).iter().filter(|other| **other != id);
        let anchor = others.next().copied().unwrap_or(id);
        self.rearrange(anchor, &[id], |library| {
            library.ensure_writable()?;
            let change = library.store.detach_tile(id, place)?;
            Ok(library.adopt(change))
        })
    }

    /// [`Self::update_group`] for how the notes share the window, and in which order. That can
    /// be taken back.
    pub fn rearrange_group(&mut self, id: NoteId, change: impl Fn(&mut TileGroup)) -> Result<bool> {
        self.rearrange(id, &[id], |library| library.update_group(id, change))
    }

    /// Lets `change` put the tiles of `notes` into other windows, and remembers which they
    /// had before. The one with `anchor` in it is the same all the time.
    fn rearrange(
        &mut self,
        anchor: NoteId,
        notes: &[NoteId],
        change: impl FnOnce(&mut Self) -> Result<bool>,
    ) -> Result<bool> {
        let from = self.tile_windows(notes);
        let changed = change(self)?;
        let notes: Vec<_> = from.notes().collect();
        let to = self.tile_windows(&notes);
        // Without a window at first, there is nowhere to go back to: this has opened one. And
        // more notes than before are in there if another program has just added some.
        let had_window = !from.closed().contains(&anchor);
        if from != to && had_window && to.notes().count() == notes.len() {
            self.tile_history
                .remember(TileStep::Windows { anchor, from, to });
        }
        Ok(changed)
    }

    /// The windows of `notes`, with everybody else who is in them.
    fn tile_windows(&self, notes: &[NoteId]) -> TileWindows {
        let mut all: Vec<NoteId> = Vec::new();
        for member in notes.iter().flat_map(|note| self.tile_members(*note)) {
            if !all.contains(member) {
                all.push(*member);
            }
        }
        TileWindows::of(all.iter().filter_map(|id| self.note(*id)), &self.groups)
    }

    /// Remembers that the user has brought the window of the tile of `id` from one place to
    /// another, for [`Self::step_tiles`].
    pub fn remember_tile_place(&mut self, id: NoteId, from: TilePlace, to: TilePlace) {
        self.tile_history.remember(TileStep::Place {
            unit: self.tile_unit(id),
            notes: self.tile_members(id).to_vec(),
            from,
            to,
        });
    }

    /// The same for `tiles` that were put next to the one of `source`.
    pub fn remember_gathering(&mut self, source: NoteId, mut tiles: Vec<GatheredTile>) {
        tiles.retain(GatheredTile::is_moved);
        if !tiles.is_empty() {
            self.tile_history
                .remember(TileStep::Gathering { source, tiles });
        }
    }

    /// The same for the links between two notes, which were like `before`.
    pub fn remember_tile_links(&mut self, before: StoredLinks) {
        if let Some(step) = self.links_since(before) {
            self.tile_history.remember(TileStep::Links(step));
        }
    }

    fn tile_unit(&self, id: NoteId) -> TileUnit {
        let group = self.groups.of(id);
        group.map_or(TileUnit::Note(id), |group| TileUnit::Group(group.id))
    }

    /// Takes back what the user has done last to the window of the tile of `id`, or does it
    /// again. Returns what that was, unless there is nothing.
    ///
    /// Windows are not known here. If one has to go to another place, or to open or close for
    /// that, it is up to the caller.
    pub fn step_tiles(&mut self, id: NoteId, step: HistoryStep) -> Result<Option<TileStep>> {
        self.ensure_writable()?;
        let unit = self.tile_unit(id);
        let notes = self.tile_members(id).to_vec();
        while let Some(next) = self.tile_history.take(step, unit, &notes) {
            match self.take_tile_step(&next) {
                Ok(Some(taken)) => {
                    let back = taken.clone().reversed();
                    self.tile_history.put(step.reversed(), back);
                    return Ok(Some(taken));
                }
                // Somebody has closed one of the tiles since then, for example.
                Ok(None) => {}
                Err(error) => {
                    self.tile_history.put(step, next);
                    return Err(error);
                }
            }
        }
        Ok(None)
    }

    /// Returns what was still possible of `step`, or `None` if that is nothing.
    fn take_tile_step(&mut self, step: &TileStep) -> Result<Option<TileStep>> {
        let is_possible = match step {
            TileStep::Place { .. } => true,
            TileStep::Windows { anchor, from, to } => {
                let change = self.store.restore_tile_windows(from, to, *anchor)?;
                let is_possible = change.is_some();
                if let Some(change) = change {
                    self.adopt(change);
                }
                is_possible
            }
            TileStep::Links(links) => {
                let is_possible = self.relink(links)?;
                if let Some(open) = self.open_board.as_mut().filter(|_| is_possible) {
                    open.accept_links(links.clone());
                }
                is_possible
            }
            TileStep::Gathering { source, tiles } => {
                // Each of them counts for itself.
                let tiles = tiles.iter().copied();
                let left: Vec<_> = tiles.filter(|tile| self.is_as_gathered(tile)).collect();
                return Ok((!left.is_empty()).then_some(TileStep::Gathering {
                    source: *source,
                    tiles: left,
                }));
            }
        };
        Ok(is_possible.then(|| step.clone()))
    }

    /// Whether nobody has opened or closed the window of `tile` since then, nor put it
    /// together with another one.
    fn is_as_gathered(&self, tile: &GatheredTile) -> bool {
        let Some(note) = self.note(tile.note) else {
            return false;
        };
        match tile.from {
            TileStand::Closed { .. } => !note.tile_open,
            TileStand::At(_) => note.tile_open && self.tile_unit(note.id) == tile.unit,
        }
    }

    fn adopt(&mut self, change: TileChange) -> bool {
        self.groups = self.with_fronts(change.groups);
        for note in change.notes {
            self.cache_stored(note);
        }
        change.changed
    }

    /// Changes the window that the tile of `id` shares with others. `Ok(false)` if it has
    /// one to itself.
    pub fn update_group(&mut self, id: NoteId, change: impl Fn(&mut TileGroup)) -> Result<bool> {
        let Some(group) = self.groups.of(id) else {
            return Ok(false);
        };
        let (group_id, mut preview) = (group.id, group.clone());
        change(&mut preview);
        if preview == *group {
            return Ok(false);
        }
        self.ensure_writable()?;
        let (groups, ()) = self.store.update_tile_groups(|stored| {
            *stored = self.with_fronts(std::mem::take(stored));
            if let Some(group) = stored.get_mut(group_id) {
                change(group);
            }
            Ok::<_, CoreError>(())
        })?;
        self.groups = groups;
        Ok(true)
    }

    /// Rolls the window of the note's tile up, or down again.
    pub fn set_shaded(&mut self, id: NoteId, shaded: bool) -> Result<bool> {
        if self.groups.of(id).is_some() {
            return self.update_group(id, |group| group.shaded = shaded);
        }
        self.modify(id, |note| replace(&mut note.shaded, shaded))
    }

    /// Moves the window of the note's tile to another layer: kind and always-on-top flag
    /// together, so that is one write.
    pub fn set_layer(&mut self, id: NoteId, kind: NoteKind, on_top: bool) -> Result<bool> {
        if self.groups.of(id).is_some() {
            return self.update_group(id, |group| {
                group.kind = kind;
                group.always_on_top = on_top;
            });
        }
        self.modify(id, |note| {
            let kind_changed = replace(&mut note.kind, kind);
            replace(&mut note.always_on_top, on_top) | kind_changed
        })
    }

    /// Stores where the window of the note's tile is (sanitized, so it always
    /// round-trips as JSON).
    pub fn update_geometry(&mut self, id: NoteId, geometry: NoteGeometry) -> Result<bool> {
        let geometry = geometry.sanitized();
        if self.groups.of(id).is_some() {
            return self.update_group(id, |group| group.geometry = geometry);
        }
        self.modify(id, |note| replace(&mut note.geometry, geometry))
    }

    // ----- Boards ----------------------------------------------------------

    /// The board that is open.
    pub fn board(&self) -> Option<&Board> {
        self.open_board.as_ref().map(OpenBoard::board)
    }

    /// All boards, the one that was open last first.
    pub fn boards(&self) -> Result<Vec<Board>> {
        self.store.boards()
    }

    /// Opens a board: `id`, or else the one that was open last. If there is none at all,
    /// one with the name `first_name` is made.
    pub fn open_board(&mut self, id: Option<BoardId>, first_name: &str) -> Result<()> {
        let mut boards = self.store.boards()?;
        let last = (!boards.is_empty()).then_some(0);
        let place = id.and_then(|id| boards.iter().position(|board| board.id == id));
        let board = match place.or(last) {
            Some(place) => self.with_show_date(boards.swap_remove(place)),
            None => self.new_board(first_name)?,
        };
        self.open_board = Some(OpenBoard::new(board));
        Ok(())
    }

    pub fn close_board(&mut self) {
        self.open_board = None;
    }

    /// Makes a board and opens it.
    pub fn create_board(&mut self, name: &str) -> Result<()> {
        let board = self.new_board(name)?;
        self.open_board = Some(OpenBoard::new(board));
        Ok(())
    }

    fn new_board(&self, name: &str) -> Result<Board> {
        self.ensure_writable()?;
        let board = Board::new(name)?;
        self.store.create_board(&board)?;
        Ok(board)
    }

    /// Says that a board is shown now, by which it is the first one the next time. It can
    /// be shown all the same if that cannot be stored.
    fn with_show_date(&self, mut board: Board) -> Board {
        board.shown_at = Timestamp::now();
        let stored = self.ensure_writable().and_then(|()| {
            self.store.update_board(board.id, |stored| {
                stored.shown_at = board.shown_at;
                Ok::<_, CoreError>(())
            })
        });
        if let Err(error) = stored {
            tracing::debug!(%error, "did not store when a board was shown");
        }
        board
    }

    /// Lets `change` edit the open board. Returns what `change` returned, and whether that
    /// has changed anything.
    pub fn change_board<T>(
        &mut self,
        change: impl FnOnce(&mut Board) -> Result<T>,
    ) -> Result<(T, bool)> {
        self.ensure_writable()?;
        let open = self.open_board.as_mut().ok_or(NO_BOARD)?;
        let (stored, result) = self.store.update_board(open.board().id, change)?;
        Ok((result, open.accept(stored)))
    }

    /// Takes the last change to the open board back, or makes it again: to its layout, and to
    /// the links between its notes. `Ok(false)` if there is none.
    pub fn step_board(&mut self, step: HistoryStep) -> Result<bool> {
        self.ensure_writable()?;
        // Links are not only a matter of the board.
        let mut open = self.open_board.take().ok_or(NO_BOARD)?;
        let result = self.take_step(&mut open, step);
        self.open_board = Some(open);
        result
    }

    fn take_step(&mut self, open: &mut OpenBoard, step: HistoryStep) -> Result<bool> {
        while let Some(Step { layout, links }) = open.next(step).cloned() {
            let mut relinked = Vec::new();
            for link in links {
                if self.relink(&link)? {
                    relinked.push(link);
                }
            }
            if relinked.is_empty() && layout == open.board().layout() {
                // It was about links that are not what they were any more.
                open.skip(step);
                continue;
            }
            let (stored, ()) = self.store.update_board(open.board().id, |board| {
                board.restore_layout(layout);
                Ok::<_, CoreError>(())
            })?;
            open.accept_step(step, stored, relinked);
            return Ok(true);
        }
        Ok(false)
    }

    /// Whether [`Self::step_board`] would do anything.
    pub fn can_step_board(&self, step: HistoryStep) -> bool {
        let open = self.open_board.as_ref();
        open.is_some_and(|open| open.next(step).is_some())
    }

    /// How many changes have been made to the open board; see [`Self::join_board_steps`].
    pub fn board_steps(&self) -> usize {
        self.open_board.as_ref().map_or(0, OpenBoard::step_count)
    }

    /// Has everything be a single step for [`Self::step_board`] that was done to the open
    /// board since [`Self::board_steps`] was `count`.
    pub fn join_board_steps(&mut self, count: usize) {
        if let Some(open) = &mut self.open_board {
            open.join_steps(count);
        }
    }

    /// Stores what is in sight on the open board, for when it is opened again.
    pub fn save_camera(&mut self, camera: Camera) -> Result<()> {
        let open = self.open_board.as_mut().ok_or(NO_BOARD)?;
        open.look_at(camera);
        let id = open.board().id;
        self.ensure_writable()?;
        self.store.update_board(id, |board| {
            board.camera = Some(camera);
            Ok::<_, CoreError>(())
        })?;
        Ok(())
    }

    /// Removes the open board, but none of the notes on it.
    pub fn delete_board(&mut self, mode: DeleteMode) -> Result<()> {
        self.ensure_writable()?;
        let id = self.board().ok_or(NO_BOARD)?.id;
        self.store.delete_board(id, mode)?;
        self.open_board = None;
        Ok(())
    }

    /// Writes the open board for other programs; see [`FsNoteStore::export_board`].
    pub fn export_board(&self, into: &Path) -> Result<PathBuf> {
        let id = self.board().ok_or(NO_BOARD)?.id;
        self.store.export_board(id, into)
    }

    /// Makes a board of a JSON Canvas file and opens it; see
    /// [`FsNoteStore::import_canvas`].
    pub fn import_canvas(&mut self, path: &Path, category: &str) -> Result<ImportedBoard> {
        self.ensure_writable()?;
        let imported = self.store.import_canvas(path, category)?;
        self.open_board = Some(OpenBoard::new(imported.board.clone()));
        self.reload()?;
        Ok(imported)
    }

    /// The links between `notes`, every two of them once.
    pub fn links_between(&self, notes: &[NoteId]) -> Vec<LinkedPair> {
        self.links.between(notes)
    }

    /// Gives the link from `source` to `target` a label, or takes it away if that is
    /// blank. A link that is only in the text is stored with that.
    pub fn label_link(&mut self, source: NoteId, target: NoteId, label: &str) -> Result<bool> {
        self.require(target)?;
        // Says what is wrong before the store is asked: `modify` cannot.
        let mut preview = self.require(source)?.clone();
        preview.link_to(target, Some(label))?;
        self.change_link(source, target, |note| {
            note.link_to(target, Some(label)).unwrap_or(false)
        })
    }

    /// Follows changes that another program has made to the open board. It closes if it
    /// is gone.
    fn reload_board(&mut self) -> bool {
        let Some(open) = &mut self.open_board else {
            return false;
        };
        match self.store.board(open.board().id) {
            Ok(stored) => open.accept_elsewhere(stored),
            Err(CoreError::BoardNotFound(_)) => {
                self.open_board = None;
                true
            }
            Err(error) => {
                tracing::warn!(%error, "cannot read the open board; leaving it as it is");
                false
            }
        }
    }

    // ----- Tasks, deleting -------------------------------------------------

    /// Toggles the `task_index`-th task checkbox when the note on disk still
    /// matches `shown_body`; see [`toggle_task_checkbox`]. `Ok(false)` if the
    /// note changed elsewhere or has no such task.
    pub fn toggle_task(&mut self, id: NoteId, task_index: usize, shown_body: &str) -> Result<bool> {
        self.rewrite(id, |body| {
            let is_shown = body == shown_body;
            is_shown.then(|| toggle_task_checkbox(body, task_index))?
        })
    }

    /// Gives a note the text that `change` makes of the one it has. `Ok(false)` if that is
    /// none.
    pub fn rewrite(&mut self, id: NoteId, change: impl Fn(&str) -> Option<String>) -> Result<bool> {
        self.modify(id, |note| {
            let body = change(&note.body).filter(|body| *body != note.body);
            let has_changed = body.is_some();
            if let Some(body) = body {
                note.set_body(body);
            }
            has_changed
        })
    }

    /// [`Self::rewrite`] for a change that takes away more than a word: the version history
    /// has the text from right before it.
    pub fn cut(&mut self, id: NoteId, change: impl Fn(&str) -> Option<String>) -> Result<bool> {
        self.store.keep_next_version(id);
        self.rewrite(id, change)
    }

    /// Deletes all of `ids`, or none. Returns what [`Self::undelete_notes`] needs, without
    /// those that were gone already.
    pub fn delete_notes(&mut self, ids: &[NoteId], mode: DeleteMode) -> Result<Vec<DeletedNote>> {
        self.ensure_writable()?;
        let deleted = self.store.delete_reversibly(ids, mode)?;
        self.forget_notes(ids);
        Ok(deleted)
    }

    pub fn undelete_notes(&mut self, deleted: &[DeletedNote]) -> Result<()> {
        self.ensure_writable()?;
        let notes = self.store.undelete(deleted)?;
        self.notes
            .retain(|known| notes.iter().all(|note| note.id != known.id));
        for note in notes {
            self.insert_sorted(note);
        }
        self.refresh_digests();
        self.refresh_links();
        self.refresh_categories()
    }

    /// Permanently deletes a note nobody wrote anything in; `Ok(false)` if it
    /// has text or a title. The note on disk decides, not the cache, so text
    /// another process just added is never deleted.
    pub fn delete_note_if_blank(&mut self, id: NoteId) -> Result<bool> {
        if self.pending.has_body(id) || !self.require(id)?.is_blank() {
            return Ok(false);
        }
        self.ensure_writable()?;
        let deleted = self.store.delete_if(id, DeleteMode::Permanent, |stored| {
            if stored.is_blank() {
                Ok(())
            } else {
                Err(BlankDeleteError::HasContent)
            }
        });
        match deleted {
            Ok(()) => {
                self.forget_notes(&[id]);
                Ok(true)
            }
            Err(BlankDeleteError::HasContent) => Ok(false),
            Err(BlankDeleteError::Store(error)) => Err(error),
        }
    }

    // ----- Pending changes -----------------------------------------------

    /// Keeps `body`, which could not be saved, until [`Self::save_pending`]
    /// can write it or an editor takes it back. `false` if the note is gone:
    /// a deleted note is never brought back by leftover text.
    pub fn keep_unsaved_body(&mut self, id: NoteId, body: String) -> bool {
        let exists = self.note(id).is_some();
        if exists {
            self.pending.keep_body(id, body);
        }
        exists
    }

    /// Hands unsaved text to an editor that opens the note.
    pub fn take_unsaved_body(&mut self, id: NoteId) -> Option<String> {
        self.pending.take_body(id)
    }

    /// Whether a save would go ahead at once; see
    /// [`FsNoteStore::accepts_writes`].
    pub fn accepts_writes(&self) -> bool {
        !self.read_only && self.store.accepts_writes()
    }

    pub fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    /// Tries to write every pending change and reports whether the library
    /// changed. What fails again stays pending; what belongs to a deleted
    /// note is dropped.
    pub fn save_pending(&mut self) -> bool {
        let (bodies, tiles) = self.pending.drain();
        let mut changed = false;
        for (id, body) in bodies {
            match self.update_body(id, &body) {
                Ok(written) => changed |= written,
                Err(CoreError::NoteNotFound(_)) => {
                    tracing::warn!(%id, "dropping unsaved text of a deleted note");
                }
                Err(error) => {
                    tracing::debug!(%id, %error, "unsaved text still cannot be written");
                    self.pending.keep_body(id, body);
                }
            }
        }
        let (opened, closed): (Vec<_>, Vec<_>) = tiles.into_iter().partition(|(_, open)| *open);
        // Together, because that makes a window of theirs one to remember.
        let closed: Vec<_> = closed.into_iter().map(|(id, _)| id).collect();
        let mut results = vec![self.close_tiles(&closed)];
        results.extend(opened.into_iter().map(|(id, _)| self.open_tile(id)));
        for result in results {
            match result {
                Ok(written) => changed |= written,
                // Kept again if the store is still busy.
                Err(error) => tracing::debug!(%error, "tile state not saved"),
            }
        }
        changed
    }

    /// Takes over what `previous` could not save, for notes this library has
    /// too (moving the data folder copies them with their ids).
    pub fn adopt_pending(&mut self, previous: &mut Self) {
        let (bodies, tiles) = previous.pending.drain();
        for (id, body) in bodies {
            if !self.keep_unsaved_body(id, body) {
                tracing::warn!(%id, "dropping unsaved text of a note in another data folder");
            }
        }
        for (id, open) in tiles {
            if self.note(id).is_some() {
                self.pending.keep_tile_open(id, open);
            }
        }
    }

    // ----- Categories ----------------------------------------------------

    pub fn create_category(&mut self, name: &str) -> Result<CategoryName> {
        self.ensure_writable()?;
        let name = self.store.create_category(name)?;
        self.refresh_categories()?;
        Ok(name)
    }

    /// Renames a category and moves its notes along; returns how many moved.
    pub fn rename_category(&mut self, old: &str, new: &str) -> Result<usize> {
        self.ensure_writable()?;
        let new_name = CategoryName::new(new)?;
        let old = old.trim();
        let moved = self.store.rename_category(old, new_name.as_str())?;
        self.recategorize_cached(old, new_name.as_str());
        self.refresh_categories()?;
        Ok(moved)
    }

    /// Deletes a category; its notes become uncategorized.
    pub fn delete_category(&mut self, name: &str) -> Result<usize> {
        self.ensure_writable()?;
        let name = name.trim();
        let moved = self.store.delete_category(name)?;
        self.recategorize_cached(name, "");
        self.refresh_categories()?;
        Ok(moved)
    }

    // ----- Files ---------------------------------------------------------

    pub fn import_file(&mut self, path: &Path, category: &str) -> Result<Note> {
        self.ensure_writable()?;
        let note = self.store.import_file(path, category)?;
        if !note.category.is_empty() {
            self.refresh_categories()?;
        }
        self.insert_sorted(note.clone());
        self.refresh_digests();
        self.refresh_links();
        Ok(note)
    }

    pub fn export_markdown_file(&self, id: NoteId, dest: &Path) -> Result<()> {
        self.store.export_markdown_file(id, dest)
    }

    /// Stores image bytes; returns the Markdown-ready `images/<file>` path.
    pub fn save_image_bytes(&self, bytes: &[u8], ext: &str) -> Result<String> {
        self.ensure_writable()?;
        self.store.save_image_bytes(bytes, ext)
    }

    // ----- Internals -----------------------------------------------------

    fn ensure_writable(&self) -> Result<()> {
        if self.read_only {
            Err(CoreError::DataDirBusy)
        } else {
            Ok(())
        }
    }

    fn require(&self, id: NoteId) -> Result<&Note> {
        self.note(id).ok_or(CoreError::NoteNotFound(id))
    }

    fn forget_notes(&mut self, ids: &[NoteId]) {
        self.notes.retain(|note| !ids.contains(&note.id));
        for id in ids {
            self.pending.drop_note(*id);
            // As the store has done. The last one in the window has changed with that.
            if let Some(last) = self.groups.leave(*id)
                && !ids.contains(&last.note)
                && let Ok(note) = self.store.load(last.note)
            {
                self.cache_stored(note);
            }
        }
        self.refresh_digests();
        self.refresh_links();
    }

    /// Applies `change` to the note *as stored on disk*, under the store's
    /// exclusive lock ([`FsNoteStore::update_note`]), then caches the result.
    ///
    /// The cache may be stale: another process may have changed or deleted the
    /// note since the last reload. Saving the cached copy would revert those
    /// changes or resurrect the note; applying the field-level `change` to the
    /// stored note keeps them. `change` first runs on the cached copy so a
    /// no-op never touches the disk (and succeeds while read-only). It must
    /// not call back into the store: the store lock is not reentrant.
    ///
    /// A note deleted elsewhere is an error and stays cached: the caller
    /// answers with [`Self::reload`], which then sees the deletion as a change
    /// and can close the note's windows.
    fn modify(&mut self, id: NoteId, change: impl Fn(&mut Note) -> bool) -> Result<bool> {
        self.modify_each(&[id], change)
    }

    /// [`Self::modify`] for several notes, one after the other. If one of them cannot be
    /// changed, those before it are all the same.
    fn modify_each(&mut self, ids: &[NoteId], change: impl Fn(&mut Note) -> bool) -> Result<bool> {
        let mut has_changed = false;
        let result = ids.iter().try_for_each(|id| {
            has_changed |= self.modify_stored(*id, &change)?;
            Ok(())
        });
        if has_changed {
            self.refresh_digests();
            self.refresh_links();
        }
        result.map(|()| has_changed)
    }

    /// The part of [`Self::modify_each`] that is done for every note.
    fn modify_stored(&mut self, id: NoteId, change: impl Fn(&mut Note) -> bool) -> Result<bool> {
        let index = self
            .notes
            .iter()
            .position(|note| note.id == id)
            .ok_or(CoreError::NoteNotFound(id))?;
        let mut preview = self.notes[index].clone();
        if !change(&mut preview) {
            return Ok(false);
        }
        self.ensure_writable()?;
        let (stored, written) = self
            .store
            .update_note(id, |stored| Ok::<_, CoreError>(change(stored)))?;
        Ok(self.replace_cached(stored) || written)
    }

    /// Replaces the cached copy of a note with `stored`, as just read from or
    /// written to disk, and reports whether they differed.
    fn cache_stored(&mut self, stored: Note) -> bool {
        let changed = self.replace_cached(stored);
        if changed {
            self.refresh_digests();
            self.refresh_links();
        }
        changed
    }

    /// [`Self::cache_stored`] without what is worked out from all notes.
    fn replace_cached(&mut self, stored: Note) -> bool {
        let previous = self
            .notes
            .iter()
            .position(|note| note.id == stored.id)
            .map(|index| self.notes.remove(index));
        let changed = previous.as_ref() != Some(&stored);
        self.insert_sorted(stored);
        changed
    }

    fn insert_sorted(&mut self, note: Note) {
        let index = self
            .notes
            .partition_point(|existing| display_order(existing, &note).is_lt());
        self.notes.insert(index, note);
    }

    fn recategorize_cached(&mut self, from: &str, to: &str) {
        for note in &mut self.notes {
            if note.category == from {
                to.clone_into(&mut note.category);
            }
        }
        // Of several notes with the same title, one in the same category is meant.
        self.refresh_links();
    }

    fn refresh_categories(&mut self) -> Result<()> {
        self.categories = self.store.list_categories()?;
        Ok(())
    }

    /// Reads the notes that are new, or not the same as before.
    fn refresh_digests(&mut self) {
        let ids: HashSet<NoteId> = self.notes.iter().map(|note| note.id).collect();
        self.digests.retain(|id, _| ids.contains(id));
        for note in &self.notes {
            let known = self.digests.get(&note.id);
            if !known.is_some_and(|digest| digest.is_current(note)) {
                self.digests.insert(note.id, NoteDigest::of(note));
            }
        }
        let digests = self.notes.iter().filter_map(|note| self.digest(note.id));
        let tags = count_tags(digests.map(|digest| &*digest.tags));
        self.tags = tags.into_iter().map(|(tag, _)| tag).collect();
    }

    fn refresh_links(&mut self) {
        self.links.update(&self.notes);
    }
}

/// The answer to a change to the open board while there is none. No window offers that.
const NO_BOARD: CoreError = CoreError::InvalidBoard("no board is open");

/// Whether the store may take the same change a little later.
fn is_busy(error: &CoreError) -> bool {
    matches!(error, CoreError::DataDirBusy | CoreError::DataDirLocked(_))
}

/// Why [`NoteLibrary::delete_note_if_blank`] left the note alone.
enum BlankDeleteError {
    HasContent,
    Store(CoreError),
}

impl From<CoreError> for BlankDeleteError {
    fn from(error: CoreError) -> Self {
        Self::Store(error)
    }
}

/// `""` for blank input, else the validated, trimmed name.
fn normalized_category(raw: &str) -> Result<String> {
    if raw.trim().is_empty() {
        Ok(String::new())
    } else {
        CategoryName::new(raw).map(CategoryName::into_string)
    }
}

/// Assigns `value` and reports whether that changed anything.
fn replace<T: PartialEq>(slot: &mut T, value: T) -> bool {
    if *slot == value {
        false
    } else {
        *slot = value;
        true
    }
}

#[cfg(test)]
mod tests {
    use std::assert_matches;

    use floret_core::boards::{Area, Card};

    use super::*;

    fn library() -> (tempfile::TempDir, NoteLibrary) {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = FsNoteStore::open(dir.path().join("data")).expect("open store");
        (dir, NoteLibrary::load(store).expect("load"))
    }

    fn reloaded(library: &NoteLibrary) -> NoteLibrary {
        let store = FsNoteStore::open(library.store().data_dir()).expect("reopen");
        NoteLibrary::load(store).expect("reload")
    }

    #[test]
    fn created_notes_persist_and_sort_newest_first() {
        let (_dir, mut library) = library();
        let first = library
            .create_note("# First", "", NoteColor::Blue)
            .expect("create");
        let second = library
            .create_note("# Second", "Work", NoteColor::Pink)
            .expect("create");

        let ids: Vec<_> = library.notes().iter().map(|n| n.id).collect();
        assert_eq!(ids, vec![second.id, first.id]);
        assert_eq!(library.categories()[0].as_str(), "Work");

        let disk = reloaded(&library);
        assert_eq!(disk.notes(), library.notes());
        assert_eq!(
            disk.note(second.id).expect("on disk").color,
            NoteColor::Pink
        );
    }

    #[test]
    fn read_only_library_refuses_every_write_and_leaves_disk_alone() {
        let (dir, mut library) = library();
        let note = library
            .create_note("- [ ] task", "Work", NoteColor::Yellow)
            .expect("create");
        let src = dir.path().join("import.md");
        std::fs::write(&src, "imported").expect("write");

        library.set_read_only(true);
        let busy = |result: Result<()>| assert_matches!(result, Err(CoreError::DataDirBusy));
        busy(library.create_note("x", "", NoteColor::Blue).map(drop));
        busy(library.update_body(note.id, "changed").map(drop));
        busy(library.update_title(note.id, Some("T")).map(drop));
        busy(library.color_notes(&[note.id], NoteColor::Pink).map(drop));
        busy(library.file_notes(&[note.id], "Home").map(drop));
        busy(library.pin_notes(&[note.id], true).map(drop));
        busy(library.open_tile(note.id).map(drop));
        busy(
            library
                .join_tiles(note.id, &[], None, Side::After)
                .map(drop),
        );
        busy(library.detach_tile(note.id, None).map(drop));
        busy(library.set_shaded(note.id, true).map(drop));
        busy(library.set_layer(note.id, NoteKind::Tile, false).map(drop));
        busy(library.toggle_task(note.id, 0, "- [ ] task").map(drop));
        busy(
            library
                .delete_notes(&[note.id], DeleteMode::Permanent)
                .map(drop),
        );
        busy(library.create_category("New").map(drop));
        busy(library.rename_category("Work", "Job").map(drop));
        busy(library.delete_category("Work").map(drop));
        busy(library.import_file(&src, "").map(drop));
        busy(library.save_image_bytes(b"png", "png").map(drop));
        // No-op changes and reads keep working.
        assert!(!library.update_body(note.id, "- [ ] task").expect("no-op"));
        let dest = dir.path().join("export.md");
        library
            .export_markdown_file(note.id, &dest)
            .expect("export");

        let disk = reloaded(&library);
        assert_eq!(
            disk.notes(),
            std::slice::from_ref(&note),
            "nothing changed on disk"
        );
        assert_eq!(disk.categories().len(), 1);

        library.set_read_only(false);
        assert!(
            library
                .update_body(note.id, "changed")
                .expect("writable again")
        );
    }

    fn card(note: NoteId, x: f32) -> Card {
        let area = Area::new(x, 0., 200., 100.);
        Card { note, area, .. }
    }

    #[test]
    fn the_board_that_was_open_last_opens_again() {
        let (_dir, mut library) = library();
        assert!(library.board().is_none());
        library.open_board(None, "Board").expect("the first one");
        let first = library.board().expect("open").id;
        assert_eq!(library.board().expect("open").name(), "Board");
        library.create_board("Trip").expect("another one");
        let trip = library.board().expect("open").id;
        assert_ne!(trip, first);

        library.close_board();
        library.open_board(None, "Board").expect("open");
        assert_eq!(library.board().expect("open").id, trip);
        library.open_board(Some(first), "Board").expect("open");
        library.open_board(None, "Board").expect("open");
        assert_eq!(library.board().expect("open").id, first);
        assert_eq!(library.boards().expect("list").len(), 2, "none was made");

        library
            .delete_board(DeleteMode::Permanent)
            .expect("deleted");
        assert!(library.board().is_none());
        library.open_board(Some(first), "Board").expect("open");
        assert_eq!(library.board().expect("open").id, trip, "the one left");
    }

    #[test]
    fn changes_to_a_board_are_stored_and_can_be_taken_back() {
        let (_dir, mut library) = library();
        let note = library
            .create_note("a", "", NoteColor::Yellow)
            .expect("create");
        library.open_board(None, "Board").expect("open");
        let ((), changed) = library
            .change_board(|board| board.add_cards([card(note.id, 0.)]))
            .expect("change");
        assert!(changed);
        let stored = |library: &NoteLibrary| {
            let id = library.board().expect("open").id;
            library.store().board(id).expect("stored").cards().len()
        };
        assert_eq!(stored(&library), 1);

        assert!(library.can_step_board(HistoryStep::Undo));
        assert!(library.step_board(HistoryStep::Undo).expect("undo"));
        assert_eq!(stored(&library), 0);
        assert!(!library.step_board(HistoryStep::Undo).expect("no more"));
        assert!(library.step_board(HistoryStep::Redo).expect("redo"));
        assert_eq!(stored(&library), 1);

        let camera = Camera {
            zoom: 0.5,
            ..Camera::default()
        };
        library.save_camera(camera).expect("save");
        library.close_board();
        library.open_board(None, "Board").expect("open");
        assert_eq!(library.board().expect("open").camera, Some(camera));

        library.set_read_only(true);
        let busy = |result: Result<()>| assert_matches!(result, Err(CoreError::DataDirBusy));
        busy(library.change_board(|_| Ok(())).map(drop));
        busy(library.step_board(HistoryStep::Undo).map(drop));
        busy(library.create_board("Another").map(drop));
        busy(library.delete_board(DeleteMode::Permanent).map(drop));
        library.open_board(None, "Board").expect("only to look at");
    }

    #[test]
    fn links_on_a_board_can_be_taken_back() {
        let (_dir, mut library) = library();
        let [a, b, c] = ["a", "b", "c"].map(|body| {
            let note = library.create_note(body, "", NoteColor::Yellow);
            note.expect("create").id
        });
        library.open_board(None, "Board").expect("open");
        let cards = |board: &mut Board| board.add_cards([card(a, 0.), card(b, 300.)]);
        library.change_board(cards).expect("change");
        let label = |library: &NoteLibrary| {
            let note = library.note(a).expect("a note");
            note.link_with(b).map(|link| link.label.clone())
        };
        let undo = |library: &mut NoteLibrary| library.step_board(HistoryStep::Undo);

        library.link_notes(a, b).expect("link");
        library.label_link(a, b, "next").expect("label");
        library.unlink_notes(a, b).expect("unlink");
        assert_eq!(label(&library), None);
        assert!(undo(&mut library).expect("undo"));
        assert_eq!(label(&library), Some(Some("next".to_owned())));
        assert!(undo(&mut library).expect("undo"));
        assert_eq!(label(&library), Some(None));
        assert!(library.step_board(HistoryStep::Redo).expect("redo"));
        assert_eq!(label(&library), Some(Some("next".to_owned())));
        let on_disk = reloaded(&library);
        assert_eq!(label(&on_disk), label(&library));

        // Something that the board does not show is no step of it.
        let steps = library.board_steps();
        library.link_notes(a, c).expect("link");
        assert_eq!(library.board_steps(), steps);

        // Somebody else has changed the link since, and only the cards are left to go back.
        let other = FsNoteStore::open(library.store().data_dir()).expect("open");
        other
            .update_note(a, |note| note.link_to(b, Some("then")))
            .expect("elsewhere");
        library.reload().expect("reload");
        assert!(undo(&mut library).expect("undo"));
        assert_eq!(label(&library), Some(Some("then".to_owned())));
        assert!(library.board().expect("open").cards().is_empty());
        assert!(!undo(&mut library).expect("nothing left"));
    }

    #[test]
    fn an_open_board_follows_other_programs() {
        let (_dir, mut library) = library();
        let note = library
            .create_note("a", "", NoteColor::Yellow)
            .expect("create");
        library.open_board(None, "Board").expect("open");
        let id = library.board().expect("open").id;
        let other = FsNoteStore::open(library.store().data_dir()).expect("open");
        assert!(!library.reload().expect("reload"), "nothing new");

        let add = |board: &mut Board| board.add_cards([card(note.id, 0.)]);
        other
            .update_board::<_, CoreError>(id, add)
            .expect("elsewhere");
        assert!(library.reload().expect("reload"));
        assert_eq!(library.board().expect("open").cards().len(), 1);

        other
            .delete_board(id, DeleteMode::Permanent)
            .expect("elsewhere");
        assert!(library.reload().expect("reload"));
        assert!(library.board().is_none());
    }

    #[test]
    fn links_have_labels() {
        let (_dir, mut library) = library();
        let [a, b] = ["a", "b"].map(|body| {
            let note = library.create_note(body, "", NoteColor::Yellow);
            note.expect("create").id
        });
        library.link_notes(a, b).expect("link");
        let label = |library: &NoteLibrary| {
            let links = library.links_between(&[a, b]);
            assert_eq!((links.len(), links[0].from, links[0].to), (1, a, b));
            links[0].label.clone()
        };
        assert_eq!(label(&library), None);
        assert!(library.label_link(a, b, " next ").expect("label"));
        assert_eq!(label(&library).as_deref(), Some("next"));
        assert!(!library.label_link(a, b, "next").expect("the same"));
        let too_long = library.label_link(a, b, &"x".repeat(33));
        assert_matches!(too_long, Err(CoreError::InvalidLink(_)));
        assert!(library.label_link(a, b, "").expect("no label"));
        assert_eq!(label(&library), None);
    }

    #[test]
    fn body_edits_are_written_through_and_resort() {
        let (_dir, mut library) = library();
        let older = library
            .create_note("old", "", NoteColor::Yellow)
            .expect("create");
        let newer = library
            .create_note("new", "", NoteColor::Yellow)
            .expect("create");
        assert_eq!(library.notes()[0].id, newer.id);

        assert!(
            library
                .update_body(older.id, "old, edited")
                .expect("update")
        );
        assert_eq!(library.notes()[0].id, older.id, "edited note moves to top");
        assert!(
            !library.update_body(older.id, "old, edited").expect("noop"),
            "unchanged bodies are not rewritten"
        );
        assert_eq!(
            reloaded(&library).note(older.id).expect("on disk").body,
            "old, edited"
        );
    }

    #[test]
    fn pinning_and_metadata_do_not_touch_updated_at() {
        let (_dir, mut library) = library();
        let a = library
            .create_note("a", "", NoteColor::Yellow)
            .expect("create");
        let b = library
            .create_note("b", "", NoteColor::Yellow)
            .expect("create");
        let stamp = library.note(a.id).expect("a").updated_at;

        assert!(library.pin_notes(&[a.id], true).expect("pin"));
        assert_eq!(library.notes()[0].id, a.id, "pinned notes come first");
        let green = library.color_notes(&[a.id], NoteColor::Green);
        assert!(green.expect("color"));
        assert!(library.open_tile(a.id).expect("tile"));
        assert!(library.set_shaded(a.id, true).expect("shade"));
        assert_eq!(library.note(a.id).expect("a").updated_at, stamp);
        assert!(library.pin_notes(&[a.id], false).expect("unpin"));
        assert_eq!(library.notes()[0].id, b.id);
    }

    #[test]
    fn title_override_is_trimmed_and_blank_clears_it() {
        let (_dir, mut library) = library();
        let note = library
            .create_note("# Derived", "", NoteColor::Yellow)
            .expect("create");
        assert!(
            library
                .update_title(note.id, Some("  Custom "))
                .expect("set")
        );
        assert_eq!(
            library
                .note(note.id)
                .expect("note")
                .title_override
                .as_deref(),
            Some("Custom")
        );
        assert!(library.update_title(note.id, Some("   ")).expect("clear"));
        assert_eq!(library.note(note.id).expect("note").title_override, None);
        assert!(!library.update_title(note.id, None).expect("noop"));
    }

    #[test]
    fn toggling_tasks_flips_the_checkbox() {
        let (_dir, mut library) = library();
        let note = library
            .create_note("- [ ] one\n- [x] two\n", "", NoteColor::Yellow)
            .expect("create");
        assert!(
            library
                .toggle_task(note.id, 0, "- [ ] one\n- [x] two\n")
                .expect("toggle")
        );
        assert!(
            library
                .toggle_task(note.id, 1, "- [x] one\n- [x] two\n")
                .expect("toggle")
        );
        assert_eq!(
            library.note(note.id).expect("note").body,
            "- [x] one\n- [ ] two\n"
        );
        assert!(
            !library
                .toggle_task(note.id, 7, "- [x] one\n- [ ] two\n")
                .expect("no such task")
        );
    }

    #[test]
    fn metadata_changes_merge_onto_edits_made_elsewhere() {
        let (_dir, mut library) = library();
        let note = library
            .create_note("# Before", "", NoteColor::Yellow)
            .expect("create");

        // Another process (e.g. `floret-cli`) edits the body on disk.
        let other_store = FsNoteStore::open(library.store().data_dir()).expect("open other");
        other_store
            .update_note::<CoreError>(note.id, |stored| {
                stored.set_body("# Updated by CLI");
                Ok(true)
            })
            .expect("cli edit");

        // The GUI still has a stale cache and updates only geometry.
        let moved = NoteGeometry {
            x: 120.0,
            y: 80.0,
            width: 320.0,
            height: 240.0,
        };
        assert!(library.update_geometry(note.id, moved).expect("geometry"));

        let cached = library.note(note.id).expect("cached");
        assert_eq!(cached.body, "# Updated by CLI");
        assert_eq!(cached.geometry, moved);

        let disk = other_store.load(note.id).expect("disk");
        assert_eq!(disk.body, "# Updated by CLI");
        assert_eq!(disk.geometry, moved);
    }

    #[test]
    fn a_note_deleted_elsewhere_is_not_resurrected() {
        let (_dir, mut library) = library();
        let note = library
            .create_note("# Ephemeral", "", NoteColor::Yellow)
            .expect("create");

        let other_store = FsNoteStore::open(library.store().data_dir()).expect("open other");
        other_store
            .delete(note.id, DeleteMode::Permanent)
            .expect("cli delete");

        assert_matches!(
            library.color_notes(&[note.id], NoteColor::Blue),
            Err(CoreError::NoteNotFound(id)) if id == note.id
        );
        assert!(
            !other_store.note_path(note.id).exists(),
            "never resurrected on disk"
        );
        // The state layer reloads on this error and must learn that something
        // changed, or the note's tile and editor would stay open.
        assert!(
            library.reload().expect("reload"),
            "the deletion is a change"
        );
        assert!(library.note(note.id).is_none());
    }

    #[test]
    fn text_that_cannot_be_saved_is_kept_and_written_later() {
        let (_dir, mut library) = library();
        let note = library
            .create_note("before", "", NoteColor::Yellow)
            .expect("create");

        library.set_read_only(true);
        let refused = library.update_body(note.id, "typed");
        assert_matches!(refused, Err(CoreError::DataDirBusy));
        assert!(library.keep_unsaved_body(note.id, "typed".to_owned()));
        assert!(!library.save_pending(), "still read-only");
        assert!(library.has_pending(), "a failed attempt keeps the text");

        library.set_read_only(false);
        assert!(library.save_pending());
        assert!(!library.has_pending());
        assert_eq!(
            reloaded(&library).note(note.id).expect("note").body,
            "typed"
        );
    }

    #[test]
    fn an_editor_takes_unsaved_text_back() {
        let (_dir, mut library) = library();
        let note = library
            .create_note("before", "", NoteColor::Yellow)
            .expect("create");
        assert!(library.keep_unsaved_body(note.id, "typed".to_owned()));
        assert_eq!(library.take_unsaved_body(note.id).as_deref(), Some("typed"));
        assert!(!library.has_pending(), "the editor owns it now");
        assert_eq!(library.take_unsaved_body(note.id), None);
    }

    #[test]
    fn unsaved_text_never_resurrects_a_deleted_note() {
        let (_dir, mut library) = library();
        let mut create = || {
            library
                .create_note("before", "", NoteColor::Yellow)
                .expect("create")
                .id
        };
        let (here, elsewhere) = (create(), create());
        assert!(library.keep_unsaved_body(here, "typed".to_owned()));
        assert!(library.keep_unsaved_body(elsewhere, "typed".to_owned()));

        library
            .delete_notes(&[here], DeleteMode::Permanent)
            .expect("delete");
        assert!(!library.keep_unsaved_body(here, "typed".to_owned()));

        let other_store = FsNoteStore::open(library.store().data_dir()).expect("open other");
        other_store
            .delete(elsewhere, DeleteMode::Permanent)
            .expect("cli delete");
        assert!(!library.save_pending());
        assert!(!library.has_pending());
        assert!(reloaded(&library).notes().is_empty());
    }

    #[test]
    fn pending_changes_follow_the_notes_into_a_moved_library() {
        let (dir, mut library) = library();
        let note = library
            .create_note("before", "", NoteColor::Yellow)
            .expect("create");
        library.open_tile(note.id).expect("open");
        let target = dir.path().join("moved");
        floret_core::storage::migrate_data_dir(library.store().data_dir(), &target)
            .expect("migrate");
        let added_after_the_copy = library
            .create_note("not copied", "", NoteColor::Yellow)
            .expect("create");

        library.set_read_only(true);
        assert!(library.keep_unsaved_body(note.id, "typed".to_owned()));
        assert!(library.keep_unsaved_body(added_after_the_copy.id, "lost".to_owned()));
        assert_matches!(library.close_tiles(&[note.id]), Err(CoreError::DataDirBusy));

        let store = FsNoteStore::open(&target).expect("open target");
        let mut moved = NoteLibrary::load(store).expect("load target");
        moved.adopt_pending(&mut library);
        assert!(!library.has_pending());
        assert!(moved.save_pending());
        let stored = reloaded(&moved).note(note.id).expect("note").clone();
        assert_eq!(stored.body, "typed");
        assert!(!stored.tile_open, "closed while the folder was moving");
        assert_eq!(moved.notes().len(), 1);
    }

    #[test]
    fn the_latest_tile_state_wins() {
        let (_dir, mut library) = library();
        let note = library
            .create_note("x", "", NoteColor::Yellow)
            .expect("create");
        library.set_read_only(true);
        assert_matches!(library.open_tile(note.id), Err(CoreError::DataDirBusy));
        assert!(library.has_pending());
        // Closed again before the store became writable: nothing to write.
        assert!(!library.close_tiles(&[note.id]).expect("no-op"));
        assert!(!library.has_pending());
    }

    /// A library with three notes in one window.
    fn library_with_a_group() -> (tempfile::TempDir, NoteLibrary, [NoteId; 3]) {
        let (dir, mut library) = library();
        let ids = ["a", "b", "c"].map(|body| {
            let note = library.create_note(body, "", NoteColor::Yellow);
            note.expect("create").id
        });
        let joined = library.join_tiles(ids[0], &ids[1..], None, Side::After);
        assert!(joined.expect("join"));
        (dir, library, ids)
    }

    #[test]
    fn tiles_that_share_a_window_are_cached_as_stored() {
        let (_dir, mut library, [a, b, c]) = library_with_a_group();
        let as_stored = |library: &NoteLibrary| {
            let disk = reloaded(library);
            assert_eq!(library.notes(), disk.notes());
            assert_eq!(library.groups, disk.groups);
        };
        as_stored(&library);
        assert_eq!(library.tile_members(b), [a, b, c]);

        assert!(library.detach_tile(a, None).expect("detach"));
        as_stored(&library);
        assert_eq!(library.tile_members(a), [a]);
        assert_eq!(library.tile_members(b), [b, c]);
        assert!(!library.detach_tile(a, None).expect("nothing to do"));

        library
            .delete_notes(&[b], DeleteMode::Permanent)
            .expect("delete");
        as_stored(&library);
        assert_eq!(library.tile_members(b), []);
        assert_eq!(library.tile_members(c), [c]);
        assert!(library.tile_group(c).is_none());

        assert!(library.close_tiles(&[a, c]).expect("close"));
        as_stored(&library);
        assert!(!library.close_tiles(&[a, c]).expect("closed already"));
    }

    #[test]
    fn tiles_find_the_way_back_into_and_out_of_a_window() {
        use HistoryStep::{Redo, Undo};

        let (_dir, mut library, [a, b, c]) = library_with_a_group();
        let company = |library: &NoteLibrary| [a, b, c].map(|id| library.tile_members(id).to_vec());
        let together = company(&library);
        let geometry = library.tile_group(a).expect("a group").geometry;
        let own = library.note(b).expect("note").geometry;
        let place = NoteGeometry { x: 900., ..own };
        assert!(library.detach_tile(b, Some(place)).expect("detach"));
        assert!(library.detach_tile(c, None).expect("detach"));
        let alone = company(&library);
        assert_eq!(alone, [vec![a], vec![b], vec![c]]);

        // Whoever left first can only come back once the others are there again.
        assert!(library.step_tiles(c, Undo).expect("undo").is_some());
        assert_eq!(company(&library), [vec![a, c], vec![b], vec![a, c]]);
        assert!(library.step_tiles(b, Undo).expect("undo").is_some());
        assert_eq!(company(&library), together);
        assert_eq!(library.tile_group(b).expect("a group").geometry, geometry);
        assert_eq!(reloaded(&library).groups, library.groups);

        assert!(library.step_tiles(a, Redo).expect("redo").is_some());
        assert_eq!(library.note(b).expect("note").geometry, place);
        assert!(library.step_tiles(a, Redo).expect("redo").is_some());
        assert_eq!(company(&library), alone);
        assert_eq!(library.step_tiles(a, Redo).expect("no more"), None);
        assert!(library.step_tiles(a, Undo).expect("undo").is_some());

        let tabs = |group: &mut TileGroup| group.set_layout(GroupLayout::Tabs);
        library.step_tiles(b, Undo).expect("undo");
        assert!(library.rearrange_group(a, tabs).expect("arrange"));
        assert!(!library.rearrange_group(a, tabs).expect("the same"));
        library.step_tiles(a, Undo).expect("undo");
        let layout = library.tile_group(a).expect("a group").layout();
        assert_eq!(layout, GroupLayout::Stack);

        // That they were all closed before is no reason to close the window.
        assert_eq!(library.step_tiles(c, Undo).expect("no more"), None);
        assert_eq!(company(&library), together);
    }

    #[test]
    fn a_step_that_has_become_impossible_is_left_out() {
        let (_dir, mut library, [a, b, c]) = library_with_a_group();
        let place = |left: f64| TilePlace {
            corner: Some((left, 0.)),
            width: 300.,
            height: 200.,
            shaded: false,
        };
        library.remember_tile_place(b, place(0.), place(50.));
        library.detach_tile(c, None).expect("detach");
        library.close_tiles(&[c]).expect("close");
        // It cannot be taken back into the window any more, but that was moved, too.
        let step = library.step_tiles(a, HistoryStep::Undo).expect("undo");
        assert_matches!(step, Some(TileStep::Place { to, .. }) if to == place(0.));

        // What cannot be stored right now is not lost.
        library.detach_tile(b, None).expect("detach");
        library.set_read_only(true);
        let step = library.step_tiles(a, HistoryStep::Undo);
        assert_matches!(step, Err(CoreError::DataDirBusy));
        library.set_read_only(false);
        let step = library.step_tiles(a, HistoryStep::Undo).expect("undo");
        assert_matches!(step, Some(TileStep::Windows { .. }));
        assert_eq!(library.tile_members(b), [a, b]);
    }

    #[test]
    fn links_made_in_a_tile_can_be_taken_back_there() {
        use HistoryStep::{Redo, Undo};

        let (_dir, mut library) = library();
        let [a, b, c] = ["a", "b", "c"].map(|body| {
            let note = library.create_note(body, "", NoteColor::Yellow);
            note.expect("create").id
        });
        let is_linked = |library: &NoteLibrary| {
            let on_disk = reloaded(library);
            assert_eq!(library.notes(), on_disk.notes());
            library.note(a).expect("the note").is_linked_to(b)
        };
        let before = library.stored_links([a, b]).expect("the notes");
        library.link_notes(a, b).expect("link");
        library.remember_tile_links(before);
        for (note, step, expected) in [(b, Undo, false), (a, Redo, true)] {
            let taken = library.step_tiles(note, step).expect("a step");
            assert_matches!(taken, Some(TileStep::Links(_)));
            assert_eq!(is_linked(&library), expected);
        }

        // It has a label now, and nobody has said that they want to lose that.
        library.label_link(a, b, "next").expect("label");
        assert_eq!(library.step_tiles(a, Undo).expect("nothing"), None);
        assert!(is_linked(&library));
        // One that was made somewhere else is no step.
        library.link_notes(a, c).expect("link");
        assert_eq!(library.step_tiles(a, Undo).expect("nothing"), None);
        assert!(library.note(a).expect("the note").is_linked_to(c));
    }

    #[test]
    fn a_link_that_goes_with_a_step_of_a_tile_comes_back_on_the_board() {
        let (_dir, mut library, [a, b, _]) = library_with_a_group();
        library.open_board(None, "Board").expect("open");
        let cards = |board: &mut Board| board.add_cards([card(a, 0.), card(b, 300.)]);
        library.change_board(cards).expect("change");
        let before = library.stored_links([a, b]).expect("the notes");
        library.link_notes(a, b).expect("link");
        library.remember_tile_links(before);
        let is_linked = |library: &NoteLibrary| library.links_between(&[a, b]).len() == 1;

        library.step_tiles(a, HistoryStep::Undo).expect("undo");
        assert!(!is_linked(&library));
        assert!(library.step_board(HistoryStep::Undo).expect("undo"));
        assert!(is_linked(&library));
    }

    #[test]
    fn only_tiles_that_are_still_there_go_back_to_where_they_were() {
        let (_dir, mut library, [a, b, c]) = library_with_a_group();
        library.detach_tile(b, None).expect("detach");
        library.detach_tile(c, None).expect("detach");
        let gathered = |note, from| GatheredTile {
            note,
            unit: TileUnit::Note(note),
            from,
            to: TileStand::At(Some((400., 0.))),
        };
        let before = TileStand::At(Some((0., 0.)));
        let tiles = [gathered(b, before), gathered(c, before)];
        let step = |library: &mut NoteLibrary, step: HistoryStep| match library
            .step_tiles(a, step)
            .expect("a step")
        {
            Some(TileStep::Gathering { tiles, .. }) => {
                tiles.iter().map(|tile| (tile.note, tile.to)).collect()
            }
            _ => Vec::new(),
        };
        library.remember_gathering(a, tiles.to_vec());
        assert_eq!(
            step(&mut library, HistoryStep::Undo),
            [(b, before), (c, before)]
        );
        // One of them is closed when the others go there again.
        library.close_tiles(&[c]).expect("close");
        assert_eq!(step(&mut library, HistoryStep::Redo), [(b, tiles[0].to)]);

        // One that is closed before is not closed again, nor is one opened that is open.
        let shut = TileStand::Closed { x: 5., y: 6. };
        library.remember_gathering(a, vec![gathered(b, shut), gathered(c, shut)]);
        assert_eq!(step(&mut library, HistoryStep::Undo), [(b, shut)]);
        assert_eq!(step(&mut library, HistoryStep::Redo), []);

        // Into the window that it was put next to.
        library.remember_gathering(a, tiles.to_vec());
        library
            .join_tiles(a, &[b], None, Side::After)
            .expect("join");
        let taken = library.step_tiles(c, HistoryStep::Undo).expect("undo");
        assert_eq!(taken, None, "closed, and the other one is in the window");
    }

    #[test]
    fn the_state_of_a_shared_window_is_not_that_of_a_note() {
        let (_dir, mut library, [a, b, _]) = library_with_a_group();
        let before = library.note(b).expect("note").clone();
        let geometry = NoteGeometry {
            x: 5.,
            ..before.geometry
        };
        assert!(library.set_shaded(b, true).expect("shade"));
        assert!(!library.set_shaded(a, true).expect("the same window"));
        assert!(library.set_layer(b, NoteKind::Tile, false).expect("layer"));
        assert!(library.update_geometry(b, geometry).expect("move"));

        assert_eq!(library.note(b), Some(&before));
        let disk = reloaded(&library);
        let group = disk.tile_group(a).expect("a group");
        assert!(group.shaded);
        assert_eq!((group.kind, group.geometry), (NoteKind::Tile, geometry));
    }

    #[test]
    fn the_note_in_front_is_stored_later() {
        let (_dir, mut library, [a, b, c]) = library_with_a_group();
        assert!(library.bring_to_front(b));
        assert!(!library.bring_to_front(b));
        assert_eq!(reloaded(&library).front_of(a), a);
        // What is on disk is older, so it does not count.
        assert!(!library.reload().expect("reload"));
        assert_eq!(library.front_of(a), b);
        library.save_fronts().expect("save");
        assert_eq!(reloaded(&library).front_of(a), b);

        // Along with any other change of the window, too.
        library.bring_to_front(c);
        library.set_shaded(a, true).expect("shade");
        assert_eq!(reloaded(&library).front_of(a), c);
        // One that has left is not in front of the others.
        library.detach_tile(c, None).expect("detach");
        assert_eq!([a, b, c].map(|id| library.front_of(id)), [b, b, c]);

        // It works while nothing can be written.
        library.set_read_only(true);
        assert!(library.bring_to_front(a));
        assert!(library.save_fronts().is_err());
        assert_eq!(library.front_of(b), a);
    }

    #[test]
    fn a_tile_closed_while_the_store_is_busy_leaves_its_window() {
        let (_dir, mut library, [a, b, c]) = library_with_a_group();
        library.set_read_only(true);
        assert_matches!(library.close_tiles(&[b]), Err(CoreError::DataDirBusy));
        assert_eq!(library.tile_members(a), [a, c]);
        assert_eq!(reloaded(&library).tile_members(a), [a, b, c]);

        library.set_read_only(false);
        assert!(library.save_pending());
        assert_eq!(reloaded(&library).tile_members(a), [a, c]);
        assert_eq!(library.tile_members(a), [a, c]);
    }

    #[test]
    fn a_window_that_was_closed_comes_back_as_it_was() {
        for is_busy in [false, true] {
            let (_dir, mut library, ids @ [a, b, _]) = library_with_a_group();
            library.set_layer(a, NoteKind::Tile, false).expect("layer");
            let mut window = library.tile_group(a).expect("the window").clone();
            window.active_member = Some(b);

            library.set_read_only(is_busy);
            assert_eq!(library.close_tiles(&ids).is_err(), is_busy);
            assert_eq!(library.tile_members(a), [a]);
            library.set_read_only(false);
            assert_eq!(library.save_pending(), is_busy);
            assert!(reloaded(&library).tile_group(a).is_none());

            assert!(library.open_tile(b).expect("open"));
            assert_eq!(library.tile_group(a), Some(&window));
            assert_eq!(library.groups, reloaded(&library).groups);
            assert_eq!(library.notes(), reloaded(&library).notes());
        }
    }

    #[test]
    fn a_window_can_open_again_before_that_it_closed_is_stored() {
        let (_dir, mut library, ids @ [a, b, _]) = library_with_a_group();
        library.set_read_only(true);
        assert_matches!(library.close_tiles(&ids), Err(CoreError::DataDirBusy));
        library.set_read_only(false);
        library.open_tile(b).expect("open");
        assert_eq!(library.tile_members(a), ids);
        assert!(!library.has_pending());
        assert_eq!(reloaded(&library).tile_members(a), ids);
    }

    #[test]
    fn only_blank_notes_are_discarded() {
        let (_dir, mut library) = library();
        let mut create = |body: &str| {
            library
                .create_note(body, "", NoteColor::Yellow)
                .expect("create")
                .id
        };
        let blank = create(" \n");
        let written = create("text");
        let titled = create("");
        let edited_elsewhere = create("");
        let unsaved = create("");
        library
            .update_title(titled, Some("Title"))
            .expect("set title");
        let other_store = FsNoteStore::open(library.store().data_dir()).expect("open other");
        other_store
            .update_note::<CoreError>(edited_elsewhere, |stored| {
                stored.set_body("from the CLI");
                Ok(true)
            })
            .expect("cli edit");
        assert!(library.keep_unsaved_body(unsaved, "typed".to_owned()));

        assert!(library.delete_note_if_blank(blank).expect("blank"));
        assert!(library.note(blank).is_none());
        for kept in [written, titled, edited_elsewhere, unsaved] {
            assert!(!library.delete_note_if_blank(kept).expect("kept"));
            other_store.load(kept).expect("still there");
        }
    }

    #[test]
    fn task_toggle_refuses_a_body_changed_elsewhere() {
        let (_dir, mut library) = library();
        let initial = "- [ ] first\n- [ ] second\n";
        let note = library
            .create_note(initial, "", NoteColor::Yellow)
            .expect("create");

        let other_store = FsNoteStore::open(library.store().data_dir()).expect("open other");
        other_store
            .update_note::<CoreError>(note.id, |stored| {
                stored.set_body("- [ ] inserted\n- [ ] first\n- [ ] second\n");
                Ok(true)
            })
            .expect("cli edit");

        // The task index was for `initial`, not the inserted list on disk:
        // the toggle must not flip the wrong checkbox, and the cache catches up.
        assert!(
            library
                .toggle_task(note.id, 0, initial)
                .expect("stale click returns updated cache state")
        );
        let expected = "- [ ] inserted\n- [ ] first\n- [ ] second\n";
        assert_eq!(other_store.load(note.id).expect("disk").body, expected);
        assert_eq!(library.note(note.id).expect("cache").body, expected);
    }

    #[test]
    fn invalid_category_is_rejected_without_touching_the_cache() {
        let (_dir, mut library) = library();
        let note = library
            .create_note("x", "", NoteColor::Yellow)
            .expect("create");
        assert_matches!(
            library.file_notes(&[note.id], "a/b"),
            Err(CoreError::InvalidCategory(_))
        );
        assert!(library.note(note.id).expect("note").is_uncategorized());
        assert_matches!(
            library.create_note("y", "../x", NoteColor::Yellow),
            Err(CoreError::InvalidCategory(_))
        );
    }

    #[test]
    fn category_lifecycle_moves_notes() {
        let (_dir, mut library) = library();
        library.create_category("Ideas").expect("create");
        let note = library
            .create_note("x", "Ideas", NoteColor::Yellow)
            .expect("create");

        assert_eq!(
            library.rename_category("Ideas", "Plans").expect("rename"),
            1
        );
        assert_eq!(library.note(note.id).expect("note").category, "Plans");
        assert_eq!(
            library
                .categories()
                .iter()
                .map(CategoryName::as_str)
                .collect::<Vec<_>>(),
            vec!["Plans"]
        );

        assert_eq!(library.delete_category("Plans").expect("delete"), 1);
        assert!(library.note(note.id).expect("note").is_uncategorized());
        assert!(library.categories().is_empty());
        assert_eq!(reloaded(&library).notes(), library.notes());
    }

    #[test]
    fn search_respects_filters_and_order() {
        let (_dir, mut library) = library();
        let work = library
            .create_note("quarterly report", "Work", NoteColor::Yellow)
            .expect("create");
        let home = library
            .create_note("quarterly taxes", "", NoteColor::Yellow)
            .expect("create");

        let in_work = CategoryFilter::Named("Work".into());
        let search = |query: &str, filter| library.search(query, filter).ids;
        assert_eq!(
            search("quarterly", &CategoryFilter::All),
            [home.id, work.id]
        );
        assert_eq!(search("", &CategoryFilter::Uncategorized), [home.id]);
        assert_eq!(search("REPORT", &in_work), [work.id]);
        assert_eq!(in_work.category_for_new_note(), "Work");
        assert_eq!(CategoryFilter::Uncategorized.category_for_new_note(), "");

        // Elsewhere there are as many as the same search would find there.
        let found = library.search("report", &CategoryFilter::Uncategorized);
        assert!(found.ids.is_empty());
        assert_eq!(found.count_in(&CategoryFilter::All), 1);
        assert_eq!(found.count_in(&in_work), 1);
        assert_eq!(found.count_in(&CategoryFilter::Uncategorized), 0);
    }

    #[test]
    fn structured_search_and_tag_counts_track_mutations() {
        let (_dir, mut library) = library();
        let rust_open = library
            .create_note(
                "# Sprint #rust #work\n\n- [ ] finish parser",
                "Work",
                NoteColor::Blue,
            )
            .expect("create");
        let rust_done = library
            .create_note(
                "---\ntags: [Rust, alpha]\n---\n\n- [x] shipped",
                "",
                NoteColor::Gray,
            )
            .expect("create");
        library.pin_notes(&[rust_open.id], true).expect("pin");

        assert_eq!(library.tags(), ["rust", "alpha", "work"]);
        let search = |query: &str| library.search(query, &CategoryFilter::All);
        assert_eq!(search("#rust -color:gray").ids, [rust_open.id]);
        assert_eq!(search("is:pinned has:open").ids, [rust_open.id]);
        assert_eq!(search("has:done -#work").ids, [rust_done.id]);

        let with_tags = |query: &str| {
            let found = search(query);
            ["Rust", "alpha", "work"].map(|tag| found.count_with_tag(tag))
        };
        assert_eq!(with_tags(""), [2, 1, 1]);
        assert_eq!(with_tags("#work"), [1, 0, 1]);

        library
            .update_body(rust_done.id, "updated #beta")
            .expect("update");
        assert_eq!(library.tags(), ["beta", "rust", "work"]);

        library
            .delete_notes(&[rust_open.id], DeleteMode::Permanent)
            .expect("delete");
        assert_eq!(library.tags(), ["beta"]);
    }

    #[test]
    fn import_export_and_delete() {
        let (dir, mut library) = library();
        let source = dir.path().join("Groceries.md");
        std::fs::write(&source, "- milk\n").expect("write");

        let note = library.import_file(&source, "").expect("import");
        assert_eq!(library.notes()[0].id, note.id);

        let dest = dir.path().join("out").join("export.md");
        library
            .export_markdown_file(note.id, &dest)
            .expect("export");
        assert_eq!(std::fs::read_to_string(&dest).expect("read"), "- milk\n");

        let deleted = library
            .delete_notes(&[note.id], DeleteMode::Permanent)
            .expect("delete");
        assert!(library.note(note.id).is_none());
        assert_matches!(
            library.update_body(note.id, "x"),
            Err(CoreError::NoteNotFound(_))
        );

        library.undelete_notes(&deleted).expect("undelete");
        assert_eq!(library.note(note.id), Some(&note));
        assert_eq!(
            library.digest(note.id).map(|digest| &*digest.tags),
            Some(&[][..])
        );
    }

    #[test]
    fn geometry_is_sanitized_before_saving() {
        let (_dir, mut library) = library();
        let note = library
            .create_note("x", "", NoteColor::Yellow)
            .expect("create");
        let broken = NoteGeometry {
            x: f32::NAN,
            y: 10.0,
            width: -1.0,
            height: 200.0,
        };
        assert!(library.update_geometry(note.id, broken).expect("save"));
        let stored = reloaded(&library).note(note.id).expect("note").geometry;
        assert_eq!(stored, broken.sanitized());
    }

    #[test]
    fn tile_state_round_trips_through_the_store() {
        let (_dir, mut library) = library();
        let note = library
            .create_note("x", "", NoteColor::Yellow)
            .expect("create");
        let geometry = NoteGeometry {
            x: -40.0,
            y: 12.5,
            width: 260.0,
            height: 180.0,
        };
        assert!(library.open_tile(note.id).expect("open"));
        assert!(library.set_shaded(note.id, true).expect("shade"));
        assert!(
            !library.set_shaded(note.id, true).expect("unchanged"),
            "an unchanged shade flag is not a write"
        );
        assert!(
            library
                .update_geometry(note.id, geometry)
                .expect("geometry")
        );
        assert!(
            library
                .set_layer(note.id, NoteKind::Tile, false)
                .expect("layer")
        );
        assert!(
            !library
                .set_layer(note.id, NoteKind::Tile, false)
                .expect("unchanged"),
            "an unchanged layer is not a write"
        );

        let disk = reloaded(&library);
        let stored = disk.note(note.id).expect("note");
        assert!(stored.tile_open);
        assert!(stored.shaded);
        assert_eq!(stored.geometry, geometry);
        assert_eq!(stored.kind, NoteKind::Tile);
        assert!(!stored.always_on_top);

        assert!(
            library
                .set_layer(note.id, NoteKind::Sticky, true)
                .expect("on top")
        );
        let stored = reloaded(&library).note(note.id).expect("note").clone();
        assert_eq!(
            (stored.kind, stored.always_on_top),
            (NoteKind::Sticky, true)
        );
    }

    #[test]
    fn reload_keeps_a_note_that_is_only_unreadable() {
        let (_dir, mut library) = library();
        let note = library
            .create_note("# Local #tag", "", NoteColor::Yellow)
            .expect("create");
        let path = library.store().note_path(note.id);

        // Another program saved it as UTF-16.
        std::fs::write(&path, b"\xff\xfeb\0a\0d\0").expect("write");
        assert!(!library.reload().expect("reload"));
        assert_eq!(library.note(note.id), Some(&note), "as last seen");
        assert!(
            library.update_body(note.id, "typed here").is_err(),
            "an undecodable file is never overwritten"
        );

        // A deleted one does go away.
        std::fs::remove_file(&path).expect("delete");
        assert!(library.reload().expect("reload"));
        assert_eq!(library.note(note.id), None);
    }

    #[test]
    fn reload_reports_whether_anything_changed_on_disk() {
        let (_dir, mut library) = library();
        let note = library
            .create_note("# Local", "", NoteColor::Yellow)
            .expect("create");
        assert!(
            !library.reload().expect("reload after self-write"),
            "self-writes leave disk identical to cache"
        );

        let other = FsNoteStore::open(library.store().data_dir()).expect("open other");
        other
            .update_note::<CoreError>(note.id, |stored| {
                stored.set_body("# Edited externally");
                Ok(true)
            })
            .expect("external edit");

        assert!(
            library.reload().expect("reload after external edit"),
            "external change is detected"
        );
        assert_eq!(
            library.note(note.id).expect("note").body,
            "# Edited externally"
        );
        assert!(
            !library.reload().expect("second reload"),
            "subsequent reload with no further changes is a no-op"
        );
    }
}
