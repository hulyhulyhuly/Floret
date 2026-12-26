//! The files of boards, and boards as JSON Canvas files of other programs.

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use serde::Serialize;

use super::fs_store::{image_extension, is_safe_image_file_name, note_from_file, read_bounded};
use super::{
    BOARDS_DIR_NAME, DeleteMode, FsNoteStore, IMAGES_DIR_NAME, MAX_IMAGE_BYTES, MAX_IMPORT_BYTES,
    file_stem_for, json_keeping_unknown_fields, remove_file, strip_bom, write_atomic,
};
use crate::boards::json_canvas::{Canvas, Content, EXTENSION, Edge, Node, NoteFile};
use crate::boards::{Board, BoardId, Card, shortened};
use crate::error::{CoreError, Result};
use crate::links::{LinkDirection, LinkGraph, LinkedPair};
use crate::markdown::extract_local_images;
use crate::model::{CategoryName, Note, NoteId};

/// Version written into every file, for future migrations.
const SCHEMA_VERSION: u32 = 1;
/// The folder by which Obsidian knows a vault. The paths in its canvas files begin there.
const VAULT_MARKER: &str = ".obsidian";
/// How many folders of the same name an export makes, one next to the other.
const MAX_SAME_NAMES: usize = 1_000;

#[derive(Serialize)]
struct BoardFile<'a> {
    schema_version: u32,
    #[serde(flatten)]
    board: &'a Board,
}

/// A canvas file that has become a board; see [`FsNoteStore::import_canvas`].
#[derive(Debug, Clone, PartialEq)]
pub struct ImportedBoard {
    pub board: Board,
    /// How many notes were made for it. The others were there already.
    pub new_notes: usize,
    /// How much of the file has no place on a board, or could not be read.
    pub left_out: usize,
}

impl FsNoteStore {
    pub fn boards_dir(&self) -> PathBuf {
        self.data_dir().join(BOARDS_DIR_NAME)
    }

    fn board_path(&self, id: BoardId) -> PathBuf {
        self.boards_dir().join(format!("{id}.json"))
    }

    /// All boards, the one that was shown last first. One that cannot be read is left out
    /// with a warning.
    pub fn boards(&self) -> Result<Vec<Board>> {
        let _guard = self.read_guard()?;
        let dir = self.boards_dir();
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(CoreError::io(&dir, e)),
        };
        let mut boards = Vec::new();
        for entry in entries {
            let path = entry.map_err(|e| CoreError::io(&dir, e))?.path();
            let Some(id) = board_id_of(&path) else {
                continue;
            };
            match read(&path, id) {
                Ok(board) => boards.push(board),
                // Deleted by another program since the directory was read.
                Err(CoreError::BoardNotFound(_)) => {}
                Err(error) => {
                    tracing::warn!(path = %path.display(), %error, "skipping an unreadable board");
                }
            }
        }
        boards.sort_by(|a, b| b.shown_at.cmp(&a.shown_at).then(b.id.cmp(&a.id)));
        Ok(boards)
    }

    pub fn board(&self, id: BoardId) -> Result<Board> {
        let _guard = self.read_guard()?;
        read(&self.board_path(id), id)
    }

    /// Stores a new board.
    pub fn create_board(&self, board: &Board) -> Result<()> {
        let _guard = self.write_guard()?;
        write(&self.board_path(board.id), board)
    }

    /// Lets `change` edit a board and stores that, all under one exclusive lock; see
    /// [`Self::update_note`]. If `change` returns an error, nothing is written. Returns
    /// the board as now stored, and what `change` returned.
    ///
    /// `change` must not call back into this store: its in-process `RwLock`
    /// is not reentrant.
    pub fn update_board<T, E: From<CoreError>>(
        &self,
        id: BoardId,
        change: impl FnOnce(&mut Board) -> std::result::Result<T, E>,
    ) -> std::result::Result<(Board, T), E> {
        let _guard = self.write_guard()?;
        let path = self.board_path(id);
        let stored = read(&path, id)?;
        let mut board = stored.clone();
        let result = change(&mut board)?;
        if board != stored {
            write(&path, &board)?;
        }
        Ok((board, result))
    }

    /// Removes a board. Its notes stay, and so do the links between them.
    pub fn delete_board(&self, id: BoardId, mode: DeleteMode) -> Result<()> {
        let _guard = self.write_guard()?;
        let path = self.board_path(id);
        remove_file(&path, mode).map_err(|error| {
            let is_gone = error.is_not_found() || matches!(path.try_exists(), Ok(false));
            if is_gone {
                CoreError::BoardNotFound(id)
            } else {
                error
            }
        })
    }

    // ----- JSON Canvas -------------------------------------------------

    /// Writes a board for other programs: into a new folder in `into`, which is named
    /// like the board, a [JSON Canvas](https://jsoncanvas.org) file with the Markdown
    /// files of the notes and their images next to it. Returns the path of that file.
    pub fn export_board(&self, id: BoardId, into: &Path) -> Result<PathBuf> {
        let board = self.board(id)?;
        let on_board: Vec<NoteId> = board.cards().iter().map(|card| card.note).collect();
        // All notes, as a link in a text can name any of them.
        let notes = self.list_all()?.into_notes_with(&on_board)?;
        let links = LinkGraph::of(&notes).between(&on_board);
        let on_board: HashSet<_> = on_board.into_iter().collect();
        let notes: Vec<&Note> = notes
            .iter()
            .filter(|note| on_board.contains(&note.id))
            .collect();

        let stem = file_stem_for(board.name());
        let folder = create_folder(into, &stem)?;
        let written = self.write_canvas(&board, &notes, &links, &folder, &stem);
        if written.is_err()
            && let Err(error) = std::fs::remove_dir_all(&folder)
        {
            // It is new, so everything in it is ours.
            tracing::warn!(path = %folder.display(), %error, "could not remove a failed export");
        }
        written
    }

    fn write_canvas(
        &self,
        board: &Board,
        notes: &[&Note],
        links: &[LinkedPair],
        folder: &Path,
        stem: &str,
    ) -> Result<PathBuf> {
        let base = path_in_vault(folder);
        let mut names = HashSet::new();
        let mut files = HashMap::new();
        let mut images = HashSet::new();
        for note in notes {
            let name = unique_name(&file_stem_for(&note.display_title("")), &mut names);
            write_atomic(&folder.join(&name), note.body.as_bytes())?;
            files.insert(
                note.id,
                NoteFile {
                    path: format!("{base}{name}"),
                    color: note.color,
                },
            );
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

        let path = folder.join(format!("{stem}.{EXTENSION}"));
        let canvas = Canvas::of(board, &files, links);
        let json = serde_json::to_vec_pretty(&canvas).map_err(|e| CoreError::json(&path, e))?;
        write_atomic(&path, &json)?;
        Ok(path)
    }

    /// Makes a board of a [JSON Canvas](https://jsoncanvas.org) file. Its texts and the
    /// Markdown files it names become notes in `category` (`""` for uncategorized), and
    /// its lines become links.
    ///
    /// A note that a canvas has from this library ([`Self::export_board`]) is not made
    /// again, unless its text is a different one by now. Either all of it is imported or
    /// nothing, but what has no place on a board is left out.
    pub fn import_canvas(&self, path: &Path, category: &str) -> Result<ImportedBoard> {
        let category = match category.trim() {
            "" => None,
            name => Some(CategoryName::new(name)?),
        };
        let bytes = read_bounded(path, "canvas", MAX_IMPORT_BYTES)?;
        let canvas = Canvas::parse(&bytes).map_err(|e| CoreError::json(path, e))?;
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let name = shortened(&name);
        let board = Board::new(if name.is_empty() { "Canvas" } else { &name })?;
        let known = self.list_all()?.notes;

        let mut import = CanvasImport {
            store: self,
            files: CanvasFiles::new(path),
            known: known.iter().map(|note| (note.id, note)).collect(),
            board,
            new: Vec::new(),
            by_node: HashMap::new(),
            by_file: HashMap::new(),
            left_out: 0,
        };
        for node in &canvas.nodes {
            import.add_node(node)?;
        }
        let graph = LinkGraph::of(&known);
        let mut new_links = Vec::new();
        for edge in &canvas.edges {
            import.add_edge(edge, &graph, &mut new_links);
        }

        let CanvasImport {
            board,
            mut new,
            left_out,
            ..
        } = import;
        for note in &mut new {
            note.category = category
                .as_ref()
                .map(ToString::to_string)
                .unwrap_or_default();
        }
        self.store_imported(&board, &new, category.as_ref(), new_links)?;
        Ok(ImportedBoard {
            board,
            new_notes: new.len(),
            left_out,
        })
    }

    /// Stores an imported board with the notes that are new and the links that notes get
    /// which were there before: all of it, or nothing.
    fn store_imported(
        &self,
        board: &Board,
        new: &[Note],
        category: Option<&CategoryName>,
        new_links: Vec<NewLink>,
    ) -> Result<()> {
        let _guard = self.write_guard()?;
        let store = || {
            for note in new {
                self.write_note_unlocked(note, category)?;
            }
            write(&self.board_path(board.id), board)
        };
        if let Err(error) = store() {
            for note in new {
                // They are a moment old, and nobody else knows of them.
                if let Err(error) = self.delete_unlocked(note.id, DeleteMode::Permanent)
                    && !matches!(error, CoreError::NoteNotFound(_))
                {
                    tracing::warn!(id = %note.id, %error, "could not remove a note of a failed import");
                }
            }
            return Err(error);
        }
        // The board is there now. A line that is missing on it is no reason to give up.
        for NewLink { from, to, label } in new_links {
            let linked = self
                .update_note_unlocked::<CoreError>(from, |note| note.link_to(to, label.as_deref()));
            if let Err(error) = linked {
                tracing::warn!(%from, %to, %error, "could not link notes of an imported board");
            }
        }
        Ok(())
    }
}

/// A link from a note that was there before a canvas was imported.
struct NewLink {
    from: NoteId,
    to: NoteId,
    label: Option<String>,
}

/// A canvas that is becoming a board.
struct CanvasImport<'a> {
    store: &'a FsNoteStore,
    files: CanvasFiles,
    /// The notes that are there already.
    known: HashMap<NoteId, &'a Note>,
    board: Board,
    new: Vec<Note>,
    /// Which note a node of the canvas has become.
    by_node: HashMap<String, NoteId>,
    /// Which note a file has become. A canvas can show it several times, a board cannot.
    by_file: HashMap<PathBuf, NoteId>,
    left_out: usize,
}

impl CanvasImport<'_> {
    fn add_node(&mut self, node: &Node) -> Result<()> {
        let note = match &node.content {
            Content::Group { label } => {
                let title = shortened(label.as_deref().unwrap_or_default());
                self.board.add_frame(&title, node.area())?;
                return Ok(());
            }
            Content::Text { text } => Some(self.note(node, Note::new(text.as_str()))),
            Content::Link { url } => Some(self.note(node, Note::new(url.as_str()))),
            Content::File { file } => self.note_of_file(node, file),
            Content::Unknown => None,
        };
        let Some(note) = note else {
            self.left_out += 1;
            return Ok(());
        };
        self.by_node.insert(node.id.clone(), note);
        let area = node.area();
        self.board.add_cards([Card { note, area }])
    }

    /// The note for `node`: the one that is there already, if that says the same as `new`.
    fn note(&mut self, node: &Node, mut new: Note) -> NoteId {
        let known = node.id.parse().ok().and_then(|id| self.known.get(&id));
        if let Some(known) = known.filter(|known| known.body == new.body) {
            return known.id;
        }
        if let Some(color) = node.color() {
            new.color = color;
        }
        let id = new.id;
        self.new.push(new);
        id
    }

    fn note_of_file(&mut self, node: &Node, file: &str) -> Option<NoteId> {
        let path = self.files.find(file)?;
        if let Some(note) = self.by_file.get(&path) {
            return Some(*note);
        }
        let name = path.file_name()?.to_string_lossy().into_owned();
        let read = match image_extension(&name) {
            Some(extension) => read_bounded(&path, "image", MAX_IMAGE_BYTES)
                .and_then(|bytes| self.store.save_image_bytes(&bytes, extension))
                .map(|image| Note::new(format!("![]({image})"))),
            None => note_from_file(&path),
        };
        let new = read
            .inspect_err(|error| {
                tracing::warn!(path = %path.display(), %error, "leaving out a file of a canvas");
            })
            .ok()?;
        self.take_images(&new.body);
        let note = self.note(node, new);
        self.by_file.insert(path, note);
        Some(note)
    }

    /// Copies the images that a note of an exported board shows, unless they are here.
    fn take_images(&self, body: &str) {
        for image in extract_local_images(body) {
            let Ok(to) = self.store.resolve_image_path(&image) else {
                continue;
            };
            let Some(name) = to.file_name().and_then(OsStr::to_str) else {
                continue;
            };
            let from = self.files.folder.join(IMAGES_DIR_NAME).join(name);
            if to.exists() || !is_safe_image_file_name(name) || !from.is_file() {
                continue;
            }
            let copied = read_bounded(&from, "image", MAX_IMAGE_BYTES)
                .and_then(|bytes| self.store.keep_image(name, &bytes));
            if let Err(error) = copied {
                tracing::warn!(path = %from.display(), %error, "leaving out an image of a canvas");
            }
        }
    }

    fn add_edge(&mut self, edge: &Edge, graph: &LinkGraph, new_links: &mut Vec<NewLink>) {
        let mut label = edge.label();
        for (from, to) in edge.directions() {
            let (Some(&from), Some(&to)) = (self.by_node.get(from), self.by_node.get(to)) else {
                // Something that is left out, or a frame, which cannot have links.
                self.left_out += 1;
                return;
            };
            // Of a line with two arrows, one link has the label.
            let label = label.take();
            if let Some(note) = self.new.iter_mut().find(|note| note.id == from) {
                if let Err(error) = note.link_to(to, label.as_deref()) {
                    tracing::warn!(%from, %to, %error, "leaving out a line of a canvas");
                    self.left_out += 1;
                }
            } else if label.is_some() || !leads_to(graph, from, to) {
                new_links.push(NewLink { from, to, label });
            }
        }
    }
}

/// Whether there is a link from one note to another, also if it is in the text.
fn leads_to(graph: &LinkGraph, from: NoteId, to: NoteId) -> bool {
    graph
        .linked_with(from)
        .iter()
        .any(|other| other.id == to && other.direction != LinkDirection::Incoming)
}

/// Finds the files that a canvas names.
struct CanvasFiles {
    /// The one that the canvas is in.
    folder: PathBuf,
    /// Where paths can begin, the most likely one first.
    roots: Vec<PathBuf>,
}

impl CanvasFiles {
    fn new(canvas: &Path) -> Self {
        let canvas = std::path::absolute(canvas).unwrap_or_else(|_| canvas.to_owned());
        let folder = canvas.parent().unwrap_or(&canvas).to_owned();
        let roots = [
            vault_of(&folder).map(Path::to_owned),
            Some(folder.clone()),
            // Where the vault was, if a folder of it was copied.
            folder.parent().map(Path::to_owned),
        ];
        Self {
            roots: roots.into_iter().flatten().collect(),
            folder,
        }
    }

    /// The file that `path` means. Never one that is not in one of the folders: a canvas
    /// can come from anywhere, and must not get at anything else.
    fn find(&self, path: &str) -> Option<PathBuf> {
        let path = Path::new(path);
        let is_inside = path
            .components()
            .all(|part| matches!(part, Component::Normal(_) | Component::CurDir));
        if !is_inside {
            tracing::warn!(path = %path.display(), "a canvas names a file outside of its folder");
            return None;
        }
        let mut files = self.roots.iter().map(|root| root.join(path));
        files.find(|file| file.is_file())
    }
}

/// The Obsidian vault that `folder` is in.
fn vault_of(folder: &Path) -> Option<&Path> {
    folder
        .ancestors()
        .find(|folder| folder.join(VAULT_MARKER).is_dir())
}

/// How paths to files in `folder` begin in a canvas file: from the vault, or else from the
/// folder itself, which can be opened as one.
fn path_in_vault(folder: &Path) -> String {
    let folder = std::path::absolute(folder).unwrap_or_else(|_| folder.to_owned());
    let inside = vault_of(&folder).and_then(|vault| folder.strip_prefix(vault).ok());
    let parts = inside.into_iter().flat_map(Path::components);
    parts
        .map(|part| format!("{}/", part.as_os_str().to_string_lossy()))
        .collect()
}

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

fn numbered(name: &str, number: usize) -> String {
    match number {
        1 => name.to_owned(),
        _ => format!("{name} {number}"),
    }
}

/// The board that a file belongs to, by its name. `None` for anything else in the folder.
fn board_id_of(path: &Path) -> Option<BoardId> {
    let id: BoardId = path
        .file_name()?
        .to_str()?
        .strip_suffix(".json")?
        .parse()
        .ok()?;
    let is_ours = path.file_stem()?.to_str()? == id.to_string();
    is_ours.then_some(id)
}

fn read(path: &Path, id: BoardId) -> Result<Board> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => return Err(CoreError::BoardNotFound(id)),
        Err(e) => return Err(CoreError::io(path, e)),
    };
    let board: Board =
        serde_json::from_slice(strip_bom(&bytes)).map_err(|e| CoreError::json(path, e))?;
    Ok(board.sanitized(id))
}

fn write(path: &Path, board: &Board) -> Result<()> {
    let existing = std::fs::read(path).ok();
    let file = BoardFile {
        schema_version: SCHEMA_VERSION,
        board,
    };
    let json = json_keeping_unknown_fields(&file, existing.as_deref())
        .map_err(|e| CoreError::json(path, e))?;
    write_atomic(path, &json)
}

#[cfg(test)]
mod tests {
    use chrono::TimeDelta;
    use serde_json::{Value, json};
    use tempfile::TempDir;

    use super::*;
    use crate::boards::Area;
    use crate::links::LinkOrigin;
    use crate::model::NoteColor;
    use crate::storage::NoteStore as _;

    fn store() -> (TempDir, FsNoteStore) {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = FsNoteStore::open(dir.path().join("data")).expect("open");
        (dir, store)
    }

    fn save(store: &FsNoteStore, body: &str) -> Note {
        let note = Note::new(body);
        store.save(&note).expect("save");
        note
    }

    /// A board with a card for each of `notes`, next to each other.
    fn board_of(store: &FsNoteStore, name: &str, notes: &[&Note]) -> Board {
        let mut board = Board::new(name).expect("a name");
        let cards = notes.iter().enumerate().map(|(index, note)| Card {
            note: note.id,
            area: Area::new(index as f32 * 300., 0., 200., 100.),
        });
        board.add_cards(cards).expect("room");
        store.create_board(&board).expect("create");
        board
    }

    fn read_json(path: &Path) -> Value {
        serde_json::from_slice(&std::fs::read(path).expect("read")).expect("json")
    }

    fn names_in(folder: &Path) -> Vec<String> {
        let entries = std::fs::read_dir(folder).expect("a folder");
        let mut names: Vec<_> = entries
            .map(|entry| {
                entry
                    .expect("entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        names
    }

    #[test]
    fn boards_are_kept_in_files() {
        let (_dir, store) = store();
        assert_eq!(store.boards().expect("none yet"), []);
        let note = save(&store, "# A");
        let first = board_of(&store, "First", &[&note]);
        let second = board_of(&store, "Second", &[]);
        assert_eq!(store.board(first.id).expect("there"), first);
        assert_eq!(
            store.boards().expect("list"),
            [second.clone(), first.clone()]
        );

        let (changed, answer) = store
            .update_board(first.id, |board| {
                board.shown_at = second.shown_at + TimeDelta::seconds(1);
                board.rename("Renamed").map(|()| 42)
            })
            .expect("update");
        assert_eq!((changed.name(), answer), ("Renamed", 42));
        let names = |store: &FsNoteStore| -> Vec<String> {
            let boards = store.boards().expect("list");
            boards.iter().map(|board| board.name().to_owned()).collect()
        };
        assert_eq!(names(&store), ["Renamed", "Second"], "the last one shown");

        let refused = store.update_board(first.id, |board| {
            board.remove_cards(&[note.id]);
            board.rename("")
        });
        assert!(refused.is_err());
        assert_eq!(store.board(first.id).expect("there"), changed);

        store
            .delete_board(first.id, DeleteMode::Permanent)
            .expect("delete");
        assert_eq!(names(&store), ["Second"]);
        store.load(note.id).expect("the note stays");
        assert!(matches!(
            store.board(first.id),
            Err(CoreError::BoardNotFound(id)) if id == first.id
        ));
        for mode in [DeleteMode::Permanent, DeleteMode::Trash] {
            assert!(matches!(
                store.delete_board(first.id, mode),
                Err(CoreError::BoardNotFound(_))
            ));
        }
    }

    #[test]
    fn a_file_that_makes_no_sense_costs_nothing_else() {
        let (_dir, store) = store();
        let [good, broken] = ["Good", "Broken"].map(|name| board_of(&store, name, &[]));
        std::fs::write(store.board_path(broken.id), "{ \"name\": ").expect("write");
        std::fs::write(store.boards_dir().join("notes.json"), "{}").expect("write");
        assert_eq!(store.boards().expect("list"), std::slice::from_ref(&good));
        // It stays the way it is, so that somebody can put it right.
        assert!(
            store
                .update_board(broken.id, |board| board.rename("New"))
                .is_err()
        );
        let left = std::fs::read_to_string(store.board_path(broken.id)).expect("read");
        assert_eq!(left, "{ \"name\": ");

        // What a newer version has added survives.
        let path = store.board_path(good.id);
        let mut json = read_json(&path);
        assert_eq!(json["schema_version"], SCHEMA_VERSION);
        json["grid"] = 8.into();
        std::fs::write(&path, json.to_string()).expect("write");
        store
            .update_board(good.id, |board| board.rename("Better"))
            .expect("update");
        let json = read_json(&path);
        assert_eq!(
            (&json["grid"], &json["name"]),
            (&8.into(), &"Better".into())
        );
    }

    /// Two linked notes with the same title, one of them with an image, and a third one
    /// that the first one names in its text, on a board with a frame.
    fn exported(store: &FsNoteStore, into: &Path) -> (Board, [Note; 3], PathBuf) {
        let image = store.save_image_bytes(b"png", "png").expect("image");
        let last = save(store, "# Last");
        let mut second = Note::new(format!("# Plan\n\n![]({image}) ![](images/gone.png)"));
        second.color = NoteColor::Custom("#7c3aed".parse().expect("a color"));
        second.link_to(last.id, Some("then")).expect("link");
        store.save(&second).expect("save");
        let mut first = Note::new("# plan\n\n[[Last]]");
        first.link_to(second.id, None).expect("link");
        store.save(&first).expect("save");
        let gone = Note::new("gone");
        let board = board_of(store, "My: plan", &[&first, &second, &last, &gone]);
        let (board, _) = store
            .update_board(board.id, |board| {
                board.add_frame("Ideas", Area::new(-20., -20., 300., 200.))
            })
            .expect("frame");
        let path = store.export_board(board.id, into).expect("export");
        (board, [first, second, last], path)
    }

    #[test]
    fn a_board_is_exported_with_its_notes() {
        let (dir, store) = store();
        let into = dir.path().join("out");
        let (_, [first, second, last], path) = exported(&store, &into);
        assert_eq!(path, into.join("My- plan").join("My- plan.canvas"));
        let folder = path.parent().expect("a folder");
        assert_eq!(
            names_in(folder),
            [
                "Last.md",
                "My- plan.canvas",
                "Plan.md",
                "images",
                "plan 2.md"
            ]
        );
        assert_eq!(names_in(&folder.join("images")).len(), 1);

        let json = read_json(&path);
        let file_of = |note: &Note| {
            let nodes = json["nodes"].as_array().expect("nodes");
            let node = nodes.iter().find(|node| node["id"] == json!(note.id));
            let file = node.expect("a node")["file"].as_str().expect("a file");
            let body = std::fs::read_to_string(folder.join(file)).expect("read");
            assert_eq!(body, note.body);
            file.to_owned()
        };
        assert_eq!(file_of(&last), "Last.md");
        assert_ne!(
            file_of(&first).to_lowercase(),
            file_of(&second).to_lowercase()
        );
        assert_eq!(json["nodes"].as_array().map(Vec::len), Some(1 + 3));
        assert_eq!(json["edges"].as_array().map(Vec::len), Some(3));

        // Nothing is ever overwritten, and in a vault the paths begin there.
        std::fs::create_dir(into.join(VAULT_MARKER)).expect("a vault");
        let board = store.boards().expect("list").remove(0);
        let again = store.export_board(board.id, &into).expect("export");
        assert_eq!(again, into.join("My- plan 2").join("My- plan.canvas"));
        let files = read_json(&again)["nodes"].to_string();
        assert!(files.contains("\"My- plan 2/Last.md\""), "{files}");
    }

    #[test]
    fn an_exported_board_comes_back_with_the_same_notes() {
        let (dir, store) = store();
        let (board, notes, path) = exported(&store, dir.path());
        let before = store.list().expect("list");
        let imported = store.import_canvas(&path, "").expect("import");
        assert_eq!((imported.new_notes, imported.left_out), (0, 0));
        assert_ne!(imported.board.id, board.id);
        assert_eq!(imported.board.name(), "My- plan");
        assert_eq!(imported.board.cards(), &board.cards()[..3]);
        assert_eq!(imported.board.frames()[0].title, "Ideas");
        assert_eq!(store.list().expect("list"), before, "no link is made twice");
        assert_eq!(store.boards().expect("list").len(), 2);

        // One was edited there, and a line was drawn. The note here stays as it is.
        let folder = path.parent().expect("a folder");
        std::fs::write(folder.join("Last.md"), "# Last\n\nmore").expect("write");
        let mut json = read_json(&path);
        let edges = json["edges"].as_array_mut().expect("edges");
        edges.push(json!({
            "id": "new", "fromNode": notes[1].id, "toNode": notes[0].id, "label": "why",
        }));
        std::fs::write(&path, json.to_string()).expect("write");
        let imported = store.import_canvas(&path, "Work").expect("import");
        assert_eq!((imported.new_notes, imported.left_out), (1, 0));
        let new = imported.board.cards()[2].note;
        assert_ne!(new, notes[2].id);
        let new = store.load(new).expect("the new note");
        assert_eq!(
            (new.body.as_str(), new.category.as_str()),
            ("# Last\n\nmore", "Work")
        );
        assert_eq!(store.load(notes[2].id).expect("there"), notes[2]);
        let second = store.load(notes[1].id).expect("there");
        let links: Vec<_> = second
            .links
            .iter()
            .map(|link| (link.target, link.label.as_deref()))
            .collect();
        assert_eq!(
            links,
            [
                (notes[2].id, Some("then")),
                (new.id, Some("then")),
                (notes[0].id, Some("why")),
            ]
        );
    }

    #[test]
    fn a_board_goes_to_another_library() {
        let (dir, here) = store();
        let (_, notes, path) = exported(&here, dir.path());
        let (_there_dir, there) = store();
        let imported = there.import_canvas(&path, "").expect("import");
        assert_eq!((imported.new_notes, imported.left_out), (3, 0));
        let on_board: Vec<_> = imported
            .board
            .cards()
            .iter()
            .map(|card| card.note)
            .collect();
        let copies = there.list().expect("list");
        let copy = |index: usize| {
            let copy = copies.iter().find(|note| note.id == on_board[index]);
            copy.expect("on the board")
        };
        for (index, note) in notes.iter().enumerate() {
            assert_eq!(copy(index).body, note.body);
            assert_eq!(copy(index).color, note.color);
            assert_ne!(copy(index).id, note.id);
        }
        let pairs = LinkGraph::of(&copies).between(&on_board);
        let pairs: Vec<_> = pairs
            .iter()
            .map(|pair| (pair.from, pair.to, pair.origin, pair.label.as_deref()))
            .collect();
        assert_eq!(
            pairs,
            [
                (on_board[0], on_board[1], LinkOrigin::Stored, None),
                (on_board[0], on_board[2], LinkOrigin::Stored, None),
                (on_board[1], on_board[2], LinkOrigin::Stored, Some("then")),
            ]
        );
        let image = &extract_local_images(&notes[1].body)[0];
        let image = there.resolve_image_path(image).expect("a path");
        assert_eq!(std::fs::read(image).expect("the image"), b"png");
    }

    #[test]
    fn a_canvas_of_another_program_becomes_a_board() {
        let (dir, store) = store();
        let vault = dir.path().join("vault");
        let folder = vault.join("plans");
        std::fs::create_dir_all(folder.join("sub")).expect("folders");
        std::fs::create_dir(vault.join(VAULT_MARKER)).expect("a vault");
        std::fs::write(vault.join("secret.txt"), "in the vault").expect("write");
        std::fs::write(dir.path().join("outside.md"), "not in the vault").expect("write");
        std::fs::write(folder.join("sub/Idea.md"), "\u{feff}just text\n").expect("write");
        std::fs::write(folder.join("photo.JPG"), b"jpg").expect("write");
        std::fs::write(folder.join("report.pdf"), b"pdf").expect("write");
        let node = |id: &str, kind: &str, value: &str, x: i32| {
            let field = match kind {
                "text" | "file" => kind,
                "link" => "url",
                _ => "label",
            };
            let mut node = json!({
                "id": id, "type": kind, "x": x, "y": 0, "width": 200, "height": 100,
            });
            node[field] = value.into();
            node
        };
        let line = |from: &str, to: &str| json!({ "id": "x", "fromNode": from, "toNode": to });
        let canvas = json!({
            "nodes": [
                node("g", "group", "  Two\nlines ", 0),
                node("text", "text", "# Text", 0),
                node("link", "link", "https://example.com", 300),
                node("file", "file", "plans/sub/Idea.md", 600),
                node("again", "file", "sub/Idea.md", 900),
                node("photo", "file", "plans/photo.JPG", 1200),
                node("pdf", "file", "plans/report.pdf", 1500),
                node("gone", "file", "plans/gone.md", 1800),
                node("up", "file", "../outside.md", 2100),
                node("root", "file", dir.path().join("outside.md").to_str().expect("utf-8"), 2400),
                node("vault", "file", "secret.txt", 2700),
            ],
            "edges": [
                { "id": "1", "fromNode": "text", "toNode": "again", "fromEnd": "arrow", "label": "both" },
                line("file", "again"),
                line("text", "g"),
                line("text", "gone"),
            ],
        });
        let path = folder.join("My canvas.canvas");
        std::fs::write(&path, canvas.to_string()).expect("write");

        let imported = store.import_canvas(&path, "Imported").expect("import");
        assert_eq!(imported.board.name(), "My canvas");
        assert_eq!(
            store.board(imported.board.id).expect("stored"),
            imported.board
        );
        // The PDF, what is missing and what is elsewhere; a line of a note to itself,
        // one to a frame, and one to something that is left out.
        assert_eq!((imported.new_notes, imported.left_out), (5, 4 + 3));
        assert_eq!(imported.board.frames()[0].title, "Two lines");
        let notes = store.list().expect("list");
        let titles: Vec<_> = imported
            .board
            .cards()
            .iter()
            .map(|card| {
                let note = notes.iter().find(|note| note.id == card.note);
                let note = note.expect("stored");
                assert_eq!(note.category, "Imported");
                (note.display_title("?"), card.area.x)
            })
            .collect();
        let title = |title: &str, x: f32| (title.to_owned(), x);
        assert_eq!(titles[0], title("Text", 0.));
        assert_eq!(titles[1].1, 300.);
        assert_eq!(titles[2], title("just text", 600.));
        assert_eq!(titles[4], title("in the vault", 2700.));
        let cards = imported.board.cards();
        let photo = notes.iter().find(|note| note.id == cards[3].note);
        let photo = extract_local_images(&photo.expect("stored").body);
        let photo = store.resolve_image_path(&photo[0]).expect("a path");
        assert_eq!(std::fs::read(photo).expect("the photo"), b"jpg");
        let pairs = LinkGraph::of(&notes).between(&[cards[0].note, cards[2].note]);
        assert!(pairs.len() == 1 && pairs[0].both_ways, "{pairs:?}");
        assert_eq!(pairs[0].label.as_deref(), Some("both"));
    }

    #[test]
    fn what_fails_leaves_nothing_behind() {
        let (dir, store) = store();
        let canvas = dir.path().join("bad.canvas");
        std::fs::write(&canvas, "[]").expect("write");
        assert!(matches!(
            store.import_canvas(&canvas, ""),
            Err(CoreError::Json { .. })
        ));
        std::fs::write(&canvas, r#"{"nodes": []}"#).expect("write");
        assert!(store.import_canvas(&canvas, "a/b").is_err());
        assert!(
            store
                .import_canvas(&dir.path().join("gone.canvas"), "")
                .is_err()
        );
        assert_eq!(store.boards().expect("list"), []);

        // The notes are written before the board, which cannot be stored here.
        let text = json!({
            "nodes": [{ "id": "a", "type": "text", "text": "x", "x": 0, "y": 0, "width": 200, "height": 100 }],
        });
        std::fs::write(&canvas, text.to_string()).expect("write");
        std::fs::write(store.boards_dir(), "a file in the way").expect("write");
        assert!(store.import_canvas(&canvas, "").is_err());
        assert_eq!(store.list().expect("list"), []);
        std::fs::remove_file(store.boards_dir()).expect("remove");

        let note = save(&store, "# A");
        let board = board_of(&store, "Board", &[&note]);
        std::fs::write(store.note_path(note.id), [0xff, 0xfe, 0x00]).expect("write");
        let into = dir.path().join("out");
        assert!(store.export_board(board.id, &into).is_err());
        assert!(!into.exists());
    }
}
