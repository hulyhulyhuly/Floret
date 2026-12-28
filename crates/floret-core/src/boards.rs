//! Boards: notes laid out on a plane, to see how they belong together.
//!
//! A board is a view. It knows where the cards of its notes are and what was in sight
//! last, and nothing else: a card shows the text of its note, and the lines between the
//! cards are the links of the notes ([`crate::links`]). So every board shows the same
//! links, and a board that is deleted takes no note with it.
//!
//! A card can outlast its note. Whatever shows a board leaves such a card out, but it
//! stays stored, as the note may come back from the trash.

mod arrange;
pub(crate) mod json_canvas;

use std::collections::HashSet;
use std::fmt;
use std::str::FromStr;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub use self::arrange::{arranged, free_place};
use crate::error::{CoreError, Result};
use crate::model::NoteId;
use crate::storage::deserialize_leniently;

/// Most cards on a board, and most frames. Far more than anybody can overlook; keeps a
/// runaway script from making a board that nobody can use.
pub const MAX_ITEMS: usize = 2_000;
/// Longest name of a board and longest title of a frame, in characters.
pub const MAX_NAME_CHARS: usize = 64;

/// How big a new card is.
pub const CARD_SIZE: (f32, f32) = (260., 180.);
/// The smallest size of a card or a frame, which still shows its title.
pub const MIN_ITEM_SIZE: (f32, f32) = (96., 48.);
/// The largest size of a card or a frame.
pub const MAX_ITEM_SIZE: f32 = 20_000.;
/// How far from the middle of the board something can be. Beyond that, an `f32` is not
/// exact enough to draw with.
const MAX_DISTANCE: f32 = 1_000_000.;

pub const MIN_ZOOM: f32 = 0.1;
pub const MAX_ZOOM: f32 = 3.;

/// Identifier of a board. Like a [`NoteId`], it sorts by creation time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct BoardId(Uuid);

impl fmt::Display for BoardId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl FromStr for BoardId {
    type Err = uuid::Error;

    fn from_str(text: &str) -> Result<Self, uuid::Error> {
        text.parse().map(Self)
    }
}

/// Identifier of a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct FrameId(Uuid);

impl fmt::Display for FrameId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// A rectangle on a board, in the pixels of the board at its natural size. `y` grows
/// downwards.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Area {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// The smallest one that has both points in it.
    pub fn between(from: (f32, f32), to: (f32, f32)) -> Self {
        let (x, y) = (from.0.min(to.0), from.1.min(to.1));
        Self::new(x, y, from.0.max(to.0) - x, from.1.max(to.1) - y)
    }

    pub fn right(self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(self) -> f32 {
        self.y + self.height
    }

    pub fn center(self) -> (f32, f32) {
        (self.x + self.width / 2., self.y + self.height / 2.)
    }

    pub fn contains(self, (x, y): (f32, f32)) -> bool {
        (self.x..=self.right()).contains(&x) && (self.y..=self.bottom()).contains(&y)
    }

    pub fn overlaps(self, other: Self) -> bool {
        self.x < other.right()
            && other.x < self.right()
            && self.y < other.bottom()
            && other.y < self.bottom()
    }

    /// Whether all of `other` is in this one.
    pub fn encloses(self, other: Self) -> bool {
        self.x <= other.x
            && self.y <= other.y
            && self.right() >= other.right()
            && self.bottom() >= other.bottom()
    }

    /// The smallest one around both.
    pub fn joined(self, other: Self) -> Self {
        Self::between(
            (self.x.min(other.x), self.y.min(other.y)),
            (
                self.right().max(other.right()),
                self.bottom().max(other.bottom()),
            ),
        )
    }

    /// The smallest one around all of them, if there are any.
    pub fn around(areas: impl IntoIterator<Item = Self>) -> Option<Self> {
        areas.into_iter().reduce(Self::joined)
    }

    pub fn moved_by(self, (dx, dy): (f32, f32)) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            ..self
        }
    }

    /// Larger by `margin` on every side.
    pub fn grown_by(self, margin: f32) -> Self {
        Self::new(
            self.x - margin,
            self.y - margin,
            self.width + 2. * margin,
            self.height + 2. * margin,
        )
    }

    /// This one if it makes sense as the place of something on a board, or else the
    /// closest one that does.
    fn sanitized(self) -> Self {
        let place = |value: f32| {
            if value.is_finite() {
                value.clamp(-MAX_DISTANCE, MAX_DISTANCE)
            } else {
                0.
            }
        };
        let size = |value: f32, usual: f32, least: f32| {
            if value.is_finite() {
                value.clamp(least, MAX_ITEM_SIZE)
            } else {
                usual
            }
        };
        Self {
            x: place(self.x),
            y: place(self.y),
            width: size(self.width, CARD_SIZE.0, MIN_ITEM_SIZE.0),
            height: size(self.height, CARD_SIZE.1, MIN_ITEM_SIZE.1),
        }
    }
}

/// Where a line between two cards leaves one of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardSide {
    Top,
    Right,
    Bottom,
    Left,
}

impl CardSide {
    /// The middle of this side of `area`.
    pub fn middle_of(self, area: Area) -> (f32, f32) {
        let (x, y) = area.center();
        match self {
            Self::Top => (x, area.y),
            Self::Right => (area.right(), y),
            Self::Bottom => (x, area.bottom()),
            Self::Left => (area.x, y),
        }
    }

    /// The direction away from the card.
    pub fn outwards(self) -> (f32, f32) {
        match self {
            Self::Top => (0., -1.),
            Self::Right => (1., 0.),
            Self::Bottom => (0., 1.),
            Self::Left => (-1., 0.),
        }
    }
}

/// Which sides of two cards a line between them connects: those that face each other.
/// Where there is room for a line both ways, it goes along the way that one reads.
pub fn facing_sides(from: Area, to: Area) -> (CardSide, CardSide) {
    /// How far apart cards are at least for a line between their left and right sides.
    const ROOM: f32 = 40.;
    let gap_x = (to.x - from.right()).max(from.x - to.right());
    let gap_y = (to.y - from.bottom()).max(from.y - to.bottom());
    if gap_x >= ROOM || gap_x >= gap_y {
        if from.center().0 <= to.center().0 {
            (CardSide::Right, CardSide::Left)
        } else {
            (CardSide::Left, CardSide::Right)
        }
    } else if from.center().1 <= to.center().1 {
        (CardSide::Bottom, CardSide::Top)
    } else {
        (CardSide::Top, CardSide::Bottom)
    }
}

/// A note on a board.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Card {
    pub note: NoteId,
    #[serde(flatten)]
    pub area: Area,
    /// The size that the card had before it became as large as its note. As long as there is
    /// one, the card gets higher and lower with that. How high it is depends on the fonts of
    /// the computer, so what is stored is only how high it was there the last time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_before: Option<(f32, f32)> = None,
}

impl Card {
    fn sanitized(self) -> Self {
        let size_before = self.size_before.map(|(width, height)| {
            let area = Area::new(0., 0., width, height).sanitized();
            (area.width, area.height)
        });
        Self {
            note: self.note,
            area: self.area.sanitized(),
            size_before,
        }
    }
}

/// A rectangle behind the cards that says what those in it have in common.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    pub id: FrameId,
    #[serde(default)]
    pub title: String,
    #[serde(flatten)]
    pub area: Area,
}

impl Frame {
    /// Whether something at `area` belongs to it: the middle of that is in the frame.
    pub fn holds(&self, area: Area) -> bool {
        self.area.contains(area.center())
    }
}

/// Which part of a board is in sight.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Camera {
    /// The point of the board in the upper left corner.
    pub x: f32 = -40.,
    pub y: f32 = -40.,
    pub zoom: f32 = 1.,
}

impl Camera {
    pub fn sanitized(self) -> Self {
        let usual = Self::default();
        let place = |value: f32, usual: f32| {
            if value.is_finite() {
                value.clamp(-MAX_DISTANCE, MAX_DISTANCE)
            } else {
                usual
            }
        };
        Self {
            x: place(self.x, usual.x),
            y: place(self.y, usual.y),
            zoom: if self.zoom.is_finite() {
                self.zoom.clamp(MIN_ZOOM, MAX_ZOOM)
            } else {
                usual.zoom
            },
        }
    }
}

/// What is on a board and where, to come back to it later.
#[derive(Debug, Clone, PartialEq)]
pub struct BoardLayout {
    cards: Vec<Card>,
    frames: Vec<Frame>,
}

/// Notes laid out on a plane; see the [module docs](self).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Board {
    pub id: BoardId,
    #[serde(default)]
    name: String,
    /// What was in sight last, or `None` if nobody has looked at the board yet, for example
    /// because it was imported. All of it should be shown then.
    #[serde(default)]
    pub camera: Option<Camera>,
    /// One for a note at most. The later ones are in front of the earlier ones.
    #[serde(default, deserialize_with = "deserialize_leniently")]
    cards: Vec<Card>,
    #[serde(default, deserialize_with = "deserialize_leniently")]
    frames: Vec<Frame>,
    /// When it was on the screen last. The app opens the one that was.
    #[serde(default)]
    pub shown_at: Timestamp,
}

impl Board {
    pub fn new(name: &str) -> Result<Self> {
        Ok(Self {
            id: BoardId(Uuid::now_v7()),
            name: checked_name(name)?,
            camera: None,
            cards: Vec::new(),
            frames: Vec::new(),
            shown_at: Timestamp::now(),
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn rename(&mut self, name: &str) -> Result<()> {
        self.name = checked_name(name)?;
        Ok(())
    }

    /// The cards, those in front last.
    pub fn cards(&self) -> &[Card] {
        &self.cards
    }

    pub fn card(&self, note: NoteId) -> Option<&Card> {
        self.cards.iter().find(|card| card.note == note)
    }

    pub fn frames(&self) -> &[Frame] {
        &self.frames
    }

    pub fn frame(&self, id: FrameId) -> Option<&Frame> {
        self.frames.iter().find(|frame| frame.id == id)
    }

    /// Puts cards in front of the others. A note that has one already keeps that one.
    pub fn add_cards(&mut self, cards: impl IntoIterator<Item = Card>) -> Result<()> {
        let mut known: HashSet<_> = self.cards.iter().map(|card| card.note).collect();
        let new: Vec<_> = cards
            .into_iter()
            .filter(|card| known.insert(card.note))
            .map(Card::sanitized)
            .collect();
        if self.cards.len() + new.len() > MAX_ITEMS {
            return Err(CoreError::InvalidBoard("too many cards for one board"));
        }
        self.cards.extend(new);
        Ok(())
    }

    /// Takes the cards of `notes` off the board. The notes stay.
    pub fn remove_cards(&mut self, notes: &[NoteId]) {
        self.cards.retain(|card| !notes.contains(&card.note));
    }

    fn card_mut(&mut self, note: NoteId) -> Option<&mut Card> {
        self.cards.iter_mut().find(|card| card.note == note)
    }

    /// Moves a card, or changes its size. One that is as large as its note stays that, unlike
    /// with [`Self::resize_card`].
    pub fn place_card(&mut self, note: NoteId, area: Area) {
        if let Some(card) = self.card_mut(note) {
            card.area = area.sanitized();
        }
    }

    /// Gives a card a size of its own, whether all of its note can be seen then or not.
    pub fn resize_card(&mut self, note: NoteId, area: Area) {
        self.place_card(note, area);
        if let Some(card) = self.card_mut(note) {
            card.size_before = None;
        }
    }

    /// Makes a card as large as its note, for which it needs `area`.
    pub fn show_whole_card(&mut self, note: NoteId, area: Area) {
        if let Some(card) = self.card_mut(note) {
            let size = (card.area.width, card.area.height);
            card.size_before.get_or_insert(size);
            card.area = area.sanitized();
        }
    }

    /// Gives a card that is as large as its note the size back that it had before.
    pub fn show_part_of_card(&mut self, note: NoteId) {
        if let Some(card) = self.card_mut(note)
            && let Some((width, height)) = card.size_before.take()
        {
            card.area = Area {
                width,
                height,
                ..card.area
            };
        }
    }

    /// Brings the cards of `notes` to the front. Among themselves they stay in order.
    pub fn raise_cards(&mut self, notes: &[NoteId]) {
        self.cards.sort_by_key(|card| notes.contains(&card.note));
    }

    pub fn add_frame(&mut self, title: &str, area: Area) -> Result<FrameId> {
        if self.frames.len() >= MAX_ITEMS {
            return Err(CoreError::InvalidBoard("too many frames for one board"));
        }
        let id = FrameId(Uuid::now_v7());
        self.frames.push(Frame {
            id,
            title: checked_title(title)?,
            area: area.sanitized(),
        });
        Ok(id)
    }

    /// Takes frames off the board. What is in them stays.
    pub fn remove_frames(&mut self, ids: &[FrameId]) {
        self.frames.retain(|frame| !ids.contains(&frame.id));
    }

    /// Moves a frame, or changes its size. What is in it stays where it is.
    pub fn place_frame(&mut self, id: FrameId, area: Area) {
        if let Some(frame) = self.frames.iter_mut().find(|frame| frame.id == id) {
            frame.area = area.sanitized();
        }
    }

    pub fn rename_frame(&mut self, id: FrameId, title: &str) -> Result<()> {
        let title = checked_title(title)?;
        if let Some(frame) = self.frames.iter_mut().find(|frame| frame.id == id) {
            frame.title = title;
        }
        Ok(())
    }

    pub fn layout(&self) -> BoardLayout {
        BoardLayout {
            cards: self.cards.clone(),
            frames: self.frames.clone(),
        }
    }

    /// Puts everything back to where it was in `layout`, and removes what was not there.
    pub fn restore_layout(&mut self, layout: BoardLayout) {
        self.cards = layout.cards;
        self.frames = layout.frames;
    }

    /// A board as it was read from a file that anybody can have changed, without what
    /// makes no sense in it.
    pub(crate) fn sanitized(mut self, id: BoardId) -> Self {
        // The name of the file counts, by which the board is found.
        self.id = id;
        self.name = shortened(&self.name);
        if self.name.is_empty() {
            self.name = "Board".to_owned();
        }
        self.camera = self.camera.map(Camera::sanitized);
        let mut notes = HashSet::new();
        self.cards.retain(|card| notes.insert(card.note));
        self.cards.truncate(MAX_ITEMS);
        for card in &mut self.cards {
            *card = card.sanitized();
        }
        let mut ids = HashSet::new();
        self.frames.retain(|frame| ids.insert(frame.id));
        self.frames.truncate(MAX_ITEMS);
        for frame in &mut self.frames {
            frame.title = shortened(&frame.title);
            frame.area = frame.area.sanitized();
        }
        self
    }
}

/// The trimmed name of a board.
fn checked_name(name: &str) -> Result<String> {
    let name = checked_title(name)?;
    if name.is_empty() {
        return Err(CoreError::InvalidBoard("a board needs a name"));
    }
    Ok(name)
}

/// The trimmed title of a frame, which may be empty.
fn checked_title(title: &str) -> Result<String> {
    let title = title.trim();
    if title.chars().count() > MAX_NAME_CHARS || title.chars().any(char::is_control) {
        return Err(CoreError::InvalidBoard(
            "a name must be a single line of at most 64 characters",
        ));
    }
    Ok(title.to_owned())
}

/// `text` as a name or a title: one line, and cut off where that gets too long.
pub(crate) fn shortened(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let cut: String = line.chars().take(MAX_NAME_CHARS).collect();
    cut.trim_end().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(x: f32, y: f32) -> Card {
        Card {
            note: NoteId::new(),
            area: Area::new(x, y, 200., 100.),
            ..
        }
    }

    fn board(cards: &[Card]) -> Board {
        let mut board = Board::new("Plan").expect("a name");
        board.add_cards(cards.iter().copied()).expect("room");
        board
    }

    fn notes(board: &Board) -> Vec<NoteId> {
        board.cards().iter().map(|card| card.note).collect()
    }

    #[test]
    fn areas_know_what_is_in_them() {
        let area = Area::new(10., 20., 100., 50.);
        assert_eq!((area.right(), area.bottom()), (110., 70.));
        assert_eq!(area.center(), (60., 45.));
        assert!(area.contains((10., 70.)) && !area.contains((9., 30.)));
        assert!(area.overlaps(Area::new(100., 60., 50., 50.)));
        assert!(!area.overlaps(Area::new(110., 20., 50., 50.)), "next to it");
        assert!(area.encloses(area) && area.encloses(Area::new(20., 30., 90., 40.)));
        assert!(!area.encloses(Area::new(20., 30., 91., 40.)));
        // Neither of these ends can be written down exactly.
        let far = Area::new(4_909.662, 4_622.24, 2_440.676, 1_935.519_2);
        assert!(far.encloses(Area::new(5_000., 5_000., 260., 180.)));
        assert_eq!(Area::between((110., 20.), (10., 70.)), area);
        assert_eq!(
            area.joined(Area::new(-10., 30., 10., 10.)),
            Area::new(-10., 20., 120., 50.)
        );
        assert_eq!(Area::around([]), None);
        assert_eq!(area.moved_by((5., -5.)), Area::new(15., 15., 100., 50.));
        assert_eq!(area.grown_by(10.), Area::new(0., 10., 120., 70.));
    }

    #[test]
    fn a_line_connects_the_sides_that_face_each_other() {
        use CardSide::{Bottom, Left, Right, Top};

        let card = Area::new(0., 0., 200., 100.);
        for (x, y, sides) in [
            (300., 0., (Right, Left)),
            (-300., 20., (Left, Right)),
            (0., 200., (Bottom, Top)),
            (150., -200., (Top, Bottom)),
            // Further below than to the right, but there is room for a line.
            (250., 500., (Right, Left)),
            (210., 500., (Bottom, Top)),
            // They overlap.
            (150., 10., (Right, Left)),
            (10., 80., (Bottom, Top)),
        ] {
            let other = Area::new(x, y, 200., 100.);
            assert_eq!(facing_sides(card, other), sides, "{x}, {y}");
            let back = facing_sides(other, card);
            assert_eq!((back.1, back.0), sides, "{x}, {y} and back");
        }
        assert_eq!(Right.middle_of(card), (200., 50.));
        assert_eq!(Top.middle_of(card), (100., 0.));
        assert_eq!(Left.outwards(), (-1., 0.));
    }

    #[test]
    fn a_note_has_one_card_at_most() {
        let [a, b] = [card(0., 0.), card(300., 0.)];
        let mut board = board(&[a, b]);
        let again = Card {
            area: Area::new(900., 900., 200., 100.),
            ..a
        };
        board
            .add_cards([again, card(0., 300.)])
            .expect("room for one more");
        assert_eq!(board.cards().len(), 3);
        assert_eq!(board.card(a.note), Some(&a), "it stays where it is");

        board.remove_cards(&[a.note]);
        assert_eq!(board.card(a.note), None);
        assert_eq!(board.cards().len(), 2);
    }

    #[test]
    fn cards_move_and_come_to_the_front() {
        let cards = [card(0., 0.), card(300., 0.), card(600., 0.), card(900., 0.)];
        let [a, b, c, d] = cards.map(|card| card.note);
        let mut board = board(&cards);
        board.raise_cards(&[c, a]);
        assert_eq!(notes(&board), [b, d, a, c]);

        board.place_card(b, Area::new(5., f32::NAN, 1., 90_000.));
        assert_eq!(
            board.card(b).expect("there").area,
            Area::new(5., 0., MIN_ITEM_SIZE.0, MAX_ITEM_SIZE)
        );
        board.place_card(NoteId::new(), Area::default());
        assert_eq!(board.cards().len(), 4);
    }

    #[test]
    fn a_card_that_is_as_large_as_its_note_remembers_its_earlier_size() {
        let card = card(10., 20.);
        let note = card.note;
        let mut board = board(&[card]);
        let now = |board: &Board| *board.card(note).expect("there");
        let whole = Area::new(10., 20., 300., 700.);
        board.show_whole_card(note, whole);
        assert_eq!(now(&board).area, whole);
        // The note has become longer, and the card is somewhere else.
        let longer = Area::new(50., 20., 300., 900.);
        board.place_card(note, longer);
        board.show_whole_card(note, longer);
        assert_eq!(now(&board).size_before, Some((200., 100.)));

        let json = serde_json::to_string(&board).expect("writes");
        assert!(json.contains(r#""size_before":[200.0,100.0]"#), "{json}");
        let read: Board = serde_json::from_str(&json).expect("reads");
        assert_eq!(now(&read), now(&board));

        board.show_part_of_card(note);
        assert_eq!(now(&board).area, Area::new(50., 20., 200., 100.));
        board.show_part_of_card(note);
        assert_eq!(now(&board).area.width, 200., "nothing to go back to");
        let json = serde_json::to_string(&board).expect("writes");
        assert!(!json.contains("size_before"), "{json}");

        // Somebody gives it another size, which it keeps.
        board.show_whole_card(note, whole);
        board.resize_card(note, Area::new(10., 20., 300., 400.));
        assert_eq!(now(&board).size_before, None);
    }

    #[test]
    fn a_frame_holds_what_has_its_middle_in_it() {
        let mut board = board(&[]);
        let id = board
            .add_frame(" Ideas ", Area::new(0., 0., 400., 300.))
            .expect("a frame");
        let frame = board.frame(id).expect("there").clone();
        assert_eq!(frame.title, "Ideas");
        assert!(frame.holds(Area::new(290., 0., 200., 100.)));
        assert!(!frame.holds(Area::new(310., 0., 200., 100.)));

        board.rename_frame(id, "").expect("no title is fine");
        assert!(board.rename_frame(id, &"x".repeat(65)).is_err());
        board.place_frame(id, Area::new(50., 50., 400., 300.));
        let frame = board.frame(id).expect("there");
        assert_eq!((frame.title.as_str(), frame.area.x), ("", 50.));
        board.remove_frames(&[id]);
        assert_eq!(board.frames(), []);
    }

    #[test]
    fn a_board_goes_back_to_an_earlier_layout() {
        let [a, b] = [card(0., 0.), card(300., 0.)];
        let mut board = board(&[a, b]);
        let before = board.layout();
        board.remove_cards(&[a.note]);
        board.place_card(b.note, Area::new(9., 9., 200., 100.));
        board.add_frame("New", Area::default()).expect("a frame");
        board.rename("Another name").expect("a name");
        assert_ne!(board.layout(), before);

        board.restore_layout(before.clone());
        assert_eq!(board.layout(), before);
        assert_eq!((board.cards(), board.frames()), (&[a, b][..], &[][..]));
        assert_eq!(board.name(), "Another name");
    }

    #[test]
    fn boards_have_names() {
        let mut board = Board::new("  Plan ").expect("a name");
        assert_eq!(board.name(), "Plan");
        for bad in ["", "  ", "two\nlines", &"x".repeat(65)] {
            assert!(Board::new(bad).is_err(), "{bad:?}");
            assert!(board.rename(bad).is_err(), "{bad:?}");
        }
        assert_eq!(board.name(), "Plan");
        board.rename(&"計".repeat(64)).expect("64 characters");
    }

    #[test]
    fn a_board_takes_only_so_many_cards() {
        let mut board = board(&[]);
        let cards = (0..MAX_ITEMS).map(|_| card(0., 0.));
        board.add_cards(cards).expect("room");
        let before = board.clone();
        assert!(board.add_cards([card(0., 0.)]).is_err());
        assert_eq!(board, before);
    }

    #[test]
    fn stored_boards_lose_only_what_makes_no_sense() {
        let kept = card(10., 20.);
        let json = serde_json::json!({
            "id": BoardId(Uuid::now_v7()),
            "name": "  a\nname  ",
            "camera": { "zoom": 99 },
            "cards": [
                kept,
                { "note": "not an id", "x": 0, "y": 0, "width": 200, "height": 100 },
                { "note": kept.note, "x": 500, "y": 0, "width": 200, "height": 100 },
                { "note": NoteId::new(), "x": 1, "y": 2, "width": 3, "height": 4, "tilt": 5 },
                { "note": NoteId::new() },
            ],
            "frames": [{ "id": FrameId(Uuid::now_v7()), "x": 0, "y": 0, "width": 1, "height": 1 }],
        });
        let id = BoardId(Uuid::now_v7());
        let board: Board = serde_json::from_value(json).expect("a board");
        let board = board.sanitized(id);
        assert_eq!((board.id, board.name()), (id, "a name"));
        let camera = board.camera.expect("stored");
        assert_eq!((camera.x, camera.zoom), (Camera::default().x, MAX_ZOOM));
        assert_eq!(board.cards().len(), 2);
        assert_eq!(board.cards()[0], kept);
        let (width, height) = MIN_ITEM_SIZE;
        assert_eq!(board.cards()[1].area, Area::new(1., 2., width, height));
        assert_eq!(board.frames()[0].title, "");

        let empty = serde_json::json!({ "id": id });
        let board: Board = serde_json::from_value(empty).expect("a board");
        assert_eq!(board.camera, None);
        assert_eq!(board.sanitized(id).name(), "Board");
    }
}
