//! The file that says which tiles share a window.
//!
//! This module is the file format; [`super::FsNoteStore`] does the locking and knows
//! which notes are tiles.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{json_keeping_unknown_fields, set_aside_corrupt, strip_bom, write_atomic};
use crate::error::{CoreError, Result};
use crate::groups::TileGroup;

/// Version written into the file, for future migrations.
const SCHEMA_VERSION: u32 = 1;

#[derive(Serialize)]
struct GroupFile<'a> {
    schema_version: u32,
    groups: &'a [TileGroup],
}

/// [`GroupFile`] the way it is read: one group that does not make sense must not cost
/// the others.
#[derive(Deserialize)]
struct StoredGroupFile {
    #[serde(default)]
    groups: Vec<Value>,
}

fn parse(bytes: &[u8]) -> serde_json::Result<StoredGroupFile> {
    serde_json::from_slice(strip_bom(bytes))
}

/// The groups in the file at `path`; none if it is missing. A group that cannot be read
/// is skipped with a warning, and so is the file: then every tile stands alone.
pub(super) fn read(path: &Path) -> Result<Vec<TileGroup>> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(CoreError::io(path, e)),
    };
    let stored = match parse(&bytes) {
        Ok(stored) => stored,
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "unreadable tile groups, ignoring them");
            return Ok(Vec::new());
        }
    };
    let groups = stored.groups.into_iter().filter_map(|group| {
        serde_json::from_value(group)
            .inspect_err(|error| {
                tracing::warn!(path = %path.display(), %error, "ignoring an unreadable tile group");
            })
            .ok()
    });
    Ok(groups.collect())
}

/// Replaces the groups in the file at `path`. If nothing in it could be read, a copy of
/// it stays next to it.
pub(super) fn write(path: &Path, groups: &[TileGroup]) -> Result<()> {
    let existing = std::fs::read(path).ok();
    if let Some(existing) = &existing
        && !existing.is_empty()
        && parse(existing).is_err()
    {
        set_aside_corrupt(&corrupt_path(path), existing);
    }
    let file = GroupFile {
        schema_version: SCHEMA_VERSION,
        groups,
    };
    let json = json_keeping_unknown_fields(&file, existing.as_deref())
        .map_err(|e| CoreError::json(path, e))?;
    write_atomic(path, &json)
}

fn corrupt_path(path: &Path) -> PathBuf {
    path.with_added_extension("corrupt")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::groups::{GroupLayout, Side, TileGroups};
    use crate::model::Note;

    fn groups() -> TileGroups {
        let mut groups = TileGroups::default();
        let notes: [Note; 4] = std::array::from_fn(|_| Note::new(""));
        for [host, guest] in [[&notes[0], &notes[1]], [&notes[2], &notes[3]]] {
            groups
                .join(host, &[guest], Some(GroupLayout::Tabs), Side::After)
                .expect("join");
        }
        groups
    }

    #[test]
    fn groups_survive_the_file() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("tile_groups.json");
        assert_eq!(read(&path).expect("no file yet"), []);

        let groups = groups();
        write(&path, groups.as_slice()).expect("write");
        assert_eq!(read(&path).expect("read"), groups.as_slice());

        // A newer version may have added something.
        let text = std::fs::read_to_string(&path).expect("read");
        let mut json: Value = serde_json::from_str(&text).expect("json");
        assert_eq!(json["schema_version"], SCHEMA_VERSION);
        json["zoom"] = 2.into();
        std::fs::write(&path, format!("\u{feff}{json}")).expect("write");
        write(&path, &groups.as_slice()[..1]).expect("write");
        assert_eq!(read(&path).expect("read"), groups.as_slice()[..1]);
        assert!(
            std::fs::read_to_string(&path)
                .expect("read")
                .contains("zoom")
        );
        assert!(!corrupt_path(&path).exists());
    }

    #[test]
    fn a_broken_group_costs_only_itself() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("tile_groups.json");
        let groups = groups();
        let mut json = serde_json::to_value(GroupFile {
            schema_version: SCHEMA_VERSION,
            groups: groups.as_slice(),
        })
        .expect("json");
        json["groups"][0]["layout"] = "circle".into();
        std::fs::write(&path, json.to_string()).expect("write");
        assert_eq!(read(&path).expect("read"), groups.as_slice()[1..]);
    }

    #[test]
    fn a_broken_file_is_kept_for_the_user() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("tile_groups.json");
        for broken in ["{ \"groups\": [", "none", ""] {
            std::fs::write(&path, broken).expect("write");
            assert_eq!(read(&path).expect("read"), []);
            write(&path, groups().as_slice()).expect("write");
            assert_eq!(read(&path).expect("read").len(), 2);
            let copy = dir.path().join("tile_groups.json.corrupt");
            let copied = std::fs::read_to_string(copy).ok();
            // There is nothing to keep of an empty file.
            if !broken.is_empty() {
                assert_eq!(copied.as_deref(), Some(broken));
            }
        }
    }
}
