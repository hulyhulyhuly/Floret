//! What is drawn of a board: only what is in sight, and from the back to the front the
//! frames, the lines with their labels, the cards, and what goes with the selection and
//! with what is being dragged.

use std::collections::HashSet;
use std::sync::Arc;

use floret_core::boards::Area;
use floret_core::model::NoteId;
use gpui_kit::component::{ActiveTheme as _, StyledExt as _};
use gpui_kit::{
    AnyElement, App, Bounds, Context, Div, Hsla, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, SharedString, Styled as _, Window, canvas, div, fill, point, px,
    size,
};

use super::BoardView;
use super::curve::Curve;
use super::drag::DragAction;
use super::scene::{Line, SIDES, SceneFrame, Target, frame_title_height};
use super::viewport::Viewport;
use crate::text::{AppText, tr_app};
use crate::theme::{scaled_px, ui_rems};
use crate::views::pointer_drag::pointer_listeners;

/// The dots in the background are this far apart, and with less zoom twice as far, or four
/// times, so that they never get too close to each other. In pixels of the board.
const DOT_SPACING: f32 = 40.;
const MIN_DOT_SPACING: f32 = 24.;
/// With less zoom than this, labels are too large for the lines they are on.
const MIN_LABEL_ZOOM: f32 = 0.4;
/// A label is no wider than this, at 100 % UI scale. It gets larger and smaller with the
/// zoom, as long as it can be read.
const LABEL_WIDTH: f32 = 180.;
const LABEL_HEIGHT: f32 = 20.;
const LABEL_ZOOM: (f32, f32) = (0.8, 2.);
/// A card that is drawn smaller than this has no dots. They would cover it.
const MIN_DOTTED_SIZE: f32 = 44.;
/// The size of such a dot, and how far the frame of what is selected is from it.
const LINK_DOT: f32 = 11.;
const SELECTION_GAP: f32 = 3.;

impl BoardView {
    /// The background. As the only thing that is always there, it also tells where the
    /// board is in the window, and what the pointer does outside of it.
    pub(super) fn render_ground(
        &self,
        viewport: Viewport,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let view = cx.entity().downgrade();
        let color = cx.theme().muted_foreground.opacity(0.28);
        let ground = canvas(
            move |bounds, _, cx| {
                let known = view.read_with(cx, |this, _| this.bounds);
                if known.is_ok_and(|known| known != bounds) {
                    // Nothing can be drawn again while it is being drawn.
                    cx.defer(move |cx| {
                        view.update(cx, |this, cx| this.set_bounds(bounds, cx)).ok();
                    });
                }
            },
            move |bounds, (), window, _| paint_dots(Viewport { bounds, ..viewport }, color, window),
        );
        div()
            .absolute()
            .inset_0()
            .child(ground.size_full())
            .child(pointer_listeners(
                Self::on_pointer_moved,
                Self::on_released,
                cx,
            ))
    }

    /// Everything on the board that is in sight.
    pub(super) fn render_picture(
        &self,
        viewport: Viewport,
        shows_text: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let sight = viewport.in_sight();
        let mut picture = Vec::new();
        let frames = self.scene.frames.iter();
        for frame in frames.filter(|frame| frame.area.overlaps(sight)) {
            picture.push(self.render_frame(frame, viewport, cx));
        }
        if !self.scene.lines.is_empty() {
            picture.push(self.render_lines(viewport, cx));
        }
        if viewport.camera.zoom >= MIN_LABEL_ZOOM {
            let lines = self.scene.lines.iter();
            picture.extend(lines.filter_map(|line| render_label(line, viewport, cx)));
        }
        let cards = self.scene.cards.iter();
        for (note, area) in cards.filter(|(_, area)| area.overlaps(sight)) {
            picture.extend(self.render_card(*note, *area, viewport, shows_text, window, cx));
        }
        self.render_handles(viewport, &mut picture, cx);
        self.render_drag(viewport, &mut picture, cx);
        if self.scene.cards.is_empty() && self.scene.frames.is_empty() {
            picture.push(render_hint(cx));
        }
        picture
    }

    fn render_frame(&self, frame: &SceneFrame, viewport: Viewport, cx: &App) -> AnyElement {
        let theme = cx.theme();
        let id = frame.id;
        let zoom = viewport.camera.zoom;
        let title_height = px(frame_title_height(1. / zoom) * viewport.scale());
        let text_size = scaled_px((14. * zoom).max(11.), viewport.ui_scale);
        placed(viewport.place_of(frame.area))
            .debug_selector(move || format!("frame-{id}"))
            .rounded(scaled_px(8. * zoom, viewport.ui_scale))
            .border_1()
            .border_color(theme.border)
            .bg(theme.secondary.opacity(0.45))
            .overflow_hidden()
            .child(
                div()
                    .h(title_height)
                    .px(text_size * 0.7)
                    .text_size(text_size)
                    .line_height(title_height)
                    .font_medium()
                    .text_color(theme.muted_foreground)
                    .truncate()
                    .child(SharedString::from(frame.title.clone())),
            )
            .into_any_element()
    }

    fn render_lines(&self, viewport: Viewport, cx: &App) -> AnyElement {
        let theme = cx.theme();
        let lines = Arc::clone(&self.scene.lines);
        let looks = LineLooks {
            usual: theme.muted_foreground.opacity(0.6),
            marked: theme.link,
            cards: self.selection.cards.iter().copied().collect(),
            line: match self.hover {
                Target::Line(from, to) => Some((from, to)),
                _ => self.selection.line,
            },
        };
        canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                let viewport = Viewport { bounds, ..viewport };
                looks.paint(&lines, viewport, window);
            },
        )
        .absolute()
        .size_full()
        .into_any_element()
    }

    /// What says which cards and frames are selected, and what they can be taken hold of by.
    fn render_handles(&self, viewport: Viewport, picture: &mut Vec<AnyElement>, cx: &App) {
        let theme = cx.theme();
        let sight = viewport.in_sight();
        let cards = self.selection.cards.iter();
        let cards = cards.filter_map(|note| self.scene.card(*note));
        let frames = self.selection.frames.iter();
        let frames = frames.filter_map(|id| Some(self.scene.frame(*id)?.area));
        for area in cards.chain(frames).filter(|area| area.overlaps(sight)) {
            picture.push(render_ring(area, theme.link, viewport));
        }
        let frame = self.cornered().and_then(|id| self.scene.frame(id));
        picture.extend(frame.map(|frame| render_corner(frame.area, theme.link, viewport)));
        let dotted = self.dotted();
        let Some((note, area)) = dotted.and_then(|note| Some((note, self.scene.card(note)?)))
        else {
            return;
        };
        let least = area.width.min(area.height) * viewport.camera.zoom;
        if least < MIN_DOTTED_SIZE {
            return;
        }
        let ui = |length: f32| scaled_px(length, viewport.ui_scale);
        picture.push(render_corner(area, theme.link, viewport));
        for side in SIDES {
            let is_hovered = self.hover == Target::Dot(note, side);
            let middle = viewport.place(side.middle_of(area));
            let diameter = ui(if is_hovered { LINK_DOT + 3. } else { LINK_DOT });
            picture.push(
                div()
                    .absolute()
                    .left(middle.x - diameter / 2.)
                    .top(middle.y - diameter / 2.)
                    .size(diameter)
                    .rounded_full()
                    .border_2()
                    .border_color(theme.link)
                    .bg(if is_hovered {
                        theme.link
                    } else {
                        theme.background
                    })
                    .into_any_element(),
            );
        }
    }

    /// The line or the area that is being drawn.
    fn render_drag(&self, viewport: Viewport, picture: &mut Vec<AnyElement>, cx: &App) {
        let theme = cx.theme();
        let Some(drag) = self.drag.as_ref().filter(|drag| drag.is_under_way) else {
            return;
        };
        match drag.action {
            DragAction::Link { from, side, to } => {
                let Some(start) = self.scene.card(from) else {
                    return;
                };
                let over = self.scene.card_at(to).filter(|note| *note != from);
                let end = over.and_then(|note| self.scene.card(note));
                let curve = match end {
                    Some(end) => Curve::between(start, end, false),
                    None => Curve::to_point(start, side, to),
                };
                picture.extend(end.map(|area| render_ring(area, theme.link, viewport)));
                let color = theme.link;
                let line = canvas(
                    |_, _, _| {},
                    move |bounds, (), window, _| {
                        paint_curve(
                            &curve,
                            color,
                            2.,
                            None,
                            Viewport { bounds, ..viewport },
                            window,
                        );
                    },
                );
                picture.push(line.absolute().size_full().into_any_element());
            }
            DragAction::Select { to, .. } => {
                let area = viewport.place_of(Area::between(drag.place(), to));
                picture.push(
                    placed(area)
                        .border_1()
                        .border_color(theme.link)
                        .bg(theme.link.opacity(0.12))
                        .into_any_element(),
                );
            }
            _ => {}
        }
    }
}

/// How lines are drawn.
struct LineLooks {
    usual: Hsla,
    marked: Hsla,
    /// Lines that lead to one of these are marked, and this one.
    cards: HashSet<NoteId>,
    line: Option<(NoteId, NoteId)>,
}

impl LineLooks {
    fn paint(&self, lines: &[Line], viewport: Viewport, window: &mut Window) {
        let sight = viewport.in_sight();
        for line in lines {
            if !line.curve.bounds().overlaps(sight) {
                continue;
            }
            let (from, to) = (line.link.from, line.link.to);
            let is_chosen = self.line == Some((from, to));
            let is_marked = is_chosen || self.cards.contains(&from) || self.cards.contains(&to);
            let color = if is_marked { self.marked } else { self.usual };
            let width = if is_chosen { 2.6 } else { 1.6 };
            // One that is only in the text of a note cannot be removed here.
            let dashes = line.is_in_text().then_some((6., 4.));
            paint_curve(&line.curve, color, width, dashes, viewport, window);
        }
    }
}

/// `width` and `dashes` are at 100 % UI scale. They hardly get smaller with the zoom.
fn paint_curve(
    curve: &Curve,
    color: Hsla,
    width: f32,
    dashes: Option<(f32, f32)>,
    viewport: Viewport,
    window: &mut Window,
) {
    let scale = viewport.ui_scale * viewport.camera.zoom.clamp(0.6, 1.4);
    let place = |spot| viewport.bounds.origin + viewport.place(spot);
    let dashes = dashes.map(|(line, gap)| [px(line * scale), px(gap * scale)]);
    let dashes = dashes.as_ref().map(<[Pixels; 2]>::as_slice);
    if let Some(line) = curve.line(px(width * scale), dashes, place) {
        window.paint_path(line, color);
    }
    for head in curve.arrow_heads(place) {
        window.paint_path(head, color);
    }
}

fn paint_dots(viewport: Viewport, color: Hsla, window: &mut Window) {
    let mut spacing = DOT_SPACING;
    while spacing * viewport.camera.zoom < MIN_DOT_SPACING {
        spacing *= 2.;
    }
    let sight = viewport.in_sight();
    let diameter = px((1.6 * viewport.ui_scale).round().max(1.));
    let from = ((sight.x / spacing).ceil(), (sight.y / spacing).ceil());
    let columns = ((sight.right() / spacing).floor() - from.0) as i32;
    let rows = ((sight.bottom() / spacing).floor() - from.1) as i32;
    for row in 0..=rows {
        for column in 0..=columns {
            let spot = (
                (from.0 + column as f32) * spacing,
                (from.1 + row as f32) * spacing,
            );
            let at = viewport.bounds.origin + viewport.place(spot);
            let corner = at - point(diameter / 2., diameter / 2.);
            let dot = fill(Bounds::new(corner, size(diameter, diameter)), color);
            window.paint_quad(dot.corner_radii(diameter / 2.));
        }
    }
}

/// What a link is called, in the middle of its line.
fn render_label(line: &Line, viewport: Viewport, cx: &App) -> Option<AnyElement> {
    let label = line.link.label.clone()?;
    let theme = cx.theme();
    let middle = line.curve.middle();
    let at = viewport.place(middle);
    let zoom = viewport.camera.zoom.clamp(LABEL_ZOOM.0, LABEL_ZOOM.1);
    let ui = |length: f32| scaled_px(length * zoom, viewport.ui_scale);
    let (width, height) = (ui(LABEL_WIDTH), ui(LABEL_HEIGHT));
    let is_in_sight = at.x > -width
        && at.y > -height
        && at.x < viewport.bounds.size.width + width
        && at.y < viewport.bounds.size.height + height;
    is_in_sight.then(|| {
        div()
            .absolute()
            .left(at.x - width / 2.)
            .top(at.y - height / 2.)
            .w(width)
            .h(height)
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .max_w_full()
                    .px(ui(7.))
                    .rounded_full()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.background)
                    .text_size(ui(12.))
                    .line_height(ui(LABEL_HEIGHT) - px(2.))
                    .text_color(theme.muted_foreground)
                    .truncate()
                    .child(SharedString::from(label)),
            )
            .into_any_element()
    })
}

/// A line around a card or a frame.
fn render_ring(area: Area, color: Hsla, viewport: Viewport) -> AnyElement {
    let gap = scaled_px(SELECTION_GAP, viewport.ui_scale);
    placed(viewport.place_of(area).dilate(gap))
        .rounded(scaled_px(8. * viewport.camera.zoom, viewport.ui_scale) + gap)
        .border_2()
        .border_color(color)
        .into_any_element()
}

/// What a card or a frame is given another size by.
fn render_corner(area: Area, color: Hsla, viewport: Viewport) -> AnyElement {
    let ui = |length: f32| scaled_px(length, viewport.ui_scale);
    let corner = viewport.place((area.right(), area.bottom()));
    div()
        .absolute()
        .left(corner.x - ui(13.))
        .top(corner.y - ui(13.))
        .size(ui(8.))
        .border_r_2()
        .border_b_2()
        .rounded_br(ui(3.))
        .border_color(color.opacity(0.7))
        .into_any_element()
}

/// What an empty board says.
fn render_hint(cx: &App) -> AnyElement {
    div()
        .debug_selector(|| "board-hint".into())
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .p_6()
        .child(
            div()
                .max_w(ui_rems(420.))
                .text_center()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(tr_app(cx, AppText::BoardIsEmpty)),
        )
        .into_any_element()
}

/// An element with these bounds in what shows the board.
fn placed(bounds: Bounds<Pixels>) -> Div {
    div()
        .absolute()
        .left(bounds.origin.x)
        .top(bounds.origin.y)
        .w(bounds.size.width)
        .h(bounds.size.height)
}
