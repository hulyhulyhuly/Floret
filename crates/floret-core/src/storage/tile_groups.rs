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
use crate::groups::{TileGroup, TileGroups};

/// Version written into the file, for future migrations.
const SCHEMA_VERSION: u32 = 1;

#[derive(Serialize)]
struct GroupFile<'a> {
    schema_version: u32,
    groups: &'a [TileGroup],
    /// Those whose windows are closed.
    closed: &'a [TileGroup],
}

/// [`GroupFile`] the way it is read: one group that does not make sense must not cost
/// the others.
#[derive(Default, Deserialize)]
#[serde(default)]
struct StoredGroupFile {
    groups: Vec<Value>,
    closed: Vec<Value>,
}

fn parse(bytes: &[u8]) -> serde_json::Result<StoredGroupFile> {
    serde_json::from_slice(strip_bom(bytes))
}

/// The groups in the file at `path`; none if it is missing. A group that cannot be read
/// is skipped with a warning, and so is the file: then every tile stands alone.
pub(super) fn read(path: &Path) -> Result<TileGroups> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(TileGroups::default()),
        Err(e) => return Err(CoreError::io(path, e)),
    };
    let stored = match parse(&bytes) {
        Ok(stored) => stored,
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "unreadable tile groups, ignoring them");
            return Ok(TileGroups::default());
        }
    };
    let readable = |groups: Vec<Value>| -> Vec<TileGroup> {
        let groups = groups.into_iter().filter_map(|group| {
            serde_json::from_value(group)
                .inspect_err(|error| {
                    tracing::warn!(path = %path.display(), %error, "ignoring an unreadable tile group");
                })
                .ok()
        });
        groups.collect()
    };
    Ok(TileGroups {
        open: readable(stored.groups),
        closed: readable(stored.closed),
    })
}

/// Replaces the groups in the file at `path`. If nothing in it could be read, a copy of
/// it stays next to it.
pub(super) fn write(path: &Path, groups: &TileGroups) -> Result<()> {
    let existing = std::fs::read(path).ok();
    if let Some(existing) = &existing
        && !existing.is_empty()
        && parse(existing).is_err()
    {
        set_aside_corrupt(&corrupt_path(path), existing);
    }
    let json = json_keeping_unknown_fields(&file(groups), existing.as_deref())
        .map_err(|e| CoreError::json(path, e))?;
    write_atomic(path, &json)
}

fn file(groups: &TileGroups) -> GroupFile<'_> {
    GroupFile {
        schema_version: SCHEMA_VERSION,
        groups: &groups.open,
        closed: &groups.closed,
    }
}

fn corrupt_path(path: &Path) -> PathBuf {
    path.with_added_extension("corrupt")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::groups::{GroupLayout, Side};
    use crate::model::Note;

    /// Two groups whose windows are open, and one that is closed.
    fn groups() -> TileGroups {
        let mut groups = TileGroups::default();
        for is_closed in [true, false, false] {
            let [host, guest] = std::array::from_fn(|_| Note::new(""));
            groups
                .join(&host, &[&guest], Some(GroupLayout::Tabs), Side::After)
                .expect("join");
            if is_closed {
                groups.close(&[host.id, guest.id]);
            }
        }
        groups
    }

    #[test]
    fn groups_survive_the_file() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("tile_groups.json");
        assert_eq!(read(&path).expect("no file yet"), TileGroups::default());

        let mut groups = groups();
        write(&path, &groups).expect("write");
        assert_eq!(read(&path).expect("read"), groups);

        // A newer version may have added something.
        let text = std::fs::read_to_string(&path).expect("read");
        let mut json: Value = serde_json::from_str(&text).expect("json");
        assert_eq!(json["schema_version"], SCHEMA_VERSION);
        json["zoom"] = 2.into();
        std::fs::write(&path, format!("\u{feff}{json}")).expect("write");
        groups.open.pop();
        groups.closed.pop();
        write(&path, &groups).expect("write");
        assert_eq!(read(&path).expect("read"), groups);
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
        let mut groups = groups();
        let mut json = serde_json::to_value(file(&groups)).expect("json");
        json["groups"][0]["layout"] = "circle".into();
        std::fs::write(&path, json.to_string()).expect("write");
        groups.open.remove(0);
        assert_eq!(read(&path).expect("read"), groups);
    }

    #[test]
    fn a_broken_file_is_kept_for_the_user() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("tile_groups.json");
        for broken in ["{ \"groups\": [", "none", ""] {
            std::fs::write(&path, broken).expect("write");
            assert_eq!(read(&path).expect("read"), TileGroups::default());
            let groups = groups();
            write(&path, &groups).expect("write");
            assert_eq!(read(&path).expect("read"), groups);
            let copy = dir.path().join("tile_groups.json.corrupt");
            let copied = std::fs::read_to_string(copy).ok();
            // There is nothing to keep of an empty file.
            if !broken.is_empty() {
                assert_eq!(copied.as_deref(), Some(broken));
            }
        }
    }
}
