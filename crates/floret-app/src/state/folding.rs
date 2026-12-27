//! Which sections of the notes are open. A click on one changes how the note looks, wherever
//! it is shown, and not what is written in it: that says how it looks at first.

use floret_core::model::NoteId;
use gpui_kit::Context;

use super::AppState;
use crate::markdown_plugins::{Folds, Section, SectionKey};

impl AppState {
    /// What the user has opened or closed in a note.
    pub fn folds(&self, note: NoteId) -> Option<&Folds> {
        self.folds.get(&note)
    }

    pub fn toggle_section(&mut self, note: NoteId, section: &Section, cx: &mut Context<Self>) {
        self.fold_sections(note, [(section.key.clone(), !section.is_open)], cx);
    }

    /// Opens or closes sections of a note.
    pub fn fold_sections(
        &mut self,
        note: NoteId,
        sections: impl IntoIterator<Item = (SectionKey, bool)>,
        cx: &mut Context<Self>,
    ) {
        let folds = self.folds.entry(note).or_default();
        for (section, is_open) in sections {
            folds.set(section, is_open);
        }
        cx.notify();
    }
}
