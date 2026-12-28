//! What the user has done to the windows of tiles, and the way back from that: they were
//! moved, resized or rolled up, and notes have come into one or left it.
//!
//! Every window has a way of its own. It is that of the notes in it, so it goes along with a
//! note from a window that it shares to one that it has to itself. Nothing of it is stored.
//!
//! GPUI-free like [`crate::library`], which keeps it.

use floret_core::groups::{GroupId, TileWindows};
use floret_core::model::NoteId;

use crate::open_board::HistoryStep;

/// How many changes can be taken back, those to all windows together.
const MAX_STEPS: usize = 200;
/// Windows stand on whole pixels, and with other scales their sizes are not quite those that
/// they were given. This much makes no difference.
const TOLERANCE: f64 = 1.;

/// What the window of a tile shows: one note, or several that share it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TileUnit {
    Note(NoteId),
    Group(GroupId),
}

/// How the window of a tile stands on the desktop.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TilePlace {
    /// Where its upper left corner is, in the units of
    /// [`ScreenRect`](floret_platform::placement::ScreenRect). `None` if the system tells
    /// nobody.
    pub corner: Option<(f64, f64)>,
    /// In logical pixels, as is the next one.
    pub width: f32,
    /// While it is not rolled up.
    pub height: f32,
    /// Rolled up to its header bar.
    pub shaded: bool,
}

impl TilePlace {
    /// Whether the user would see no difference.
    pub fn looks_like(&self, other: &Self) -> bool {
        let is_near = |one: f64, other: f64| (one - other).abs() <= TOLERANCE;
        let is_there = match (self.corner, other.corner) {
            (Some(one), Some(other)) => is_near(one.0, other.0) && is_near(one.1, other.1),
            _ => true,
        };
        is_there
            && is_near(self.width.into(), other.width.into())
            && is_near(self.height.into(), other.height.into())
            && self.shaded == other.shaded
    }
}

/// A step on the way of a window.
#[derive(Debug, Clone, PartialEq)]
pub enum TileStep {
    /// It goes to another place, gets another size, or is rolled up or down.
    Place {
        unit: TileUnit,
        /// The notes in it.
        notes: Vec<NoteId>,
        from: TilePlace,
        to: TilePlace,
    },
    /// Notes come into it or leave it, or share it in another way.
    Windows {
        /// One that is in the same window all the time.
        anchor: NoteId,
        from: TileWindows,
        to: TileWindows,
    },
}

impl TileStep {
    /// The way back.
    pub fn reversed(self) -> Self {
        match self {
            Self::Place {
                unit,
                notes,
                from,
                to,
            } => Self::Place {
                unit,
                notes,
                from: to,
                to: from,
            },
            Self::Windows { anchor, from, to } => Self::Windows {
                anchor,
                from: to,
                to: from,
            },
        }
    }

    fn notes(&self) -> Vec<NoteId> {
        match self {
            Self::Place { notes, .. } => notes.clone(),
            Self::Windows { from, .. } => from.notes().collect(),
        }
    }

    /// Whether it leads on from the window of `unit`, with these `notes` in it.
    fn is_about(&self, unit: TileUnit, notes: &[NoteId]) -> bool {
        match self {
            Self::Place { unit: own, .. } => *own == unit,
            Self::Windows { .. } => self.shares_notes_with(notes),
        }
    }

    fn shares_notes_with(&self, notes: &[NoteId]) -> bool {
        self.notes().iter().any(|note| notes.contains(note))
    }
}

/// The steps that can be taken now, in either direction.
#[derive(Debug, Default)]
pub struct TileHistory {
    /// The latest last, both of them.
    undo: Vec<TileStep>,
    redo: Vec<TileStep>,
}

impl TileHistory {
    /// Takes note of what the user has done. What they had taken back before that in the same
    /// windows cannot be done again.
    pub fn remember(&mut self, done: TileStep) {
        let notes = done.notes();
        self.redo.retain(|step| !step.shares_notes_with(&notes));
        self.put(HistoryStep::Undo, done.reversed());
    }

    /// Takes out what the next step is for the window of `unit`, with these `notes` in it.
    pub fn take(
        &mut self,
        step: HistoryStep,
        unit: TileUnit,
        notes: &[NoteId],
    ) -> Option<TileStep> {
        let steps = self.steps(step);
        let next = steps.iter().rposition(|step| step.is_about(unit, notes))?;
        Some(steps.remove(next))
    }

    /// Has `next` be the next step in that direction.
    pub fn put(&mut self, step: HistoryStep, next: TileStep) {
        let steps = self.steps(step);
        if steps.len() == MAX_STEPS {
            steps.remove(0);
        }
        steps.push(next);
    }

    fn steps(&mut self, step: HistoryStep) -> &mut Vec<TileStep> {
        match step {
            HistoryStep::Undo => &mut self.undo,
            HistoryStep::Redo => &mut self.redo,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::HistoryStep::{Redo, Undo};
    use super::*;

    fn place(left: f64) -> TilePlace {
        TilePlace {
            corner: Some((left, 0.)),
            width: 300.,
            height: 200.,
            shaded: false,
        }
    }

    fn moved(note: NoteId, from: f64, to: f64) -> TileStep {
        TileStep::Place {
            unit: TileUnit::Note(note),
            notes: vec![note],
            from: place(from),
            to: place(to),
        }
    }

    /// Takes a step for the window of `note`, and returns where that leads.
    fn go(history: &mut TileHistory, step: HistoryStep, note: NoteId) -> Option<f64> {
        let taken = history.take(step, TileUnit::Note(note), &[note])?;
        history.put(step.reversed(), taken.clone().reversed());
        let TileStep::Place { to, .. } = taken else {
            panic!("windows only move here");
        };
        Some(to.corner?.0)
    }

    #[test]
    fn every_window_goes_its_own_way() {
        let [a, b] = [NoteId::new(), NoteId::new()];
        let mut history = TileHistory::default();
        history.remember(moved(a, 0., 10.));
        history.remember(moved(b, 500., 600.));
        history.remember(moved(a, 10., 20.));

        assert_eq!(go(&mut history, Undo, a), Some(10.));
        assert_eq!(go(&mut history, Undo, a), Some(0.));
        assert_eq!(go(&mut history, Undo, a), None);
        assert_eq!(go(&mut history, Redo, b), None);
        assert_eq!(go(&mut history, Undo, b), Some(500.));

        // Something new ends what could be done again, but only there.
        history.remember(moved(b, 500., 700.));
        assert_eq!(go(&mut history, Redo, b), None);
        assert_eq!(go(&mut history, Redo, a), Some(10.));
        assert_eq!(go(&mut history, Redo, a), Some(20.));
        assert_eq!(go(&mut history, Redo, a), None);
        assert_eq!(go(&mut history, Undo, a), Some(10.));
    }

    #[test]
    fn only_so_many_steps_are_remembered() {
        let note = NoteId::new();
        let mut history = TileHistory::default();
        for step in 0..MAX_STEPS + 5 {
            history.remember(moved(note, step as f64, step as f64 + 1.));
        }
        let mut last = None;
        while let Some(left) = go(&mut history, Undo, note) {
            last = Some(left);
        }
        assert_eq!(last, Some(5.));
    }

    #[test]
    fn what_nobody_sees_is_no_difference() {
        let here = place(100.);
        assert!(here.looks_like(&place(101.)));
        assert!(!here.looks_like(&place(102.)));
        let wider = |by: f32| TilePlace {
            width: here.width + by,
            ..here
        };
        assert!(here.looks_like(&wider(0.7)));
        assert!(!here.looks_like(&wider(5.)));
        let rolled_up = TilePlace {
            shaded: true,
            ..here
        };
        assert!(!here.looks_like(&rolled_up));
        // Where the system tells no place, only the rest counts.
        let somewhere = TilePlace {
            corner: None,
            ..here
        };
        assert!(somewhere.looks_like(&somewhere) && somewhere.looks_like(&here));
    }
}
