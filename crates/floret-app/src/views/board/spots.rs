//! What a click does in the text of a card: it ticks a task, follows a link, or folds a
//! section.
//!
//! That is only on a click. A card can still be dragged by every part of it, and a double
//! click anywhere else edits its note.

use floret_core::model::NoteId;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{App, Context, Pixels, Point, Window};

use super::BoardView;
use super::cards::MIN_TILE_ZOOM;
use super::scene::Target;
use crate::markdown_plugins::Spot;
use crate::views::note_links::{LinkPlace, go_to_url};

/// Something in the text of a card that a click does something with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CardSpot {
    note: NoteId,
    spot: Spot,
}

impl BoardView {
    /// What is at `point` of the window in the text of the card that `target` is. With less
    /// zoom than cards need to look like tiles, all of that is too small to be meant.
    pub(super) fn spot_at(
        &self,
        target: Target,
        point: Point<Pixels>,
        cx: &App,
    ) -> Option<CardSpot> {
        let Target::Card(note) = target else {
            return None;
        };
        let zoom = self.camera.zoom;
        let card = self.cards.get(&note).filter(|_| zoom >= MIN_TILE_ZOOM)?;
        let spot = card.spot_at(point, cx.theme().font_size * zoom, cx)?;
        Some(CardSpot { note, spot })
    }

    /// Does what a click there is for.
    pub(super) fn use_spot(&mut self, spot: CardSpot, window: &mut Window, cx: &mut Context<Self>) {
        let note = spot.note;
        match &spot.spot {
            Spot::Task(index) => {
                let state = self.app.read(cx);
                let shown = state.note(note).filter(|stored| {
                    let card = self.cards.get(&note);
                    card.is_some_and(|card| card.is_of(stored))
                });
                if let Some(body) = shown.map(|note| note.body.clone()) {
                    let index = *index;
                    self.app.update(cx, |state, cx| {
                        state.toggle_task_checkbox(note, index, body, cx);
                    });
                }
            }
            Spot::Link(url) => {
                let url = url.clone();
                // It may lead to another card on this board.
                window.defer(cx, move |window, cx| {
                    go_to_url(&url, Some(note), LinkPlace::MainWindow, false, window, cx);
                });
            }
            Spot::Section(index) => {
                let card = self.cards.get(&note);
                if let Some(section) = card.and_then(|card| card.section(*index)) {
                    self.app
                        .update(cx, |state, cx| state.toggle_section(note, section, cx));
                }
            }
        }
        self.used_spot = Some(spot);
    }
}
