//! The board that the main window shows, and the way back from what was done to it.
//!
//! GPUI-free like [`crate::library`], which keeps it.

use floret_core::boards::{Board, BoardLayout, Camera};

/// How many changes can be taken back.
const MAX_STEPS: usize = 100;

/// The direction of a step through the changes to a board.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryStep {
    Undo,
    Redo,
}

/// A board as it is stored, and the layouts it had before.
///
/// Only what the user has done here can be taken back. Once another program has changed
/// the layout, the earlier ones would undo that as well, so they are forgotten.
#[derive(Debug)]
pub struct OpenBoard {
    board: Board,
    /// The latest last, both of them.
    undo: Vec<BoardLayout>,
    redo: Vec<BoardLayout>,
}

impl OpenBoard {
    pub fn new(board: Board) -> Self {
        Self {
            board,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    pub fn board(&self) -> &Board {
        &self.board
    }

    /// Takes over what the user has made of the board, once that is stored. Returns
    /// whether it is anything new.
    pub fn accept(&mut self, stored: Board) -> bool {
        let before = self.board.layout();
        if stored.layout() != before {
            if self.undo.len() == MAX_STEPS {
                self.undo.remove(0);
            }
            self.undo.push(before);
            self.redo.clear();
        }
        self.replace(stored)
    }

    /// The layout that a step leads to, if there is one.
    pub fn layout_after(&self, step: HistoryStep) -> Option<&BoardLayout> {
        match step {
            HistoryStep::Undo => self.undo.last(),
            HistoryStep::Redo => self.redo.last(),
        }
    }

    /// Takes over the board after a step to [`Self::layout_after`], once that is stored.
    pub fn accept_step(&mut self, step: HistoryStep, stored: Board) {
        let (from, to) = match step {
            HistoryStep::Undo => (&mut self.undo, &mut self.redo),
            HistoryStep::Redo => (&mut self.redo, &mut self.undo),
        };
        from.pop();
        to.push(self.board.layout());
        self.replace(stored);
    }

    /// Takes over the board as another program may have left it. Returns whether that has
    /// changed anything.
    pub fn accept_elsewhere(&mut self, stored: Board) -> bool {
        if stored.layout() != self.board.layout() {
            self.undo.clear();
            self.redo.clear();
        }
        self.replace(stored)
    }

    /// Remembers what is in sight. That is no change to the board, and not stored yet.
    pub fn look_at(&mut self, camera: Camera) {
        self.board.camera = Some(camera);
    }

    fn replace(&mut self, mut stored: Board) -> bool {
        // Newer than what is stored; see `look_at`.
        stored.camera = self.board.camera;
        stored.shown_at = self.board.shown_at;
        let is_new = stored != self.board;
        self.board = stored;
        is_new
    }
}

#[cfg(test)]
mod tests {
    use floret_core::boards::{Area, Card};
    use floret_core::model::NoteId;

    use super::HistoryStep::{Redo, Undo};
    use super::*;

    fn with_card(board: &Board, x: f32) -> Board {
        let mut board = board.clone();
        let card = Card {
            note: NoteId::new(),
            area: Area::new(x, 0., 200., 100.),
        };
        board.add_cards([card]).expect("room");
        board
    }

    fn step(open: &mut OpenBoard, step: HistoryStep) -> bool {
        let Some(layout) = open.layout_after(step).cloned() else {
            return false;
        };
        let mut stored = open.board().clone();
        stored.restore_layout(layout);
        open.accept_step(step, stored);
        true
    }

    #[test]
    fn changes_can_be_taken_back_and_made_again() {
        let empty = Board::new("Plan").expect("a name");
        let one = with_card(&empty, 0.);
        let two = with_card(&one, 300.);
        let mut open = OpenBoard::new(empty.clone());
        assert!(!step(&mut open, Undo), "nothing was done yet");

        assert!(open.accept(one.clone()));
        assert!(open.accept(two.clone()));
        assert!(!open.accept(two), "that is what it is already");
        assert!(step(&mut open, Undo));
        assert_eq!(open.board(), &one);
        assert!(step(&mut open, Undo));
        assert_eq!(open.board(), &empty);
        assert!(!step(&mut open, Undo));
        assert!(step(&mut open, Redo));
        assert_eq!(open.board(), &one);

        let other = with_card(&one, 600.);
        open.accept(other);
        assert!(!step(&mut open, Redo), "something else was done instead");
        assert!(step(&mut open, Undo));
        assert_eq!(open.board(), &one);
    }

    #[test]
    fn a_new_name_is_no_step() {
        let mut open = OpenBoard::new(Board::new("Plan").expect("a name"));
        let mut renamed = open.board().clone();
        renamed.rename("Trip").expect("a name");
        assert!(open.accept(renamed));
        assert_eq!(open.board().name(), "Trip");
        assert!(open.layout_after(Undo).is_none());
    }

    #[test]
    fn what_another_program_did_is_not_taken_back() {
        let empty = Board::new("Plan").expect("a name");
        let one = with_card(&empty, 0.);
        let mut open = OpenBoard::new(empty);
        open.accept(one.clone());
        assert!(!open.accept_elsewhere(one.clone()), "nothing new");
        assert!(open.layout_after(Undo).is_some());
        assert!(open.accept_elsewhere(with_card(&one, 300.)));
        assert!(open.layout_after(Undo).is_none());
    }

    #[test]
    fn what_is_in_sight_stays_there() {
        let mut open = OpenBoard::new(Board::new("Plan").expect("a name"));
        let stored = open.board().clone();
        let camera = Camera {
            x: 500.,
            y: 20.,
            zoom: 0.5,
        };
        open.look_at(camera);
        assert!(!open.accept_elsewhere(stored.clone()), "not a change");
        open.accept(with_card(&stored, 0.));
        assert_eq!(open.board().camera, Some(camera));
    }

    #[test]
    fn only_so_many_steps_are_kept() {
        let mut open = OpenBoard::new(Board::new("Plan").expect("a name"));
        for x in 0..MAX_STEPS + 5 {
            let next = with_card(open.board(), x as f32);
            open.accept(next);
        }
        let mut steps = 0;
        while step(&mut open, Undo) {
            steps += 1;
        }
        assert_eq!(steps, MAX_STEPS);
        assert_eq!(open.board().cards().len(), 5);
    }
}
