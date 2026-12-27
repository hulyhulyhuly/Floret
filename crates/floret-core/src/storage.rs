//! Persistence primitives: directory layout, crash-safe writes and the
//! [`NoteStore`] contract implemented by concrete backends.
//!
//! [`FsNoteStore`] is the production backend; its on-disk layout under the
//! data directory is:
//!
//! ```text
//! notes/<uuid>.md     Markdown body only, readable by any editor
//! meta/<uuid>.json    metadata sidecar (color, geometry, category, …)
//! images/<uuid>.<ext> pasted or imported images
//! history/<uuid>.jsonl earlier versions of the note's text
//! categories.json     category names, so empty categories persist
//! tile_groups.json    which tiles share a window
//! boards/<uuid>.json  where the cards of notes are on a board
//! deleted/<title>/    a note on its way to the trash of the system, or back from there
//! .seeded             marker: the first-run welcome note was handled
//! .floret.lock        cross-process advisory lock; never holds data
//! .floret-moved       marker: the library moved elsewhere (see below)
//! ```
//!
//! A folder holding [`MOVED_MARKER_FILE_NAME`] was left behind by
//! [`migrate_data_dir`]: every [`FsNoteStore`] operation on it fails with
//! [`CoreError::DataDirMoved`], so a process that opened the store before the
//! move (e.g. `floret-cli`) can never write into the abandoned copy.

mod app_dirs;
mod boards;
mod deleted;
mod export;
mod fs_store;
mod history;
mod migrate;
mod relocate;
mod seen;
mod tile_groups;

use std::collections::BTreeMap;
use std::io::{ErrorKind, Write as _};
use std::path::{Path, PathBuf};
use std::sync::nonpoison::RwLock;

use serde::de::DeserializeOwned;
use serde::{Deserialize as _, Deserializer, Serialize};
use serde_json::Value;

pub use self::app_dirs::{AppDirs, OWN_FOLDER_NAME};
pub use self::boards::ImportedBoard;
pub use self::deleted::DeletedNote;
pub use self::fs_store::{
    FsNoteStore, NoteListing, TileChange, UnreadableNote, WriterHold, is_safe_image_file_name,
    read_bounded,
};
pub use self::history::NoteVersion;
pub use self::migrate::migrate_data_dir;
pub use self::relocate::{
    CopiedAppDirs, clear_left_app_dirs, delete_app_dirs, finish_move, move_app_dirs,
};
use crate::error::{CoreError, Result};
use crate::model::{Note, NoteId};

/// Directory of note bodies, relative to the data directory.
pub const NOTES_DIR_NAME: &str = "notes";
/// Directory of metadata sidecars, relative to the data directory.
pub const META_DIR_NAME: &str = "meta";
/// Directory of note images, relative to the data directory. Notes refer to
/// images as `images/<file>`, relative to the data directory.
pub const IMAGES_DIR_NAME: &str = "images";
/// Directory of earlier note versions, relative to the data directory.
pub const HISTORY_DIR_NAME: &str = "history";
/// Directory of boards, relative to the data directory; see [`crate::boards`].
pub const BOARDS_DIR_NAME: &str = "boards";
/// Where a note is for the moment in which the trash of the system takes it, and where
/// that puts it back to, relative to the data directory. Usually not there.
pub const DELETED_DIR_NAME: &str = "deleted";
/// Category list, relative to the data directory.
pub const CATEGORIES_FILE_NAME: &str = "categories.json";
/// Which tiles share a window, relative to the data directory; see [`crate::groups`].
pub const TILE_GROUPS_FILE_NAME: &str = "tile_groups.json";
/// First-run marker, relative to the data directory.
pub const SEEDED_MARKER_FILE_NAME: &str = ".seeded";
/// Cross-process advisory lock file, relative to the data directory. It is
/// empty and never part of the library: migration neither copies it nor
/// counts it as data.
pub const LOCK_FILE_NAME: &str = ".floret.lock";
/// Marker left in a data directory whose library moved elsewhere, relative
/// to that directory; it holds the new location. Like the lock file it is
/// never part of the library: migration neither copies it nor counts it as
/// data, and removes it from a target that still has one.
pub const MOVED_MARKER_FILE_NAME: &str = ".floret-moved";
/// Environment variable that relocates every app folder (config, notes,
/// images) under one root; see [`AppDirs::resolve`].
pub const HOME_ENV: &str = "FLORET_HOME";
/// Image file extensions accepted for storage (lowercase).
pub const IMAGE_EXTENSIONS: [&str; 6] = ["png", "jpg", "jpeg", "webp", "gif", "svg"];
/// Largest image Floret stores or previews, in bytes. Far above any real
/// screenshot or photo, low enough that a stray paste or a hostile
/// reference cannot exhaust memory.
pub const MAX_IMAGE_BYTES: u64 = 50 * 1024 * 1024;
/// Largest Markdown/text file [`FsNoteStore::import_file`] reads.
pub const MAX_IMPORT_BYTES: u64 = 16 * 1024 * 1024;

/// Prefix and suffix of the temp files [`write_atomic`] creates; anything
/// matching both is an in-flight or crashed write, never user data.
pub(crate) const TEMP_FILE_PREFIX: &str = ".floret-";
pub(crate) const TEMP_FILE_SUFFIX: &str = ".tmp";

/// How a deletion should treat the underlying file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DeleteMode {
    /// Move to the OS trash / recycle bin so the user can recover it.
    #[default]
    Trash,
    Permanent,
}

/// Storage backend contract. Implementations must be safe to share across
/// the UI thread and background save tasks.
pub trait NoteStore: Send + Sync {
    /// All notes, ordered by id (i.e. creation time).
    fn list(&self) -> Result<Vec<Note>>;
    fn load(&self, id: NoteId) -> Result<Note>;
    /// Inserts or replaces the note with the same id.
    fn save(&self, note: &Note) -> Result<()>;
    fn delete(&self, id: NoteId, mode: DeleteMode) -> Result<()>;

    /// Notes matching `query` in `category`, in sidebar order; see
    /// [`crate::model::search_notes`] for the exact semantics. UIs that
    /// already hold the note list should call that function directly.
    fn search(&self, query: &str, category: Option<&str>) -> Result<Vec<Note>> {
        Ok(crate::model::search_notes(self.list()?, query, category))
    }
}

/// Volatile store for tests and previews. `DeleteMode` is irrelevant here.
#[derive(Debug, Default)]
pub struct InMemoryNoteStore {
    notes: RwLock<BTreeMap<NoteId, Note>>,
}

impl NoteStore for InMemoryNoteStore {
    fn list(&self) -> Result<Vec<Note>> {
        Ok(self.notes.read().values().cloned().collect())
    }

    fn load(&self, id: NoteId) -> Result<Note> {
        self.notes
            .read()
            .get(&id)
            .cloned()
            .ok_or(CoreError::NoteNotFound(id))
    }

    fn save(&self, note: &Note) -> Result<()> {
        self.notes.write().insert(note.id, note.clone());
        Ok(())
    }

    fn delete(&self, id: NoteId, _mode: DeleteMode) -> Result<()> {
        self.notes
            .write()
            .remove(&id)
            .map(drop)
            .ok_or(CoreError::NoteNotFound(id))
    }
}

/// `bytes` without the UTF-8 byte-order mark some editors add, which a JSON
/// parser rejects.
pub(crate) fn strip_bom(bytes: &[u8]) -> &[u8] {
    bytes.trim_prefix("\u{feff}".as_bytes())
}

/// Reads the items of a list one by one, so that one that makes no sense, written by
/// hand or by a newer version, does not cost the others.
pub(crate) fn deserialize_leniently<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    let items = Vec::<Value>::deserialize(deserializer)?;
    let items = items.into_iter().filter_map(|item| {
        serde_json::from_value(item)
            .inspect_err(|error| {
                let kind = std::any::type_name::<T>();
                tracing::warn!(%error, kind, "ignoring an item that makes no sense");
            })
            .ok()
    });
    Ok(items.collect())
}

/// `value` as JSON to replace a file that now holds `existing`, with the fields
/// in there that this version of Floret does not know.
///
/// Several versions can share a library: a synced folder, an older
/// `floret-cli`, a downgrade. Each of them rewrites whole files, so an older one
/// would otherwise delete what a newer one stored in them.
///
/// `T` has to serialize every field, empty ones too: one it leaves out looks
/// unknown, and its old value would come back.
pub(crate) fn json_keeping_unknown_fields<T: Serialize>(
    value: &T,
    existing: Option<&[u8]>,
) -> serde_json::Result<Vec<u8>> {
    let mut json = serde_json::to_value(value)?;
    let adopted = existing
        .and_then(|bytes| serde_json::from_slice(strip_bom(bytes)).ok())
        .is_some_and(|existing| adopt_unknown_fields(&mut json, existing));
    if adopted {
        serde_json::to_vec_pretty(&json)
    } else {
        // Keeps the fields in their usual order, which a `Value` does not.
        serde_json::to_vec_pretty(value)
    }
}

/// Adds the fields only `source` has to `target`, in nested objects too.
/// Returns whether there were any.
fn adopt_unknown_fields(target: &mut Value, source: Value) -> bool {
    let (Value::Object(target), Value::Object(source)) = (target, source) else {
        return false;
    };
    let mut adopted = false;
    for (name, value) in source {
        if let Some(known) = target.get_mut(&name) {
            adopted |= adopt_unknown_fields(known, value);
        } else {
            target.insert(name, value);
            adopted = true;
        }
    }
    adopted
}

/// Keeps `bytes`, the content of a JSON file that makes no sense (say, a hand edit that
/// lost a brace), at `aside` before the file is written anew, so the user can still
/// recover it. Best effort: writing the file matters more.
pub(crate) fn set_aside_corrupt(aside: &Path, bytes: &[u8]) {
    match write_atomic(aside, bytes) {
        Ok(()) => {
            tracing::warn!(path = %aside.display(), "kept a copy of an unreadable file");
        }
        Err(error) => {
            tracing::warn!(path = %aside.display(), %error, "could not keep an unreadable file");
        }
    }
}

/// Most characters in the name of an exported file. With the ending and a number, that
/// stays below what file systems allow, also where each one takes several bytes.
const MAX_FILE_STEM_CHARS: usize = 80;

/// The name of a file for something called `title`, without an ending: characters that
/// Windows forbids, such as path separators, are replaced.
pub fn file_stem_for(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => ' ',
            c => c,
        })
        .take(MAX_FILE_STEM_CHARS)
        .collect();
    let stem = cleaned.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if stem.is_empty() {
        "note".to_owned()
    } else if fs_store::is_windows_reserved_name(stem) {
        format!("{stem}_")
    } else {
        stem.to_owned()
    }
}

/// How many folders of the same name [`create_folder`] makes, one next to the other.
const MAX_SAME_NAMES: usize = 1_000;

/// Makes a folder in `into` that is named `name`, or `name 2` if there is one already.
fn create_folder(into: &Path, name: &str) -> Result<PathBuf> {
    std::fs::create_dir_all(into).map_err(|e| CoreError::io(into, e))?;
    let mut last = None;
    for number in 1..=MAX_SAME_NAMES {
        let folder = into.join(numbered(name, number));
        match std::fs::create_dir(&folder) {
            Ok(()) => return Ok(folder),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => last = Some((folder, e)),
            Err(e) => return Err(CoreError::io(&folder, e)),
        }
    }
    let (folder, error) = last.unwrap_or_else(|| (into.to_owned(), ErrorKind::Other.into()));
    Err(CoreError::io(folder, error))
}

fn numbered(name: &str, number: usize) -> String {
    match number {
        1 => name.to_owned(),
        _ => format!("{name} {number}"),
    }
}

/// Writes `bytes` to `path` atomically: readers observe either the old or the
/// new content, never a torn file, even if the process dies mid-write.
///
/// The temp file lives in the destination directory so the final rename never
/// crosses filesystems. On Unix the directory is synced after the rename, so
/// the new directory entry (not just the file contents) survives a power
/// loss; Windows offers no portable way to sync a directory.
///
/// A new file is private to the user on Unix (mode `0600`, as notes should
/// be); replacing a file keeps the permissions it had, so a shared library
/// or an export over a public file stays readable to the same people.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(dir).map_err(|e| CoreError::io(dir, e))?;

    let mut tmp = tempfile::Builder::new()
        .prefix(TEMP_FILE_PREFIX)
        .suffix(TEMP_FILE_SUFFIX)
        .tempfile_in(dir)
        .map_err(|e| CoreError::io(dir, e))?;
    tmp.write_all(bytes)
        .map_err(|e| CoreError::io(tmp.path(), e))?;
    #[cfg(unix)]
    if let Ok(existing) = std::fs::metadata(path)
        && let Err(error) = tmp.as_file().set_permissions(existing.permissions())
    {
        tracing::debug!(path = %path.display(), %error, "could not keep file permissions");
    }
    tmp.as_file()
        .sync_all()
        .map_err(|e| CoreError::io(tmp.path(), e))?;
    tmp.persist(path)
        .map_err(|e| CoreError::io(path, e.error))?;
    sync_dir(dir);
    Ok(())
}

/// Flushes a directory's entries to disk (Unix only; a no-op elsewhere).
///
/// Best effort: the data itself is already durable and renamed into place,
/// and some filesystems (network mounts, FUSE) refuse to sync directories,
/// so a failure is logged rather than turned into a failed save.
fn sync_dir(dir: &Path) {
    #[cfg(unix)]
    {
        if let Err(error) = std::fs::File::open(dir).and_then(|handle| handle.sync_all()) {
            tracing::debug!(dir = %dir.display(), %error, "could not sync directory");
        }
    }
    #[cfg(not(unix))]
    let _ = dir;
}

/// Removes a file according to `mode`.
pub fn remove_file(path: &Path, mode: DeleteMode) -> Result<()> {
    tracing::debug!(path = %path.display(), ?mode, "removing file");
    match mode {
        DeleteMode::Trash => move_to_trash(&[path.to_owned()]),
        DeleteMode::Permanent => std::fs::remove_file(path).map_err(|e| CoreError::io(path, e)),
    }
}

/// Moves files and folders to the trash of the system.
fn move_to_trash(paths: &[PathBuf]) -> Result<()> {
    let Some(first) = paths.first() else {
        return Ok(());
    };
    trash::delete_all(paths).map_err(|source| CoreError::Trash {
        path: first.clone(),
        source,
    })
}

/// Where the library in `data_dir` has gone, if it was moved; see
/// [`MOVED_MARKER_FILE_NAME`].
fn moved_to(data_dir: &Path) -> Result<Option<PathBuf>> {
    let marker = data_dir.join(MOVED_MARKER_FILE_NAME);
    match std::fs::read_to_string(&marker) {
        Ok(target) => Ok(Some(PathBuf::from(target.trim_end()))),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(CoreError::io(&marker, e)),
    }
}

/// Whether two paths lead to the same folder, however they are written.
pub fn is_same_folder(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// Whether `name` is a temp file left by [`write_atomic`].
pub(crate) fn is_temp_file_name(name: &str) -> bool {
    name.starts_with(TEMP_FILE_PREFIX) && name.ends_with(TEMP_FILE_SUFFIX)
}

#[cfg(test)]
mod tests {
    use std::assert_matches;

    use serde_json::json;

    use super::*;

    #[test]
    fn unknown_fields_are_kept_and_known_ones_replaced() {
        let existing = json!({
            "color": "blue",
            "size": { "width": 1, "unit": "cm" },
            "links": [{ "to": "x" }],
        });
        let value = json!({ "color": "pink", "size": { "width": 2 } });
        let kept = json_keeping_unknown_fields(&value, Some(existing.to_string().as_bytes()));
        assert_eq!(
            serde_json::from_slice::<Value>(&kept.expect("JSON")).expect("JSON"),
            json!({
                "color": "pink",
                "size": { "width": 2, "unit": "cm" },
                "links": [{ "to": "x" }],
            })
        );
    }

    #[test]
    fn without_unknown_fields_the_order_stays_the_usual_one() {
        #[derive(Serialize)]
        struct Unsorted {
            z: u8,
            a: u8,
        }
        let value = Unsorted { z: 1, a: 2 };
        let usual = serde_json::to_vec_pretty(&value).expect("JSON");
        for existing in [None, Some("{ not json"), Some("[1]"), Some(r#"{"a": 9}"#)] {
            let json = json_keeping_unknown_fields(&value, existing.map(str::as_bytes));
            assert_eq!(json.expect("JSON"), usual, "{existing:?}");
        }
    }

    #[test]
    fn in_memory_store_crud() {
        let store = InMemoryNoteStore::default();
        let mut note = Note::new("first");
        store.save(&note).expect("save");

        note.set_body("edited");
        store.save(&note).expect("update");
        assert_eq!(store.load(note.id).expect("load").body, "edited");
        assert_eq!(store.list().expect("list").len(), 1);

        store
            .delete(note.id, DeleteMode::Permanent)
            .expect("delete");
        assert_matches!(store.load(note.id), Err(CoreError::NoteNotFound(id)) if id == note.id);
        assert_matches!(
            store.delete(note.id, DeleteMode::Permanent),
            Err(CoreError::NoteNotFound(_))
        );
    }

    #[test]
    fn in_memory_store_searches_through_trait_default() {
        let store = InMemoryNoteStore::default();
        let mut pinned = Note::new("alpha pinned");
        pinned.pinned = true;
        let plain = Note::new("alpha plain");
        let other = Note::new("beta");
        for note in [&plain, &pinned, &other] {
            store.save(note).expect("save");
        }
        let found = store.search("ALPHA", None).expect("search");
        assert_eq!(
            found.iter().map(|n| n.id).collect::<Vec<_>>(),
            vec![pinned.id, plain.id]
        );
        assert_eq!(store.search("", None).expect("search").len(), 3);
    }

    #[test]
    fn file_names_are_safe() {
        for (title, stem) in [
            ("Groceries", "Groceries"),
            ("a/b: c?", "a-b- c-"),
            ("  .. ", "note"),
            ("", "note"),
            (".hidden. ", "hidden"),
            ("日記", "日記"),
            ("two\nlines", "two lines"),
            ("con", "con_"),
            ("Lpt1.x", "Lpt1.x_"),
        ] {
            assert_eq!(file_stem_for(title), stem, "{title:?}");
        }
        let long = file_stem_for(&"長".repeat(500));
        assert_eq!(long.chars().count(), MAX_FILE_STEM_CHARS);
        assert!(long.len() < 250, "{}", long.len());
    }

    #[test]
    fn write_atomic_creates_and_replaces() {
        let dir = tempfile::tempdir().expect("tempdir");
        let target = dir.path().join("nested").join("file.json");

        write_atomic(&target, b"one").expect("first write");
        write_atomic(&target, b"two").expect("second write");

        assert_eq!(std::fs::read(&target).expect("read"), b"two");
        let leftovers = std::fs::read_dir(target.parent().expect("parent"))
            .expect("read_dir")
            .count();
        assert_eq!(leftovers, 1, "temp files must not be left behind");
    }

    #[cfg(unix)]
    #[test]
    fn write_atomic_keeps_the_permissions_of_a_replaced_file() {
        use std::os::unix::fs::PermissionsExt as _;

        let mode = |path: &Path| {
            std::fs::metadata(path)
                .expect("metadata")
                .permissions()
                .mode()
                & 0o777
        };
        let dir = tempfile::tempdir().expect("tempdir");
        let target = dir.path().join("note.md");
        write_atomic(&target, b"new").expect("create");
        assert_eq!(mode(&target), 0o600, "new files are private");

        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o664)).expect("chmod");
        write_atomic(&target, b"replaced").expect("replace");
        assert_eq!(mode(&target), 0o664);
        assert_eq!(std::fs::read(&target).expect("read"), b"replaced");
    }

    #[test]
    fn permanent_remove_deletes_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let target = dir.path().join("gone.md");
        std::fs::write(&target, "x").expect("write");

        remove_file(&target, DeleteMode::Permanent).expect("remove");
        assert!(!target.exists());
        assert!(
            remove_file(&target, DeleteMode::Permanent)
                .expect_err("already gone")
                .is_not_found()
        );
    }

    #[test]
    fn temp_file_names_are_recognized() {
        assert!(is_temp_file_name(".floret-abc123.tmp"));
        assert!(!is_temp_file_name("floret-abc.tmp"));
        assert!(!is_temp_file_name(".floret-abc.md"));
        assert!(
            !is_temp_file_name(LOCK_FILE_NAME),
            "the lock file is never swept"
        );
    }

    #[test]
    fn image_prefix_matches_markdown_extraction() {
        // `markdown::extract_local_images` and `FsNoteStore` agree on the
        // `images/` prefix through this constant.
        let refs = crate::markdown::extract_local_images("![x](images/a.png)");
        assert_eq!(refs, vec![format!("{IMAGES_DIR_NAME}/a.png")]);
    }
}
