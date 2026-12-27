//! What can be done with several notes at once. Everybody is told once, when it is done.

use std::path::PathBuf;

use floret_core::i18n::TextKey;
use floret_core::model::{Note, NoteColor, NoteId};
use floret_core::{CoreError, Result};
use gpui_kit::{AppContext as _, Context, Task};

use super::AppState;
use crate::text::AppText;

impl AppState {
    pub fn set_note_color(&mut self, id: NoteId, color: NoteColor, cx: &mut Context<Self>) {
        self.color_notes(&[id], color, cx);
    }

    pub fn color_notes(&mut self, ids: &[NoteId], color: NoteColor, cx: &mut Context<Self>) {
        let result = self.library.color_notes(ids, color);
        self.apply_to_several(result, cx);
    }

    /// Files notes under `category` (`""` for none), which need not exist yet.
    /// Returns whether they are filed there now. Failures are toasted, except
    /// for a note that no longer exists.
    pub fn file_notes(&mut self, ids: &[NoteId], category: &str, cx: &mut Context<Self>) -> bool {
        let result = self.library.file_notes(ids, category);
        self.apply_to_several(result, cx)
    }

    /// [`Self::file_notes`] for a dialog, which says itself what is wrong with the name.
    pub fn file_notes_under(
        &mut self,
        ids: &[NoteId],
        category: &str,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let result = self.library.file_notes(ids, category);
        if !matches!(result, Ok(false)) {
            self.notes_changed(cx);
        }
        self.answer(result.map(drop), cx)
    }

    /// Pins notes to the top of the list, or unpins them if all of them are there already.
    pub fn toggle_notes_pinned(&mut self, ids: &[NoteId], cx: &mut Context<Self>) {
        let is_pinned = self.are_pinned(ids);
        let result = self.library.pin_notes(ids, !is_pinned);
        self.apply_to_several(result, cx);
    }

    pub fn are_pinned(&self, ids: &[NoteId]) -> bool {
        let mut notes = ids.iter().filter_map(|id| self.note(*id));
        notes.all(|note| note.pinned)
    }

    /// Tells everybody what has changed, also if something went wrong after the first of
    /// several notes. Returns whether nothing did.
    fn apply_to_several(&mut self, result: Result<bool>, cx: &mut Context<Self>) -> bool {
        if !matches!(result, Ok(false)) {
            self.notes_changed(cx);
        }
        self.report(result, cx).is_some()
    }

    /// Makes another note like `id`, and selects it.
    pub fn duplicate_note(&mut self, id: NoteId, cx: &mut Context<Self>) {
        let title = self.shown_title(Some(id));
        let title = self.text_fmt(AppText::CopyOfNote, &[("title", &title)]);
        let result = self.library.duplicate_note(id, &title);
        if let Some(note) = self.report(result, cx) {
            self.notes_changed(cx);
            self.set_search_query("", cx);
            self.set_active_note(Some(note.id), cx);
        }
    }

    // ----- Files ---------------------------------------------------------------

    /// [`Self::import_files`], and selects the first of the new notes.
    pub fn import_and_show(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) -> Task<()> {
        let imported = self.import_files(paths, cx);
        cx.spawn(async move |this, cx| {
            let notes = imported.await;
            this.update(cx, |state, cx| {
                if let Some(first) = notes.first() {
                    state.set_search_query("", cx);
                    state.set_active_note(Some(*first), cx);
                    state.want_active_note(cx);
                }
            })
            .ok();
        })
    }

    /// Imports texts and images into the current category. The answer is what the new notes
    /// are.
    pub fn import_files(
        &mut self,
        paths: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) -> Task<Vec<NoteId>> {
        if self.is_migrating() {
            self.toast_error(AppText::ImportFailed, &CoreError::DataDirBusy, cx);
            return Task::ready(Vec::new());
        }
        let category = self.category_filter.category_for_new_note().to_owned();
        if let [path] = &paths[..] {
            let result = self.library.import_file(path, &category);
            return Task::ready(self.finish_import(vec![result], cx));
        }
        // There may be a lot of them.
        let store = self.shared_store();
        let imported = cx.background_spawn(async move {
            let results = paths.iter().map(|path| store.import_file(path, &category));
            results.collect()
        });
        cx.spawn(async move |this, cx| {
            let results = imported.await;
            let notes = this.update(cx, |state, cx| {
                state.reload_from_disk(cx);
                state.finish_import(results, cx)
            });
            notes.unwrap_or_default()
        })
    }

    /// Tells what has become of the files.
    fn finish_import(
        &mut self,
        results: Vec<Result<Note>>,
        cx: &mut Context<Self>,
    ) -> Vec<NoteId> {
        let count = results.len();
        let (mut notes, mut failure) = (Vec::with_capacity(count), None);
        for result in results {
            match result {
                Ok(note) => notes.push(note),
                Err(error) => failure = failure.or(Some(error)),
            }
        }
        if !notes.is_empty() {
            self.notes_changed(cx);
        }
        match (failure, &notes[..]) {
            (Some(error), []) => self.toast_error(AppText::ImportFailed, &error, cx),
            (Some(error), _) => {
                let failed = count - notes.len();
                let message = self.text_fmt(
                    AppText::ImportedInPart,
                    &[
                        ("count", &notes.len()),
                        ("failed", &failed),
                        ("error", &error),
                    ],
                );
                self.toast(message, true, cx);
            }
            (None, [note]) => {
                let title = note.display_title(self.locale.tr(TextKey::Untitled));
                let message = self.text_fmt(AppText::ImportedNote, &[("title", &title)]);
                self.toast(message, false, cx);
            }
            (None, _) => {
                let message = self.text_fmt(AppText::ImportedNotes, &[("count", &notes.len())]);
                self.toast(message, false, cx);
            }
        }
        notes.into_iter().map(|note| note.id).collect()
    }

    /// Writes notes as Markdown files into a new folder in `into`.
    pub fn export_notes(&mut self, ids: Vec<NoteId>, into: PathBuf, cx: &mut Context<Self>) {
        let count = ids.len();
        let store = self.shared_store();
        let today = jiff::ZonedDateTime::now().date();
        let name = format!("{} {today}", floret_core::APP_NAME);
        let written = cx.background_spawn(async move { store.export_notes(&ids, &into, &name) });
        cx.spawn(async move |this, cx| {
            let result = written.await;
            this.update(cx, |state, cx| match result {
                Ok(folder) => {
                    let path = folder.display();
                    let message = state.text_fmt(
                        AppText::ExportedNotes,
                        &[("count", &count), ("path", &path)],
                    );
                    state.toast(message, false, cx);
                }
                Err(error) => state.toast_error(AppText::ExportFailed, &error, cx),
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui_kit::TestAppContext;

    use super::*;
    use crate::state::AppEvent;
    use crate::test_app::TestApp;

    #[gpui_kit::test]
    fn several_notes_change_at_once(cx: &mut TestAppContext) {
        let app = TestApp::start(&["one", "two", "three"], cx);
        let ids = [app.notes[0], app.notes[2]];
        let news = Rc::new(RefCell::new(0));
        let _subscription = cx.update(|cx| {
            let news = Rc::clone(&news);
            cx.subscribe(&app.state, move |_, event: &AppEvent, _| {
                if *event == AppEvent::NotesChanged {
                    *news.borrow_mut() += 1;
                }
            })
        });
        app.state.update(cx, |state, cx| {
            assert!(state.file_notes(&ids, "Work", cx));
            state.color_notes(&ids, NoteColor::Pink, cx);
            state.toggle_notes_pinned(&ids[..1], cx);
            // One of them is not pinned yet.
            state.toggle_notes_pinned(&ids, cx);
        });
        cx.run_until_parked();
        assert_eq!(*news.borrow(), 4);
        for (id, is_meant) in [(ids[0], true), (app.notes[1], false), (ids[1], true)] {
            let note = app.on_disk(id);
            assert_eq!(note.pinned, is_meant);
            assert_eq!(note.color == NoteColor::Pink, is_meant);
            assert_eq!(note.category == "Work", is_meant);
        }
        app.state.update(cx, |state, cx| {
            state.toggle_notes_pinned(&ids, cx);
            assert!(state.notes().iter().all(|note| !note.pinned));
            assert!(!state.file_notes(&ids, "a/b", cx), "no name for a category");
        });
    }

    #[gpui_kit::test]
    fn a_duplicate_has_another_name(cx: &mut TestAppContext) {
        let app = TestApp::start(&["# Milk\n\nand bread", "other"], cx);
        app.state.update(cx, |state, cx| {
            state.file_notes(&[app.notes[0]], "Home", cx);
            state.set_note_color(app.notes[0], NoteColor::Teal, cx);
            state.duplicate_note(app.notes[0], cx);
        });
        let copy = app.on_disk(app.active(cx));
        assert_ne!(copy.id, app.notes[0]);
        assert_eq!(copy.body, "# Milk\n\nand bread");
        assert_eq!(copy.display_title(""), "Milk (copy)");
        assert_eq!((&*copy.category, copy.color), ("Home", NoteColor::Teal));
    }

    #[gpui_kit::test]
    fn many_files_go_out_and_come_in(cx: &mut TestAppContext) {
        let app = TestApp::start(&["# One", "# Two"], cx);
        let place = tempfile::tempdir().expect("temp dir");
        app.state.update(cx, |state, cx| {
            state.file_notes(&[app.notes[1]], "Work", cx);
            state.export_notes(app.notes.clone(), place.path().to_path_buf(), cx);
        });
        cx.run_until_parked();
        let folders = std::fs::read_dir(place.path()).expect("exported");
        let folder = folders.flatten().next().expect("a folder").path();
        let files = [folder.join("One.md"), folder.join("Work").join("Two.md")];
        assert!(files.iter().all(|file| file.is_file()), "{folder:?}");

        let count = |cx: &TestAppContext| app.state.read_with(cx, |state, _| state.notes().len());
        let import = |paths: &[PathBuf], cx: &mut TestAppContext| {
            let paths = paths.to_vec();
            app.state
                .update(cx, |state, cx| state.import_and_show(paths, cx))
                .detach();
            cx.run_until_parked();
        };
        import(&files, cx);
        assert_eq!(count(cx), 4);
        assert_eq!(app.body_on_disk(app.active(cx)), "# One");
        // What can be read comes in, whatever else there is.
        import(&[place.path().join("none.md"), files[1].clone()], cx);
        assert_eq!(count(cx), 5);
        assert_eq!(app.body_on_disk(app.active(cx)), "# Two");
        import(&[place.path().join("none.md")], cx);
        assert_eq!(count(cx), 5);
    }
}
