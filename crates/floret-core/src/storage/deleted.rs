//! Deleted notes: on their way to the trash of the system, and back.
//!
//! All files of a note go to the trash together, in a folder that has the title of the
//! note and is in [`DELETED_DIR_NAME`] for that moment. So the user finds the note there,
//! and what the system puts back is a whole note with its category, its color and its
//! earlier versions. [`FsNoteStore::take_back_deleted`] files it where it was.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::fs_store::note_id_from_file_name;
use super::{
    DELETED_DIR_NAME, DeleteMode, FsNoteStore, create_folder, file_stem_for, write_atomic,
};
use crate::error::{CoreError, Result};
use crate::model::{Note, NoteId};

/// A note as it was when it was deleted: all it takes to bring it back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeletedNote {
    id: NoteId,
    /// What was in each of [`FsNoteStore::files_of`] that was there.
    files: [Option<Vec<u8>>; 4],
}

impl DeletedNote {
    pub const fn id(&self) -> NoteId {
        self.id
    }
}

impl FsNoteStore {
    fn deleted_dir(&self) -> PathBuf {
        self.data_dir().join(DELETED_DIR_NAME)
    }

    /// Deletes notes as [`NoteStore::delete`](super::NoteStore::delete) does, all of them or
    /// none, and returns what [`Self::undelete`] needs. Those that are gone already are left
    /// out.
    pub fn delete_reversibly(&self, ids: &[NoteId], mode: DeleteMode) -> Result<Vec<DeletedNote>> {
        let _guard = self.write_guard()?;
        let mut deleted = Vec::new();
        for id in ids {
            let mut files = [const { None }; 4];
            for (path, content) in self.files_of(*id).iter().zip(&mut files) {
                *content = match std::fs::read(path) {
                    Ok(bytes) => Some(bytes),
                    Err(e) if e.kind() == ErrorKind::NotFound => None,
                    Err(e) => return Err(CoreError::io(path, e)),
                };
            }
            if let [.., Some(_)] = files {
                deleted.push(DeletedNote { id: *id, files });
            }
        }
        let ids: Vec<_> = deleted.iter().map(DeletedNote::id).collect();
        self.delete_all_unlocked(&ids, mode)?;
        Ok(deleted)
    }

    /// Brings deleted notes back, as they were. One that is there again already stays as it
    /// is.
    pub fn undelete(&self, deleted: &[DeletedNote]) -> Result<Vec<Note>> {
        let _guard = self.write_guard()?;
        let undelete = |DeletedNote { id, files }: &DeletedNote| {
            if !self.note_path(*id).exists() {
                for (path, content) in self.files_of(*id).iter().zip(files) {
                    if let Some(content) = content {
                        write_atomic(path, content)?;
                    }
                }
            }
            self.load_unlocked(*id)
        };
        deleted.iter().map(undelete).collect()
    }

    /// Lets `trash` take a folder for each of the notes `ids`, with all of its files. If it
    /// does not, they go back to their places.
    pub(super) fn trash_notes_unlocked(
        &self,
        ids: &[NoteId],
        trash: impl FnOnce(&[PathBuf]) -> Result<()>,
    ) -> Result<()> {
        let deleted_dir = self.deleted_dir();
        let mut folders = Vec::new();
        let taken = ids
            .iter()
            .try_for_each(|id| {
                let title = self
                    .load_unlocked(*id)
                    .map_or_default(|note| note.display_title(""));
                let folder = create_folder(&deleted_dir, &file_stem_for(&title))?;
                folders.push(folder.clone());
                // The text first: whatever happens in between, a folder that has it is a
                // note.
                let mut files = self.files_of(*id).into_iter().rev();
                files.try_for_each(|path| move_into(&path, &folder))
            })
            .and_then(|()| trash(&folders));
        if taken.is_err() {
            for folder in folders.iter().filter(|folder| folder.exists()) {
                if let Err(error) = self.take_back_unlocked(folder) {
                    tracing::error!(path = %folder.display(), %error, "a note that could not be deleted is not back in its place");
                }
            }
        }
        // Not if there is something else in it.
        let _ = std::fs::remove_dir(&deleted_dir);
        taken
    }

    /// Files the notes again that the system has put back from its trash. Costs next to
    /// nothing if there are none, and waits for another time if nobody may write now.
    pub fn take_back_deleted(&self) -> Result<()> {
        let deleted_dir = self.deleted_dir();
        if !deleted_dir.is_dir() || !self.accepts_writes() {
            return Ok(());
        }
        let _guard = self.write_guard()?;
        let entries = match std::fs::read_dir(&deleted_dir) {
            Ok(entries) => entries,
            // Another process was deleting something, and is done with it.
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(CoreError::io(&deleted_dir, e)),
        };
        for entry in entries.flatten() {
            let folder = entry.path();
            if folder.is_dir()
                && let Err(error) = self.take_back_unlocked(&folder)
            {
                tracing::warn!(path = %folder.display(), %error, "could not take a deleted note back");
            }
        }
        let _ = std::fs::remove_dir(&deleted_dir);
        Ok(())
    }

    /// Files the notes in `folder`, which should be one. A note that exists stays as it is,
    /// and gets the other one as a neighbor.
    fn take_back_unlocked(&self, folder: &Path) -> Result<()> {
        let entries = std::fs::read_dir(folder).map_err(|e| CoreError::io(folder, e))?;
        let ids: Vec<NoteId> = entries
            .flatten()
            .filter_map(|entry| note_id_from_file_name(&entry.file_name(), ".md"))
            .collect();
        for id in ids {
            let new_id = if self.note_path(id).exists() {
                NoteId::new()
            } else {
                id
            };
            // The text comes last here, and completes the note.
            for (place, new_place) in self.files_of(id).iter().zip(self.files_of(new_id)) {
                let from = folder.join(place.file_name().unwrap_or_default());
                move_file(&from, &new_place)?;
            }
            tracing::info!(id = %new_id, "took a deleted note back");
        }
        let _ = std::fs::remove_dir(folder);
        Ok(())
    }
}

/// Moves a file into `folder`, if there is one.
fn move_into(path: &Path, folder: &Path) -> Result<()> {
    move_file(path, &folder.join(path.file_name().unwrap_or_default()))
}

fn move_file(from: &Path, to: &Path) -> Result<()> {
    if !from.exists() {
        return Ok(());
    }
    if let Some(folder) = to.parent() {
        std::fs::create_dir_all(folder).map_err(|e| CoreError::io(folder, e))?;
    }
    std::fs::rename(from, to).map_err(|e| CoreError::io(from, e))
}

#[cfg(test)]
mod tests {
    use std::slice;

    use tempfile::TempDir;

    use super::*;
    use crate::model::NoteColor;
    use crate::storage::NoteStore as _;

    /// A store with a note that has everything a note can have. Next to it is room for a
    /// stand-in for the trash.
    fn store() -> (TempDir, FsNoteStore, Note) {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = FsNoteStore::open(dir.path().join("data")).expect("open");
        let mut note = Note::new("# Milk: and eggs");
        note.category = "Home".into();
        note.color = NoteColor::Pink;
        note.pinned = true;
        store.save(&note).expect("save");
        note.set_body("# Milk: and eggs\n\nand bread");
        store.save(&note).expect("save");
        (dir, store, note)
    }

    fn trash_of(dir: &TempDir) -> PathBuf {
        dir.path().join("trash")
    }

    /// Moves notes into the stand-in for the trash.
    fn trash(dir: &TempDir, store: &FsNoteStore, ids: &[NoteId]) {
        let trash = trash_of(dir);
        store
            .trash_notes_unlocked(ids, |folders| {
                std::fs::create_dir_all(&trash).expect("the trash");
                for folder in folders {
                    let name = folder.file_name().expect("a name");
                    std::fs::rename(folder, trash.join(name)).expect("into the trash");
                }
                Ok(())
            })
            .expect("delete");
    }

    /// What the system does when the user restores everything.
    fn put_back(dir: &TempDir, store: &FsNoteStore) {
        std::fs::create_dir_all(store.deleted_dir()).expect("where it was");
        for entry in std::fs::read_dir(trash_of(dir)).expect("the trash") {
            let entry = entry.expect("entry");
            let to = store.deleted_dir().join(entry.file_name());
            std::fs::rename(entry.path(), to).expect("put back");
        }
    }

    #[test]
    fn the_trash_has_a_folder_named_like_each_note() {
        let (dir, store, note) = store();
        let other = Note::new("milk- and eggs");
        store.save(&other).expect("save");
        trash(&dir, &store, &[note.id, other.id]);
        assert_eq!(store.list().expect("list"), []);
        assert!(!store.deleted_dir().exists());
        assert!(store.files_of(note.id).iter().all(|path| !path.exists()));

        let count = |name: &str| {
            let folder = std::fs::read_dir(trash_of(&dir).join(name));
            folder.expect("the folder").count()
        };
        assert_eq!(count("Milk- and eggs"), 3, "text, sidecar and history");
        assert!(count("milk- and eggs 2") == 2 || count("milk- and eggs") == 2);
    }

    #[test]
    fn a_note_from_the_trash_is_what_it_was() {
        let (dir, store, note) = store();
        let before = store.load(note.id).expect("load");
        let versions = store.versions(note.id).expect("versions");
        assert_eq!(versions.len(), 1);
        trash(&dir, &store, &[note.id]);
        assert_eq!(store.list().expect("list"), []);

        put_back(&dir, &store);
        // Whoever looks at the notes next takes it back.
        assert_eq!(store.list().expect("list"), [before]);
        assert_eq!(store.versions(note.id).expect("versions"), versions);
        assert!(!store.deleted_dir().exists());
    }

    #[test]
    fn a_note_that_is_there_again_gets_a_neighbor() {
        let (dir, store, note) = store();
        trash(&dir, &store, &[note.id]);
        let mut again = note;
        again.set_body("something else");
        store.save(&again).expect("save");

        put_back(&dir, &store);
        let notes = store.list().expect("list");
        let bodies: Vec<_> = notes.iter().map(|note| note.body.as_str()).collect();
        assert_eq!(bodies, ["something else", "# Milk: and eggs\n\nand bread"]);
        assert!(notes.iter().all(|note| note.category == "Home"));
    }

    #[test]
    fn a_note_that_the_trash_does_not_take_stays() {
        let (_dir, store, note) = store();
        let before = store.load(note.id).expect("load");
        let refused = store.trash_notes_unlocked(&[note.id], |_| {
            Err(CoreError::InvalidBoard("there is no trash here"))
        });
        assert!(refused.is_err());
        assert_eq!(store.load(note.id).expect("load"), before);
        assert_eq!(store.versions(note.id).expect("versions").len(), 1);
        assert!(!store.deleted_dir().exists());
    }

    #[test]
    fn a_deletion_can_be_undone() {
        let (_dir, store, note) = store();
        let before = store.load(note.id).expect("load");
        let deleted = store
            .delete_reversibly(&[note.id, NoteId::new()], DeleteMode::Permanent)
            .expect("delete");
        assert_eq!(
            deleted.iter().map(DeletedNote::id).collect::<Vec<_>>(),
            [note.id]
        );
        assert_eq!(store.list().expect("list"), []);
        assert_eq!(
            store.undelete(&deleted).expect("undo"),
            slice::from_ref(&before)
        );
        assert_eq!(store.versions(note.id).expect("versions").len(), 1);

        // Once is enough.
        let mut edited = before;
        edited.set_body("edited");
        store.save(&edited).expect("save");
        assert_eq!(store.undelete(&deleted).expect("again")[0].body, "edited");
    }

    #[test]
    fn what_is_not_a_note_stays_where_it_is() {
        let (_dir, store, note) = store();
        let strangers = store.deleted_dir().join("something");
        std::fs::create_dir_all(&strangers).expect("folder");
        std::fs::write(strangers.join("letter.md"), "not a note").expect("write");
        assert_eq!(store.list().expect("list").len(), 1);
        assert!(strangers.join("letter.md").exists());
        assert!(store.note_path(note.id).exists());
    }
}
