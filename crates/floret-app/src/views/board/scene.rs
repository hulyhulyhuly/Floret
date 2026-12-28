//! What there is to be seen on a board, where it is, and what is at a point of it.
//!
//! GPUI-free: a board has cards that stand over each other, lines that only cover a part
//! of the space they are in, and handles that are larger than they look. One place that
//! knows all of that is easier to follow than as many elements with listeners.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use floret_core::boards::{Area, Board, CardSide, FrameId};
use floret_core::links::{LinkOrigin, LinkedPair};
use floret_core::model::NoteId;

use super::curve::Curve;

/// How far from a line a click still means it. This and the others below are in pixels of
/// the window at 100 % UI scale, however large the board is shown.
const LINE_TOLERANCE: f32 = 6.;
/// The size of the corner of a card or a frame by which its size is changed.
const CORNER: f32 = 14.;
/// How far from the middle of a dot a press still means it.
const DOT_TOLERANCE: f32 = 9.;
/// The height of the title of a frame, by which it is moved: in pixels of the board, but
/// never less than so many of the window.
const FRAME_TITLE: f32 = 30.;
const MIN_FRAME_TITLE: f32 = 22.;

pub(super) const SIDES: [CardSide; 4] = [
    CardSide::Top,
    CardSide::Right,
    CardSide::Bottom,
    CardSide::Left,
];

/// Something at a point of a board.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Target {
    /// The board itself, where nothing else is.
    Board,
    Card(NoteId),
    /// The lower right corner of a card.
    CardCorner(NoteId),
    /// The dot at a side of a card that a link is dragged from.
    Dot(NoteId, CardSide),
    /// The title of a frame. The rest of it is just background.
    Frame(FrameId),
    FrameCorner(FrameId),
    /// The line of the link from one note to another.
    Line(NoteId, NoteId),
}

/// The items that the user has chosen to do something with.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Selection {
    pub cards: Vec<NoteId>,
    pub frames: Vec<FrameId>,
    /// A line is chosen on its own.
    pub line: Option<(NoteId, NoteId)>,
}

impl Selection {
    pub fn of_card(note: NoteId) -> Self {
        Self {
            cards: vec![note],
            ..Self::default()
        }
    }

    pub fn of_frame(id: FrameId) -> Self {
        Self {
            frames: vec![id],
            ..Self::default()
        }
    }

    /// Just `target`, if that can be chosen.
    pub fn of(target: Target) -> Self {
        match target {
            Target::Board => Self::default(),
            Target::Card(id) | Target::CardCorner(id) | Target::Dot(id, _) => Self::of_card(id),
            Target::Frame(id) | Target::FrameCorner(id) => Self::of_frame(id),
            Target::Line(from, to) => Self {
                line: Some((from, to)),
                ..Self::default()
            },
        }
    }

    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub fn contains(&self, target: Target) -> bool {
        match target {
            Target::Board => false,
            Target::Card(id) | Target::CardCorner(id) | Target::Dot(id, _) => {
                self.cards.contains(&id)
            }
            Target::Frame(id) | Target::FrameCorner(id) => self.frames.contains(&id),
            Target::Line(from, to) => self.line == Some((from, to)),
        }
    }

    /// Adds a card or a frame, or takes it out if it is in there.
    pub fn toggle(&mut self, target: Target) {
        let Self { cards, frames, .. } = Self::of(target);
        self.line = None;
        for id in cards {
            toggle(&mut self.cards, id);
        }
        for id in frames {
            toggle(&mut self.frames, id);
        }
    }

    /// Takes out what is not there any more.
    pub fn keep_only(&mut self, scene: &Scene) {
        self.cards.retain(|note| scene.card(*note).is_some());
        self.frames.retain(|id| scene.frame(*id).is_some());
        self.line = self.line.filter(|pair| scene.line(*pair).is_some());
    }

    /// Adds what is in `other`.
    pub fn extend(&mut self, other: Self) {
        let known: HashSet<_> = self.cards.iter().copied().collect();
        self.cards
            .extend(other.cards.into_iter().filter(|id| !known.contains(id)));
        for id in other.frames {
            if !self.frames.contains(&id) {
                self.frames.push(id);
            }
        }
    }
}

fn toggle<T: PartialEq>(items: &mut Vec<T>, item: T) {
    match items.iter().position(|other| *other == item) {
        Some(index) => {
            items.remove(index);
        }
        None => items.push(item),
    }
}

/// Places of cards and frames, such as those of what is dragged and not stored yet.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Moves {
    pub cards: HashMap<NoteId, Area>,
    pub frames: HashMap<FrameId, Area>,
}

impl Moves {
    /// Just the card or the frame that `target` is, at `area`.
    pub fn of(target: Target, area: Area) -> Self {
        let Selection { cards, frames, .. } = Selection::of(target);
        Self {
            cards: cards.into_iter().map(|note| (note, area)).collect(),
            frames: frames.into_iter().map(|id| (id, area)).collect(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.cards.is_empty() && self.frames.is_empty()
    }

    /// All of them, `offset` further.
    pub fn moved_by(mut self, offset: (f32, f32)) -> Self {
        for area in self.cards.values_mut().chain(self.frames.values_mut()) {
            *area = area.moved_by(offset);
        }
        self
    }

    /// Where the card or the frame that `target` is goes.
    pub fn place_of(&self, target: Target) -> Option<Area> {
        match target {
            Target::Card(id) | Target::CardCorner(id) | Target::Dot(id, _) => {
                self.cards.get(&id).copied()
            }
            Target::Frame(id) | Target::FrameCorner(id) => self.frames.get(&id).copied(),
            Target::Board | Target::Line(..) => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct SceneFrame {
    pub id: FrameId,
    pub title: String,
    pub area: Area,
}

/// A link between two cards.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Line {
    pub link: LinkedPair,
    pub curve: Curve,
}

impl Line {
    /// Whether the link is only in the text of a note, where nothing but an edit removes it.
    pub fn is_in_text(&self) -> bool {
        self.link.origin == LinkOrigin::Text
    }
}

/// Everything on a board as it is shown right now.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Scene {
    pub frames: Vec<SceneFrame>,
    /// Shared with what draws them, which looks whether they are still the same.
    pub lines: Arc<Vec<Line>>,
    /// Those in front last.
    pub cards: Vec<(NoteId, Area)>,
    /// The cards that are as large as their notes.
    pub whole: HashSet<NoteId>,
}

impl Scene {
    /// Leaves out the cards of notes that do not exist, as `exists` says. The cards that
    /// are `chosen` are in front of the others.
    pub fn new(
        board: &Board,
        links: &[LinkedPair],
        moves: &Moves,
        exists: impl Fn(NoteId) -> bool,
        chosen: &[NoteId],
    ) -> Self {
        let frames = board
            .frames()
            .iter()
            .map(|frame| SceneFrame {
                id: frame.id,
                title: frame.title.clone(),
                area: moves.frames.get(&frame.id).copied().unwrap_or(frame.area),
            })
            .collect();
        let chosen: HashSet<_> = chosen.iter().collect();
        let mut cards: Vec<_> = board
            .cards()
            .iter()
            .filter(|card| exists(card.note))
            .map(|card| {
                let area = moves.cards.get(&card.note).copied();
                (card.note, area.unwrap_or(card.area))
            })
            .collect();
        cards.sort_by_key(|(note, _)| chosen.contains(note));
        let whole = board.cards().iter();
        let whole = whole.filter(|card| card.size_before.is_some());
        let whole = whole.map(|card| card.note).collect();
        let places: HashMap<_, _> = cards.iter().copied().collect();
        let lines = links
            .iter()
            .filter_map(|link| {
                let (from, to) = (places.get(&link.from)?, places.get(&link.to)?);
                Some(Line {
                    link: link.clone(),
                    curve: Curve::between(*from, *to, link.both_ways),
                })
            })
            .collect();
        Self {
            frames,
            lines: Arc::new(lines),
            cards,
            whole,
        }
    }

    pub fn card(&self, note: NoteId) -> Option<Area> {
        let mut cards = self.cards.iter();
        cards.find(|(id, _)| *id == note).map(|(_, area)| *area)
    }

    pub fn frame(&self, id: FrameId) -> Option<&SceneFrame> {
        self.frames.iter().find(|frame| frame.id == id)
    }

    pub fn line(&self, (from, to): (NoteId, NoteId)) -> Option<&Line> {
        let mut lines = self.lines.iter();
        lines.find(|line| (line.link.from, line.link.to) == (from, to))
    }

    /// Every card and every frame.
    pub fn everything(&self) -> Selection {
        Selection {
            cards: self.cards.iter().map(|(note, _)| *note).collect(),
            frames: self.frames.iter().map(|frame| frame.id).collect(),
            line: None,
        }
    }

    /// Where the cards and the frames are.
    pub fn areas(&self) -> impl Iterator<Item = Area> {
        let frames = self.frames.iter().map(|frame| frame.area);
        self.cards.iter().map(|(_, area)| *area).chain(frames)
    }

    /// The area that everything is in.
    pub fn bounds(&self) -> Option<Area> {
        Area::around(self.areas())
    }

    /// Where the items of `selection` are.
    pub fn places_of(&self, selection: &Selection) -> Moves {
        let cards = selection.cards.iter();
        let frames = selection.frames.iter();
        Moves {
            cards: cards
                .filter_map(|note| Some((*note, self.card(*note)?)))
                .collect(),
            frames: frames
                .filter_map(|id| Some((*id, self.frame(*id)?.area)))
                .collect(),
        }
    }

    /// All that is in `area` as a whole.
    pub fn inside(&self, area: Area) -> Selection {
        Selection {
            cards: self
                .cards
                .iter()
                .filter(|(_, card)| area.encloses(*card))
                .map(|(note, _)| *note)
                .collect(),
            frames: self
                .frames
                .iter()
                .filter(|frame| area.encloses(frame.area))
                .map(|frame| frame.id)
                .collect(),
            line: None,
        }
    }

    /// What goes along if the items of `selection` are moved: those, and all that the
    /// frames among them hold.
    pub fn moved_with(&self, selection: &Selection) -> Selection {
        let areas: Vec<_> = selection
            .frames
            .iter()
            .filter_map(|id| Some(self.frame(*id)?.area))
            .collect();
        let is_held = |area: Area| areas.iter().any(|frame| frame.contains(area.center()));
        let mut moved = selection.clone();
        moved.extend(Selection {
            cards: self
                .cards
                .iter()
                .filter(|(_, area)| is_held(*area))
                .map(|(note, _)| *note)
                .collect(),
            // One that is around another has its middle in it as well, but is no part of it.
            frames: self
                .frames
                .iter()
                .filter(|frame| areas.iter().any(|area| area.encloses(frame.area)))
                .map(|frame| frame.id)
                .collect(),
            line: None,
        });
        moved
    }

    /// The area that the items of `selection` are in.
    pub fn bounds_of(&self, selection: &Selection) -> Option<Area> {
        let Moves { cards, frames } = self.places_of(selection);
        Area::around(cards.into_values().chain(frames.into_values()))
    }

    /// The card at a point, the one in front if there are several.
    pub fn card_at(&self, place: (f32, f32)) -> Option<NoteId> {
        let mut cards = self.cards.iter().rev();
        cards
            .find(|(_, area)| area.contains(place))
            .map(|(note, _)| *note)
    }

    /// What is at a point. `dotted` is the card that shows its dots, and `pixel` how much
    /// of the board one pixel of the window is at 100 % UI scale.
    pub fn target_at(&self, place: (f32, f32), dotted: Option<NoteId>, pixel: f32) -> Target {
        let dots = dotted.and_then(|note| Some((note, self.card(note)?)));
        if let Some((note, area)) = dots {
            let reach = DOT_TOLERANCE * pixel;
            for side in SIDES {
                let (x, y) = side.middle_of(area);
                if (place.0 - x).hypot(place.1 - y) <= reach {
                    return Target::Dot(note, side);
                }
            }
        }
        for (note, area) in self.cards.iter().rev() {
            if area.contains(place) {
                return if is_in_corner(*area, place, pixel) {
                    Target::CardCorner(*note)
                } else {
                    Target::Card(*note)
                };
            }
        }
        let tolerance = LINE_TOLERANCE * pixel;
        let mut lines = self.lines.iter().rev();
        if let Some(line) = lines.find(|line| line.curve.passes(place, tolerance)) {
            return Target::Line(line.link.from, line.link.to);
        }
        for frame in self.frames.iter().rev() {
            if !frame.area.contains(place) {
                continue;
            }
            if is_in_corner(frame.area, place, pixel) {
                return Target::FrameCorner(frame.id);
            }
            if place.1 - frame.area.y <= frame_title_height(pixel) {
                return Target::Frame(frame.id);
            }
        }
        Target::Board
    }
}

/// The height of the title of a frame, in pixels of the board.
pub(super) fn frame_title_height(pixel: f32) -> f32 {
    FRAME_TITLE.max(MIN_FRAME_TITLE * pixel)
}

fn is_in_corner(area: Area, (x, y): (f32, f32), pixel: f32) -> bool {
    // Of something small, most still has to be there to be moved.
    let size = (CORNER * pixel).min(area.width / 3.).min(area.height / 3.);
    x >= area.right() - size && y >= area.bottom() - size
}

#[cfg(test)]
mod tests {
    use floret_core::boards::Card;

    use super::*;

    fn link(from: NoteId, to: NoteId) -> LinkedPair {
        LinkedPair {
            from,
            to,
            both_ways: false,
            origin: LinkOrigin::Stored,
            label: None,
        }
    }

    /// Cards of 200 by 100 pixels at these places.
    fn board<const N: usize>(places: [(f32, f32); N]) -> (Board, [NoteId; N]) {
        let mut board = Board::new("Plan").expect("a name");
        let notes = places.map(|_| NoteId::new());
        let cards = notes.iter().zip(places).map(|(note, (x, y))| Card {
            note: *note,
            area: Area::new(x, y, 200., 100.),
            ..
        });
        board.add_cards(cards).expect("room");
        (board, notes)
    }

    fn scene(board: &Board, links: &[LinkedPair]) -> Scene {
        Scene::new(board, links, &Moves::default(), |_| true, &[])
    }

    #[test]
    fn a_scene_shows_what_is_there() {
        let (mut board, [a, b, gone]) = board([(0., 0.), (400., 0.), (800., 0.)]);
        let frame = board
            .add_frame("Ideas", Area::new(-20., -40., 500., 200.))
            .expect("a frame");
        let links = [link(a, b), link(b, gone)];
        let moves = Moves {
            cards: [(b, Area::new(0., 400., 200., 100.))].into(),
            frames: [(frame, Area::new(0., 0., 300., 300.))].into(),
        };
        let scene = Scene::new(&board, &links, &moves, |note| note != gone, &[a]);
        assert_eq!(
            scene.cards,
            [
                (b, Area::new(0., 400., 200., 100.)),
                (a, Area::new(0., 0., 200., 100.)),
            ],
            "the chosen one is in front"
        );
        assert_eq!(
            scene.lines.len(),
            1,
            "one leads to a card that is not there"
        );
        assert_eq!(scene.frames[0].area, Area::new(0., 0., 300., 300.));
        assert_eq!(scene.bounds(), Some(Area::new(0., 0., 300., 500.)));
        assert!(scene.line((a, b)).is_some() && scene.line((b, a)).is_none());
        assert_eq!(Scene::default().bounds(), None);
    }

    #[test]
    fn what_is_in_front_is_found_first() {
        let (mut board, [a, b, c]) = board([(0., 0.), (100., 50.), (600., 0.)]);
        let frame = board
            .add_frame("Ideas", Area::new(-50., -50., 1_000., 500.))
            .expect("a frame");
        let scene = scene(&board, &[link(b, c)]);
        let at = |x: f32, y: f32| scene.target_at((x, y), None, 1.);
        assert_eq!(at(50., 20.), Target::Card(a));
        assert_eq!(at(150., 80.), Target::Card(b), "it is in front there");
        assert_eq!(scene.card_at((150., 80.)), Some(b));
        assert_eq!(at(295., 145.), Target::CardCorner(b));
        assert_eq!(at(195., 95.), Target::Card(b), "and covers that corner");
        assert_eq!(at(310., 100.), Target::Line(b, c));
        assert_eq!(at(310., 110.), Target::Board);
        assert_eq!(at(400., -45.), Target::Frame(frame));
        assert_eq!(at(400., 300.), Target::Board, "just its background");
        assert_eq!(at(945., 445.), Target::FrameCorner(frame));
        assert_eq!(at(2_000., 0.), Target::Board);
    }

    #[test]
    fn dots_reach_further_than_their_card() {
        let (board, [a]) = board([(0., 0.)]);
        let scene = scene(&board, &[]);
        let outside = (207., 50.);
        assert_eq!(scene.target_at(outside, None, 1.), Target::Board);
        assert_eq!(
            scene.target_at(outside, Some(a), 1.),
            Target::Dot(a, CardSide::Right)
        );
        assert_eq!(
            scene.target_at((100., 4.), Some(a), 1.),
            Target::Dot(a, CardSide::Top)
        );
        assert_eq!(scene.target_at((220., 50.), Some(a), 1.), Target::Board);
        // Twice as much of the board is under the pointer if it is shown half as large.
        assert_eq!(
            scene.target_at((217., 50.), Some(a), 2.),
            Target::Dot(a, CardSide::Right)
        );
    }

    #[test]
    fn handles_stay_large_enough_when_the_board_is_small() {
        let mut board = Board::new("Plan").expect("a name");
        let frame = board
            .add_frame("Ideas", Area::new(0., 0., 1_000., 800.))
            .expect("a frame");
        let scene = scene(&board, &[]);
        let below_title = (500., 100.);
        assert_eq!(scene.target_at(below_title, None, 1.), Target::Board);
        assert_eq!(scene.target_at(below_title, None, 5.), Target::Frame(frame));
    }

    #[test]
    fn a_frame_takes_along_what_it_holds() {
        let (mut board, [inside, outside]) = board([(50., 50.), (900., 50.)]);
        let around = board
            .add_frame("All", Area::new(-100., -100., 2_000., 900.))
            .expect("a frame");
        let frame = board
            .add_frame("Ideas", Area::new(0., 0., 300., 300.))
            .expect("a frame");
        let scene = scene(&board, &[]);
        let moved = scene.moved_with(&Selection::of_frame(frame));
        assert_eq!((moved.cards, moved.frames), (vec![inside], vec![frame]));
        let moved = scene.moved_with(&Selection::of_frame(around));
        assert_eq!(moved.cards, [inside, outside]);
        assert_eq!(moved.frames, [around, frame]);
        let moved = scene.moved_with(&Selection::of_card(outside));
        assert_eq!((moved.cards, moved.frames), (vec![outside], vec![]));

        let places = scene.places_of(&scene.moved_with(&Selection::of_frame(frame)));
        let places = places.moved_by((10., -20.));
        let card = Area::new(60., 30., 200., 100.);
        assert_eq!(places.place_of(Target::Card(inside)), Some(card));
        assert_eq!(places.place_of(Target::CardCorner(outside)), None);
        let area = Area::new(10., -20., 300., 300.);
        assert_eq!(places.place_of(Target::Frame(frame)), Some(area));
        assert!(!places.is_empty() && Moves::default().is_empty());
        let resized = Moves::of(Target::FrameCorner(frame), area);
        assert_eq!(resized.place_of(Target::Frame(frame)), Some(area));
    }

    #[test]
    fn an_area_selects_what_is_in_it_as_a_whole() {
        let (board, [a, b]) = board([(0., 0.), (300., 0.)]);
        let scene = scene(&board, &[]);
        let inside = |x: f32| scene.inside(Area::between((-10., -10.), (x, 110.)));
        assert_eq!(inside(150.).cards, []);
        assert_eq!(inside(400.).cards, [a]);
        assert_eq!(inside(500.).cards, [a, b]);
        let both = inside(500.);
        assert_eq!(scene.bounds_of(&both), Some(Area::new(0., 0., 500., 100.)));
        assert_eq!(scene.bounds_of(&Selection::default()), None);
    }

    #[test]
    fn a_selection_grows_and_shrinks() {
        let [a, b] = [NoteId::new(), NoteId::new()];
        let mut selection = Selection::of(Target::Line(a, b));
        assert!(selection.contains(Target::Line(a, b)));
        selection.toggle(Target::Card(a));
        assert_eq!(selection, Selection::of_card(a), "a line is on its own");
        selection.toggle(Target::Card(b));
        assert!(selection.contains(Target::CardCorner(b)));
        selection.toggle(Target::Card(a));
        assert_eq!(selection, Selection::of_card(b));
        selection.extend(Selection {
            cards: vec![a, b],
            ..Selection::default()
        });
        assert_eq!(selection.cards, [b, a]);
        assert!(Selection::of(Target::Board).is_empty());
    }

    #[test]
    fn what_is_gone_is_not_selected_any_more() {
        let (mut board, [a, b]) = board([(0., 0.), (300., 0.)]);
        let frame = board
            .add_frame("Ideas", Area::new(-50., -50., 1_000., 500.))
            .expect("a frame");
        let links = [link(a, b)];
        let before = scene(&board, &links);
        let mut all = before.everything();
        assert_eq!((all.cards.len(), all.frames.len()), (2, 1));
        all.line = Some((a, b));
        all.keep_only(&before);
        assert_eq!((all.cards.len(), all.frames.len()), (2, 1));
        assert_eq!(all.line, Some((a, b)));

        board.remove_cards(&[b]);
        board.remove_frames(&[frame]);
        all.keep_only(&scene(&board, &links));
        assert_eq!(all, Selection::of_card(a));
    }
}
