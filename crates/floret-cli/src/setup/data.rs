//! `setup data`: where settings and notes are, and how they get into Floret's folder or are
//! deleted. The installers and uninstallers use it, so what they ask about and what happens
//! is decided by the version of Floret that is installed.

use std::fmt::Write as _;
use std::io::{BufRead as _, BufReader, Read, Write as _};
use std::path::{Path, PathBuf};

use floret_core::config::AppConfig;
use floret_core::storage::{
    AppDirs, DeleteMode, FsNoteStore, NOTES_DIR_NAME, delete_app_dirs, is_same_folder,
    move_app_dirs,
};
use floret_platform::single_instance::InstanceMessage;
use serde_json::{Value, json};

use crate::args::DataSetup;
use crate::context::{NotifyMode, app_dirs};
use crate::error::{CliError, CliResult, ErrorKind};
use crate::output::Report;

/// The options outside of `setup data` that matter for it.
pub struct Options {
    pub home: Option<PathBuf>,
    pub data_dir: Option<PathBuf>,
    pub no_notify: bool,
    pub instance_key: Option<String>,
}

pub fn run(
    command: DataSetup,
    options: Options,
    stdin: &mut impl Read,
    is_terminal: bool,
) -> CliResult<Report> {
    // Whoever names a folder does not expect that another one is deleted.
    if options.data_dir.is_some() {
        return Err(CliError::usage(
            "`setup data` is about settings and notes together; use --home, not --data-dir",
        ));
    }
    let dirs = app_dirs(options.home.as_deref())?;
    match command {
        DataSetup::Status => {
            let place = Place::new(dirs)?;
            Ok(Report::new(place.json()?, place.text()?))
        }
        DataSetup::Move { permanent } => {
            let place = Place::new(dirs)?;
            place.move_to_program(options, permanent)
        }
        DataSetup::Delete { yes } => {
            // Damaged settings are no reason to keep them. A folder that they name stays.
            let place = Place::new(dirs.clone()).unwrap_or_else(|_| Place::unread(dirs));
            if !yes && !is_confirmed(&place, stdin, is_terminal)? {
                return Ok(Report::new(
                    json!({ "deleted": false }),
                    "Nothing deleted.\n",
                ));
            }
            place.delete(options)
        }
    }
}

/// Where this `floret-cli` finds settings and notes.
struct Place {
    dirs: AppDirs,
    /// The folder with the notes, which the settings can put anywhere.
    data_dir: PathBuf,
}

impl Place {
    fn new(dirs: AppDirs) -> CliResult<Self> {
        let config = AppConfig::load(&dirs.config_file())?;
        Ok(Self {
            data_dir: config.effective_data_dir(&dirs),
            dirs,
        })
    }

    fn unread(dirs: AppDirs) -> Self {
        Self {
            data_dir: dirs.data_dir.clone(),
            dirs,
        }
    }

    /// The folder with the notes, if the user has chosen it.
    fn chosen_folder(&self) -> Option<&Path> {
        (!is_same_folder(&self.data_dir, &self.dirs.data_dir)).then_some(&self.data_dir)
    }

    /// Without beginning a library, which opening it would do.
    fn note_count(&self) -> CliResult<usize> {
        if !self.data_dir.join(NOTES_DIR_NAME).is_dir() {
            return Ok(0);
        }
        Ok(FsNoteStore::open(&self.data_dir)?.list_all()?.ids().count())
    }

    /// The uninstaller for Windows reads this, also one of an older version.
    fn json(&self) -> CliResult<Value> {
        let own_place = self.dirs.own_place();
        Ok(json!({
            "config_path": self.dirs.config_file().to_string_lossy(),
            "data_dir": self.data_dir.to_string_lossy(),
            "note_count": self.note_count()?,
            "chosen_folder": self.chosen_folder().is_some(),
            // Where `setup data move` would bring them, unless they are there already.
            "own_folder": own_place.map(|own| own.data_dir.to_string_lossy().into_owned()),
        }))
    }

    fn text(&self) -> CliResult<String> {
        let mut text = format!(
            "Settings: {}\nNotes:    {} ({})\n",
            self.dirs.config_file().display(),
            self.data_dir.display(),
            self.note_count()?,
        );
        if let Some(own) = self.dirs.own_place() {
            let _ = writeln!(
                text,
                "\n`floret-cli setup data move` brings them into Floret's folder: {}",
                own.data_dir.display()
            );
        }
        Ok(text)
    }

    /// The app would go on with the old folder, and write to it when it quits.
    fn ensure_app_is_closed(&self, options: Options) -> CliResult<()> {
        let app = NotifyMode::resolve(
            options.home.as_deref(),
            None,
            &self.data_dir,
            options.no_notify,
            options.instance_key,
        );
        if app.notify(&InstanceMessage::Reload)? {
            return Err(CliError::new(
                ErrorKind::Conflict,
                "Floret is running; quit it first (its settings can move everything, too, \
                 under Storage)",
            ));
        }
        Ok(())
    }

    fn move_to_program(self, options: Options, permanent: bool) -> CliResult<Report> {
        let Some(own) = self.dirs.own_place() else {
            if AppDirs::beside_program().as_ref() != Some(&self.dirs) {
                return Err(CliError::invalid(format!(
                    "this copy of Floret has no folder of its own for settings and notes; they \
                     stay in {}",
                    self.dirs.config_dir.display()
                )));
            }
            let text = format!("They are there already.\n{}", self.text()?);
            return Ok(Report::new(with(self.json()?, "changed", false), text));
        };
        self.ensure_app_is_closed(options)?;
        let mode = if permanent {
            DeleteMode::Permanent
        } else {
            DeleteMode::Trash
        };
        move_app_dirs(&self.dirs, &own, mode)?;
        let place = Self::new(own)?;
        let text = format!("Moved into Floret's folder.\n{}", place.text()?);
        Ok(Report::new(with(place.json()?, "changed", true), text))
    }

    fn delete(self, options: Options) -> CliResult<Report> {
        self.ensure_app_is_closed(options)?;
        delete_app_dirs(&self.dirs)?;
        let mut kept: Vec<_> = [&self.data_dir, &self.dirs.data_dir]
            .into_iter()
            .filter(|folder| folder.join(NOTES_DIR_NAME).is_dir())
            .map(|folder| folder.to_string_lossy())
            .collect();
        kept.dedup();
        let mut text = "Deleted.\n".to_owned();
        for folder in &kept {
            let _ = writeln!(text, "There are still notes in {folder}");
        }
        let json = json!({ "deleted": true, "kept_notes": kept });
        Ok(Report::new(json, text))
    }
}

fn with(mut json: Value, name: &str, value: bool) -> Value {
    json[name] = json!(value);
    json
}

fn is_confirmed(place: &Place, stdin: &mut impl Read, is_terminal: bool) -> CliResult<bool> {
    if !is_terminal {
        return Err(CliError::usage(
            "there is nobody to ask here; pass --yes to delete everything without a question",
        ));
    }
    let question = question(place)?;
    // Not on stdout, which is for the result.
    let mut stderr = std::io::stderr();
    write!(stderr, "{question}")
        .and_then(|()| stderr.flush())
        .map_err(|error| CliError::new(ErrorKind::Io, format!("could not ask: {error}")))?;
    let mut answer = String::new();
    BufReader::new(stdin)
        .read_line(&mut answer)
        .map_err(|error| CliError::new(ErrorKind::Io, format!("failed to read stdin: {error}")))?;
    Ok(answer.trim().eq_ignore_ascii_case("yes"))
}

fn question(place: &Place) -> CliResult<String> {
    let settings = place.dirs.config_file();
    let settings = settings.display();
    let notes = place.dirs.data_dir.display();
    Ok(match place.chosen_folder() {
        Some(folder) => format!(
            "This deletes for good:\n  \
             Settings: {settings}\n  \
             Notes:    only an old copy, if one was left in {notes}\n\
             Your notes stay in {}, the folder you chose for them.\n\
             Type yes to go on: ",
            folder.display()
        ),
        None => format!(
            "This deletes for good:\n  \
             Settings: {settings}\n  \
             Notes:    {notes} ({}), with their images, earlier versions and boards\n\
             Type yes to go on: ",
            place.note_count()?
        ),
    })
}

#[cfg(test)]
mod tests {
    use floret_core::model::Note;
    use floret_core::storage::NoteStore as _;

    use super::*;

    fn options(home: &Path) -> Options {
        Options {
            home: Some(home.to_owned()),
            data_dir: None,
            no_notify: false,
            instance_key: None,
        }
    }

    fn delete(home: &Path, yes: bool, answer: Option<&str>) -> CliResult<Report> {
        let mut stdin = answer.unwrap_or_default().as_bytes();
        let command = DataSetup::Delete { yes };
        run(command, options(home), &mut stdin, answer.is_some())
    }

    #[test]
    fn nothing_is_deleted_without_a_clear_yes() {
        let home = tempfile::tempdir().expect("home");
        let dirs = AppDirs::rooted_at(home.path());
        FsNoteStore::open(&dirs.data_dir)
            .and_then(|store| store.save(&Note::new("keep me")))
            .expect("save");

        let error = delete(home.path(), false, None)
            .err()
            .expect("nobody there");
        assert_eq!(error.kind, ErrorKind::Usage);
        for answer in ["", "\n", "y\n", "no\n"] {
            let report = delete(home.path(), false, Some(answer)).expect("a no");
            assert_eq!(report.json, json!({ "deleted": false }));
        }
        let place = Place::new(dirs.clone()).expect("settings");
        assert_eq!(place.note_count().expect("notes"), 1);
        let question = question(&place).expect("question");
        let folder = dirs.data_dir.display();
        assert!(question.contains(&format!("\n  Notes:    {folder} (1), ")));
        assert!(question.contains(&*dirs.config_file().to_string_lossy()));

        let report = delete(home.path(), false, Some("Yes\n")).expect("a yes");
        assert_eq!(report.json, json!({ "deleted": true, "kept_notes": [] }));
        assert!(!dirs.data_dir.exists());
        // Nothing left to delete is what was asked for.
        delete(home.path(), true, None).expect("again");
        assert!(!dirs.data_dir.exists());
    }

    #[test]
    fn a_folder_with_notes_alone_is_refused() {
        let home = tempfile::tempdir().expect("home");
        let dirs = AppDirs::rooted_at(home.path());
        FsNoteStore::open(&dirs.data_dir).expect("open");
        let options = Options {
            data_dir: Some(home.path().join("other")),
            ..options(home.path())
        };
        let command = DataSetup::Delete { yes: true };
        let error = run(command, options, &mut std::io::empty(), false)
            .err()
            .expect("which one is meant?");
        assert_eq!(error.kind, ErrorKind::Usage);
        assert!(dirs.notes_dir().exists());
    }

    #[test]
    fn damaged_settings_can_be_deleted() {
        let home = tempfile::tempdir().expect("home");
        let dirs = AppDirs::rooted_at(home.path());
        std::fs::create_dir_all(&dirs.config_dir).expect("mkdir");
        std::fs::write(dirs.config_file(), "{ broken").expect("write");
        let mut stdin = std::io::empty();
        run(DataSetup::Status, options(home.path()), &mut stdin, false)
            .err()
            .expect("it cannot be told where the notes are");
        delete(home.path(), true, None).expect("delete");
        assert!(!dirs.config_dir.exists());
    }

    #[test]
    fn notes_in_a_chosen_folder_are_told_apart() {
        let home = tempfile::tempdir().expect("home");
        let chosen = tempfile::tempdir().expect("chosen");
        let dirs = AppDirs::rooted_at(home.path());
        let config = AppConfig {
            data_dir_override: Some(chosen.path().to_owned()),
            ..AppConfig::default()
        };
        config.save(&dirs.config_file()).expect("save settings");
        FsNoteStore::open(chosen.path())
            .and_then(|store| store.save(&Note::new("elsewhere")))
            .expect("save");

        let mut stdin = std::io::empty();
        let status = run(DataSetup::Status, options(home.path()), &mut stdin, false);
        let status = status.expect("status").json;
        assert_eq!(status["note_count"], 1);
        assert_eq!(status["chosen_folder"], true);
        assert_eq!(status["own_folder"], Value::Null);
        let question = question(&Place::new(dirs).expect("settings")).expect("question");
        let stays = format!("Your notes stay in {}, ", chosen.path().display());
        assert!(question.contains(&stays), "{question}");

        let report = delete(home.path(), true, None).expect("delete");
        let folder = chosen.path().to_string_lossy();
        assert_eq!(report.json["kept_notes"], json!([folder]));
        assert!(report.text.contains(&*folder));
        assert!(chosen.path().join(NOTES_DIR_NAME).is_dir());
    }
}
