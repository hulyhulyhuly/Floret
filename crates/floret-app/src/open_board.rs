//! The board that the main window shows, and the way back from what was done to it.
//!
//! That includes the links between its notes, which are not stored with it: the lines
//! between the cards are a part of what one sees and changes there.
//!
//! GPUI-free like [`crate::library`], which keeps it.

use floret_core::boards::{Board, BoardLayout, Camera};
use floret_core::links::NoteLink;
use floret_core::model::NoteId;

/// How many changes can be taken back.
const MAX_STEPS: usize = 100;

/// The direction of a step through the changes to a board.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryStep {
    Undo,
    Redo,
}

impl HistoryStep {
    pub fn reversed(self) -> Self {
        match self {
            Self::Undo => Self::Redo,
            Self::Redo => Self::Undo,
        }
    }
}

/// The links between two notes that are stored with these: from the first one to the second,
/// and back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredLinks {
    pub notes: [NoteId; 2],
    pub links: [Option<NoteLink>; 2],
}

/// A change to the links between two notes, which only makes sense as long as they are
/// `before`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkStep {
    pub before: StoredLinks,
    pub after: StoredLinks,
}

impl LinkStep {
    /// The way back.
    pub fn reversed(self) -> Self {
        Self {
            before: self.after,
            after: self.before,
        }
    }
}

/// What has to be done to take a change back, or to make it again.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    /// What the layout is after that.
    pub layout: BoardLayout,
    /// What is done to links, in this order.
    pub links: Vec<LinkStep>,
}

/// A board as it is stored, and the way back to what it was before.
///
/// Only what the user has done here can be taken back. Once another program has changed
/// the layout, the earlier ones would undo that as well, so they are forgotten.
#[derive(Debug)]
pub struct OpenBoard {
    board: Board,
    /// The latest last, both of them.
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// How many steps there have been so far, without those back and forth.
    count: usize,
}

impl OpenBoard {
    pub fn new(board: Board) -> Self {
        Self {
            board,
            undo: Vec::new(),
            redo: Vec::new(),
            count: 0,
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
            self.remember(Step {
                layout: before,
                links: Vec::new(),
            });
        }
        self.replace(stored)
    }

    /// Takes note of what the user has done to the links between two notes. If the board
    /// does not show both of them, that has nothing to do with it.
    pub fn accept_links(&mut self, change: LinkStep) {
        let [from, to] = change.before.notes;
        if self.board.card(from).is_some() && self.board.card(to).is_some() {
            self.remember(Step {
                layout: self.board.layout(),
                links: vec![change.reversed()],
            });
        }
    }

    fn remember(&mut self, way_back: Step) {
        if self.undo.len() == MAX_STEPS {
            self.undo.remove(0);
        }
        self.undo.push(way_back);
        self.redo.clear();
        self.count += 1;
    }

    /// How many changes the user has made so far.
    pub fn step_count(&self) -> usize {
        self.count
    }

    /// Has everything since [`Self::step_count`] was `count` be taken back at once.
    pub fn join_steps(&mut self, count: usize) {
        let new = self.count.saturating_sub(count);
        if new < 2 {
            return;
        }
        let steps = self.undo.split_off(self.undo.len().saturating_sub(new));
        let Some(first) = steps.first() else {
            return;
        };
        self.undo.push(Step {
            layout: first.layout.clone(),
            links: steps
                .into_iter()
                .rev()
                .flat_map(|step| step.links)
                .collect(),
        });
        self.count = count + 1;
    }

    /// What a step does, if there is one.
    pub fn next(&self, step: HistoryStep) -> Option<&Step> {
        match step {
            HistoryStep::Undo => self.undo.last(),
            HistoryStep::Redo => self.redo.last(),
        }
    }

    /// Forgets [`Self::next`].
    pub fn skip(&mut self, step: HistoryStep) {
        match step {
            HistoryStep::Undo => self.undo.pop(),
            HistoryStep::Redo => self.redo.pop(),
        };
    }

    /// Takes over the board after [`Self::next`], once that is stored. `relinked` is what has
    /// become of the links with that, in this order.
    pub fn accept_step(&mut self, step: HistoryStep, stored: Board, relinked: Vec<LinkStep>) {
        self.skip(step);
        let back = Step {
            layout: self.board.layout(),
            links: relinked.into_iter().rev().map(LinkStep::reversed).collect(),
        };
        match step {
            HistoryStep::Undo => self.redo.push(back),
            HistoryStep::Redo => self.undo.push(back),
        }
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

    use super::HistoryStep::{Redo, Undo};
    use super::*;

    fn with_card(board: &Board, x: f32) -> Board {
        let mut board = board.clone();
        let card = Card {
            note: NoteId::new(),
            area: Area::new(x, 0., 200., 100.),
            ..
        };
        board.add_cards([card]).expect("room");
        board
    }

    /// Takes a step, as if all links were still what they have to be for that.
    fn step(open: &mut OpenBoard, step: HistoryStep) -> bool {
        let Some(Step { layout, links }) = open.next(step).cloned() else {
            return false;
        };
        let mut stored = open.board().clone();
        stored.restore_layout(layout);
        open.accept_step(step, stored, links);
        true
    }

    /// The first note is linked to the second one.
    fn linked(notes: [NoteId; 2]) -> LinkStep {
        let [_, target] = notes;
        let before = StoredLinks {
            notes,
            links: [None, None],
        };
        let mut after = before.clone();
        after.links[0] = Some(NoteLink {
            target,
            label: None,
        });
        LinkStep { before, after }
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
        assert!(open.next(Undo).is_none());
    }

    #[test]
    fn links_between_its_cards_are_steps() {
        let empty = Board::new("Plan").expect("a name");
        let two = with_card(&with_card(&empty, 0.), 300.);
        let [a, b] = [0, 1].map(|index| two.cards()[index].note);
        let mut open = OpenBoard::new(empty.clone());
        open.accept(two.clone());
        open.accept_links(linked([a, NoteId::new()]));
        assert_eq!(open.step_count(), 1, "that note is not on the board");

        let change = linked([a, b]);
        open.accept_links(change.clone());
        assert_eq!(open.step_count(), 2);
        let undo = open.next(Undo).expect("a step").clone();
        assert_eq!(undo.layout, two.layout(), "nothing has moved");
        assert_eq!(undo.links, [change.clone().reversed()]);
        assert!(step(&mut open, Undo));
        assert_eq!(open.next(Redo).expect("a step").links, [change]);
        assert!(step(&mut open, Undo));
        assert_eq!(open.board().cards(), empty.cards());
    }

    #[test]
    fn several_changes_can_be_one_step() {
        let empty = Board::new("Plan").expect("a name");
        let one = with_card(&empty, 0.);
        let two = with_card(&one, 300.);
        let [a, b] = [0, 1].map(|index| two.cards()[index].note);
        let mut open = OpenBoard::new(empty);
        open.accept(one.clone());
        let before = open.step_count();
        open.accept(two.clone());
        open.accept_links(linked([a, b]));
        open.accept_links(linked([b, a]));
        open.join_steps(before);
        assert_eq!(open.step_count(), before + 1);
        // What was done last is taken back first, and made again last.
        let back = [linked([b, a]).reversed(), linked([a, b]).reversed()];
        assert_eq!(open.next(Undo).expect("a step").links, back);
        assert!(step(&mut open, Undo));
        assert_eq!(open.board(), &one);
        let again = [linked([a, b]), linked([b, a])];
        assert_eq!(open.next(Redo).expect("a step").links, again);
        assert!(step(&mut open, Redo));
        assert_eq!(open.board(), &two);

        let count = open.step_count();
        open.join_steps(count);
        assert!(step(&mut open, Undo) && step(&mut open, Undo));
    }

    #[test]
    fn what_another_program_did_is_not_taken_back() {
        let empty = Board::new("Plan").expect("a name");
        let one = with_card(&empty, 0.);
        let mut open = OpenBoard::new(empty);
        open.accept(one.clone());
        assert!(!open.accept_elsewhere(one.clone()), "nothing new");
        assert!(open.next(Undo).is_some());
        assert!(open.accept_elsewhere(with_card(&one, 300.)));
        assert!(open.next(Undo).is_none());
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
