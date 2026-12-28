//! What the user has done to tiles, and the way back from that: their windows were moved,
//! resized, rolled up or gathered, notes have come into one or left it, and notes were linked.
//!
//! Every window has a way of its own. It is that of the notes in it, so it goes along with a
//! note from a window that it shares to one that it has to itself. Nothing of it is stored.
//!
//! GPUI-free like [`crate::library`], which keeps it.

use floret_core::groups::{GroupId, TileWindows};
use floret_core::model::NoteId;

use crate::open_board::{HistoryStep, LinkStep};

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

/// Where the upper left corner of a window is, to the right and down in the units of
/// [`ScreenRect`](floret_platform::placement::ScreenRect).
pub type Corner = (f64, f64);

/// How the window of a tile stands on the desktop.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TilePlace {
    /// `None` if the system tells nobody.
    pub corner: Option<Corner>,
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
        is_same_corner(self.corner, other.corner)
            && is_near(self.width.into(), other.width.into())
            && is_near(self.height.into(), other.height.into())
            && self.shaded == other.shaded
    }
}

fn is_near(one: f64, other: f64) -> bool {
    (one - other).abs() <= TOLERANCE
}

/// As far as anybody can tell.
fn is_same_corner(one: Option<Corner>, other: Option<Corner>) -> bool {
    match (one, other) {
        (Some(one), Some(other)) => is_near(one.0, other.0) && is_near(one.1, other.1),
        _ => true,
    }
}

/// A window that goes next to another one, or back to where it was before that.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GatheredTile {
    /// A note in it.
    pub note: NoteId,
    /// What it shows while it is open.
    pub unit: TileUnit,
    pub from: TileStand,
    pub to: TileStand,
}

impl GatheredTile {
    /// Whether the user sees a difference.
    pub fn is_moved(&self) -> bool {
        match (self.from, self.to) {
            (TileStand::At(from), TileStand::At(to)) => !is_same_corner(from, to),
            _ => true,
        }
    }

    fn reversed(self) -> Self {
        Self {
            from: self.to,
            to: self.from,
            ..self
        }
    }
}

/// Where a window is before or after it is gathered.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TileStand {
    /// Nowhere: it is closed. This is where it opens, as it is stored
    /// ([`NoteGeometry`](floret_core::model::NoteGeometry)).
    Closed { x: f32, y: f32 },
    /// `None` as in [`TilePlace`].
    At(Option<Corner>),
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
    /// Two notes are linked, or no longer.
    Links(LinkStep),
    /// Other windows go next to it, or away again.
    Gathering {
        /// A note in the one that stays where it is.
        source: NoteId,
        tiles: Vec<GatheredTile>,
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
            Self::Links(links) => Self::Links(links.reversed()),
            Self::Gathering { source, tiles } => Self::Gathering {
                source,
                tiles: tiles.into_iter().map(GatheredTile::reversed).collect(),
            },
        }
    }

    fn notes(&self) -> Vec<NoteId> {
        match self {
            Self::Place { notes, .. } => notes.clone(),
            Self::Windows { from, .. } => from.notes().collect(),
            Self::Links(links) => links.before.notes.to_vec(),
            Self::Gathering { source, tiles } => {
                let gathered = tiles.iter().map(|tile| tile.note);
                gathered.chain([*source]).collect()
            }
        }
    }

    /// Whether it leads on from the window of `unit`, with these `notes` in it.
    fn is_about(&self, unit: TileUnit, notes: &[NoteId]) -> bool {
        match self {
            Self::Place { unit: own, .. } => *own == unit,
            Self::Windows { .. } | Self::Links(_) | Self::Gathering { .. } => {
                self.shares_notes_with(notes)
            }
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
    fn what_was_gathered_goes_back_from_each_of_the_windows() {
        let [source, open, closed, other] = [(); 4].map(|()| NoteId::new());
        let tile = |note, from| GatheredTile {
            note,
            unit: TileUnit::Note(note),
            from,
            to: TileStand::At(Some((400., 0.))),
        };
        let was_open = tile(open, TileStand::At(Some((900., 0.))));
        let was_closed = tile(closed, TileStand::Closed { x: 120., y: 120. });
        let gathered = TileStep::Gathering {
            source,
            tiles: vec![was_open, was_closed],
        };
        for note in [source, open, closed] {
            let mut history = TileHistory::default();
            history.remember(gathered.clone());
            let unit = TileUnit::Note(note);
            assert_eq!(
                history.take(Undo, TileUnit::Note(other), &[other]),
                None,
                "has nothing to do with it"
            );
            let back = history.take(Undo, unit, &[note]).expect("a step");
            let TileStep::Gathering { tiles, .. } = &back else {
                panic!("the same step");
            };
            assert_eq!(tiles[0].to, was_open.from);
            assert_eq!(tiles[1].to, was_closed.from);
            assert_eq!(back.reversed(), gathered);
        }

        assert!(was_open.is_moved() && was_closed.is_moved());
        assert!(!tile(open, was_open.to).is_moved());
        assert!(!tile(open, TileStand::At(None)).is_moved(), "nobody knows");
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
