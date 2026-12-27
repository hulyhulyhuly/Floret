//! Notes as Markdown files for other programs, with their images.

use std::collections::{BTreeMap, HashSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use super::fs_store::{is_safe_image_file_name, read_bounded};
use super::{
    FsNoteStore, IMAGES_DIR_NAME, MAX_IMAGE_BYTES, create_folder, file_stem_for, numbered,
    write_atomic,
};
use crate::error::{CoreError, Result};
use crate::markdown::extract_local_images;
use crate::model::{Note, NoteId};

impl FsNoteStore {
    /// Writes notes into a new folder in `into` that is named `name`: a folder in there for
    /// each category, and next to the notes the images they show. Returns that folder.
    ///
    /// All of `ids` are written or none.
    pub fn export_notes(&self, ids: &[NoteId], into: &Path, name: &str) -> Result<PathBuf> {
        let mut wanted: HashSet<_> = ids.iter().copied().collect();
        let mut by_category: BTreeMap<String, Vec<Note>> = BTreeMap::new();
        for note in self.list_all()?.into_notes_with(ids)? {
            if wanted.remove(&note.id) {
                let notes = by_category.entry(note.category.clone()).or_default();
                notes.push(note);
            }
        }
        if let Some(missing) = wanted.into_iter().next() {
            return Err(CoreError::NoteNotFound(missing));
        }
        let folder = create_folder(into, &file_stem_for(name))?;
        let written = by_category.iter().try_for_each(|(category, notes)| {
            let folder = if category.is_empty() {
                folder.clone()
            } else {
                create_folder(&folder, &file_stem_for(category))?
            };
            let notes: Vec<_> = notes.iter().collect();
            self.write_notes(&notes, &folder).map(drop)
        });
        if let Err(error) = written {
            // It is new, so everything in it is ours.
            if let Err(error) = std::fs::remove_dir_all(&folder) {
                tracing::warn!(path = %folder.display(), %error, "could not remove a failed export");
            }
            return Err(error);
        }
        Ok(folder)
    }

    /// Writes notes and the images they show into `folder`. Returns the names of the files,
    /// in the order of `notes`.
    pub(super) fn write_notes(&self, notes: &[&Note], folder: &Path) -> Result<Vec<String>> {
        let mut taken = HashSet::new();
        let mut names = Vec::with_capacity(notes.len());
        let mut images = HashSet::new();
        for note in notes {
            let name = unique_name(&file_stem_for(&note.display_title("")), &mut taken);
            write_atomic(&folder.join(&name), note.body.as_bytes())?;
            names.push(name);
            images.extend(extract_local_images(&note.body));
        }
        for image in images {
            // One that is missing or no image at all is missing in the app as well.
            let Ok(from) = self.resolve_image_path(&image) else {
                continue;
            };
            let (Some(name), Ok(bytes)) = (
                from.file_name(),
                read_bounded(&from, "image", MAX_IMAGE_BYTES),
            ) else {
                continue;
            };
            write_atomic(&folder.join(IMAGES_DIR_NAME).join(name), &bytes)?;
        }
        Ok(names)
    }

    /// Copies the images that a note from `folder` shows, as [`Self::write_notes`] has put
    /// them there, unless they are here already.
    pub(super) fn take_images(&self, body: &str, folder: &Path) {
        for image in extract_local_images(body) {
            let Ok(to) = self.resolve_image_path(&image) else {
                continue;
            };
            let Some(name) = to.file_name().and_then(OsStr::to_str) else {
                continue;
            };
            let from = folder.join(IMAGES_DIR_NAME).join(name);
            if to.exists() || !is_safe_image_file_name(name) || !from.is_file() {
                continue;
            }
            let copied = read_bounded(&from, "image", MAX_IMAGE_BYTES)
                .and_then(|bytes| self.keep_image(name, &bytes));
            if let Err(error) = copied {
                tracing::warn!(path = %from.display(), %error, "leaving out an image of a note");
            }
        }
    }
}

/// `stem` as the name of a Markdown file that is not in `names` yet, which can be on a
/// disk that does not tell capital letters from small ones.
fn unique_name(stem: &str, names: &mut HashSet<String>) -> String {
    let mut number = 1;
    loop {
        let name = format!("{}.md", numbered(stem, number));
        if names.insert(name.to_lowercase()) {
            return name;
        }
        number += 1;
    }
}

#[cfg(test)]
mod tests {
    use std::assert_matches;

    use super::*;
    use crate::storage::{DeleteMode, NoteStore as _};

    #[test]
    fn notes_are_exported_by_category_and_come_back_with_their_images() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = FsNoteStore::open(dir.path().join("data")).expect("open");
        let image = store.save_image_bytes(b"png", "png").expect("image");
        let note = |body: &str, category: &str| {
            let mut note = Note::new(body);
            note.category = category.to_owned();
            store.save(&note).expect("save");
            note
        };
        let picture = note(&format!("# Trip\n\n![]({image})"), "Plans");
        let ids = [
            picture.id,
            note("# trip", "Plans").id,
            note("loose: end", "").id,
        ];
        let left_out = note("# Secret", "Plans").id;
        let into = dir.path().join("out");
        let folder = store.export_notes(&ids, &into, "Floret").expect("export");
        assert_eq!(folder, into.join("Floret"));

        let read = |name: &str| std::fs::read_to_string(folder.join(name)).ok();
        assert_eq!(read("Plans/Trip.md").as_ref(), Some(&picture.body));
        assert_eq!(read("Plans/trip 2.md").as_deref(), Some("# trip"));
        assert_eq!(read("loose- end.md").as_deref(), Some("loose: end"));
        assert_eq!(read("Plans/Secret.md"), None);
        assert!(folder.join("Plans").join(&image).is_file());
        assert!(!folder.join(IMAGES_DIR_NAME).exists());

        let other = FsNoteStore::open(dir.path().join("other")).expect("open");
        let path = folder.join("Plans/Trip.md");
        let imported = other.import_markdown_file(&path, "").expect("import");
        assert_eq!(imported.body, picture.body);
        let shown = other.resolve_image_path(&image).expect("a path");
        assert_eq!(std::fs::read(shown).expect("the image"), b"png");

        // Another export gets a folder of its own, and one that fails leaves none.
        let again = store.export_notes(&ids[2..], &into, "Floret");
        assert_eq!(again.expect("export"), into.join("Floret 2"));
        store
            .delete(left_out, DeleteMode::Permanent)
            .expect("delete");
        assert_matches!(
            store.export_notes(&[left_out], &into, "Floret"),
            Err(CoreError::NoteNotFound(_))
        );
        assert!(!into.join("Floret 3").exists());
    }
}
