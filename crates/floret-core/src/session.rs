//! What the app remembers of the last time: where its main window was, and what it showed.
//!
//! Nobody chooses any of this in the settings, so it is not among them, and nobody misses
//! much if it is gone: a file that makes no sense is as good as none.

use std::io::ErrorKind;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::config::{parse_leniently, sanitize_length};
use crate::error::{CoreError, Result};
use crate::model::{NoteGeometry, NoteId, ViewMode};
use crate::storage::{json_keeping_unknown_fields, write_atomic};

/// Where a window was.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowPlace {
    /// While it was not maximized.
    pub geometry: NoteGeometry,
    pub is_maximized: bool,
}

/// `#[serde(default)]` as for [`AppConfig`](crate::config::AppConfig).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub main_window: Option<WindowPlace>,
    /// In logical pixels at a UI scale of 100 %.
    pub sidebar_width: Option<f32>,
    pub is_sidebar_hidden: bool,
    pub are_categories_folded: bool,
    pub are_tags_folded: bool,
    pub view_mode: Option<ViewMode>,
    /// The main window showed the board instead of a note.
    pub shows_board: bool,
    pub active_note: Option<NoteId>,
    /// The user has decided what becomes of Floret when its window is closed.
    pub knows_tray: bool,
    /// The user has been told that tiles only come back if Floret starts by itself.
    pub knows_autostart: bool,
}

impl Session {
    /// What is in the file at `path`, as far as it makes sense.
    pub fn load(path: &Path) -> Self {
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) => {
                if error.kind() != ErrorKind::NotFound {
                    tracing::warn!(path = %path.display(), %error, "cannot read what was open last");
                }
                return Self::default();
            }
        };
        match parse_leniently::<Self>(&bytes) {
            Ok((session, _)) => session.sanitized(),
            Err(error) => {
                tracing::warn!(path = %path.display(), %error, "what was open last makes no sense");
                Self::default()
            }
        }
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let existing = std::fs::read(path).ok();
        let json = json_keeping_unknown_fields(self, existing.as_deref())
            .map_err(|e| CoreError::json(path, e))?;
        write_atomic(path, &json)
    }

    fn sanitized(mut self) -> Self {
        if let Some(place) = &mut self.main_window {
            place.geometry = place.geometry.sanitized();
        }
        self.sidebar_width = self.sidebar_width.and_then(sanitize_length);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_is_what_it_was() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("session.json");
        assert_eq!(Session::load(&path), Session::default());
        let session = Session {
            main_window: Some(WindowPlace {
                geometry: NoteGeometry {
                    x: -1200.,
                    y: 40.,
                    width: 900.,
                    height: 700.,
                },
                is_maximized: true,
            }),
            sidebar_width: Some(320.),
            is_sidebar_hidden: true,
            are_categories_folded: true,
            are_tags_folded: true,
            view_mode: Some(ViewMode::Preview),
            shows_board: true,
            active_note: Some(NoteId::new()),
            knows_tray: true,
            knows_autostart: true,
        };
        session.save(&path).expect("save");
        assert_eq!(Session::load(&path), session);
    }

    #[test]
    fn what_makes_no_sense_is_left_out() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("session.json");
        let load = |text: &str| {
            std::fs::write(&path, text).expect("write");
            Session::load(&path)
        };
        assert_eq!(load("{ not json"), Session::default());
        assert_eq!(load("[]"), Session::default());

        let session = load(
            r#"{
                "main_window": {"geometry": {"x": 5, "width": -3}, "is_maximized": true},
                "sidebar_width": -20,
                "view_mode": "upside_down",
                "knows_tray": true
            }"#,
        );
        let expected = Session {
            main_window: Some(WindowPlace {
                geometry: NoteGeometry {
                    x: 5.,
                    ..NoteGeometry::default()
                },
                is_maximized: true,
            }),
            knows_tray: true,
            ..Session::default()
        };
        assert_eq!(session, expected);
    }

    #[test]
    fn a_newer_version_finds_its_own_things_again() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("session.json");
        std::fs::write(&path, r#"{"zoomed_board": 3}"#).expect("write");
        Session::load(&path).save(&path).expect("save");
        let text = std::fs::read_to_string(&path).expect("read");
        assert!(text.contains("zoomed_board"), "{text}");
    }
}
