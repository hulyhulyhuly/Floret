//! Gives a card the size at which all of its note can be seen.
//!
//! How much room a text needs is only known once it has been laid out, and GPUI does that
//! while it draws. So the next frame lays out the whole note on the side, and the card gets
//! its size after that.

use floret_core::boards::{Area, CARD_SIZE, MAX_ITEM_SIZE};
use floret_core::model::NoteId;
use gpui_kit::{
    AnyElement, App, AvailableSpace, Context, IntoElement as _, Styled as _, Subscription, Window,
    canvas, px, size,
};

use super::cards::{CardText, MIN_TILE_ZOOM};
use super::scene::{Moves, Target};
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

/// A card that is about to get as large as its note.
pub(super) struct Fitting {
    note: NoteId,
    /// All of the note. The card itself only has as much as it shows.
    whole: CardText,
    /// How wide the card may get.
    widest: f32,
    /// Whether a card that is as large as its note already gets its earlier size.
    goes_back: bool,
    _reading: Option<Subscription>,
}

impl BoardView {
    /// Makes a card as large as its note. With `goes_back`, one that is that already gets
    /// the size that it had before.
    pub(super) fn fit_card(&mut self, note: NoteId, goes_back: bool, cx: &mut Context<Self>) {
        self.store_moves(cx);
        let app = self.app.clone();
        let state = app.read(cx);
        let (Some(content), Some(card)) = (state.note(note), self.scene.card(note)) else {
            return;
        };
        let widest = card
            .width
            .max(f32::from(state.config().font_size) * MAX_LINE);
        let mut whole = CardText::default();
        whole.read_title(content, state);
        let largest = Area {
            width: widest,
            height: MAX_ITEM_SIZE,
            ..card
        };
        whole.read_text(note, largest, &app, cx);
        // A long text is read on another thread.
        let reading = whole.view();
        let reading = reading.map(|view| cx.observe(view, |_, _, cx| cx.notify()));
        self.fitting = Some(Fitting {
            note,
            whole,
            widest,
            goes_back,
            _reading: reading,
        });
        cx.notify();
    }

    /// Lays out the note of a card that is to fit it. Nothing of that is to be seen.
    pub(super) fn render_fitting(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let fitting = self.fitting.as_ref()?;
        let (note, widest) = (fitting.note, fitting.widest);
        let card = self.scene.card(note)?;
        if fitting.whole.is_being_read(cx) {
            return None;
        }
        let ui_scale = current_ui_scale(cx);
        let [Some(near), Some(far)] = ZOOMS.map(|zoom| {
            let content = self.render_near(note, &fitting.whole, zoom, true, window, cx)?;
            let scale = zoom * ui_scale;
            Some(Layout { scale, content })
        }) else {
            return None;
        };
        let view = cx.entity().downgrade();
        let layout = canvas(
            move |_, window, cx| {
                let fitted = fitted(card, widest, [near, far], window, cx);
                // Nothing can be drawn again while it is being drawn.
                cx.defer(move |cx| {
                    view.update(cx, |this, cx| this.give_size(note, fitted, cx))
                        .ok();
                });
            },
            |_, (), _, _| {},
        );
        Some(layout.absolute().into_any_element())
    }

    /// Gives a card the area that its note needs. The size is stored a little later: images
    /// may still be on their way, and need more of it.
    fn give_size(&mut self, note: NoteId, fitted: Area, cx: &mut Context<Self>) {
        let Some(card) = self.scene.card(note) else {
            return;
        };
        let Some(fitting) = self.fitting.as_mut().filter(|fitting| fitting.note == note) else {
            return;
        };
        let goes_back = std::mem::take(&mut fitting.goes_back);
        let is_fitted =
            (card.width - fitted.width).abs() < 1. && (card.height - fitted.height).abs() < 1.;
        let area = if !is_fitted {
            let size = (card.width, card.height);
            self.sizes_before.entry(note).or_insert(size);
            fitted
        } else if goes_back {
            self.fitting = None;
            let (width, height) = self.sizes_before.remove(&note).unwrap_or(CARD_SIZE);
            Area {
                width,
                height,
                ..card
            }
        } else {
            if self.moves.is_empty() {
                self.fitting = None;
            }
            return;
        };
        self.move_for_now(Moves::of(Target::Card(note), area), cx);
        self.bring_into_sight(area, cx);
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

/// The area that `card` has with room for a note, but at most as wide as `widest`. `layouts`
/// has that note at each of the [`ZOOMS`].
fn fitted(
    card: Area,
    widest: f32,
    mut layouts: [Layout; ZOOMS.len()],
    window: &mut Window,
    cx: &mut App,
) -> Area {
    let line = layouts[0].width(window, cx) + SPARE_WIDTH;
    // It never gets narrower, as somebody may have made it that wide.
    let least = next_step(card.x + line.min(widest).max(card.width));
    let most = next_step(card.x + widest);
    let width_at = |step: i32| step as f32 * GRID - card.x;
    let mut heights_at = |width| {
        layouts
            .each_mut()
            .map(|layout| layout.height(width, window, cx))
    };
    let step = if least < most {
        // The cells of a table wrap in a card that is higher than the widest one would be.
        let lowest = heights_at(width_at(most));
        let steps: Vec<_> = (least..most).collect();
        let wrapped = steps.partition_point(|step| {
            let heights = heights_at(width_at(*step) - SPARE_WIDTH);
            heights
                .iter()
                .zip(&lowest)
                .any(|(height, lowest)| height > lowest)
        });
        steps.get(wrapped).copied().unwrap_or(most)
    } else {
        least
    };
    let width = width_at(step);
    let height = heights_at(width).into_iter().fold(0., f32::max);
    let height = next_step(card.y + height) as f32 * GRID - card.y;
    Area {
        width,
        height: height.min(MAX_ITEM_SIZE),
        ..card
    }
}

/// How many steps of the grid it takes to `value`, or past it.
fn next_step(value: f32) -> i32 {
    // What is on the grid already may have got a tiny bit larger from adding up.
    ((value - 0.01) / GRID).ceil() as i32
}
