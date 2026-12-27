//! Where a copy of Floret keeps its settings and notes.
//!
//! On Windows they are with the program, in the folder [`OWN_FOLDER_NAME`] next to it.
//! So Floret is in one place: it can go to another drive as a whole, and leaves nothing in
//! the user's profile. On macOS and Linux programs are not in folders of their own, and the
//! platform says where data goes.
//!
//! Floret 1.0 used the platform's folder on Windows, too. Whoever has notes there keeps
//! them there until they are moved ([`super::move_app_dirs`]), so that nobody ever opens
//! Floret and finds it empty.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use super::{
    CATEGORIES_FILE_NAME, HOME_ENV, IMAGES_DIR_NAME, META_DIR_NAME, NOTES_DIR_NAME, moved_to,
};
use crate::error::{CoreError, Result};

/// The folder next to the program, on Windows. A package of Floret must not contain
/// anything of this name: an update would put it in the place of the user's.
pub const OWN_FOLDER_NAME: &str = "data";

const CONFIG_FILE_NAME: &str = "config.json";
const SESSION_FILE_NAME: &str = "session.json";

/// Compiled into what `cargo xtask` packages and installs, which has a folder of its own.
/// A program that Cargo has built is somewhere in `target`, and that is no place for notes.
const IS_PACKAGED: bool = option_env!("FLORET_SELF_UPDATE").is_some();

/// Resolved on-disk locations for configuration and user data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppDirs {
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
}

impl AppDirs {
    /// The folders every Floret binary uses: everything under `$FLORET_HOME`
    /// ([`HOME_ENV`]) when it is set and non-empty, else those next to the program
    /// ([`Self::beside_program`]) or [`Self::from_platform`], see the
    /// [module documentation](self).
    ///
    /// The GUI and `floret-cli` both resolve through here (and then through
    /// [`crate::config::AppConfig::effective_data_dir`]), so they always
    /// agree on where the library lives.
    pub fn resolve() -> Result<Self> {
        Self::resolve_with_home(std::env::var_os(HOME_ENV).as_deref())
    }

    /// [`Self::resolve`] with the value of `$FLORET_HOME` passed in, so the
    /// rule is testable without touching the process environment.
    pub fn resolve_with_home(home: Option<&OsStr>) -> Result<Self> {
        match home {
            Some(root) if !root.is_empty() => Ok(Self::rooted_at(root)),
            _ => match Self::beside_program() {
                Some(own) => {
                    let is_wanted = own.is_wanted(IS_PACKAGED);
                    own.or_platform(Self::from_platform(), is_wanted)
                }
                None => Self::from_platform(),
            },
        }
    }

    /// Platform-conventional locations:
    /// - Windows: `%APPDATA%\floret` for both config and data
    /// - macOS: `~/Library/Application Support/floret` for both
    /// - Linux: `$XDG_CONFIG_HOME/floret` and `$XDG_DATA_HOME/floret`
    pub fn from_platform() -> Result<Self> {
        let config = dirs::config_dir().ok_or(CoreError::MissingPlatformDir("config"))?;
        let data = dirs::data_dir().ok_or(CoreError::MissingPlatformDir("data"))?;
        Ok(Self {
            config_dir: config.join(crate::APP_ID),
            data_dir: data.join(crate::APP_ID),
        })
    }

    /// Everything under a single root; used by tests and portable installs.
    pub fn rooted_at(root: impl AsRef<Path>) -> Self {
        let root = root.as_ref();
        Self {
            config_dir: root.join("config"),
            data_dir: root.join("data"),
        }
    }

    /// Settings and notes in one folder, as they are in `%APPDATA%\floret`.
    pub fn together_in(folder: impl Into<PathBuf>) -> Self {
        let folder = folder.into();
        Self {
            config_dir: folder.clone(),
            data_dir: folder,
        }
    }

    /// The folder next to the running program, whether or not it is there. `None` where
    /// Floret does not keep its data with the program.
    pub fn beside_program() -> Option<Self> {
        if !cfg!(windows) {
            return None;
        }
        let program = std::env::current_exe()
            .inspect_err(|error| tracing::warn!(%error, "the path of the program is unknown"))
            .ok()?;
        Some(Self::together_in(program.parent()?.join(OWN_FOLDER_NAME)))
    }

    /// The folder next to the program, if this copy has its settings and notes elsewhere and
    /// should better have them there.
    pub fn own_place(&self) -> Option<Self> {
        Self::beside_program().filter(|own| own != self && own.is_wanted(IS_PACKAGED))
    }

    /// Whether this copy of Floret should have its data here, next to the program. Whoever
    /// has built Floret says so with an empty folder.
    fn is_wanted(&self, is_packaged: bool) -> bool {
        // Archive programs start what is in an archive from a folder that they delete.
        self.data_dir.is_dir() || is_packaged && !is_temporary(&self.data_dir)
    }

    /// `self`, the folder next to the program, or the one of the platform.
    fn or_platform(self, platform: Result<Self>, is_wanted: bool) -> Result<Self> {
        if self.is_in_use() {
            return Ok(self);
        }
        // Also if there is an empty folder next to the program.
        if platform.as_ref().is_ok_and(Self::is_in_use) {
            return platform;
        }
        // Another Floret may be starting for the first time, too.
        if is_wanted && (can_be_filled(&self.data_dir) || self.is_in_use()) {
            return Ok(self);
        }
        // Another copy of Floret may have moved everything into its own folder. As long as
        // the platform's folder says so, this one, which has none, goes on with it there.
        let platform = platform?;
        let moved = platform.moved_to().map(Self::together_in);
        Ok(moved.filter(Self::is_in_use).unwrap_or(platform))
    }

    /// Whether Floret has been here and has not moved away.
    pub(super) fn is_in_use(&self) -> bool {
        self.config_file().exists() || self.notes_dir().is_dir() && self.moved_to().is_none()
    }

    /// Where the notes have gone that were here.
    pub(super) fn moved_to(&self) -> Option<PathBuf> {
        moved_to(&self.data_dir).ok().flatten()
    }

    pub fn config_file(&self) -> PathBuf {
        self.config_dir.join(CONFIG_FILE_NAME)
    }

    /// For a [`Session`](crate::session::Session).
    pub fn session_file(&self) -> PathBuf {
        self.config_dir.join(SESSION_FILE_NAME)
    }

    pub fn notes_dir(&self) -> PathBuf {
        self.data_dir.join(NOTES_DIR_NAME)
    }

    pub fn meta_dir(&self) -> PathBuf {
        self.data_dir.join(META_DIR_NAME)
    }

    pub fn images_dir(&self) -> PathBuf {
        self.data_dir.join(IMAGES_DIR_NAME)
    }

    pub fn categories_file(&self) -> PathBuf {
        self.data_dir.join(CATEGORIES_FILE_NAME)
    }
}

/// Whether there is nothing in the folder at `path`, or this user can create it. Only
/// trying it tells that on every system.
fn can_be_filled(path: &Path) -> bool {
    match std::fs::create_dir(path) {
        Ok(()) => std::fs::remove_dir(path).is_ok(),
        Err(_) => is_empty_folder(path),
    }
}

pub(super) fn is_empty_folder(path: &Path) -> bool {
    std::fs::read_dir(path).is_ok_and(|mut entries| entries.next().is_none())
}

fn is_temporary(path: &Path) -> bool {
    let full = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_owned());
    // It may not be there yet, unlike the program next to it.
    path.parent()
        .is_some_and(|folder| full(folder).starts_with(full(&std::env::temp_dir())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;
    use crate::model::Note;
    use crate::storage::{DeleteMode, FsNoteStore, NoteStore as _, move_app_dirs};

    /// A program folder and the platform's one, below a folder for the test.
    fn places(root: &Path) -> (AppDirs, AppDirs) {
        std::fs::create_dir(root.join("program")).expect("mkdir");
        (
            AppDirs::together_in(root.join("program").join(OWN_FOLDER_NAME)),
            AppDirs::together_in(root.join("roaming").join("floret")),
        )
    }

    fn pick(own: &AppDirs, platform: &AppDirs, is_wanted: bool) -> AppDirs {
        let picked = own.clone().or_platform(Ok(platform.clone()), is_wanted);
        picked.expect("one of them")
    }

    #[test]
    fn rooted_layout_is_stable() {
        let dirs = AppDirs::rooted_at("/tmp/floret-test");
        assert!(dirs.config_file().ends_with("config/config.json"));
        assert!(dirs.notes_dir().ends_with("data/notes"));
        assert!(dirs.meta_dir().ends_with("data/meta"));
        assert!(dirs.images_dir().ends_with("data/images"));
        assert!(dirs.categories_file().ends_with("data/categories.json"));
    }

    #[test]
    fn home_override_roots_every_folder() {
        let root = std::env::temp_dir().join("floret-home-test");
        assert_eq!(
            AppDirs::resolve_with_home(Some(root.as_os_str())).expect("rooted"),
            AppDirs::rooted_at(&root)
        );
        // Unset and empty both mean "use the platform folders", for a program that Cargo
        // has built; where those are cannot be pinned here, only that the override is not
        // used.
        for home in [None, Some(OsStr::new(""))] {
            if let Ok(dirs) = AppDirs::resolve_with_home(home) {
                assert_ne!(dirs, AppDirs::rooted_at(""));
                assert!(dirs.data_dir.ends_with(crate::APP_ID));
            }
        }
    }

    #[test]
    fn a_new_copy_keeps_its_data_with_the_program() {
        let root = tempfile::tempdir().expect("tempdir");
        let (own, platform) = places(root.path());
        assert_eq!(pick(&own, &platform, false), platform);
        assert_eq!(pick(&own, &platform, true), own);
        assert!(!own.data_dir.exists(), "asking changes nothing");

        // A library that somebody opened and left empty is one.
        FsNoteStore::open(&own.data_dir).expect("open");
        assert_eq!(pick(&own, &platform, true), own);
        // Whatever turns up in the other place later.
        FsNoteStore::open(&platform.data_dir)
            .and_then(|store| store.save(&Note::new("older")))
            .expect("save");
        assert_eq!(pick(&own, &platform, false), own);
    }

    #[test]
    fn whoever_has_notes_in_the_platforms_folder_keeps_them_there() {
        let root = tempfile::tempdir().expect("tempdir");
        let (own, platform) = places(root.path());
        FsNoteStore::open(&platform.data_dir).expect("open");
        assert_eq!(pick(&own, &platform, true), platform);
        std::fs::create_dir(&own.data_dir).expect("mkdir");
        assert_eq!(pick(&own, &platform, true), platform, "it is empty");

        // With the notes in a third place, there are only settings.
        std::fs::remove_dir_all(&platform.data_dir).expect("remove");
        AppConfig::default()
            .save(&platform.config_file())
            .expect("save");
        assert_eq!(pick(&own, &platform, true), platform);
        AppConfig::default().save(&own.config_file()).expect("save");
        assert_eq!(pick(&own, &platform, true), own);
    }

    #[test]
    fn a_place_that_was_left_does_not_count() {
        let root = tempfile::tempdir().expect("tempdir");
        let (own, platform) = places(root.path());
        // Moved to a folder that has been deleted since.
        FsNoteStore::open(&platform.data_dir)
            .and_then(|store| store.hold_off_writers())
            .and_then(|hold| hold.mark_moved(&own.data_dir))
            .expect("mark");
        assert_eq!(platform.moved_to().as_ref(), Some(&own.data_dir));
        assert_eq!(pick(&own, &platform, true), own);
        assert_eq!(pick(&own, &platform, false), platform, "nothing to follow");
    }

    #[test]
    fn a_copy_without_a_folder_of_its_own_follows_a_move() {
        let root = tempfile::tempdir().expect("tempdir");
        let (own, platform) = places(root.path());
        let taken = AppDirs::together_in(root.path().join("another copy").join(OWN_FOLDER_NAME));
        FsNoteStore::open(&platform.data_dir)
            .and_then(|store| store.save(&Note::new("on the way")))
            .expect("save");
        move_app_dirs(&platform, &taken, DeleteMode::Permanent).expect("move");
        assert_eq!(pick(&own, &platform, false), taken);
        assert_eq!(pick(&own, &platform, true), own, "it has one");
    }

    #[test]
    fn data_of_somebody_else_is_left_alone() {
        let root = tempfile::tempdir().expect("tempdir");
        let (own, platform) = places(root.path());
        std::fs::create_dir(&own.data_dir).expect("mkdir");
        std::fs::write(own.data_dir.join("game.sav"), "level 3").expect("write");
        assert_eq!(pick(&own, &platform, true), platform);

        // Nor is there a way without a folder.
        let nowhere = || Err(CoreError::MissingPlatformDir("data"));
        own.clone().or_platform(nowhere(), true).unwrap_err();
        std::fs::remove_dir_all(&own.data_dir).expect("remove");
        let picked = own.clone().or_platform(nowhere(), true);
        assert_eq!(picked.expect("its own"), own);
    }

    #[test]
    fn only_packaged_copies_have_a_folder_without_being_asked() {
        let root = tempfile::tempdir().expect("tempdir");
        let (own, _) = places(root.path());
        assert!(!own.is_wanted(false));
        assert!(!own.is_wanted(true), "in a temporary folder");
        std::fs::create_dir(&own.data_dir).expect("mkdir");
        assert!(own.is_wanted(false), "somebody asks for it");

        let elsewhere = std::env::current_dir().expect("the crate's folder");
        assert!(AppDirs::together_in(elsewhere.join("no-such-data")).is_wanted(true));
        // These tests are run by Cargo.
        let dirs = AppDirs::rooted_at(root.path());
        assert_eq!(dirs.own_place(), None);
    }
}
