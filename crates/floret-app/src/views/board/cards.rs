//! What a card shows of its note: the title, and as much of the text as there is room for.

use chrono::{DateTime, Utc};
use floret_core::boards::Area;
use floret_core::i18n::TextKey;
use floret_core::markdown::{TaskProgress, derive_title};
use floret_core::model::{Note, NoteId};
use gpui_kit::component::text::TextViewState;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Pixels, SharedString, Styled as _, Window, div,
};

use super::BoardView;
use super::scaled::Scaled;
use super::viewport::Viewport;
use crate::assets::Lucide;
use crate::state::AppState;
use crate::theme::{NotePalette, note_palette_for, note_text_size, scaled_px, ui_rems};
use crate::views::note_links::LinkPlace;
use crate::views::note_text::NoteText;
use crate::views::widgets::task_progress_badge;

/// With less zoom than this, nobody can read the text, and a card shows its title only.
const MIN_TEXT_ZOOM: f32 = 0.5;
/// The size of that title, as large as the zoom makes it, but not smaller than the second.
const FAR_TITLE_SIZE: f32 = 26.;
const MIN_FAR_TITLE_SIZE: f32 = 10.5;
const CORNER_RADIUS: f32 = 8.;

/// The note of a card, ready to be drawn. It is only read again if it has changed.
pub(super) struct CardText {
    updated_at: DateTime<Utc>,
    title: SharedString,
    progress: TaskProgress,
    /// Only once it has been shown. With little zoom there are many cards without it.
    text: Option<(NoteText, Entity<TextViewState>)>,
}

impl Default for CardText {
    fn default() -> Self {
        Self {
            updated_at: DateTime::<Utc>::MIN_UTC,
            title: SharedString::default(),
            progress: TaskProgress::default(),
            text: None,
        }
    }
}

impl CardText {
    /// Takes over the title of the note as it is now.
    fn read_title(&mut self, note: &Note, state: &AppState) {
        if self.updated_at != note.updated_at || self.title.is_empty() {
            self.updated_at = note.updated_at;
            let untitled = state.locale().tr(TextKey::Untitled);
            self.title = note.display_title(untitled).into();
            self.progress = note.task_progress();
        }
    }

    /// Takes over the text of the note as it is now, for a card with this area.
    fn read_text(&mut self, note: NoteId, area: Area, app: &Entity<AppState>, cx: &mut App) {
        let (text, _) = self.text.get_or_insert_with(|| {
            let view = cx.new(|cx| TextViewState::markdown("", cx));
            (NoteText::new(app.read(cx)), view)
        });
        let state = app.read(cx);
        if let Some(note) = state.note(note) {
            let font_size = f32::from(state.config().font_size);
            let shown = visible_part(text_below_title(note), area, font_size);
            text.set(Some(note.id), shown, state);
        }
    }
}

impl BoardView {
    /// Reads what the cards in sight show, as far as it is new.
    pub(super) fn read_cards(&mut self, viewport: Viewport, cx: &mut Context<Self>) {
        let app = self.app.clone();
        let sight = viewport.in_sight();
        let shows_text = viewport.camera.zoom >= MIN_TEXT_ZOOM;
        for (id, area) in &self.scene.cards {
            let state = app.read(cx);
            let Some(note) = state.note(*id).filter(|_| area.overlaps(sight)) else {
                continue;
            };
            let card = self.cards.entry(*id).or_default();
            card.read_title(note, state);
            if shows_text {
                card.read_text(*id, *area, &app, cx);
            }
        }
    }

    pub(super) fn render_card(
        &self,
        id: NoteId,
        area: Area,
        viewport: Viewport,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let card = self.cards.get(&id)?;
        let note = self.app.read(cx).note(id)?;
        let (color, pinned) = (note.color, note.pinned);
        let palette = note_palette_for(color, cx);
        let place = viewport.place_of(area);
        let zoom = viewport.camera.zoom;
        let content = match &card.text {
            Some(text) if zoom >= MIN_TEXT_ZOOM => {
                let size = CardSize {
                    rem: cx.theme().font_size * zoom,
                    text: note_text_size(self.app.read(cx).config()) * zoom,
                };
                render_near(card, text, pinned, &palette, size, window, cx)
            }
            _ => render_far(card, viewport, &palette),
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
}

/// What the lengths in a card depend on.
#[derive(Clone, Copy)]
struct CardSize {
    rem: Pixels,
    text: Pixels,
}

/// The card the way a tile looks.
fn render_near(
    card: &CardText,
    (text, view): &(NoteText, Entity<TextViewState>),
    pinned: bool,
    palette: &NotePalette,
    size: CardSize,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let header = h_flex()
        .flex_none()
        .h(ui_rems(28.))
        .px(ui_rems(10.))
        .gap(ui_rems(6.))
        .rounded_t(ui_rems(CORNER_RADIUS - 1.))
        .bg(palette.header_bg)
        .text_color(palette.accent)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_sm()
                .font_medium()
                .child(card.title.clone()),
        )
        .when(card.progress.has_tasks(), |this| {
            this.child(task_progress_badge(card.progress, palette, true, cx))
        })
        .when(pinned, |this| this.child(Icon::new(Lucide::Pin).xsmall()));
    // Some lengths in the text are worked out here already, from the rem.
    let text = window.with_rem_size(Some(size.rem), |window| {
        text.view_in(view, LinkPlace::MainWindow, None, window, cx)
            .selectable(false)
            .scrollable(false)
            .px(ui_rems(10.))
            .py(ui_rems(6.))
            .text_size(size.text)
    });
    let content = v_flex()
        .size_full()
        .child(header)
        .child(div().flex_1().min_h_0().overflow_hidden().child(text));
    Scaled::new(size.rem, content).into_any_element()
}

/// The title, large enough to find the card by it.
fn render_far(card: &CardText, viewport: Viewport, palette: &NotePalette) -> AnyElement {
    let size = (FAR_TITLE_SIZE * viewport.camera.zoom).max(MIN_FAR_TITLE_SIZE);
    let size = scaled_px(size, viewport.ui_scale);
    div()
        .size_full()
        .p(size * 0.4)
        .text_size(size)
        .line_height(size * 1.25)
        .font_medium()
        .text_color(palette.accent)
        .child(card.title.clone())
        .into_any_element()
}

/// The text without the line that the title is taken from, if that is a heading or a line
/// of its own. A list or a table would miss its first line.
fn text_below_title(note: &Note) -> &str {
    let has_own_title = note
        .title_override
        .as_deref()
        .is_some_and(|title| !title.trim().is_empty());
    if has_own_title {
        return &note.body;
    }
    let body = note.body.trim_start_matches(['\r', '\n']);
    let (first, rest) = body.split_once('\n').unwrap_or((body, ""));
    let heading = first.trim_start_matches('#');
    let is_heading = heading.len() < first.len() && heading.starts_with([' ', '\t']);
    let is_line_of_its_own = first.starts_with(char::is_alphanumeric)
        && rest
            .lines()
            .next()
            .is_none_or(|next| next.trim().is_empty());
    // One that is too long for a title has to be shown.
    let is_whole = || derive_title(first).is_some_and(|title| !title.ends_with('…'));
    if (is_heading || is_line_of_its_own) && is_whole() {
        rest
    } else {
        &note.body
    }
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
    fn the_title_is_not_shown_twice() {
        let below = |body: &str| text_below_title(&Note::new(body)).to_owned();
        assert_eq!(below("# Trip\n\nPack the bags"), "\nPack the bags");
        assert_eq!(below("\n\n## Trip\nPack"), "Pack");
        assert_eq!(below("Trip\n\nPack"), "\nPack");
        assert_eq!(below("Trip"), "");
        assert_eq!(below("旅行\r\n\r\n打包"), "\r\n打包");
        assert_eq!(below(""), "");
    }

    #[test]
    fn a_line_that_belongs_to_the_text_stays() {
        for body in [
            "- [ ] milk\n- [x] eggs",
            "Two lines\nof one paragraph",
            "#tag\n\ntext",
            "| a | b |\n|---|---|",
            "```\ncode\n```",
        ] {
            assert_eq!(text_below_title(&Note::new(body)), body);
        }
        let long = format!("{}\n\nmore", "word ".repeat(80));
        assert_eq!(
            text_below_title(&Note::new(&long)),
            long,
            "cut in the title"
        );

        let mut named = Note::new("# Trip\n\nPack");
        named.title_override = Some("Summer".to_owned());
        assert_eq!(text_below_title(&named), named.body);
    }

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
