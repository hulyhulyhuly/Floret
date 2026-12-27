//! Gives cards the size at which all of their notes can be seen, and has them follow their
//! notes from then on.
//!
//! How much room a text needs is only known once it has been laid out, and GPUI does that
//! while it draws. So the next frame lays out the whole notes on the side, and the cards get
//! their sizes after that.
//!
//! What is drawn of a card that [is as large as its note](floret_core::boards::Card) tells
//! when that needs another height, whatever the reason is: an edit, an image that has been
//! loaded, or other fonts. Only what the user does is stored, and such a height is not a part
//! of that: two computers that share a folder would correct each other forever.

use std::rc::Rc;

use floret_core::boards::{Area, MAX_ITEM_SIZE};
use floret_core::model::NoteId;
use gpui_kit::component::text::TextViewState;
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, Context, Entity, IntoElement as _, Pixels,
    Styled as _, Subscription, Window, canvas, px, size,
};

use super::cards::{CardText, MIN_TILE_ZOOM};
use super::{BoardView, GRID};
use crate::theme::current_ui_scale;

/// No card gets wider than for lines of this many times the size of the text. Longer ones
/// are hard to read.
const MAX_LINE: f32 = 56.;
/// The line around a card, in pixels of the window.
const BORDER: f32 = 1.;
/// How much wider a card gets than its note needs, so that no line wraps with another zoom,
/// where lengths are rounded differently.
const SPARE_WIDTH: f32 = 6.;
/// The zooms at which a note has to fit its card, and first the one of its natural size. The
/// lines around things are as thick with less zoom, and need more of the card there.
const ZOOMS: [f32; 2] = [1., MIN_TILE_ZOOM];
/// No more notes than this are laid out for a frame, which would take too long otherwise.
const MAX_AT_ONCE: usize = 20;
/// How much more room than it needs a note may have when it is first seen. Its card may have
/// got its size on a computer with other fonts.
const TOLERANCE: f32 = 2. * GRID;

/// A card whose note is being measured.
pub(super) struct Fitting {
    note: NoteId,
    /// All of the note. The card itself only has as much as it shows.
    whole: CardText,
    /// How wide the card may get. `None` if it follows its note, for which it only gets
    /// higher or lower.
    widest: Option<f32>,
    /// What the card needs, once that is known.
    fitted: Option<Area>,
    _reading: Option<Subscription>,
}

impl BoardView {
    /// Whether all of these cards are as large as their notes.
    pub(super) fn are_whole(&self, notes: &[NoteId]) -> bool {
        notes.iter().all(|note| self.scene.whole.contains(note))
    }

    /// Makes cards as large as their notes. If all of them are that already, they get the
    /// sizes that they had before.
    pub(super) fn toggle_whole_cards(&mut self, notes: &[NoteId], cx: &mut Context<Self>) {
        if self.are_whole(notes) {
            self.change(
                |board| {
                    for note in notes {
                        board.show_part_of_card(*note);
                    }
                    Ok(())
                },
                cx,
            );
            self.refresh(cx);
        } else {
            self.store_moves(cx);
            let steps = self.app.read(cx).board_steps();
            self.show_whole_cards(notes, steps, cx);
        }
    }

    /// Makes cards as large as their notes, in one step for "undo" with everything that was
    /// done to the board since there were so many `steps`.
    pub(super) fn show_whole_cards(
        &mut self,
        notes: &[NoteId],
        steps: usize,
        cx: &mut Context<Self>,
    ) {
        self.steps_before_fitting = steps;
        let longest_line = f32::from(self.app.read(cx).config().font_size) * MAX_LINE;
        for note in notes {
            let card = self.scene.card(*note);
            // It never gets narrower, as somebody may have made it that wide.
            let widest = card.map(|card| card.width.max(longest_line));
            self.measure(*note, widest, cx);
        }
    }

    /// Finds out how high a card has to be that is as large as its note.
    pub(super) fn follow_note(&mut self, note: NoteId, cx: &mut Context<Self>) {
        let is_known = |other: &Fitting| other.note == note && other.widest.is_some();
        if self.scene.whole.contains(&note) && !self.fittings.iter().any(is_known) {
            self.measure(note, None, cx);
        }
    }

    fn measure(&mut self, note: NoteId, widest: Option<f32>, cx: &mut Context<Self>) {
        let app = self.app.clone();
        let state = app.read(cx);
        let (Some(content), Some(card)) = (state.note(note), self.scene.card(note)) else {
            return;
        };
        let mut whole = CardText::default();
        whole.read_title(content, state);
        let largest = Area {
            width: widest.unwrap_or(card.width),
            height: MAX_ITEM_SIZE,
            ..card
        };
        whole.read_text(note, largest, &app, cx);
        // A long text is read on another thread.
        let reading = whole.view();
        let reading = reading.map(|view| cx.observe(view, |_, _, cx| cx.notify()));
        self.fittings.retain(|other| other.note != note);
        self.fittings.push(Fitting {
            note,
            whole,
            widest,
            fitted: None,
            _reading: reading,
        });
        cx.notify();
    }

    /// Lays out the notes that are to be measured. Nothing of that is to be seen.
    pub(super) fn render_fittings(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let waiting = self.fittings.iter();
        let waiting =
            waiting.filter(|fitting| fitting.fitted.is_none() && !fitting.whole.is_being_read(cx));
        let waiting: Vec<_> = waiting.take(MAX_AT_ONCE).collect();
        let laid_out: Vec<_> = waiting
            .into_iter()
            .filter_map(|fitting| self.lay_out(fitting, window, cx))
            .collect();
        if laid_out.is_empty() {
            return None;
        }
        let view = cx.entity().downgrade();
        let layout = canvas(
            move |_, window, cx| {
                let sizes: Vec<_> = laid_out
                    .into_iter()
                    .filter_map(|note| Some((note.id, note.fitted(window, cx)?)))
                    .collect();
                // Nothing can be drawn again while it is being drawn.
                cx.defer(move |cx| {
                    view.update(cx, |this, cx| this.give_sizes(&sizes, cx)).ok();
                });
            },
            |_, (), _, _| {},
        );
        Some(layout.absolute().into_any_element())
    }

    fn lay_out(
        &self,
        fitting: &Fitting,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<LaidOut> {
        let card = self.scene.card(fitting.note)?;
        let ui_scale = current_ui_scale(cx);
        let [Some(near), Some(far)] = ZOOMS.map(|zoom| {
            let content = self.render_near(fitting.note, &fitting.whole, zoom, None, window, cx)?;
            let scale = zoom * ui_scale;
            Some(Layout { scale, content })
        }) else {
            return None;
        };
        Some(LaidOut {
            id: fitting.note,
            view: fitting.whole.view()?.clone(),
            card,
            widest: fitting.widest,
            layouts: [near, far],
        })
    }

    /// Gives cards the areas that their notes need.
    fn give_sizes(&mut self, sizes: &[(NoteId, Area)], cx: &mut Context<Self>) {
        for (note, area) in sizes {
            let mut fittings = self.fittings.iter_mut();
            let Some(fitting) = fittings.find(|fitting| fitting.note == *note) else {
                continue;
            };
            if fitting.widest.is_some() {
                fitting.fitted = Some(*area);
            } else {
                self.fittings.retain(|fitting| fitting.note != *note);
                self.heights.insert(*note, area.height);
            }
        }
        let is_there = |fitting: &Fitting| self.scene.card(fitting.note).is_some();
        self.fittings.retain(is_there);
        let is_ready = |fitting: &Fitting| fitting.widest.is_none() || fitting.fitted.is_some();
        // All of them together, so that this is one step for "undo".
        if self.fittings.iter().all(is_ready) {
            self.store_fitted(cx);
        }
        self.refresh(cx);
    }

    fn store_fitted(&mut self, cx: &mut Context<Self>) {
        let fitted = self.fittings.iter();
        let fitted: Vec<_> = fitted
            .filter_map(|fitting| Some((fitting.note, fitting.fitted?)))
            .collect();
        if fitted.is_empty() {
            return;
        }
        self.fittings.retain(|fitting| fitting.fitted.is_none());
        for (note, _) in &fitted {
            self.heights.remove(note);
        }
        self.change(
            |board| {
                for (note, area) in &fitted {
                    board.show_whole_card(*note, *area);
                }
                Ok(())
            },
            cx,
        );
        let steps = self.steps_before_fitting;
        self.app
            .update(cx, |state, _| state.join_board_steps(steps));
        if let [(_, area)] = fitted[..] {
            self.bring_into_sight(area, cx);
        }
    }

    /// What tells when the note of a card needs another height than `height`, which the card
    /// has: a listener that gets the bounds of its text. `header` is above that.
    pub(super) fn watch_height(
        note: NoteId,
        card: &CardText,
        height: f32,
        (header, zoom): (Pixels, f32),
        cx: &Context<Self>,
    ) -> impl Fn(Vec<Bounds<Pixels>>, &mut Window, &mut App) + use<> {
        let view = cx.entity().downgrade();
        let seen = Rc::clone(&card.seen);
        let scale = zoom * current_ui_scale(cx);
        move |children, _, cx| {
            let Some(text) = children.first() else {
                return;
            };
            let needed = ((header + text.size.height).as_f32() + 2. * BORDER) / scale;
            let is_off = match seen.replace(Some((zoom, needed))) {
                None => !(-1. ..TOLERANCE).contains(&(height - needed)),
                // With another zoom, it is always a little different.
                Some((known_zoom, known)) => known_zoom == zoom && (known - needed).abs() > 0.5,
            };
            if is_off {
                let view = view.clone();
                cx.defer(move |cx| {
                    view.update(cx, |this, cx| this.follow_note(note, cx)).ok();
                });
            }
        }
    }
}

/// All of a card, laid out at one scale.
struct Layout {
    scale: f32,
    content: AnyElement,
}

impl Layout {
    /// How wide it is if nothing wraps but the cells of tables, which do not say how much
    /// room they would like.
    fn width(&mut self, window: &mut Window, cx: &mut App) -> f32 {
        let room = size(AvailableSpace::MaxContent, AvailableSpace::MinContent);
        let content = self.content.layout_as_root(room, window, cx);
        (content.width.as_f32() + 2. * BORDER) / self.scale
    }

    /// How high it is in a card of this width.
    fn height(&mut self, width: f32, window: &mut Window, cx: &mut App) -> f32 {
        let width = AvailableSpace::Definite(px(width * self.scale - 2. * BORDER));
        let room = size(width, AvailableSpace::MinContent);
        let content = self.content.layout_as_root(room, window, cx);
        (content.height.as_f32() + 2. * BORDER) / self.scale
    }
}

/// A card and all of its note at each of the [`ZOOMS`].
struct LaidOut {
    id: NoteId,
    view: Entity<TextViewState>,
    card: Area,
    /// See [`Fitting::widest`].
    widest: Option<f32>,
    layouts: [Layout; ZOOMS.len()],
}

impl LaidOut {
    /// The area that the card has with room for its note. `None` if that has only just been
    /// started to be read, as happens to a long text when it is first laid out.
    fn fitted(mut self, window: &mut Window, cx: &mut App) -> Option<Area> {
        let card = self.card;
        self.heights(card.width, window, cx);
        if self.view.read(cx).is_parsing() {
            return None;
        }
        let width = self
            .widest
            .map_or(card.width, |widest| self.fitted_width(widest, window, cx));
        let heights = self.heights(width, window, cx);
        let height = heights.into_iter().fold(0., f32::max);
        let height = next_step(card.y + height) as f32 * GRID - card.y;
        Some(Area {
            width,
            height: height.min(MAX_ITEM_SIZE),
            ..card
        })
    }

    fn heights(&mut self, width: f32, window: &mut Window, cx: &mut App) -> [f32; ZOOMS.len()] {
        self.layouts
            .each_mut()
            .map(|layout| layout.height(width, window, cx))
    }

    /// How wide the card has to be so that no line of its note wraps, but at most `widest`.
    fn fitted_width(&mut self, widest: f32, window: &mut Window, cx: &mut App) -> f32 {
        let card = self.card;
        let line = self.layouts[0].width(window, cx) + SPARE_WIDTH;
        let least = next_step(card.x + line.min(widest).max(card.width));
        let most = next_step(card.x + widest);
        let width_at = |step: i32| step as f32 * GRID - card.x;
        if least >= most {
            return width_at(least);
        }
        // The cells of a table wrap in a card that is higher than the widest one would be.
        let lowest = self.heights(width_at(most), window, cx);
        let steps: Vec<_> = (least..most).collect();
        let wrapped = steps.partition_point(|step| {
            let heights = self.heights(width_at(*step) - SPARE_WIDTH, window, cx);
            heights
                .iter()
                .zip(&lowest)
                .any(|(height, lowest)| height > lowest)
        });
        width_at(steps.get(wrapped).copied().unwrap_or(most))
    }
}

/// How many steps of the grid it takes to `value`, or past it.
fn next_step(value: f32) -> i32 {
    // What is on the grid already may have got a tiny bit larger from adding up.
    ((value - 0.01) / GRID).ceil() as i32
}
