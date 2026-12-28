//! The editors of the notes that were shown last.
//!
//! Every note has one of its own, so whoever comes back to a note finds the cursor and the
//! text where they were, and can still undo what they did there.

use floret_core::model::NoteId;
use gpui_kit::component::input::{EditorState, RangeDecorationCollection};
use gpui_kit::{Entity, Subscription};

/// How many notes keep their editor: enough to go back and forth between those one works
/// with.
const KEPT_EDITORS: usize = 16;

pub(super) struct NoteEditor {
    pub state: Entity<EditorState>,
    pub marks: RangeDecorationCollection,
    pub _events: Subscription,
}

/// Those that are not shown right now. The one that was shown last is at the end.
#[derive(Default)]
pub(super) struct KeptEditors(Vec<(NoteId, NoteEditor)>);

impl KeptEditors {
    pub fn keep(&mut self, note: NoteId, editor: NoteEditor) {
        self.forget(|kept| kept == note);
        if self.0.len() >= KEPT_EDITORS {
            self.0.remove(0);
        }
        self.0.push((note, editor));
    }

    pub fn take(&mut self, note: NoteId) -> Option<NoteEditor> {
        let place = self.0.iter().position(|(kept, _)| *kept == note)?;
        Some(self.0.remove(place).1)
    }

    pub fn iter(&self) -> impl Iterator<Item = &NoteEditor> {
        self.0.iter().map(|(_, editor)| editor)
    }

    pub fn forget(&mut self, is_unwanted: impl Fn(NoteId) -> bool) {
        self.0.retain(|(note, _)| !is_unwanted(*note));
    }
}
