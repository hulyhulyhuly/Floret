//! What a card shows of its note: the title, and as much of the text as there is room for.

use std::cell::Cell;
use std::rc::Rc;

use floret_core::boards::Area;
use floret_core::config::AppConfig;
use floret_core::i18n::TextKey;
use floret_core::markdown::TaskProgress;
use floret_core::model::{Note, NoteId};
use gpui_kit::component::text::TextViewState;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Div, Entity, InteractiveElement as _,
    IntoElement as _, ParentElement as _, Pixels, Point, SharedString, Styled as _, Window, div,
    relative,
};
use jiff::Timestamp;

use super::BoardView;
use super::scaled::Scaled;
use super::viewport::Viewport;
use crate::assets::Lucide;
use crate::markdown_plugins::{Section, Spot, zoomed};
use crate::state::AppState;
use crate::theme::{NotePalette, note_palette_for, note_text_size, scaled_px, ui_rems};
use crate::views::note_links::LinkPlace;
use crate::views::note_text::{NoteText, text_below_title};
use crate::views::widgets::task_progress_badge;

/// With less zoom than this, nobody could find a card by the title of a tile, so it gets a
/// larger one.
pub(super) const MIN_TILE_ZOOM: f32 = 0.5;
/// The size of that title, as large as the zoom makes it, but not smaller than the second.
const FAR_TITLE_SIZE: f32 = 26.;
const MIN_FAR_TITLE_SIZE: f32 = 10.5;
/// On a narrow card it is no larger than this part of the width, or there would only be room
/// for its first letter. The second is as small as it gets.
const NARROW_TITLE_SIZE: f32 = 0.2;
const MIN_NARROW_TITLE_SIZE: f32 = 7.;
/// The text is below that title, unless its letters are smaller than this in pixels of the
/// screen, where they are nothing but dots.
const MIN_TEXT_SIZE: f32 = 4.;
/// Nor is it there on a board with more cards than this. All of them may be in sight then,
/// and it would take too long to draw so many texts.
pub(super) const MAX_SMALL_TEXTS: usize = 100;
const CORNER_RADIUS: f32 = 8.;
/// The height of what is above the text.
const HEADER: f32 = 28.;

/// The note of a card, ready to be drawn. It is only read again if it has changed.
#[derive(Default)]
pub(super) struct CardText {
    updated_at: Timestamp = Timestamp::MIN,
    title: SharedString,
    progress: TaskProgress,
    /// Only once it has been shown. With little zoom there are many cards without it.
    text: Option<(NoteText, Entity<TextViewState>)>,
    /// A zoom, and the height that the note needed the last time that it was drawn.
    pub seen: Rc<Cell<Option<(f32, f32)>>>,
}

impl CardText {
    /// Takes over the title of the note as it is now.
    pub fn read_title(&mut self, note: &Note, state: &AppState) {
        if self.updated_at != note.updated_at || self.title.is_empty() {
            self.updated_at = note.updated_at;
            let untitled = state.locale().tr(TextKey::Untitled);
            self.title = note.display_title(untitled).into();
            self.progress = note.task_progress();
        }
    }

    /// Takes over the text of the note as it is now, for a card with this area. Returns
    /// whether it had another one before.
    pub fn read_text(
        &mut self,
        note: NoteId,
        area: Area,
        app: &Entity<AppState>,
        cx: &mut App,
    ) -> bool {
        let is_first = self.text.is_none();
        let (text, _) = self.text.get_or_insert_with(|| {
            let view = cx.new(|cx| TextViewState::markdown("", cx));
            (NoteText::new(app.read(cx)), view)
        });
        let state = app.read(cx);
        let Some(note) = state.note(note) else {
            return false;
        };
        let font_size = f32::from(state.config().font_size);
        let has_changed = text.set_part(Some(note.id), text_below_title(note), state, |text| {
            visible_part(text, area, font_size).len()
        });
        has_changed && !is_first
    }

    /// What shows the text, once that has been read.
    pub fn view(&self) -> Option<&Entity<TextViewState>> {
        self.text.as_ref().map(|(_, view)| view)
    }

    /// What a click at `point` of the window does something with, in the text of this card
    /// as it was last drawn, with this size of a rem.
    pub fn spot_at(&self, point: Point<Pixels>, rem: Pixels, cx: &App) -> Option<Spot> {
        let (text, view) = self.text.as_ref()?;
        text.prepared().spot_at(view.read(cx), point, rem)
    }

    /// Whether this is still the text of `note`.
    pub fn is_of(&self, note: &Note) -> bool {
        let text = self.text.as_ref();
        text.is_some_and(|(text, _)| *text_below_title(note) == **text.source())
    }

    /// The section with this index, see [`Spot::Section`].
    pub fn section(&self, index: usize) -> Option<&Section> {
        let (text, _) = self.text.as_ref()?;
        text.sections().get(index)
    }

    /// Whether the text is still being read, and the view has none or an earlier one.
    pub fn is_being_read(&self, cx: &App) -> bool {
        self.view().is_none_or(|view| view.read(cx).is_parsing())
    }
}

impl BoardView {
    /// Whether the cards show their texts, or only their titles.
    pub(super) fn shows_text(&self, viewport: Viewport, window: &Window, cx: &App) -> bool {
        let zoom = viewport.camera.zoom;
        let size = note_text_size(self.app.read(cx).config()) * zoom * window.scale_factor();
        zoom >= MIN_TILE_ZOOM
            || (size.as_f32() >= MIN_TEXT_SIZE && self.scene.cards.len() <= MAX_SMALL_TEXTS)
    }

    /// Reads what the cards in sight show, as far as it is new.
    pub(super) fn read_cards(
        &mut self,
        viewport: Viewport,
        shows_text: bool,
        cx: &mut Context<Self>,
    ) {
        let app = self.app.clone();
        let sight = viewport.in_sight();
        let mut changed = Vec::new();
        for (id, area) in &self.scene.cards {
            let state = app.read(cx);
            let Some(note) = state.note(*id).filter(|_| area.overlaps(sight)) else {
                continue;
            };
            let card = self.cards.entry(*id).or_default();
            card.read_title(note, state);
            if shows_text && card.read_text(*id, *area, &app, cx) {
                changed.push(*id);
            }
        }
        for id in changed {
            self.follow_note(id, cx);
        }
    }

    pub(super) fn render_card(
        &self,
        id: NoteId,
        area: Area,
        viewport: Viewport,
        shows_text: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let card = self.cards.get(&id)?;
        let color = self.app.read(cx).note(id)?.color;
        let palette = note_palette_for(color, cx);
        let place = viewport.place_of(area);
        let zoom = viewport.camera.zoom;
        let content = if zoom >= MIN_TILE_ZOOM {
            self.render_near(id, card, zoom, Some(area.height), window, cx)?
        } else {
            let text = card.text.as_ref().filter(|_| shows_text).map(|text| {
                let size = CardSize::at(zoom, self.app.read(cx).config(), window, cx);
                let text = render_text(id, text, size, window, cx);
                Scaled::new(size.rem, text).into_any_element()
            });
            let size = far_title_size(place.size.width, viewport);
            render_far(card.title.clone(), size, text, &palette)
        };
        let element = div()
            .debug_selector(move || format!("card-{id}"))
            .absolute()
            .left(place.origin.x)
            .top(place.origin.y)
            .w(place.size.width)
            .h(place.size.height)
            .rounded(scaled_px(CORNER_RADIUS * zoom, viewport.ui_scale))
            .border_1()
            .border_color(palette.border)
            .bg(palette.surface_bg)
            .text_color(palette.foreground)
            .shadow_sm()
            .overflow_hidden()
            .child(content);
        Some(element.into_any_element())
    }

    /// The card the way a tile looks. It is cut off where the card ends, which is `height`
    /// high. Without that, this is for finding out how large all of it is.
    pub(super) fn render_near(
        &self,
        id: NoteId,
        card: &CardText,
        zoom: f32,
        height: Option<f32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let state = self.app.read(cx);
        let note = state.note(id)?;
        let is_pinned = note.pinned;
        let palette = note_palette_for(note.color, cx);
        let size = CardSize::at(zoom, state.config(), window, cx);
        let title = div().text_sm().font_medium().child(card.title.clone());
        let title = if height.is_none() {
            title.whitespace_nowrap()
        } else {
            title.flex_1().min_w_0().truncate()
        };
        let header = h_flex()
            .flex_none()
            .h(ui_rems(HEADER))
            .px(ui_rems(10.))
            .gap(ui_rems(6.))
            .rounded_t(ui_rems(CORNER_RADIUS - 1.))
            .bg(palette.header_bg)
            .text_color(palette.accent)
            .child(title)
            .when(card.progress.has_tasks(), |this| {
                this.child(task_progress_badge(card.progress, &palette, true, cx))
            })
            .when(is_pinned, |this| {
                this.child(Icon::new(Lucide::Pin).xsmall())
            });
        let text = render_text(id, card.text.as_ref()?, size, window, cx);
        let content = v_flex().w_full().child(header);
        let Some(height) = height else {
            return Some(Scaled::new(size.rem, content.child(text)).into_any_element());
        };
        let text = div()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .when(self.scene.whole.contains(&id), |this| {
                let header = ui_rems(HEADER).to_pixels(size.rem);
                this.on_children_prepainted(Self::watch_height(
                    id,
                    card,
                    height,
                    (header, zoom),
                    cx,
                ))
            })
            .child(text);
        Some(Scaled::new(size.rem, content.h_full().child(text)).into_any_element())
    }
}

/// What the lengths in a card depend on.
#[derive(Clone, Copy)]
struct CardSize {
    rem: Pixels,
    text: Pixels,
    /// The height of a line, as a multiple of the size of the text.
    line: f32,
}

impl CardSize {
    fn at(zoom: f32, config: &AppConfig, window: &Window, cx: &App) -> Self {
        let rem = cx.theme().font_size;
        let text = note_text_size(config);
        let line = window.text_style().line_height;
        let line = line.to_pixels(text.into(), rem).round();
        // A line is a whole number of pixels high. Rounded to the nearest one, a text would
        // need more of its card at some zooms than at others, and be cut off there.
        let shown_line = (line * zoom).floor();
        Self {
            rem: rem * zoom,
            text: text * zoom,
            line: shown_line / (text * zoom),
        }
    }
}

fn render_text(
    id: NoteId,
    (text, view): &(NoteText, Entity<TextViewState>),
    size: CardSize,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    // Some lengths in it are worked out here already, from the rem.
    let view = window.with_rem_size(Some(size.rem), |window| {
        let view = text.view_in(view, LinkPlace::MainWindow, None, window, cx);
        zoomed(view, window, cx)
            .selectable(false)
            .scrollable(false)
            .px(ui_rems(10.))
            .py(ui_rems(6.))
            .text_size(size.text)
            .line_height(relative(size.line))
    });
    div()
        .debug_selector(move || format!("card-text-{id}"))
        .child(view)
}

/// The size of the title of a card that is seen from far away, and `width` wide in the window.
fn far_title_size(width: Pixels, viewport: Viewport) -> Pixels {
    let ui = |length: f32| scaled_px(length, viewport.ui_scale);
    let size = ui((FAR_TITLE_SIZE * viewport.camera.zoom).max(MIN_FAR_TITLE_SIZE));
    size.min(width * NARROW_TITLE_SIZE)
        .max(ui(MIN_NARROW_TITLE_SIZE))
}

/// The title, large enough to find the card by it, and below that the text, if any, as small
/// as the zoom makes it.
fn render_far(
    title: SharedString,
    size: Pixels,
    text: Option<AnyElement>,
    palette: &NotePalette,
) -> AnyElement {
    let title = div()
        .flex_none()
        .p(size * 0.3)
        .text_size(size)
        .line_height(size * 1.25)
        .font_medium()
        .text_color(palette.accent)
        .child(title);
    v_flex()
        .size_full()
        .child(title)
        .children(text.map(|text| div().flex_1().min_h_0().overflow_hidden().child(text)))
        .into_any_element()
}

/// The beginning of a text that has room in a card with this area, or a little more. So a
/// long note does not take longer to draw than a short one.
fn visible_part(text: &str, area: Area, font_size: f32) -> &str {
    let most_lines = (area.height / font_size) as usize + 1;
    // Most characters are higher than they are wide, and lines have space between them.
    let most_chars = (area.width * area.height / (font_size * font_size * 0.2)) as usize;
    let (mut lines, mut chars) = (0, 0);
    let mut end = 0;
    for line in text.split_inclusive('\n') {
        if lines > most_lines {
            break;
        }
        if let Some((rest, _)) = line.char_indices().nth(most_chars - chars) {
            return &text[..end + rest];
        }
        end += line.len();
        chars += line.chars().count();
        // Blank lines are no higher than what is between two paragraphs anyway.
        lines += usize::from(!line.trim().is_empty());
    }
    &text[..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_takes_no_more_text_than_it_can_show() {
        let area = Area::new(0., 0., 260., 180.);
        let short = "A few words.\n\nAnd more.";
        assert_eq!(visible_part(short, area, 14.), short);

        let lines = "line\n\n".repeat(1_000);
        let shown = visible_part(&lines, area, 14.);
        assert!(shown.lines().count() < 40 && shown.lines().count() > 13);

        let long = "字".repeat(100_000);
        let shown = visible_part(&long, area, 14.);
        assert!((1_000..2_000).contains(&shown.chars().count()));
        assert_eq!(visible_part("", area, 14.), "");
        let small = visible_part(&long, Area::new(0., 0., 1., 1.), 14.);
        assert_eq!(small, "");
    }
}
