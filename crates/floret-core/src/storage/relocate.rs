//! Moves settings and notes together, or deletes them.
//!
//! A move into the folder next to the program ([`AppDirs::own_place`]) takes four steps, so
//! that the notes are always whole in one of the two places, whatever happens in between:
//!
//! 1. Nobody may write any more ([`FsNoteStore::hold_off_writers`]).
//! 2. [`CopiedAppDirs`] is a checked copy, which then takes its place in one step.
//! 3. The old place gets the mark that says where to look now ([`WriterHold::mark_moved`]).
//! 4. [`clear_left_app_dirs`] moves the old files to the trash.
//!
//! [`move_app_dirs`] does all of it. The app does the same step by step, because it goes on
//! running meanwhile. The mark stays for a day ([`finish_move`]).
//!
//! [`WriterHold::mark_moved`]: super::WriterHold::mark_moved

use std::ffi::OsStr;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use tempfile::TempDir;

use super::app_dirs::is_empty_folder;
use super::migrate::{CopyLog, DATA_DIRS, DATA_FILES, migrate_data_dir, remove_even_if_read_only};
use super::{
    AppDirs, DeleteMode, FsNoteStore, LOCK_FILE_NAME, MOVED_MARKER_FILE_NAME, OWN_FOLDER_NAME,
    is_same_folder, is_temp_file_name, moved_to,
};
use crate::config::AppConfig;
use crate::error::{CoreError, Result};

/// Start of the name of the folder in which a copy is made. The Windows installer deletes
/// what begins with `.floret-`, should a crash leave it there.
const WORK_FOLDER_PREFIX: &str = ".floret-move-";

/// How long the old place says where everything has gone. A `floret-cli mcp` that an AI tool
/// keeps running finds the new place by that. One of Floret 1.0 cannot, but at least does not
/// begin a new library in the old place.
const MARK_LIFETIME: Duration = Duration::from_hours(24);

/// A copy that is older than this is not being made any more.
const COPY_LIFETIME: Duration = Duration::from_hours(1);

/// Moves the settings in `from` to `to`, and the notes, too, unless they are in a folder that
/// the user has chosen. Fails without a change if `to` has something in it.
///
/// The app must not be running: it would go on with the old place. The old files end up as
/// `mode` says. If only that fails, the move is done nevertheless.
pub fn move_app_dirs(from: &AppDirs, to: &AppDirs, mode: DeleteMode) -> Result<()> {
    let hold = if has_notes_of_its_own(from)? {
        Some(FsNoteStore::open(&from.data_dir)?.hold_off_writers()?)
    } else {
        None
    };
    CopiedAppDirs::new(from, to)?.put_in_place()?;
    if let Some(hold) = hold {
        hold.mark_moved(&to.data_dir)?;
    }
    if let Err(error) = clear_left_app_dirs(from, mode) {
        tracing::warn!(folder = %from.data_dir.display(), %error, "could not clear the old folder");
    }
    Ok(())
}

/// Whether the notes are where the settings are, and not in a folder that the user has chosen.
fn has_notes_of_its_own(dirs: &AppDirs) -> Result<bool> {
    let config = AppConfig::load(&dirs.config_file())?;
    Ok(is_same_folder(
        &config.effective_data_dir(dirs),
        &dirs.data_dir,
    ))
}

/// A checked copy of what [`move_app_dirs`] moves, next to the place it is for. Nobody takes
/// it for a library there, also after a crash. Dropping it deletes it.
#[derive(Debug)]
pub struct CopiedAppDirs {
    work_folder: TempDir,
    place: AppDirs,
    has_notes: bool,
}

impl CopiedAppDirs {
    /// Copies the settings in `from`, and the notes unless they are somewhere else. `from`
    /// stays as it is, and nothing may write there until the copy is in its place.
    pub fn new(from: &AppDirs, to: &AppDirs) -> Result<Self> {
        let target = &to.data_dir;
        if target.exists() && !is_empty_folder(target) {
            let message = format!("{} is not empty", target.display());
            return Err(CoreError::Migration(message));
        }
        let parent = target.parent().unwrap_or(target);
        std::fs::create_dir_all(parent).map_err(|e| CoreError::io(parent, e))?;
        let copied = Self {
            work_folder: tempfile::Builder::new()
                .prefix(WORK_FOLDER_PREFIX)
                .tempdir_in(parent)
                .map_err(|e| CoreError::io(parent, e))?,
            place: to.clone(),
            has_notes: has_notes_of_its_own(from)?,
        };

        let copy = copied.copy();
        if copied.has_notes {
            migrate_data_dir(&from.data_dir, &copy.data_dir)?;
        }
        let mut log = CopyLog::default();
        log.create_dir_all(&copy.config_dir)?;
        for file in config_files(from)? {
            let name = file.file_name().unwrap_or_default();
            log.copy_file(&file, &copy.config_dir.join(name))?;
        }
        let mut config = AppConfig::load(&copy.config_file())?;
        if copied.has_notes && config.data_dir_override.take().is_some() {
            config.save(&copy.config_file())?;
        }
        Ok(copied)
    }

    fn copy(&self) -> AppDirs {
        AppDirs::together_in(self.work_folder.path().join(OWN_FOLDER_NAME))
    }

    /// Whether the notes are in the copy, too.
    pub const fn has_notes(&self) -> bool {
        self.has_notes
    }

    /// From now on, this is where Floret finds settings and notes.
    pub fn put_in_place(self) -> Result<AppDirs> {
        put_in_place(&self.copy().data_dir, &self.place.data_dir)?;
        Ok(self.place)
    }
}

/// The settings, what the app has kept of damaged ones, and what it remembers of the last
/// time.
fn config_files(dirs: &AppDirs) -> Result<Vec<PathBuf>> {
    let config_file = dirs.config_file();
    let name = config_file.file_name().unwrap_or_default();
    let session_file = dirs.session_file();
    let belongs_to_it = |other: &OsStr| {
        let rest = other.to_str().zip(name.to_str());
        rest.and_then(|(other, name)| other.strip_prefix(name))
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(".corrupt-"))
            || session_file.file_name() == Some(other)
    };
    let entries = match std::fs::read_dir(&dirs.config_dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(CoreError::io(&dirs.config_dir, e)),
    };
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| CoreError::io(&dirs.config_dir, e))?;
        if belongs_to_it(&entry.file_name()) && entry.path().is_file() {
            files.push(entry.path());
        }
    }
    Ok(files)
}

/// Renames a folder that has just been filled. `to` may be there, but empty.
fn put_in_place(from: &Path, to: &Path) -> Result<()> {
    if to.exists() {
        std::fs::remove_dir(to).map_err(|e| CoreError::io(to, e))?;
    }
    // On Windows, a virus scanner or the search index that looks into a new file keeps the
    // folder from being renamed for a moment.
    let mut attempts_left = if cfg!(windows) { 50 } else { 0 };
    loop {
        match std::fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(error) if attempts_left == 0 => return Err(CoreError::io(to, error)),
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
        attempts_left -= 1;
    }
}

/// Removes the files of Floret from `left` after everything has moved away from there. What
/// says so stays, see [`finish_move`].
pub fn clear_left_app_dirs(left: &AppDirs, mode: DeleteMode) -> Result<()> {
    let mut paths = config_files(left)?;
    // Without the mark, this is not where the notes of these settings were.
    let is_marked = left.moved_to().is_some();
    if is_marked {
        paths.extend(library_paths(left));
    }
    remove_all(&paths, mode)?;
    if !is_marked {
        remove_if_empty(left);
    }
    Ok(())
}

/// What is there of a library in `dirs`.
fn library_paths(dirs: &AppDirs) -> impl Iterator<Item = PathBuf> {
    let names = DATA_DIRS.into_iter().chain(DATA_FILES);
    names
        .map(|name| dirs.data_dir.join(name))
        .filter(|path| path.exists())
}

fn remove_all(paths: &[PathBuf], mode: DeleteMode) -> Result<()> {
    match mode {
        DeleteMode::Trash if paths.is_empty() => Ok(()),
        DeleteMode::Trash => trash::delete_all(paths).map_err(|source| CoreError::Trash {
            path: paths[0].clone(),
            source,
        }),
        DeleteMode::Permanent => {
            // One that is in use is no reason to keep the others.
            let mut result = Ok(());
            for path in paths {
                let removed = if path.is_dir() {
                    std::fs::remove_dir_all(path)
                } else {
                    remove_even_if_read_only(path)
                };
                if let Err(error) = removed {
                    result = result.and_then(|()| Err(CoreError::io(path, error)));
                }
            }
            result
        }
    }
}

/// Cleans up in the platform's folder if everything has moved from there to `here`. For the
/// start of the app: the last one may have ended too early, and a day later nobody needs the
/// mark any more.
pub fn finish_move(here: &AppDirs, mode: DeleteMode) {
    if let Ok(left) = AppDirs::from_platform() {
        finish_move_from(&left, here, mode, MARK_LIFETIME);
    }
    if let Some(own) = AppDirs::beside_program() {
        delete_unfinished_copies(&own, COPY_LIFETIME);
    }
}

/// Deletes copies for the place `to` that a crash has left behind.
fn delete_unfinished_copies(to: &AppDirs, min_age: Duration) {
    let folder = to.data_dir.parent().map(std::fs::read_dir);
    for entry in folder.into_iter().flatten().flatten().flatten() {
        let name = entry.file_name();
        let is_copy = name
            .to_str()
            .is_some_and(|name| name.starts_with(WORK_FOLDER_PREFIX));
        // `floret-cli setup data move` may be at it right now.
        if is_copy && is_older_than(&entry.path(), min_age) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

fn is_older_than(path: &Path, min_age: Duration) -> bool {
    let modified = std::fs::metadata(path).and_then(|metadata| metadata.modified());
    modified.is_ok_and(|time| {
        SystemTime::now()
            .duration_since(time)
            .is_ok_and(|age| age >= min_age)
    })
}

fn finish_move_from(left: &AppDirs, here: &AppDirs, mode: DeleteMode, mark_lifetime: Duration) {
    if !has_moved_here(left, here) {
        return;
    }
    if let Err(error) = clear_left_app_dirs(left, mode) {
        tracing::warn!(folder = %left.data_dir.display(), %error, "could not clear the old folder");
        return;
    }
    let marker = left.data_dir.join(MOVED_MARKER_FILE_NAME);
    if is_older_than(&marker, mark_lifetime) {
        let _ = std::fs::remove_file(&marker);
        remove_if_empty(left);
    }
}

/// Whether the notes in `here` have come from `left`.
fn has_moved_here(left: &AppDirs, here: &AppDirs) -> bool {
    left != here
        && moved_to(&left.data_dir)
            .ok()
            .flatten()
            .is_some_and(|target| is_same_folder(&target, &here.data_dir))
}

/// Removes the folders if nothing but the skeleton of a library is in them.
fn remove_if_empty(dirs: &AppDirs) {
    for name in DATA_DIRS {
        let _ = std::fs::remove_dir(dirs.data_dir.join(name));
    }
    let lock_file = dirs.data_dir.join(LOCK_FILE_NAME);
    let is_all = std::fs::read_dir(&dirs.data_dir)
        .is_ok_and(|entries| entries.flatten().all(|entry| entry.path() == lock_file));
    if is_all {
        let _ = std::fs::remove_file(lock_file);
        let _ = std::fs::remove_dir(&dirs.data_dir);
    }
    let _ = std::fs::remove_dir(&dirs.config_dir);
}

/// Deletes the settings and notes in `dirs` for good, and what is left in the platform's
/// folder if they have come from there. What others have put there stays. So do notes in a
/// folder that the user has chosen, and then also those in `dirs`, unless they are the old
/// copy of a move from there.
///
/// Goes on after an error, and returns the first one.
pub fn delete_app_dirs(dirs: &AppDirs) -> Result<()> {
    let left = AppDirs::from_platform().ok();
    let left = left.filter(|left| has_moved_here(left, dirs));
    let deleted = delete_one(dirs);
    let left_deleted = left.as_ref().map_or(Ok(()), delete_one);
    deleted.and(left_deleted)
}

fn delete_one(dirs: &AppDirs) -> Result<()> {
    // Writers have to wait, and then find nothing to write into.
    let hold = dirs
        .notes_dir()
        .is_dir()
        .then(|| FsNoteStore::open(&dirs.data_dir)?.hold_off_writers());
    if let Some(Err(error)) = &hold {
        tracing::warn!(%error, "deleting a library without a hold on it");
    }
    let mut paths = config_files(dirs)?;
    // Damaged settings do not say it. Then these are most likely the notes.
    let is_another_library =
        has_notes_of_its_own(dirs).is_ok_and(|has_notes| !has_notes) && dirs.moved_to().is_none();
    if !is_another_library {
        paths.extend(library_paths(dirs));
    }
    let own_files = [LOCK_FILE_NAME, MOVED_MARKER_FILE_NAME];
    paths.extend(own_files.map(|name| dirs.data_dir.join(name)));
    for folder in [&dirs.data_dir, &dirs.config_dir] {
        let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
        paths.extend(
            entries
                .filter(|entry| entry.file_name().to_str().is_some_and(is_temp_file_name))
                .map(|entry| entry.path()),
        );
    }
    paths.retain(|path| path.exists());
    paths.sort_unstable();
    paths.dedup();
    let result = remove_all(&paths, DeleteMode::Permanent);
    drop(hold);
    for folder in [&dirs.data_dir, &dirs.config_dir] {
        // Fails if something of somebody else is in there.
        let _ = std::fs::remove_dir(folder);
    }
    result
}

#[cfg(test)]
mod tests {
    use std::assert_matches;

    use super::*;
    use crate::model::{Note, NoteColor};
    use crate::storage::{NOTES_DIR_NAME, NoteStore as _};

    /// The place that is moved away from, with settings and a note, and the new one.
    fn places(root: &Path) -> (AppDirs, AppDirs, Note) {
        let old = AppDirs::together_in(root.join("roaming").join("floret"));
        let new = AppDirs::together_in(root.join("program").join(OWN_FOLDER_NAME));
        let config = AppConfig {
            default_note_color: NoteColor::Blue,
            ..AppConfig::default()
        };
        config.save(&old.config_file()).expect("save settings");
        let kept = old.config_dir.join("config.json.corrupt-1");
        std::fs::write(kept, "{").expect("write");
        std::fs::write(old.session_file(), "{}").expect("write");
        let store = FsNoteStore::open(&old.data_dir).expect("open");
        let note = Note::new("# Move me");
        store.save(&note).expect("save");
        std::fs::write(store.images_dir().join("a.png"), "png").expect("image");
        (old, new, note)
    }

    fn names_in(folder: &Path) -> Vec<String> {
        let entries = std::fs::read_dir(folder).expect("read");
        let mut names: Vec<_> = entries
            .map(|entry| {
                let name = entry.expect("entry").file_name();
                name.to_string_lossy().into_owned()
            })
            .collect();
        names.sort_unstable();
        names
    }

    #[test]
    fn settings_and_notes_move_together() {
        let root = tempfile::tempdir().expect("tempdir");
        let (old, new, note) = places(root.path());
        let lingering = FsNoteStore::open(&old.data_dir).expect("open");
        let strangers = old.data_dir.join("notes.zip");
        std::fs::write(&strangers, "a backup").expect("write");

        move_app_dirs(&old, &new, DeleteMode::Permanent).expect("move");
        let config = AppConfig::load(&new.config_file()).expect("settings");
        assert_eq!(config.default_note_color, NoteColor::Blue);
        assert!(new.config_dir.join("config.json.corrupt-1").is_file());
        let store = FsNoteStore::open(&new.data_dir).expect("open");
        assert_eq!(store.load(note.id).expect("load"), note);
        assert!(store.images_dir().join("a.png").is_file());
        assert_eq!(names_in(&root.path().join("program")), [OWN_FOLDER_NAME]);

        // Only what does not belong to Floret is still there, and the way to the new place.
        assert_eq!(
            names_in(&old.data_dir),
            [MOVED_MARKER_FILE_NAME, LOCK_FILE_NAME, "notes.zip"]
        );
        assert_matches!(
            lingering.save(&note),
            Err(CoreError::DataDirMoved { to, .. }) if to == new.data_dir
        );
        assert!(new.is_in_use() && !old.is_in_use());

        // Nobody else's files are lost if they are where the new place would be.
        assert_matches!(
            move_app_dirs(&new, &old, DeleteMode::Permanent),
            Err(CoreError::Migration(_))
        );
        assert_eq!(store.load(note.id).expect("still here"), note);
    }

    #[test]
    fn notes_in_a_chosen_folder_stay_there() {
        let root = tempfile::tempdir().expect("tempdir");
        let (old, new, _) = places(root.path());
        let chosen = root.path().join("chosen");
        let store = FsNoteStore::open(&chosen).expect("open");
        store.save(&Note::new("elsewhere")).expect("save");
        let choose = |folder: &Path| {
            let config = AppConfig {
                data_dir_override: Some(folder.to_owned()),
                ..AppConfig::default()
            };
            config.save(&old.config_file()).expect("save settings");
        };
        choose(&chosen);
        // The empty folder of somebody who has built Floret.
        std::fs::create_dir_all(&new.data_dir).expect("mkdir");

        move_app_dirs(&old, &new, DeleteMode::Permanent).expect("move");
        let config = AppConfig::load(&new.config_file()).expect("settings");
        assert_eq!(config.effective_data_dir(&new), chosen);
        assert_eq!(store.list().expect("list").len(), 1);
        assert!(!new.notes_dir().exists());
        // Not the notes of these settings, so nobody has said what to do with them.
        assert!(old.notes_dir().is_dir() && !old.config_file().exists());

        // A choice that means the usual place is none.
        std::fs::remove_dir_all(&new.data_dir).expect("remove");
        choose(&old.data_dir.join(".").join(NOTES_DIR_NAME).join(".."));
        move_app_dirs(&old, &new, DeleteMode::Permanent).expect("move");
        let config = AppConfig::load(&new.config_file()).expect("settings");
        assert_eq!(config.data_dir_override, None);
        assert!(new.notes_dir().is_dir() && !old.notes_dir().exists());
    }

    #[test]
    fn a_move_that_fails_changes_nothing() {
        let root = tempfile::tempdir().expect("tempdir");
        let (old, new, note) = places(root.path());
        let before = names_in(&old.data_dir);
        std::fs::create_dir_all(&new.data_dir).expect("mkdir");
        let save_game = new.data_dir.join("game.sav");
        std::fs::write(&save_game, "level 3").expect("write");
        assert_matches!(
            move_app_dirs(&old, &new, DeleteMode::Permanent),
            Err(CoreError::Migration(_))
        );
        std::fs::remove_file(&save_game).expect("remove");

        std::fs::write(old.config_file(), "{ broken").expect("write");
        assert_matches!(
            move_app_dirs(&old, &new, DeleteMode::Permanent),
            Err(CoreError::Json { .. })
        );
        assert_eq!(names_in(&root.path().join("program")), [OWN_FOLDER_NAME]);
        assert!(names_in(&new.data_dir).is_empty());
        let mut after = names_in(&old.data_dir);
        after.retain(|name| name != LOCK_FILE_NAME);
        assert_eq!(after, {
            let mut before = before;
            before.retain(|name| name != LOCK_FILE_NAME);
            before
        });
        let store = FsNoteStore::open(&old.data_dir).expect("open");
        assert_eq!(store.load(note.id).expect("load"), note);
    }

    #[test]
    fn a_move_that_was_cut_short_is_finished_later() {
        let root = tempfile::tempdir().expect("tempdir");
        let (old, new, _) = places(root.path());
        let hold = FsNoteStore::open(&old.data_dir)
            .and_then(|store| store.hold_off_writers())
            .expect("hold");
        let copied = CopiedAppDirs::new(&old, &new).expect("copy");
        assert!(!new.is_in_use() && copied.has_notes());
        copied.put_in_place().expect("a new place");
        hold.mark_moved(&new.data_dir).expect("mark");
        // The app has ended here.
        assert!(old.notes_dir().is_dir());

        let finish = |here: &AppDirs, mark_lifetime| {
            finish_move_from(&old, here, DeleteMode::Permanent, mark_lifetime);
        };
        let another_copy = AppDirs::together_in(root.path().join("other").join(OWN_FOLDER_NAME));
        finish(&another_copy, Duration::ZERO);
        assert!(old.notes_dir().is_dir(), "not that one's business");
        finish(&new, MARK_LIFETIME);
        assert!(!old.notes_dir().exists() && !old.config_file().exists());
        assert!(old.moved_to().is_some(), "somebody may need it");

        // An old version has tried to begin a library.
        FsNoteStore::open(&old.data_dir).expect("open");
        finish(&new, Duration::ZERO);
        assert!(!old.data_dir.exists());
        assert!(new.is_in_use());
    }

    #[test]
    fn a_copy_that_was_never_finished_is_deleted() {
        let root = tempfile::tempdir().expect("tempdir");
        let (old, new, _) = places(root.path());
        let copied = CopiedAppDirs::new(&old, &new).expect("copy");
        // As if the program had crashed here.
        let left = copied.work_folder.keep();
        let program = root.path().join("program").join("floret.exe");
        std::fs::write(&program, "MZ").expect("write");

        delete_unfinished_copies(&new, COPY_LIFETIME);
        assert!(left.is_dir(), "somebody may be at it");
        delete_unfinished_copies(&new, Duration::ZERO);
        assert!(!left.exists());
        assert!(program.is_file());
    }

    #[test]
    fn everything_can_be_deleted_except_what_is_not_florets() {
        let root = tempfile::tempdir().expect("tempdir");
        let (old, _, note) = places(root.path());
        let lingering = FsNoteStore::open(&old.data_dir).expect("open");
        let strangers = old.data_dir.join("notes.zip");
        std::fs::write(&strangers, "a backup").expect("write");
        std::fs::write(old.data_dir.join(".floret-x.tmp"), "half").expect("write");
        delete_one(&old).expect("delete");
        assert_eq!(names_in(&old.data_dir), ["notes.zip"]);

        std::fs::remove_file(&strangers).expect("remove");
        lingering.list().expect("an empty folder");
        delete_one(&old).expect("delete");
        assert!(!old.data_dir.exists());
        assert!(lingering.save(&note).expect_err("gone").is_not_found());
        assert!(!old.data_dir.exists(), "it does not come back");
    }

    #[test]
    fn deleting_spares_notes_in_a_chosen_folder() {
        let root = tempfile::tempdir().expect("tempdir");
        let (dirs, _, note) = places(root.path());
        let chosen = root.path().join("chosen");
        let chosen_store = FsNoteStore::open(&chosen).expect("open");
        chosen_store.save(&Note::new("elsewhere")).expect("save");
        let config = AppConfig {
            data_dir_override: Some(chosen.clone()),
            ..AppConfig::default()
        };
        config.save(&dirs.config_file()).expect("save settings");
        delete_one(&dirs).expect("delete");
        assert!(!dirs.config_file().exists());
        assert_eq!(chosen_store.list().expect("list").len(), 1);
        // Nobody has moved from this library, so it is not an old copy.
        let store = FsNoteStore::open(&dirs.data_dir).expect("open");
        assert_eq!(store.load(note.id).expect("load"), note);

        config.save(&dirs.config_file()).expect("save settings");
        let hold = store.hold_off_writers().expect("hold");
        hold.mark_moved(&chosen).expect("mark");
        delete_one(&dirs).expect("delete");
        assert!(!dirs.data_dir.exists());
        assert_eq!(chosen_store.list().expect("list").len(), 1);
    }
}
