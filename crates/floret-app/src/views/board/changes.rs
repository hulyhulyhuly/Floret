//! What can be done to a board: notes put on it and taken off, links, frames, and order.
//!
//! Every change goes through [`AppState::change_board`](crate::state::AppState::change_board)
//! and is one step for "undo". So is a change to the links between two notes on the board,
//! though they belong to the notes.

use floret_core::Result;
use floret_core::boards::{Area, Board, CARD_SIZE, Card, FrameId, arranged, free_place};
use floret_core::groups::{GroupLayout, MAX_GROUP_MEMBERS, Side};
use floret_core::model::NoteId;
use gpui_kit::{App, Context, Window};

use super::scene::{Selection, Target};
use super::{BoardView, on_grid};
use crate::views::note_links::toggle_link;
use crate::views::tile::open_tile_window;

/// The space between a frame and what is in it, and the height of its title.
const FRAME_MARGIN: f32 = 20.;
const FRAME_TITLE: f32 = 30.;
/// The size of a frame that is not made for anything in particular.
const FRAME_SIZE: (f32, f32) = (440., 300.);
/// The space between a card and a new one that is linked with it.
const LINK_GAP: f32 = 90.;

impl BoardView {
    /// Lets `change` edit the board. Returns what that returned, or `None` if it could not
    /// be stored.
    pub(super) fn change<T>(
        &mut self,
        change: impl FnOnce(&mut Board) -> Result<T>,
        cx: &mut App,
    ) -> Option<T> {
        self.store_moves(cx);
        self.app
            .update(cx, |state, cx| state.change_board(change, cx))
    }

    /// [`Self::change`] for a name from a dialog, which tells what is wrong with it.
    pub(super) fn change_name(
        &mut self,
        change: impl FnOnce(&mut Board) -> Result<()>,
        cx: &mut App,
    ) -> Result<()> {
        self.store_moves(cx);
        self.app
            .update(cx, |state, cx| state.name_on_board(change, cx))
    }

    /// Has everything that `does` does to the board be one step for "undo".
    pub(super) fn in_one_step<T>(
        &mut self,
        cx: &mut Context<Self>,
        does: impl FnOnce(&mut Self, &mut Context<Self>) -> T,
    ) -> T {
        self.store_moves(cx);
        let steps = self.app.read(cx).board_steps();
        let result = does(self, cx);
        self.app
            .update(cx, |state, _| state.join_board_steps(steps));
        result
    }

    /// Stores where things have been moved to. Cards come to the front with that.
    pub(super) fn store_moves(&mut self, cx: &mut App) {
        self.moves_save = None;
        self.store_places(Board::place_card, cx);
    }

    /// Stores the size that a card or a frame has been given by hand.
    pub(super) fn store_size(&mut self, cx: &mut App) {
        self.store_places(Board::resize_card, cx);
    }

    fn store_places(&mut self, place_card: fn(&mut Board, NoteId, Area), cx: &mut App) {
        let moves = std::mem::take(&mut self.moves);
        if moves.is_empty() {
            return;
        }
        let notes: Vec<_> = moves.cards.keys().copied().collect();
        self.change(
            |board| {
                for (note, area) in moves.cards {
                    place_card(board, note, area);
                }
                for (frame, area) in moves.frames {
                    board.place_frame(frame, area);
                }
                board.raise_cards(&notes);
                Ok(())
            },
            cx,
        );
    }

    // ----- Notes ---------------------------------------------------------------

    /// Puts notes on the board, arranged by their links, close to what is in the middle.
    /// Those that are there already stay where they are.
    pub fn add_notes(&mut self, notes: &[NoteId], cx: &mut Context<Self>) {
        let near = self.viewport(cx).in_sight().center();
        self.add_notes_near(notes, near, cx);
    }

    pub(super) fn add_notes_near(
        &mut self,
        notes: &[NoteId],
        near: (f32, f32),
        cx: &mut Context<Self>,
    ) {
        let (width, height) = CARD_SIZE;
        let new: Vec<Card> = notes
            .iter()
            .filter(|note| self.scene.card(**note).is_none())
            .map(|note| Card {
                note: *note,
                area: Area::new(0., 0., width, height),
                ..
            })
            .collect();
        let new = self.arranged(&new, (0., 0.), cx);
        let Some(size) = Area::around(new.iter().map(|card| card.area)) else {
            return;
        };
        let taken: Vec<_> = self.scene.areas().collect();
        let place = on_grid(free_place(&taken, (size.width, size.height), near));
        self.put(&moved_by(&new, (place.x, place.y)), cx);
    }

    /// Puts a note at `area`. If it is on the board already, it goes there.
    pub(super) fn put_note(&mut self, note: NoteId, area: Area, cx: &mut Context<Self>) {
        let area = self.scene.card(note).map_or(area, |card| Area {
            width: card.width,
            height: card.height,
            ..area
        });
        self.put(&[Card { note, area, .. }], cx);
    }

    fn put(&mut self, cards: &[Card], cx: &mut Context<Self>) {
        let notes: Vec<_> = cards.iter().map(|card| card.note).collect();
        let area = Area::around(cards.iter().map(|card| card.area));
        let is_stored = self.change(|board| place(board, cards), cx).is_some();
        if let Some(area) = area.filter(|_| is_stored) {
            self.select(
                Selection {
                    cards: notes,
                    ..Selection::default()
                },
                cx,
            );
            self.show_all_of(area, cx);
        }
    }

    /// Brings all of `area` into sight, with less zoom if it has to be.
    fn show_all_of(&mut self, area: Area, cx: &mut Context<Self>) {
        let sight = self.viewport(cx).in_sight();
        if area.width > sight.width || area.height > sight.height {
            self.look_at(self.viewport(cx).fitted(area), cx);
        } else {
            self.bring_into_sight(area, cx);
        }
    }

    /// Writes a new note at `area`, which `source` gets a link to.
    pub(super) fn new_note(&mut self, area: Area, source: Option<NoteId>, cx: &mut Context<Self>) {
        let new = self
            .app
            .update(cx, |state, cx| state.create_note(None, None, cx));
        let Some(note) = new else {
            return;
        };
        self.in_one_step(cx, |this, cx| {
            this.put(&[Card { note, area, .. }], cx);
            if let Some(source) = source {
                this.link(source, note, cx);
            }
        });
        self.edit_note(note, cx);
    }

    /// Writes a new note somewhere in sight.
    pub fn new_note_in_sight(&mut self, cx: &mut Context<Self>) {
        let taken: Vec<_> = self.scene.areas().collect();
        let near = self.viewport(cx).in_sight().center();
        self.new_note(on_grid(free_place(&taken, CARD_SIZE, near)), None, cx);
    }

    /// Adds the notes that `note` is linked with, next to its card.
    pub(super) fn add_linked(&mut self, note: NoteId, cx: &mut Context<Self>) {
        let state = self.app.read(cx);
        let linked: Vec<_> = state.linked_with(note).iter().map(|link| link.id).collect();
        if let Some(card) = self.scene.card(note) {
            let (_, y) = card.center();
            let near = (card.right() + LINK_GAP + CARD_SIZE.0 / 2., y);
            self.add_notes_near(&linked, near, cx);
        }
    }

    /// The notes linked with `note` that are not on the board.
    pub(super) fn missing_links(&self, note: NoteId, cx: &App) -> usize {
        let linked = self.app.read(cx).linked_with(note).iter();
        linked
            .filter(|linked| self.scene.card(linked.id).is_none())
            .count()
    }

    /// Adds every note that the list shows.
    pub(super) fn add_listed_notes(&mut self, cx: &mut Context<Self>) {
        let state = self.app.read(cx);
        let notes: Vec<_> = state.visible_notes().map(|note| note.id).collect();
        self.add_notes(&notes, cx);
    }

    // ----- Links ---------------------------------------------------------------

    /// Links `from` to `to`. If it does already, nothing happens: this is not the way to
    /// remove a link.
    pub(super) fn link(&mut self, from: NoteId, to: NoteId, cx: &mut Context<Self>) {
        self.app.update(cx, |state, cx| {
            if !state.links_to(from, to) {
                state.toggle_note_link(from, to, cx);
            }
        });
    }

    /// Removes what is selected. Notes stay, and links that are in their text, which it
    /// says.
    pub(super) fn remove_selection(&mut self, cx: &mut Context<Self>) {
        if let Some(line) = self.selection.line.and_then(|line| self.scene.line(line)) {
            let (from, to) = (line.link.from, line.link.to);
            let goes_back = line.link.both_ways;
            self.in_one_step(cx, |_, cx| {
                toggle_link(from, to, false, cx);
                if goes_back {
                    toggle_link(to, from, false, cx);
                }
            });
            return;
        }
        if self.selection.is_empty() {
            return;
        }
        let Selection { cards, frames, .. } = self.selection.clone();
        self.change(
            |board| {
                board.remove_cards(&cards);
                board.remove_frames(&frames);
                Ok(())
            },
            cx,
        );
    }

    // ----- Frames --------------------------------------------------------------

    /// Puts a frame around what is selected, or else an empty one in the middle.
    pub(super) fn frame_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let area = self.scene.bounds_of(&self.selection).map(framed);
        let area = area.unwrap_or_else(|| {
            let taken: Vec<_> = self.scene.areas().collect();
            free_place(&taken, FRAME_SIZE, self.viewport(cx).in_sight().center())
        });
        self.add_frame(on_grid(area), window, cx);
    }

    /// Makes a frame and asks for its title.
    pub(super) fn add_frame(&mut self, area: Area, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(frame) = self.change(|board| board.add_frame("", area), cx) {
            self.select(Selection::of_frame(frame), cx);
            self.prompt_frame_title(frame, window, cx);
        }
    }

    /// The notes in a frame, in the order one reads them.
    pub(super) fn notes_in(&self, frame: FrameId) -> Vec<NoteId> {
        let held = self.scene.moved_with(&Selection::of_frame(frame)).cards;
        let mut cards: Vec<_> = held
            .into_iter()
            .filter_map(|note| Some((note, self.scene.card(note)?)))
            .collect();
        cards.sort_by(|(_, a), (_, b)| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
        cards.into_iter().map(|(note, _)| note).collect()
    }

    /// Opens the notes in a frame as tiles in one window, below each other.
    pub(super) fn open_in_one_window(&mut self, frame: FrameId, cx: &mut Context<Self>) {
        let mut notes = self.notes_in(frame);
        notes.truncate(MAX_GROUP_MEMBERS);
        let [first, others @ ..] = notes.as_slice() else {
            return;
        };
        if !others.is_empty() {
            let layout = Some(GroupLayout::Stack);
            self.app.update(cx, |state, cx| {
                state.join_tiles(*first, others, layout, Side::After, *first, cx);
            });
        }
        open_tile_window(*first, cx);
    }

    /// Puts the notes that share a window with the tile of `note` below each other, and a
    /// frame around them.
    pub(super) fn frame_tile_window(
        &mut self,
        note: NoteId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(start) = self.scene.card(note) else {
            return;
        };
        let members = self.app.read(cx).tile_members(note).to_vec();
        let mut y = start.y;
        let cards: Vec<_> = members
            .into_iter()
            .map(|note| {
                let known = self.scene.card(note);
                let (width, height) = known.map_or(CARD_SIZE, |area| (area.width, area.height));
                let area = Area::new(start.x, y, width, height);
                y = area.bottom() + FRAME_MARGIN;
                Card { note, area, .. }
            })
            .collect();
        let Some(area) = Area::around(cards.iter().map(|card| card.area)) else {
            return;
        };
        let frame = self.change(
            |board| {
                place(board, &cards)?;
                board.add_frame("", framed(area))
            },
            cx,
        );
        if let Some(frame) = frame {
            self.select(Selection::of_frame(frame), cx);
            self.show_all_of(framed(area), cx);
            self.prompt_frame_title(frame, window, cx);
        }
    }

    // ----- Order ---------------------------------------------------------------

    /// Arranges cards by their links: those that are selected, those in the frame that is,
    /// or else all that are in no frame.
    pub(super) fn tidy_up(&mut self, cx: &mut Context<Self>) {
        let Selection { cards, frames, .. } = self.selection.clone();
        match (cards.len(), frames.as_slice()) {
            (0, [frame]) => self.tidy_up_frame(*frame, cx),
            (2.., []) => {
                if let Some(area) = self.scene.bounds_of(&self.selection) {
                    let cards = self.arranged(&self.cards_of(&cards), (area.x, area.y), cx);
                    self.change(|board| place(board, &cards), cx);
                }
            }
            _ => self.tidy_up_rest(cx),
        }
    }

    fn tidy_up_frame(&mut self, frame: FrameId, cx: &mut Context<Self>) {
        let Some(area) = self.scene.frame(frame).map(|frame| frame.area) else {
            return;
        };
        let origin = (area.x + FRAME_MARGIN, area.y + FRAME_TITLE + FRAME_MARGIN);
        let cards = self.arranged(&self.cards_of(&self.notes_in(frame)), origin, cx);
        let Some(area) = Area::around(cards.iter().map(|card| card.area)) else {
            return;
        };
        self.change(
            |board| {
                board.place_frame(frame, framed(area));
                place(board, &cards)
            },
            cx,
        );
    }

    /// Arranges what is in no frame, and out of the way of those.
    fn tidy_up_rest(&mut self, cx: &mut Context<Self>) {
        let frames: Vec<_> = self.scene.frames.iter().map(|frame| frame.area).collect();
        let is_free = |area: Area| !frames.iter().any(|frame| frame.contains(area.center()));
        let cards = self.scene.cards.iter();
        let notes: Vec<_> = cards
            .filter(|(_, area)| is_free(*area))
            .map(|(note, _)| *note)
            .collect();
        let cards = self.cards_of(&notes);
        let Some(before) = Area::around(cards.iter().map(|card| card.area)) else {
            return;
        };
        let cards = self.arranged(&cards, (before.x, before.y), cx);
        let Some(after) = Area::around(cards.iter().map(|card| card.area)) else {
            return;
        };
        let place_for_them = if frames.is_empty() {
            after
        } else {
            on_grid(free_place(
                &frames,
                (after.width, after.height),
                after.center(),
            ))
        };
        let offset = (place_for_them.x - after.x, place_for_them.y - after.y);
        let cards = moved_by(&cards, offset);
        if self.change(|board| place(board, &cards), cx).is_some() {
            self.refresh(cx);
            self.fit(cx);
        }
    }

    fn cards_of(&self, notes: &[NoteId]) -> Vec<Card> {
        let cards = notes.iter().filter_map(|note| {
            Some(Card {
                note: *note,
                area: self.scene.card(*note)?,
                ..
            })
        });
        cards.collect()
    }

    /// `cards` in an order that shows how their notes are linked.
    fn arranged(&self, cards: &[Card], origin: (f32, f32), cx: &App) -> Vec<Card> {
        let notes: Vec<_> = cards.iter().map(|card| card.note).collect();
        let links = self.app.read(cx).links_between(&notes);
        let links: Vec<_> = links.iter().map(|link| (link.from, link.to)).collect();
        arranged(cards, &links, origin)
    }

    /// The menu was opened for a card or a frame that is one of several selected ones, or
    /// for just that.
    pub(super) fn is_one_of_several(&self, target: Target) -> bool {
        self.selection.contains(target)
            && self.selection.cards.len() + self.selection.frames.len() > 1
    }
}

fn moved_by(cards: &[Card], offset: (f32, f32)) -> Vec<Card> {
    let cards = cards.iter().map(|card| Card {
        area: card.area.moved_by(offset),
        ..*card
    });
    cards.collect()
}

/// Puts `cards` where they say, whether they are on the board already or not, and in front.
fn place(board: &mut Board, cards: &[Card]) -> Result<()> {
    board.add_cards(cards.iter().copied())?;
    for card in cards {
        board.place_card(card.note, card.area);
    }
    let notes: Vec<_> = cards.iter().map(|card| card.note).collect();
    board.raise_cards(&notes);
    Ok(())
}

/// A new frame with its middle at `place`.
pub(super) fn frame_around((x, y): (f32, f32)) -> Area {
    let (width, height) = FRAME_SIZE;
    on_grid(Area::new(x - width / 2., y - height / 2., width, height))
}

/// A frame around `area`, with room for its title.
fn framed(area: Area) -> Area {
    let around = area.grown_by(FRAME_MARGIN);
    Area {
        y: around.y - FRAME_TITLE,
        height: around.height + FRAME_TITLE,
        ..around
    }
}
