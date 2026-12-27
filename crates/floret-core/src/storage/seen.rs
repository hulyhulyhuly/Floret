//! Notes that have been read before, so that nobody has to read them again.
//!
//! The app looks at all notes whenever something in the data folder has changed, and that is
//! after each of its own saves, too. With thousands of notes it takes so long to open all of
//! their files that the next letter comes late, while their folder tells at once when each of
//! them was written, and how long it is.

use std::collections::{BTreeMap, HashMap};
use std::ffi::OsString;
use std::fs::DirEntry;
use std::io::ErrorKind;
use std::path::Path;
use std::time::{Duration, SystemTime};

use crate::error::{CoreError, Result};
use crate::model::{Note, NoteId};

/// How long a file that was just written can be written again without looking any different.
/// File systems round their times, and FAT does so to two seconds.
const COARSEST_TIME: Duration = Duration::from_secs(2);

/// What a folder says about one of its files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct FileStamp {
    modified: Option<SystemTime>,
    size: u64,
}

impl FileStamp {
    /// `None` if `entry` is no file.
    fn of(entry: &DirEntry) -> Option<Self> {
        let metadata = entry.metadata().ok()?;
        // About a link, the folder says nothing that belongs to the file.
        let metadata = if metadata.is_symlink() {
            std::fs::metadata(entry.path()).ok()?
        } else {
            metadata
        };
        metadata.is_file().then(|| Self {
            modified: metadata.modified().ok(),
            size: metadata.len(),
        })
    }

    /// Whether whatever happens to the file from `now` on will show here.
    fn is_settled(self, now: SystemTime) -> bool {
        self.modified
            .and_then(|modified| now.duration_since(modified).ok())
            .is_some_and(|age| age > COARSEST_TIME)
    }
}

/// The name of everything in the folder `dir`, and what that says about it if it is a file.
/// There is nothing in a folder that does not exist.
pub(super) fn files_in(dir: &Path) -> Result<Vec<(OsString, Option<FileStamp>)>> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(CoreError::io(dir, e)),
    };
    entries
        .map(|entry| {
            let entry = entry.map_err(|e| CoreError::io(dir, e))?;
            Ok((entry.file_name(), FileStamp::of(&entry)))
        })
        .collect()
}

/// The files of a note, as their folders describe them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct NoteStamp {
    pub(super) body: FileStamp,
    /// `None` without a sidecar.
    pub(super) meta: Option<FileStamp>,
}

impl NoteStamp {
    fn is_settled(self, now: SystemTime) -> bool {
        self.body.is_settled(now) && self.meta.is_none_or(|meta| meta.is_settled(now))
    }
}

/// The notes that a store has read, and what their files looked like then.
#[derive(Debug, Default)]
pub(super) struct SeenNotes(HashMap<NoteId, (NoteStamp, Note)>);

impl SeenNotes {
    /// The note `id`, if its files still look the same.
    pub(super) fn get(&self, id: NoteId, stamp: NoteStamp) -> Option<&Note> {
        let (seen, note) = self.0.get(&id)?;
        (*seen == stamp).then_some(note)
    }

    /// Remembers `note`. Its files looked like `stamp` at the time `looked_at`, before it was
    /// read. If they had just been written then, they may look the same with another content,
    /// so that nobody can rely on it.
    pub(super) fn remember(&mut self, note: &Note, stamp: NoteStamp, looked_at: SystemTime) {
        if stamp.is_settled(looked_at) {
            self.0.insert(note.id, (stamp, note.clone()));
        } else {
            self.forget(note.id);
        }
    }

    pub(super) fn forget(&mut self, id: NoteId) {
        self.0.remove(&id);
    }

    pub(super) fn forget_all(&mut self) {
        self.0.clear();
    }

    /// Forgets the notes that do not exist any more.
    pub(super) fn keep_only(&mut self, existing: &BTreeMap<NoteId, NoteStamp>) {
        self.0.retain(|id, _| existing.contains_key(id));
    }
}
