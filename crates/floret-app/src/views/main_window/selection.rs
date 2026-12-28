//! The rows that are selected in the list of notes, for what is done with several of them.
//!
//! That has nothing to do with the note that is open. Most of the time nothing is selected.

use std::collections::HashSet;

use floret_core::model::NoteId;

#[derive(Debug, Default)]
pub(super) struct Selection {
    notes: HashSet<NoteId>,
    /// Where the range begins that Shift selects, and where it ended the last time.
    anchor: Option<NoteId>,
    head: Option<NoteId>,
}

impl Selection {
    pub fn is_empty(&self) -> bool {
        self.notes.is_empty()
    }

    pub fn contains(&self, note: NoteId) -> bool {
        self.notes.contains(&note)
    }

    pub const fn head(&self) -> Option<NoteId> {
        self.head
    }

    /// The selected notes in the order of `rows`.
    pub fn in_order(&self, rows: &[NoteId]) -> Vec<NoteId> {
        let rows = rows.iter().copied();
        rows.filter(|note| self.contains(*note)).collect()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Selects nothing but `note`.
    pub fn select(&mut self, note: NoteId) {
        *self = Self {
            notes: HashSet::from([note]),
            anchor: Some(note),
            head: Some(note),
        };
    }

    /// Adds a note, or takes it out again. The note that is `open` is the first one to be
    /// selected, as that is what it looks like.
    pub fn toggle(&mut self, note: NoteId, open: Option<NoteId>) {
        if self.is_empty() {
            self.notes.extend(open);
        }
        if !self.notes.remove(&note) {
            self.notes.insert(note);
        }
        self.anchor = Some(note);
        self.head = Some(note);
    }

    /// Selects everything up to `note`, from where the range begins or else from the note
    /// that is `open`.
    pub fn extend_to(&mut self, note: NoteId, open: Option<NoteId>, rows: &[NoteId]) {
        let place_of = |note: NoteId| rows.iter().position(|row| *row == note);
        let Some(to) = place_of(note) else {
            return;
        };
        let anchor = self.anchor.or(open);
        let anchor = anchor.filter(|anchor| rows.contains(anchor));
        let from = anchor.and_then(place_of).unwrap_or(to);
        let range = from.min(to)..=from.max(to);
        self.notes = rows[range].iter().copied().collect();
        self.anchor = anchor.or(Some(note));
        self.head = Some(note);
    }

    pub fn select_all(&mut self, rows: &[NoteId]) {
        self.notes = rows.iter().copied().collect();
        self.anchor = rows.first().copied();
        self.head = rows.last().copied();
    }

    /// Lets go of what is not among `rows` any more.
    pub fn keep_only(&mut self, rows: &HashSet<NoteId>) {
        self.notes.retain(|note| rows.contains(note));
        if self.is_empty() {
            self.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_notes_come_and_go() {
        let rows: Vec<_> = (0..4).map(|_| NoteId::new()).collect();
        let mut selection = Selection::default();
        selection.toggle(rows[2], Some(rows[0]));
        assert_eq!(selection.in_order(&rows), [rows[0], rows[2]]);
        selection.toggle(rows[0], Some(rows[0]));
        assert_eq!(selection.in_order(&rows), [rows[2]]);
        selection.toggle(rows[2], Some(rows[0]));
        assert!(selection.is_empty());
        // The one that is open does not have to be there.
        selection.toggle(rows[3], None);
        assert_eq!(selection.in_order(&rows), [rows[3]]);
    }

    #[test]
    fn a_range_keeps_its_beginning() {
        let rows: Vec<_> = (0..5).map(|_| NoteId::new()).collect();
        let mut selection = Selection::default();
        selection.extend_to(rows[3], Some(rows[1]), &rows);
        assert_eq!(selection.in_order(&rows), rows[1..=3]);
        selection.extend_to(rows[0], Some(rows[1]), &rows);
        assert_eq!(selection.in_order(&rows), rows[0..=1]);
        assert_eq!(selection.head(), Some(rows[0]));
        // From the note that was selected last.
        selection.select(rows[4]);
        selection.extend_to(rows[2], Some(rows[1]), &rows);
        assert_eq!(selection.in_order(&rows), rows[2..=4]);
        // The open one is not in the list.
        selection.clear();
        selection.extend_to(rows[2], Some(NoteId::new()), &rows);
        assert_eq!(selection.in_order(&rows), [rows[2]]);
    }

    #[test]
    fn notes_that_are_gone_are_not_selected() {
        let rows: Vec<_> = (0..3).map(|_| NoteId::new()).collect();
        let mut selection = Selection::default();
        selection.select_all(&rows);
        let left = [rows[1]].into();
        selection.keep_only(&left);
        assert_eq!(selection.in_order(&rows), [rows[1]]);
        selection.keep_only(&HashSet::new());
        assert!(selection.is_empty());
        assert_eq!(selection.head(), None);
    }
}
